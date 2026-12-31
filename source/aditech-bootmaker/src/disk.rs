//! USB drives: listing, erasing and writing. Only USB / SD drives that hold neither Windows nor the boot files are ever shown.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::i18n::{t, tf};
use crate::image::Kind;
use crate::setup::WinOptions;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Disk {
    #[serde(rename = "Number")]
    pub number: u32,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Size")]
    pub size: u64,
    #[serde(rename = "Bus", default)]
    pub bus: String,
    #[serde(rename = "Letters", default)]
    pub letters: String,
    #[serde(rename = "Sector", default)]
    pub sector: u32,
}

impl Disk {
    pub fn title(&self) -> String {
        let letters: Vec<String> = self.letters.chars().map(|c| format!("{c}:")).collect();
        let l = if letters.is_empty() { String::new() } else { format!(" ({})", letters.join(" ")) };
        format!("{}{} · {}", self.name.trim(), l, human(self.size))
    }
}

pub fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e12 {
        format!("{:.1} TB", f / 1e12)
    } else if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.0} MB", f / 1e6)
    } else {
        format!("{} KB", n / 1000)
    }
}

// ------------------------------------------------------------------ PowerShell

/// Single quotes for PowerShell strings.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Runs a PowerShell script without a window. Returns stdout, or the error text.
pub fn ps(script: &str) -> Result<String, String> {
    let full = format!("$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8\ntry {{\n{script}\n}} catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}");
    // -EncodedCommand runs the script as one piece. ("-Command -" reads stdin line by line like the
    // interactive prompt, so multi-line blocks never ran and the drive list came back empty.)
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode_ps(&full)]);
    run_quiet(cmd)
}

/// PowerShell's -EncodedCommand: base64 of the UTF-16LE script.
pub fn encode_ps(script: &str) -> String {
    use base64::Engine as _;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn run_quiet(mut cmd: std::process::Command) -> Result<String, String> {
    use std::process::Stdio;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    let so = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(so)
    } else {
        let se = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if se.is_empty() { so } else { se })
    }
}

/// Runs a program without a window and returns its output (for DISM and bootsect).
pub fn run(exe: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(text.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("error").to_string())
    }
}

const LIST: &str = r#"
$d = @(Get-Disk | Where-Object { @('USB','SD','MMC') -contains [string]$_.BusType -and -not $_.IsBoot -and -not $_.IsSystem -and $_.Size -gt 0 })
$out = @(foreach ($x in $d) {
  $l = @(Get-Partition -DiskNumber $x.Number -ErrorAction SilentlyContinue | Where-Object { $_.DriveLetter } | ForEach-Object { [string]$_.DriveLetter })
  # never offer a drive that holds the running Windows or its page file
  if ($l -contains $env:SystemDrive.Substring(0,1)) { continue }
  [pscustomobject]@{ Number=[int]$x.Number; Name=[string]$x.FriendlyName; Size=[int64]$x.Size; Bus=[string]$x.BusType; Letters=($l -join ''); Sector=[int]$x.LogicalSectorSize }
})
if ($out.Count -eq 0) { '[]' } else { ConvertTo-Json -InputObject $out -Compress }
"#;

pub fn list() -> Result<Vec<Disk>, String> {
    if !cfg!(windows) {
        return Ok(vec![]);
    }
    let out = ps(LIST)?;
    if out.trim().is_empty() {
        return Ok(vec![]);
    }
    let v: serde_json::Value = serde_json::from_str(&out).map_err(|e| format!("{e}: {out}"))?;
    let items = match v {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Null => vec![],
        one => vec![one],
    };
    Ok(items.into_iter().filter(|x| !x.is_null()).filter_map(|x| serde_json::from_value(x).ok()).collect())
}

/// The drive must still be the same one the person picked (drive numbers change when drives are replugged).
pub fn recheck(d: &Disk) -> Result<(), String> {
    let now = list()?;
    match now.iter().find(|x| x.number == d.number) {
        Some(x) if x.size == d.size && x.name == d.name => Ok(()),
        _ => Err(t("แฟลชไดรฟ์ถูกถอดหรือเปลี่ยนไป กรุณากดรีเฟรชแล้วเลือกใหม่").to_string()),
    }
}

// ------------------------------------------------------------------ progress

#[derive(Default)]
pub struct Status {
    pub stage: String,
    pub frac: f32,
    pub bytes: u64,
    pub total: u64,
    pub log: Vec<String>,
}

#[derive(Clone)]
pub struct Job {
    pub status: Arc<Mutex<Status>>,
    pub cancel: Arc<AtomicBool>,
}

impl Job {
    pub fn new() -> Self {
        Job { status: Arc::new(Mutex::new(Status::default())), cancel: Arc::new(AtomicBool::new(false)) }
    }
    fn stage(&self, s: impl Into<String>) {
        let s = s.into();
        let mut st = self.status.lock().unwrap();
        st.log.push(s.clone());
        st.stage = s;
        st.frac = 0.0;
        st.bytes = 0;
        st.total = 0;
    }
    fn progress(&self, done: u64, total: u64) {
        let mut st = self.status.lock().unwrap();
        st.bytes = done;
        st.total = total;
        st.frac = if total == 0 { 0.0 } else { (done as f64 / total as f64) as f32 };
    }
    pub fn cancelled_pub(&self) -> Result<(), String> {
        self.cancelled()
    }
    pub fn set_stage(&self, s: impl Into<String>) {
        self.stage(s)
    }
    pub fn set_progress(&self, done: u64, total: u64) {
        self.progress(done, total)
    }
    fn cancelled(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(t("ยกเลิกแล้ว แฟลชไดรฟ์อาจยังใช้งานไม่ได้ ให้ทำใหม่อีกครั้ง").to_string())
        } else {
            Ok(())
        }
    }
}

// ------------------------------------------------------------------ raw writing

/// Memory aligned to 4096 bytes: required for unbuffered disk I/O.
pub struct Aligned {
    ptr: *mut u8,
    len: usize,
}

impl Aligned {
    pub fn new(len: usize) -> Self {
        let layout = std::alloc::Layout::from_size_align(len, 4096).unwrap();
        let ptr = unsafe { std::alloc::alloc_zeroed(layout) };
        assert!(!ptr.is_null());
        Aligned { ptr, len }
    }
    pub fn buf(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Aligned {
    fn drop(&mut self) {
        unsafe { std::alloc::dealloc(self.ptr, std::alloc::Layout::from_size_align(self.len, 4096).unwrap()) }
    }
}

pub fn read_full(f: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        let n = f.read(&mut buf[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    Ok(got)
}

pub fn open_device(path: &str, write: bool) -> io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(write);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ|WRITE, FILE_FLAG_NO_BUFFERING|FILE_FLAG_WRITE_THROUGH
        o.share_mode(3).custom_flags(0x2000_0000 | 0x8000_0000);
    }
    o.open(path)
}

pub const CHUNK: usize = 4 << 20;

/// Copies `src` (plain or compressed) to `dst` sector by sector, then reads it back and compares.
pub fn write_raw(src: &Path, dst: &str, sector: usize, verify: bool, job: &Job) -> Result<(), String> {
    let o = crate::packed::open(src).map_err(|e| e.to_string())?;
    let consumed = o.consumed.clone();
    let total = o.total;
    write_stream(o.reader, &move || (consumed.load(std::sync::atomic::Ordering::Relaxed), total), dst, 0, sector, verify, job).map(|_| ())
}

/// Writes a stream at `offset` on `dst`. `progress` gives (done, total) for the bar.
/// Returns the number of bytes written.
pub fn write_stream(mut inp: impl Read, progress: &dyn Fn() -> (u64, u64), dst: &str, offset: u64, sector: usize, verify: bool, job: &Job) -> Result<u64, String> {
    let sector = sector.max(512);
    let mut out = open_device(dst, true).map_err(|e| tf("เปิดแฟลชไดรฟ์เพื่อเขียนไม่ได้: {0}", &[e.to_string()]))?;
    out.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    let mut buf = Aligned::new(CHUNK);
    let mut hash = Sha256::new();
    let mut done = 0u64;
    // The first sector (partition table) is written last, so Windows does not find and
    // mount half-written partitions while the rest is still being copied.
    let mut first = Aligned::new(sector.max(4096));
    job.stage(t("กำลังเขียนลงแฟลชไดรฟ์"));
    loop {
        job.cancelled()?;
        let b = buf.buf();
        let n = read_full(&mut inp, b).map_err(|e| tf("อ่านไฟล์อิมเมจไม่ได้: {0}", &[e.to_string()]))?;
        if n == 0 {
            break;
        }
        hash.update(&b[..n]);
        let padded = n.div_ceil(sector) * sector;
        b[n..padded].fill(0);
        if done == 0 {
            first.buf()[..sector].copy_from_slice(&b[..sector]);
            b[..sector].fill(0);
        }
        out.write_all(&b[..padded]).map_err(|e| tf("เขียนไม่สำเร็จที่ตำแหน่ง {0}: {1}", &[human(done), e.to_string()]))?;
        done += n as u64;
        let (d, t_) = progress();
        job.progress(d, t_);
    }
    let total = done;
    if total > 0 {
        out.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        out.write_all(&first.buf()[..sector]).map_err(|e| tf("เขียนไม่สำเร็จที่ตำแหน่ง {0}: {1}", &["0".to_string(), e.to_string()]))?;
    }
    out.flush().map_err(|e| e.to_string())?;
    if !verify {
        return Ok(total);
    }
    job.stage(t("กำลังอ่านกลับมาตรวจว่าเขียนถูกต้อง"));
    let want = hash.finalize();
    drop(out);
    let mut back = open_device(dst, false).map_err(|e| e.to_string())?;
    back.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut left = total;
    while left > 0 {
        job.cancelled()?;
        let b = buf.buf();
        let want_n = (left as usize).min(CHUNK);
        let ask = want_n.div_ceil(sector) * sector;
        let n = read_full(&mut back, &mut b[..ask]).map_err(|e| e.to_string())?;
        if n < want_n {
            return Err(t("อ่านกลับได้ไม่ครบ แฟลชไดรฟ์อาจเสียหรือเป็นของปลอม").to_string());
        }
        h.update(&b[..want_n]);
        left -= want_n as u64;
        job.progress(total - left, total);
    }
    if h.finalize() != want {
        return Err(t("ข้อมูลที่อ่านกลับไม่ตรงกับไฟล์ แฟลชไดรฟ์อาจเสียหรือเป็นของปลอม").to_string());
    }
    Ok(total)
}

/// macOS Recovery for Intel Macs: GPT with one HFS+/APFS partition holding BaseSystem.
fn write_mac(p: &Plan, job: &Job) -> Result<(), String> {
    let part = crate::dmg::open(&p.image)?;
    if (p.disk.sector as u64).max(512) != 512 {
        return Err(t("แฟลชไดรฟ์นี้ใช้เซกเตอร์ 4K ใช้ทำแฟลชไดรฟ์ Mac ไม่ได้ ลองลูกอื่น").to_string());
    }
    let layout = crate::gpt::build(p.disk.size, part.bytes, if part.apfs { crate::gpt::APFS } else { crate::gpt::HFS_PLUS }, "macOS Base System")
        .map_err(|_| tf("ไฟล์ใหญ่ ({0}) กว่าแฟลชไดรฟ์ ({1})", &[human(part.bytes), human(p.disk.size)]))?;
    job.stage(t("ล้างพาร์ทิชันเดิม"));
    ps(&clear_script(p.disk.number))?;
    let dev = format!("\\\\.\\PhysicalDrive{}", p.disk.number);
    write_mac_image(&p.image, &part, layout, &dev, p.verify, job)?;
    let _ = ps("Update-HostStorageCache");
    Ok(())
}

fn write_mac_image(image: &Path, part: &crate::dmg::Partition, layout: crate::gpt::Layout, dev: &str, verify: bool, job: &Job) -> Result<(), String> {
    let reader = part.reader(image).map_err(|e| e.to_string())?;
    let consumed = reader.consumed.clone();
    let total_c = std::fs::metadata(image).map(|m| m.len()).unwrap_or(0);
    let stream = std::io::Cursor::new(layout.primary).chain(reader);
    write_stream(stream, &move || (consumed.load(std::sync::atomic::Ordering::Relaxed), total_c), dev, 0, 512, verify, job)?;
    // backup GPT at the very end of the drive
    let mut out = open_device(dev, true).map_err(|e| e.to_string())?;
    let mut b = Aligned::new(layout.backup.len().div_ceil(4096) * 4096);
    b.buf()[..layout.backup.len()].copy_from_slice(&layout.backup);
    out.seek(SeekFrom::Start(layout.backup_offset)).map_err(|e| e.to_string())?;
    out.write_all(&b.buf()[..layout.backup.len()]).map_err(|e| tf("เขียนไม่สำเร็จที่ตำแหน่ง {0}: {1}", &[human(layout.backup_offset), e.to_string()]))?;
    out.flush().map_err(|e| e.to_string())?;
    Ok(())
}

// ------------------------------------------------------------------ the whole job

#[derive(Clone)]
pub struct Plan {
    pub disk: Disk,
    pub image: PathBuf,
    pub kind: Kind,
    pub gpt: bool,
    pub label: String,
    pub verify: bool,
    pub win: WinOptions,
}

pub fn clear_script(n: u32) -> String {
    // Robustly wipe the drive back to RAW. Clear-Disk alone can leave some drives
    // still "initialized" (so a later Initialize-Disk fails with "The disk has
    // already been initialized"), so if the disk is not RAW afterwards we fall
    // back to diskpart `clean`, which zeroes the partition table at a low level.
    format!(
        "$n={n}\n\
         Set-Disk -Number $n -IsReadOnly $false -ErrorAction SilentlyContinue\n\
         Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue | Remove-Partition -Confirm:$false -ErrorAction SilentlyContinue\n\
         Clear-Disk -Number $n -RemoveData -RemoveOEM -Confirm:$false -ErrorAction SilentlyContinue\n\
         Start-Sleep -Milliseconds 400\n\
         if ((Get-Disk -Number $n).PartitionStyle -ne 'RAW') {{ @(\"select disk $n\",\"clean\",\"rescan\") | diskpart | Out-Null; Start-Sleep -Milliseconds 700 }}\n"
    )
}

/// FAT32 label: 11 characters, upper case, no symbols Windows rejects.
pub fn fat_label(s: &str) -> String {
    let l: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == ' ').take(11).collect::<String>().to_ascii_uppercase();
    if l.trim().is_empty() {
        "BOOT".into()
    } else {
        l.trim().to_string()
    }
}

/// Creates one FAT32 partition and returns its drive letter. `size` is a PowerShell expression in bytes.
pub fn new_fat_partition(n: u32, gpt: bool, size: &str, label: &str, active: bool) -> Result<char, String> {
    let part = if gpt { "-GptType '{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}'".to_string() } else if active { "-IsActive".into() } else { String::new() };
    let script = format!(
        "$n={n}\n$size = [int64]({size})\n$p = New-Partition -DiskNumber $n -Size $size {part} -AssignDriveLetter\nStart-Sleep -Milliseconds 800\n$v = Format-Volume -Partition $p -FileSystem FAT32 -NewFileSystemLabel {} -Confirm:$false -Force\n[string](Get-Partition -DiskNumber $n -PartitionNumber $p.PartitionNumber).DriveLetter",
        ps_quote(&fat_label(label))
    );
    let out = ps(&script)?;
    out.trim().chars().last().filter(|c| c.is_ascii_alphabetic()).ok_or_else(|| t("Windows ไม่ได้ให้ตัวอักษรไดรฟ์กับแฟลชไดรฟ์").to_string())
}

pub fn init_disk(n: u32, gpt: bool) -> Result<(), String> {
    // After clear_script the disk is normally RAW, so Initialize-Disk just works.
    // Guard against the "already been initialized" error: only initialize a RAW
    // disk; if it is somehow already initialized to the wrong style, convert it
    // with diskpart instead of letting Initialize-Disk throw.
    let style = if gpt { "GPT" } else { "MBR" };
    let conv = if gpt { "gpt" } else { "mbr" };
    ps(&format!(
        "{clear}\
         $s = (Get-Disk -Number $n).PartitionStyle\n\
         if ($s -eq 'RAW') {{ Initialize-Disk -Number $n -PartitionStyle {style} }}\n\
         elseif ($s -ne '{style}') {{ @(\"select disk $n\",\"clean\",\"convert {conv}\") | diskpart | Out-Null }}\n\
         Start-Sleep -Milliseconds 500",
        clear = clear_script(n)
    ))
    .map(|_| ())
}

/// Mounts an ISO and returns its drive letter.
pub fn mount(iso: &Path) -> Result<char, String> {
    let q = ps_quote(&iso.to_string_lossy());
    let out = ps(&format!(
        "$i = Get-DiskImage -ImagePath {q}\nif (-not $i.Attached) {{ $i = Mount-DiskImage -ImagePath {q} -PassThru; Start-Sleep -Milliseconds 700 }}\n[string](($i | Get-Volume).DriveLetter)"
    ))?;
    out.trim().chars().next().filter(|c| c.is_ascii_alphabetic()).ok_or_else(|| t("เปิดไฟล์ ISO ไม่ได้").to_string())
}

pub fn dismount(iso: &Path) {
    let _ = ps(&format!("Dismount-DiskImage -ImagePath {} | Out-Null", ps_quote(&iso.to_string_lossy())));
}

const FAT_MAX: u64 = 4_294_967_295;

/// What is on a mounted ISO, and whether it fits FAT32.
pub struct Source {
    pub root: PathBuf,
    pub files: Vec<(PathBuf, u64)>,
    pub wim: PathBuf,
    pub big_wim: bool,
    /// bytes that end up on the USB drive
    pub total: u64,
}

pub fn scan_source(letter: char, kind: Kind) -> Result<Source, String> {
    let root = PathBuf::from(format!("{letter}:\\"));
    let wim = root.join("sources").join("install.wim");
    let esd = root.join("sources").join("install.esd");
    if kind == Kind::Windows && !wim.exists() && !esd.exists() {
        return Err(t("ไม่ใช่ไฟล์ติดตั้ง Windows (ไม่พบ sources\\install.wim)").to_string());
    }
    let big_wim = wim.exists() && std::fs::metadata(&wim).map(|m| m.len()).unwrap_or(0) > FAT_MAX;
    if esd.exists() && std::fs::metadata(&esd).map(|m| m.len()).unwrap_or(0) > FAT_MAX {
        return Err(t("install.esd ใหญ่เกิน 4 GB ยังไม่รองรับ").to_string());
    }
    let files = walk(&root).map_err(|e| e.to_string())?;
    if let Some((f, _)) = files.iter().find(|(f, s)| *s > FAT_MAX && !(big_wim && *f == wim)) {
        return Err(tf("ไฟล์ {0} ใหญ่เกิน 4 GB ใส่ใน FAT32 ไม่ได้", &[f.display().to_string()]));
    }
    let wim_size = if big_wim { std::fs::metadata(&wim).map(|m| m.len()).unwrap_or(0) } else { 0 };
    let total: u64 = files.iter().filter(|(f, _)| !(big_wim && *f == wim)).map(|(_, s)| s).sum::<u64>() + wim_size;
    Ok(Source { root, files, wim, big_wim, total })
}

/// Copies a mounted ISO to a freshly formatted drive (and splits a big install.wim).
pub fn copy_source(src: &Source, dst: char, job: &Job) -> Result<(), String> {
    let droot = PathBuf::from(format!("{dst}:\\"));
    job.stage(t("คัดลอกไฟล์"));
    let total: u64 = src.files.iter().filter(|(f, _)| !(src.big_wim && *f == src.wim)).map(|(_, s)| s).sum();
    let mut done = 0u64;
    let mut buf = vec![0u8; CHUNK];
    for (f, _) in &src.files {
        if src.big_wim && *f == src.wim {
            continue;
        }
        let rel = f.strip_prefix(&src.root).unwrap();
        let to = droot.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut a = File::open(f).map_err(|e| e.to_string())?;
        let mut b = File::create(&to).map_err(|e| tf("คัดลอก {0} ไม่ได้: {1}", &[rel.display().to_string(), e.to_string()]))?;
        loop {
            job.cancelled()?;
            let k = a.read(&mut buf).map_err(|e| e.to_string())?;
            if k == 0 {
                break;
            }
            b.write_all(&buf[..k]).map_err(|e| tf("คัดลอก {0} ไม่ได้: {1}", &[rel.display().to_string(), e.to_string()]))?;
            done += k as u64;
            job.progress(done, total);
        }
    }
    for d in dirs(&src.root) {
        let _ = std::fs::create_dir_all(droot.join(d.strip_prefix(&src.root).unwrap()));
    }
    if src.big_wim {
        job.stage(t("แบ่ง install.wim ที่ใหญ่เกิน 4 GB (ใช้เวลาหลายนาที)"));
        let swm = droot.join("sources").join("install.swm");
        run(&system32("Dism.exe"), &["/Split-Image", &format!("/ImageFile:{}", src.wim.display()), &format!("/SWMFile:{}", swm.display()), "/FileSize:3800"])
            .map_err(|e| tf("แบ่ง install.wim ไม่สำเร็จ: {0}", &[e]))?;
    }
    Ok(())
}

pub fn system32(exe: &str) -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("System32").join(exe)
}

fn warn(job: &Job, msg: String) {
    job.status.lock().unwrap().log.push(msg);
}

/// Everything after copying that only Windows setup needs.
fn windows_extras(p: &Plan, src: &Source, dst: char, job: &Job) -> Result<(), String> {
    let droot = PathBuf::from(format!("{dst}:\\"));
    if p.win.any() {
        job.stage(t("ใส่การตั้งค่าการติดตั้ง Windows"));
        std::fs::write(droot.join("autounattend.xml"), crate::setup::autounattend(&p.win)).map_err(|e| e.to_string())?;
        if p.win.debloat {
            // sources\$OEM$\$$ is copied into C:\Windows by setup
            let dir = droot.join("sources").join("$OEM$").join("$$").join("Setup").join("Scripts");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("aditech-debloat.ps1"), crate::setup::DEBLOAT_PS1).map_err(|e| e.to_string())?;
        }
    }
    // Windows setup loads every driver found in \$WinPEDriver$ on any drive
    let drv = droot.join("$WinPEDriver$");
    if p.win.drivers_this_pc {
        job.stage(t("คัดลอกไดรเวอร์จากเครื่องนี้"));
        let to = drv.join("this-pc");
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        if let Err(e) = run(&system32("pnputil.exe"), &["/export-driver", "*", &to.to_string_lossy()]) {
            warn(job, tf("คำเตือน: คัดลอกไดรเวอร์จากเครื่องนี้ได้ไม่ครบ ({0})", &[e]));
        }
    }
    if let Some(dir) = &p.win.drivers_dir {
        job.stage(t("คัดลอกไดรเวอร์ที่เลือก"));
        let files = walk(dir).map_err(|e| e.to_string())?;
        let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "drivers".into());
        let total: u64 = files.iter().map(|(_, s)| s).sum();
        let mut done = 0;
        for (f, s) in files {
            let to = drv.join(&name).join(f.strip_prefix(dir).unwrap());
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::copy(&f, &to).map_err(|e| tf("คัดลอก {0} ไม่ได้: {1}", &[f.display().to_string(), e.to_string()]))?;
            done += s;
            job.progress(done, total);
        }
    }
    if !p.gpt {
        let bootsect = src.root.join("boot").join("bootsect.exe");
        if bootsect.exists() {
            job.stage(t("ทำให้บูตได้บนเครื่องรุ่นเก่า (BIOS)"));
            if let Err(e) = run(&bootsect, &["/nt60", &format!("{dst}:"), "/mbr", "/force"]) {
                warn(job, tf("คำเตือน: ตั้งค่าบูตแบบ BIOS ไม่สำเร็จ ({0}) แต่ยังบูตแบบ UEFI ได้", &[e]));
            }
        }
    }
    Ok(())
}

/// One drive. For file-copy images the ISO is already mounted at `src`.
fn run_one(p: &Plan, src: Option<&Source>, job: &Job) -> Result<(), String> {
    job.stage(t("ตรวจสอบแฟลชไดรฟ์"));
    recheck(&p.disk)?;
    match (p.kind, src) {
        (Kind::MacDmg, _) => write_mac(p, job)?,
        (Kind::Raw, _) => {
            let img_size = crate::packed::open(&p.image).map_err(|e| e.to_string())?.size.unwrap_or(0);
            if img_size > p.disk.size {
                return Err(tf("ไฟล์ใหญ่ ({0}) กว่าแฟลชไดรฟ์ ({1})", &[human(img_size), human(p.disk.size)]));
            }
            job.stage(t("ล้างพาร์ทิชันเดิม"));
            ps(&clear_script(p.disk.number))?;
            write_raw(&p.image, &format!("\\\\.\\PhysicalDrive{}", p.disk.number), p.disk.sector as usize, p.verify, job)?;
            job.stage(t("ให้ Windows อ่านแฟลชไดรฟ์ใหม่"));
            let _ = ps("Update-HostStorageCache");
        }
        (_, Some(src)) => {
            if src.total + 64 * 1024 * 1024 > p.disk.size {
                return Err(tf("ไฟล์ทั้งหมด ({0}) ใหญ่กว่าแฟลชไดรฟ์ ({1})", &[human(src.total), human(p.disk.size)]));
            }
            job.stage(t("ล้างและสร้างพาร์ทิชันใหม่ (FAT32)"));
            init_disk(p.disk.number, p.gpt)?;
            // Windows can only format FAT32 up to 32 GB; setup files need far less
            let dst = new_fat_partition(p.disk.number, p.gpt, "[Math]::Min((Get-Disk -Number $n).LargestFreeExtent, 32GB - 1MB)", &p.label, true)?;
            copy_source(src, dst, job)?;
            if p.kind == Kind::Windows {
                windows_extras(p, src, dst, job)?;
            }
        }
        _ => return Err(t("เปิดไฟล์ ISO ไม่ได้").to_string()),
    }
    job.stage(t("เสร็จแล้ว"));
    Ok(())
}

/// Several drives at once; each gets its own Job for progress. The ISO is mounted once for all of them.
pub fn run_many(plans: Vec<(Plan, Job)>) -> Vec<Result<(), String>> {
    let Some(first) = plans.first().map(|p| p.0.clone()) else { return vec![] };
    let mut source = None;
    let files = matches!(first.kind, Kind::Windows | Kind::FilesUefi);
    if files {
        for (_, j) in &plans {
            j.stage(t("เปิดไฟล์ ISO"));
        }
        match mount(&first.image).and_then(|l| scan_source(l, first.kind)) {
            Ok(s) => source = Some(s),
            Err(e) => {
                dismount(&first.image);
                return plans.iter().map(|_| Err(e.clone())).collect();
            }
        }
    }
    let results = std::thread::scope(|s| {
        let handles: Vec<_> = plans.iter().map(|(p, j)| s.spawn(|| run_one(p, source.as_ref(), j))).collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("crash".into()))).collect::<Vec<_>>()
    });
    if files {
        dismount(&first.image);
    }
    results
}

pub fn walk(root: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let t = e.file_type()?;
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                out.push((e.path(), e.metadata()?.len()));
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    out.push(e.path());
                    stack.push(e.path());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_write_and_verify() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.img");
        let data: Vec<u8> = (0..(CHUNK * 2 + 1234)).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&src, &data).unwrap();
        let dst = d.path().join("disk.bin");
        std::fs::write(&dst, vec![0xEEu8; CHUNK * 3]).unwrap();
        let job = Job::new();
        write_raw(&src, dst.to_str().unwrap(), 512, true, &job).unwrap();
        let got = std::fs::read(&dst).unwrap();
        assert_eq!(&got[..data.len()], &data[..]);
        // padded to the sector size with zeros
        assert!(got[data.len()..data.len().div_ceil(512) * 512].iter().all(|b| *b == 0));
        assert!((job.status.lock().unwrap().frac - 1.0).abs() < 1e-6);
    }

    #[test]
    fn compressed_and_mac() {
        use std::io::Write;
        let d = tempfile::tempdir().unwrap();
        let data: Vec<u8> = (0..(CHUNK + 777)).map(|i| (i * 13 % 241) as u8).collect();
        let src = d.path().join("pi.img.xz");
        let mut e = xz2::write::XzEncoder::new(vec![], 1);
        e.write_all(&data).unwrap();
        std::fs::write(&src, e.finish().unwrap()).unwrap();
        let dst = d.path().join("sd.bin");
        std::fs::write(&dst, vec![0xEEu8; CHUNK * 2]).unwrap();
        let job = Job::new();
        write_raw(&src, dst.to_str().unwrap(), 512, true, &job).unwrap();
        assert_eq!(&std::fs::read(&dst).unwrap()[..data.len()], &data[..]);

        let dmg = d.path().join("BaseSystem.dmg");
        let want = crate::dmg::tests::make_dmg(&dmg);
        let part = crate::dmg::open(&dmg).unwrap();
        let size = 8u64 << 20;
        let usb = d.path().join("usb.bin");
        std::fs::write(&usb, vec![0xEEu8; size as usize]).unwrap();
        let layout = crate::gpt::build(size, part.bytes, crate::gpt::HFS_PLUS, "macOS Base System").unwrap();
        write_mac_image(&dmg, &part, layout, usb.to_str().unwrap(), true, &job).unwrap();
        let got = std::fs::read(&usb).unwrap();
        assert_eq!(&got[510..512], &[0x55, 0xAA]);
        assert_eq!(&got[512..520], b"EFI PART");
        assert_eq!(&got[1 << 20..(1 << 20) + want.len()], &want[..]);
        assert_eq!(&got[size as usize - 512..size as usize - 504], b"EFI PART");
        if let Ok(keep) = std::env::var("ADITECH_KEEP_GPT") {
            std::fs::write(keep, &got).unwrap();
        }
    }

    #[test]
    fn labels_and_quotes() {
        assert_eq!(fat_label("win11 24h2 thai!"), "WIN11 24H2");
        assert_eq!(fat_label("ภาษาไทย"), "BOOT");
        assert_eq!(ps_quote("C:\\it's.iso"), "'C:\\it''s.iso'");
        let disks: Vec<Disk> = serde_json::from_str(r#"[{"Number":2,"Name":"SanDisk Ultra","Size":30752636928,"Bus":"USB","Letters":"E","Sector":512}]"#).unwrap();
        assert_eq!(disks[0].title(), "SanDisk Ultra (E:) · 30.8 GB");
        // "hi" in UTF-16LE base64, as PowerShell expects
        assert_eq!(encode_ps("hi"), "aABpAA==");
    }
}

//! USB drive tools: fake-capacity and speed check, backup to an image, and repair (back to a normal drive).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::disk::{self, human, Aligned, Disk, Job};
use crate::i18n::{t, tf};

// ------------------------------------------------------------------ fake capacity / speed

pub struct CheckReport {
    pub tested: u64,
    pub good: u64,
    pub first_bad: Option<u64>,
    pub write_speed: f64,
    pub read_speed: f64,
}

const FILE_SIZE: u64 = 1 << 30;
const BLOCK: usize = 4 << 20;

/// The test pattern: every 8 bytes hold their own position, so data written to the wrong place is caught.
fn fill(buf: &mut [u8], file: u64, offset: u64) {
    for (i, c) in buf.chunks_exact_mut(8).enumerate() {
        let pos = file * FILE_SIZE + offset + (i as u64) * 8;
        c.copy_from_slice(&(pos ^ 0xAD17_EC00_B007_0000).to_le_bytes());
    }
}

fn open_unbuffered(p: &Path, write: bool) -> std::io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    if write {
        o.write(true).create(true).truncate(true);
    } else {
        o.read(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // no Windows file cache: reads must come from the drive itself, or a fake drive would pass
        o.custom_flags(0x2000_0000 | 0x8000_0000);
    }
    o.open(p)
}

/// Fills the free space of a mounted volume with test files, reads them back and checks every byte.
/// Nothing already on the drive is touched; the test files are deleted at the end.
pub fn check_volume(root: &Path, free: u64, job: &Job) -> Result<CheckReport, String> {
    let dir = root.join("AditechBootMaker-Test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = check_inner(&dir, free.saturating_sub(16 << 20), job);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn check_inner(dir: &Path, budget: u64, job: &Job) -> Result<CheckReport, String> {
    let budget = budget / BLOCK as u64 * BLOCK as u64;
    let mut buf = Aligned::new(BLOCK);
    job.set_stage(t("เขียนไฟล์ทดสอบเต็มพื้นที่ว่าง"));
    let started = Instant::now();
    let mut written = 0u64;
    let mut files = 0u64;
    'files: while written < budget {
        let path = dir.join(format!("{files:04}.bin"));
        let mut f = open_unbuffered(&path, true).map_err(|e| e.to_string())?;
        let mut off = 0u64;
        while off < FILE_SIZE && written < budget {
            job.cancelled_pub()?;
            fill(buf.buf(), files, off);
            if f.write_all(buf.buf()).is_err() {
                // drive full earlier than Windows said: test what was written
                break 'files;
            }
            off += BLOCK as u64;
            written += BLOCK as u64;
            job.set_progress(written, budget);
        }
        let _ = f.flush();
        files += 1;
    }
    let write_speed = written as f64 / started.elapsed().as_secs_f64().max(0.001);

    job.set_stage(t("อ่านกลับมาตรวจทุกไบต์"));
    let started = Instant::now();
    let mut want = Aligned::new(BLOCK);
    let mut read = 0u64;
    let mut good = 0u64;
    let mut first_bad = None;
    for fi in 0..files {
        let path = dir.join(format!("{fi:04}.bin"));
        let Ok(mut f) = open_unbuffered(&path, false) else {
            first_bad.get_or_insert(fi * FILE_SIZE);
            continue;
        };
        let mut off = 0u64;
        while off < FILE_SIZE && read < written {
            job.cancelled_pub()?;
            let n = disk::read_full(&mut f, buf.buf()).unwrap_or(0);
            if n == 0 {
                break;
            }
            fill(want.buf(), fi, off);
            if buf.buf()[..n] == want.buf()[..n] && n == BLOCK {
                good += n as u64;
            } else {
                first_bad.get_or_insert(fi * FILE_SIZE + off);
            }
            off += BLOCK as u64;
            read += BLOCK as u64;
            job.set_progress(read, written);
        }
    }
    let read_speed = read as f64 / started.elapsed().as_secs_f64().max(0.001);
    Ok(CheckReport { tested: written, good, first_bad, write_speed, read_speed })
}

/// Free space and root of a drive letter.
pub fn volume_free(letter: char) -> Result<u64, String> {
    let out = disk::ps(&format!("[string](Get-Volume -DriveLetter {letter}).SizeRemaining"))?;
    out.trim().parse::<u64>().map_err(|_| t("อ่านพื้นที่ว่างของไดรฟ์ไม่ได้").to_string())
}

// ------------------------------------------------------------------ backup

/// Copies the whole drive, sector by sector, into an image file that can be written back later.
pub fn backup(d: &Disk, dest: &Path, job: &Job) -> Result<(), String> {
    disk::recheck(d)?;
    let mut src = disk::open_device(&format!("\\\\.\\PhysicalDrive{}", d.number), false).map_err(|e| e.to_string())?;
    let part = dest.with_extension("img.part");
    let mut out = File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = Aligned::new(disk::CHUNK);
    let total = d.size;
    let sector = (d.sector as u64).max(512);
    let mut done = 0u64;
    job.set_stage(t("อ่านแฟลชไดรฟ์ทั้งลูกเก็บเป็นไฟล์"));
    let r = (|| -> Result<(), String> {
        while done < total {
            job.cancelled_pub()?;
            let want = ((total - done).min(disk::CHUNK as u64)).div_ceil(sector) * sector;
            let n = disk::read_full(&mut src, &mut buf.buf()[..want as usize]).map_err(|e| tf("อ่านไม่ได้ที่ตำแหน่ง {0}: {1}", &[human(done), e.to_string()]))?;
            if n == 0 {
                break;
            }
            let keep = (n as u64).min(total - done) as usize;
            out.write_all(&buf.buf()[..keep]).map_err(|e| e.to_string())?;
            done += keep as u64;
            job.set_progress(done, total);
        }
        out.flush().map_err(|e| e.to_string())
    })();
    drop(out);
    match r {
        Ok(()) => {
            let _ = std::fs::remove_file(dest);
            std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
            job.set_stage(t("เสร็จแล้ว"));
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

// ------------------------------------------------------------------ repair

#[derive(Clone, Copy, PartialEq)]
pub enum Fs {
    ExFat,
    Fat32,
    Ntfs,
}

impl Fs {
    pub fn name(self) -> &'static str {
        match self {
            Fs::ExFat => "exFAT",
            Fs::Fat32 => "FAT32",
            Fs::Ntfs => "NTFS",
        }
    }
}

/// Wipes the drive and makes it one normal partition again (after Linux ISOs, broken partitions, etc).
pub fn repair(d: &Disk, fs: Fs, label: &str, job: &Job) -> Result<char, String> {
    disk::recheck(d)?;
    if fs == Fs::Fat32 && d.size > 32 << 30 {
        return Err(t("Windows ฟอร์แมต FAT32 ได้ไม่เกิน 32 GB เลือก exFAT แทน (ใช้ได้กับทีวี รถ และ Mac)").to_string());
    }
    job.set_stage(t("ล้างข้อมูลและพาร์ทิชันทั้งหมด"));
    // erase the first and last MB too: some images leave a second partition table at the end
    zap_ends(d)?;
    job.set_stage(t("สร้างพาร์ทิชันใหม่และฟอร์แมต"));
    let lab = disk::ps_quote(&if fs == Fs::Ntfs { label.chars().take(32).collect() } else { disk::fat_label(label) });
    let script = format!(
        "{}Initialize-Disk -Number $n -PartitionStyle MBR\nStart-Sleep -Milliseconds 500\n$p = New-Partition -DiskNumber $n -UseMaximumSize -AssignDriveLetter\nStart-Sleep -Milliseconds 800\n$v = Format-Volume -Partition $p -FileSystem {} -NewFileSystemLabel {lab} -Confirm:$false -Force\n[string](Get-Partition -DiskNumber $n -PartitionNumber $p.PartitionNumber).DriveLetter",
        disk::clear_script(d.number),
        fs.name()
    );
    let out = disk::ps(&script)?;
    job.set_stage(t("เสร็จแล้ว"));
    out.trim().chars().last().filter(|c| c.is_ascii_alphabetic()).ok_or_else(|| t("Windows ไม่ได้ให้ตัวอักษรไดรฟ์กับแฟลชไดรฟ์").to_string())
}

fn zap_ends(d: &Disk) -> Result<(), String> {
    disk::ps(&disk::clear_script(d.number))?;
    let mut f = disk::open_device(&format!("\\\\.\\PhysicalDrive{}", d.number), true).map_err(|e| e.to_string())?;
    let mut z = Aligned::new(1 << 20);
    z.buf().fill(0);
    f.write_all(z.buf()).map_err(|e| e.to_string())?;
    if d.size > 2 << 20 {
        let end = (d.size - (1 << 20)) / 4096 * 4096;
        f.seek(SeekFrom::Start(end)).map_err(|e| e.to_string())?;
        let _ = f.write_all(&z.buf()[..((d.size - end) as usize / 4096 * 4096).min(1 << 20)]);
    }
    let _ = f.flush();
    let _ = disk::ps("Update-HostStorageCache");
    Ok(())
}

/// Reads a file's SHA-256 with progress (to compare with the checksum on a download page).
pub fn sha256_file(p: &Path, job: &Job) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = File::open(p).map_err(|e| e.to_string())?;
    let total = f.metadata().map_err(|e| e.to_string())?.len();
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 4 << 20];
    let mut done = 0;
    job.set_stage(t("กำลังคำนวณ SHA-256"));
    loop {
        job.cancelled_pub()?;
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        done += n as u64;
        job.set_progress(done, total);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn default_backup_name(d: &Disk) -> PathBuf {
    let name: String = d.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    PathBuf::from(format!("{}-{}.img", name.trim_matches('-'), chrono::Local::now().format("%Y%m%d")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_on_a_folder() {
        let d = tempfile::tempdir().unwrap();
        let job = Job::new();
        let r = check_volume(d.path(), 40 << 20, &job).unwrap();
        assert_eq!(r.tested, 24 << 20);
        assert_eq!(r.good, r.tested);
        assert!(r.first_bad.is_none());
        assert!(!d.path().join("AditechBootMaker-Test").exists());
        // the pattern differs by position
        let (mut a, mut b) = (vec![0u8; 64], vec![0u8; 64]);
        fill(&mut a, 0, 0);
        fill(&mut b, 0, 64);
        assert_ne!(a, b);
    }

    #[test]
    fn hash() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p, &Job::new()).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}

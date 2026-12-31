//! Fetches, checks, updates and runs the official ClamAV programs. They stay separate programs:
//! `clamd` answers on a port that only this computer reaches, `freshclam` keeps the virus list new.

use crate::manifest::{FILES, URL};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Another address can be built in, to try the program where GitHub cannot be reached.
const PACKAGE: &str = match option_env!("ADITECH_CLAMAV_PACKAGE") { Some(u) => u, None => URL };

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    Cancelled,
    Net(String),
    /// the fetched file is not the one ClamAV published
    NotGenuine(String),
    /// the list server asked to wait
    TooOften,
    NoSpace,
    Memory,
    /// the engine did not start; its last words
    Engine(String),
    Io(String),
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self { if e.kind() == std::io::ErrorKind::StorageFull { Fail::NoSpace } else { Fail::Io(e.to_string()) } }
}
pub type Res<T> = Result<T, Fail>;

/// How far a long job is.
#[derive(Default)]
pub struct Way {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
    pub now: Mutex<String>,
}
impl Way {
    pub fn check(&self) -> Res<()> { if self.stop.load(Relaxed) { Err(Fail::Cancelled) } else { Ok(()) } }
    pub fn say(&self, s: &str) { if let Ok(mut n) = self.now.lock() { n.clear(); n.push_str(s); } }
}

pub fn home() -> PathBuf {
    let b = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).unwrap_or_else(std::env::temp_dir);
    b.join("Aditech").join("Virus Check")
}
fn dir(h: &Path) -> PathBuf { h.join("engine") }
fn list(h: &Path) -> PathBuf { h.join("list") }

pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
pub fn sha_of(p: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(p)?, Sha256::new(), vec![0u8; 1 << 20]);
    loop { let n = f.read(&mut b)?; if n == 0 { return Ok(hex(&h.finalize())); } h.update(&b[..n]); }
}

/// Every program file is there, is the published one, and nothing else lies beside it that Windows could load.
pub fn genuine(h: &Path) -> bool {
    let d = dir(h);
    if !FILES.iter().all(|f| sha_of(&d.join(f.0)).is_ok_and(|s| s == f.5)) { return false; }
    std::fs::read_dir(&d).is_ok_and(|r| r.flatten().all(|e| { let n = e.file_name().to_string_lossy().to_string(); n == "certs" || n == "COPYING" || FILES.iter().any(|f| f.0 == n) }))
}

/// The program files, taken out of ClamAV's own package on GitHub one by one (about a tenth of it).
pub fn install(h: &Path, w: &Way) -> Res<()> {
    let d = dir(h);
    w.total.store(FILES.iter().map(|f| f.2).sum(), Relaxed);
    w.done.store(0, Relaxed);
    if d.is_dir() && !genuine(h) { for e in std::fs::read_dir(&d)?.flatten() { if e.path().is_file() && !FILES.iter().any(|f| *f.0 == *e.file_name().to_string_lossy()) { std::fs::remove_file(e.path())?; } } }
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // first the certificates Windows knows; an old Windows may lack one, so then Mozilla's list.
    // Every file is checked by its SHA-256 as well.
    let agents = [RootCerts::PlatformVerifier, RootCerts::WebPki].map(|roots| -> ureq::Agent {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(roots).build();
        ureq::Agent::config_builder().tls_config(tls).timeout_connect(Some(Duration::from_secs(20))).timeout_recv_response(Some(Duration::from_secs(30))).build().into()
    });
    let mut good = 0;
    for (name, at, len, size, packed, sha) in FILES {
        w.check()?;
        w.say(name);
        let p = d.join(name);
        if sha_of(&p).is_ok_and(|s| s == *sha) { w.done.fetch_add(*len, Relaxed); continue; }
        if let Some(q) = p.parent() { std::fs::create_dir_all(q)?; }
        let before = w.done.load(Relaxed);
        let mut last = Fail::Net(String::new());
        let mut got = None;
        for turn in 0..4 {
            if turn > 0 { std::thread::sleep(Duration::from_secs(turn)); w.done.store(before, Relaxed); }
            match fetch(&agents[(good + turn as usize) % 2], *at, *len, w) { Ok(b) => { got = Some(b); good = (good + turn as usize) % 2; break; } Err(Fail::Cancelled) => return Err(Fail::Cancelled), Err(e) => last = e }
        }
        let b = got.ok_or(last)?;
        let mut out = Vec::with_capacity(*size as usize);
        if *packed { flate2::read::DeflateDecoder::new(&b[..]).take(*size + 1).read_to_end(&mut out).map_err(|_| Fail::NotGenuine(name.to_string()))?; } else { out = b; }
        if hex(&Sha256::digest(&out)) != *sha { return Err(Fail::NotGenuine(name.to_string())); }
        let t = p.with_extension("part");
        std::fs::write(&t, &out)?;
        std::fs::rename(&t, &p)?;
    }
    Ok(())
}

fn fetch(a: &ureq::Agent, at: u64, len: u64, w: &Way) -> Res<Vec<u8>> {
    let net = |e: String| Fail::Net(e);
    let mut r = a.get(PACKAGE).header("Range", format!("bytes={at}-{}", at + len - 1)).call().map_err(|e| net(e.to_string()))?;
    if r.status() != 206 { return Err(net(format!("HTTP {}", r.status()))); }
    let (mut s, mut out, mut b) = (r.body_mut().as_reader(), Vec::with_capacity(len as usize), vec![0u8; 64 * 1024]);
    while (out.len() as u64) < len {
        w.check()?;
        let n = s.read(&mut b).map_err(|e| net(e.to_string()))?;
        if n == 0 { return Err(net("connection closed".into())); }
        out.extend_from_slice(&b[..n]);
        w.done.fetch_add(n as u64, Relaxed);
    }
    out.truncate(len as usize);
    Ok(out)
}

fn quiet(p: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(p);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c
}

/// Tests on Linux run the package of the system instead.
fn program(h: &Path, name: &str) -> PathBuf {
    if cfg!(windows) { dir(h).join(format!("{name}.exe")) } else { PathBuf::from(if name == "clamd" { "/usr/sbin/clamd" } else { "/usr/bin/freshclam" }) }
}

/// Only what `freshclam` writes may lie in the list folder: another file there could hide a virus from the engine.
fn tidy_list(h: &Path) {
    let Ok(r) = std::fs::read_dir(list(h)) else { return };
    for e in r.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        let ours = n == "freshclam.dat" || n.ends_with(".cvd") || n.ends_with(".cld") || n.ends_with(".cvd.sign") || n.ends_with(".cdiff.sign") || n.starts_with("tmp");
        let known = ["main", "daily", "bytecode", "freshclam", "tmp"].iter().any(|k| n.starts_with(k));
        if !(ours && known) && e.path().is_file() { let _ = std::fs::remove_file(e.path()); }
    }
}

/// When the list was made and its number, read from the head of the daily file.
pub fn list_info(h: &Path) -> Option<(chrono::DateTime<chrono::Utc>, u32)> {
    if !["main.cvd", "main.cld"].iter().any(|f| list(h).join(f).is_file()) { return None; }
    ["daily.cld", "daily.cvd"].iter().filter_map(|f| {
        let mut b = [0u8; 512];
        std::fs::File::open(list(h).join(f)).ok()?.read_exact(&mut b).ok()?;
        head(&String::from_utf8_lossy(&b))
    }).max()
}
/// `ClamAV-VDB:30 Dec 2026 06-25 +0000:28226:…`
pub fn head(s: &str) -> Option<(chrono::DateTime<chrono::Utc>, u32)> {
    let mut p = s.strip_prefix("ClamAV-VDB:")?.split(':');
    let t = chrono::DateTime::parse_from_str(p.next()?, "%d %b %Y %H-%M %z").ok()?;
    Some((t.with_timezone(&chrono::Utc), p.next()?.parse().ok()?))
}

/// Newer entries for the virus list, fetched by ClamAV's own updater from ClamAV's servers. What came
/// before a line broke stays, so one more try only fetches the rest.
pub fn update(h: &Path, w: &Way) -> Res<()> {
    match update_once(h, w) {
        Err(Fail::Net(_)) => { for _ in 0..30 { w.check()?; std::thread::sleep(Duration::from_millis(100)); } update_once(h, w) }
        r => r,
    }
}
fn update_once(h: &Path, w: &Way) -> Res<()> {
    std::fs::create_dir_all(list(h))?;
    tidy_list(h);
    let conf = h.join("freshclam.conf");
    std::fs::write(&conf, format!("DatabaseDirectory {}\nDatabaseMirror database.clamav.net\nMaxAttempts 3\nConnectTimeout 30\n", list(h).display()))?;
    w.total.store(0, Relaxed);
    let mut c = quiet(&program(h, "freshclam"));
    c.arg(format!("--config-file={}", conf.display())).arg("--stdout").current_dir(if cfg!(windows) { dir(h) } else { h.to_path_buf() });
    if !cfg!(windows) { c.arg(format!("--user={}", std::env::var("USER").unwrap_or_else(|_| "root".into()))); }
    let mut k = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut out = k.stdout.take().unwrap();
    let (mut b, mut line, mut said) = ([0u8; 4096], Vec::new(), String::new());
    loop {
        if w.stop.load(Relaxed) { let _ = k.kill(); let _ = k.wait(); return Err(Fail::Cancelled); }
        let n = out.read(&mut b).unwrap_or(0);
        if n == 0 { break; }
        for x in &b[..n] {
            if *x != b'\r' && *x != b'\n' { line.push(*x); continue; }
            let l = String::from_utf8_lossy(&std::mem::take(&mut line)).to_string();
            if let Some((a, z)) = progress(&l) { w.done.store(a, Relaxed); w.total.store(z, Relaxed); }
            else if !l.trim().is_empty() {
                if let Some(n) = l.split(' ').next().filter(|_| l.contains("database available")) { w.say(n); w.done.store(0, Relaxed); w.total.store(0, Relaxed); }
                said.push_str(&l); said.push('\n');
            }
        }
    }
    let ok = k.wait()?.success();
    let _ = std::fs::write(h.join("update.log"), &said);
    if ["code 429", "code 403", "cool-down"].iter().any(|x| said.contains(x)) { return Err(Fail::TooOften); }
    if ok && list_info(h).is_some() { return Ok(()); }
    let why = said.lines().rev().find(|l| l.contains("ERROR") || l.contains("WARNING")).unwrap_or("").to_string();
    Err(Fail::Net(why))
}

/// `Time: 0.1s, ETA: 2.2s [=>   ] 1.35MiB/22.36MiB`
pub fn progress(l: &str) -> Option<(u64, u64)> {
    if !l.trim_start().starts_with("Time:") { return None; }
    let (a, z) = l.rsplit(']').next()?.trim().split_once('/')?;
    let n = |s: &str| -> Option<u64> { let s = s.trim(); let i = s.find(|c: char| c.is_ascii_alphabetic())?; let f: f64 = s[..i].parse().ok()?; Some((f * match &s[i..] { "B" => 1.0, "KiB" => 1024.0, "MiB" => 1_048_576.0, "GiB" => 1_073_741_824.0, _ => return None }) as u64) };
    Some((n(a)?, n(z)?))
}

/// The running engine. It ends with this value, and with the program even if that crashes.
pub struct Daemon {
    child: Child,
    pub port: u16,
    #[cfg(windows)]
    _job: Job,
}

/// Files over this are not looked into (a limit of ClamAV).
pub const BIGGEST: u64 = 2_000 * 1_048_576;

impl Daemon {
    pub fn start(h: &Path, w: &Way) -> Res<Daemon> {
        if cfg!(windows) && !genuine(h) { return Err(Fail::NotGenuine(String::new())); }
        tidy_list(h);
        let tmp = h.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port();
        let (conf, log) = (h.join("clamd.conf"), h.join("clamd.log"));
        let _ = std::fs::remove_file(&log);
        std::fs::write(&conf, format!("TCPSocket {port}\nTCPAddr 127.0.0.1\nForeground yes\nDatabaseDirectory {}\nTemporaryDirectory {}\nLogFile {}\nLogFileMaxSize 5M\nMaxThreads 6\nMaxQueue 40\nStreamMaxLength 2000M\nMaxScanSize 2000M\nMaxFileSize 2000M\nMaxScanTime 300000\nSelfCheck 0\nAllowAllMatchScan no\n", list(h).display(), tmp.display(), log.display()))?;
        let mut c = quiet(&program(h, "clamd"));
        let mut child = c.arg(format!("--config-file={}", conf.display())).current_dir(if cfg!(windows) { dir(h) } else { h.to_path_buf() }).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        #[cfg(windows)]
        let job = Job::holding(&child);
        let until = Instant::now() + Duration::from_secs(240);
        loop {
            if ask(port, b"PING", 2).is_ok_and(|a| a.contains("PONG")) { break; }
            let ended = child.try_wait()?.is_some();
            if ended || Instant::now() > until || w.stop.load(Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                w.check()?;
                let l = std::fs::read_to_string(&log).unwrap_or_default();
                if l.to_lowercase().contains("allocate memory") || l.contains("Malloc") { return Err(Fail::Memory); }
                return Err(Fail::Engine(l.lines().rev().find(|x| x.contains("ERROR")).or(l.lines().last()).unwrap_or("").to_string()));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(Daemon { child, port, #[cfg(windows)] _job: job })
    }
    #[cfg(test)]
    pub fn end(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
    pub fn alive(&mut self) -> bool { matches!(self.child.try_wait(), Ok(None)) }
}
impl Drop for Daemon {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

fn ask(port: u16, cmd: &[u8], secs: u64) -> std::io::Result<String> {
    let mut s = TcpStream::connect_timeout(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(3))?;
    s.set_read_timeout(Some(Duration::from_secs(secs)))?;
    s.write_all(b"z")?; s.write_all(cmd)?; s.write_all(b"\0")?;
    let mut o = Vec::new();
    s.take(64 * 1024).read_to_end(&mut o)?;
    Ok(String::from_utf8_lossy(&o).trim_end_matches('\0').trim().to_string())
}

/// Is the engine there at all?
pub fn up(port: u16) -> bool { ask(port, b"PING", 20).is_ok_and(|a| a.contains("PONG")) }

/// Reads the answer, which may take minutes for a big file, unless the user stops.
fn answer(c: &mut TcpStream, stop: &AtomicBool) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind::*};
    c.set_read_timeout(Some(Duration::from_millis(300)))?;
    let (until, mut o, mut b) = (Instant::now() + Duration::from_secs(330), Vec::new(), [0u8; 4096]);
    loop {
        match c.read(&mut b) {
            Ok(0) => break,
            Ok(n) => { o.extend_from_slice(&b[..n]); if o.len() > 64 * 1024 { break; } }
            Err(e) if matches!(e.kind(), WouldBlock | TimedOut | Interrupted) => if stop.load(Relaxed) || Instant::now() > until { return Err(Error::from(TimedOut)); }
            Err(e) => return Err(e),
        }
    }
    Ok(String::from_utf8_lossy(&o).trim_end_matches('\0').trim().to_string())
}

/// What the engine says about one file: a virus name, nothing, or why it could not look.
pub fn scan(port: u16, p: &Path, stop: &AtomicBool) -> Result<Option<String>, String> {
    let s = |e: std::io::Error| e.to_string();
    let name = p.to_string_lossy();
    // a name with a control character or half a character cannot be sent as a command
    if p.to_str().is_some() && !name.contains(['\0', '\n']) {
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(s)?;
        c.write_all(format!("zSCAN {name}\0").as_bytes()).map_err(s)?;
        match verdict(&answer(&mut c, stop).map_err(s)?) { Err(_) => {} ok => return ok }
    }
    // files the engine cannot open by name: read here, only the bytes go over
    let mut f = std::fs::File::open(p).map_err(s)?;
    let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(s)?;
    c.write_all(b"zINSTREAM\0").map_err(s)?;
    let mut b = vec![0u8; 1 << 18];
    loop {
        if stop.load(Relaxed) { return Err(String::new()); }
        let n = f.read(&mut b).map_err(s)?;
        c.write_all(&(n as u32).to_be_bytes()).map_err(s)?;
        if n == 0 { break; }
        c.write_all(&b[..n]).map_err(s)?;
    }
    verdict(&answer(&mut c, stop).map_err(s)?)
}

pub fn verdict(a: &str) -> Result<Option<String>, String> {
    if a.ends_with(": OK") || a.ends_with(": Empty file") || a.ends_with(": Excluded") { return Ok(None); }
    if let Some(x) = a.strip_suffix(" FOUND") { return Ok(Some(x.rsplit(": ").next().unwrap_or(x).to_string())); }
    Err(a.strip_suffix(" ERROR").unwrap_or(a).rsplit(": ").next().unwrap_or(a).to_string())
}

#[cfg(windows)]
struct Job(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
unsafe impl Send for Job {}
#[cfg(windows)]
impl Job {
    fn holding(c: &Child) -> Job {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: the structure is plain data of the size given; a failed call only means no safety net
        unsafe {
            let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as _, std::mem::size_of_val(&i) as u32);
            AssignProcessToJobObject(j, c.as_raw_handle() as _);
            Job(j)
        }
    }
}
#[cfg(windows)]
impl Drop for Job { fn drop(&mut self) { unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0); } } }

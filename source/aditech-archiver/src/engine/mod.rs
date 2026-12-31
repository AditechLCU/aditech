//! The part that knows archives. No window code in here.
//!
//! `open` lists an archive, `extract` / `test` go through it, `write::create` makes one,
//! `repair::salvage` pulls the good files out of a broken ZIP.

pub mod disc;
pub mod extract;
pub mod names;
pub mod read;
pub mod repair;
pub mod safety;
pub mod write;

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// a password is needed, or the one given is wrong
    Password,
    Cancelled,
    /// the archive is broken here
    Damaged(String),
    /// not an archive, or a kind that cannot be read
    Unsupported(String),
    /// more came out than the archive said
    Bomb,
    NoSpace { need: u64, free: u64 },
    /// these files alone are bigger than one part may be
    TooBigForPart(Vec<String>),
    MissingPart(String),
    Nothing,
    Io(String),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Self {
        Fail::Io(e.to_string())
    }
}

pub type Res<T> = Result<T, Fail>;

/// Shared with the window: how far the work is, and the cancel button.
#[derive(Default)]
pub struct Ctx {
    pub cancel: AtomicBool,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub now: Mutex<String>,
}

impl Ctx {
    pub fn check(&self) -> Res<()> {
        if self.cancel.load(Ordering::Relaxed) { Err(Fail::Cancelled) } else { Ok(()) }
    }
    pub fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }
    pub fn name(&self, s: &str) {
        if let Ok(mut n) = self.now.lock() {
            n.clear();
            n.push_str(s);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Zip, SevenZ, Rar, Tar, Gz, Bz2, Xz, Zst, Cab, Iso }

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Zip => "ZIP",
            Kind::SevenZ => "7z",
            Kind::Rar => "RAR",
            Kind::Tar => "TAR",
            Kind::Gz => "GZ",
            Kind::Bz2 => "BZ2",
            Kind::Xz => "XZ",
            Kind::Zst => "ZST",
            Kind::Cab => "CAB",
            Kind::Iso => "ISO",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// path inside the archive, always with /
    pub name: String,
    /// the bytes of the name when the archive does not say which character set it is
    pub raw: Option<Vec<u8>>,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub dir: bool,
    pub link: bool,
    pub encrypted: bool,
    /// seconds since 1970
    pub modified: Option<i64>,
}

/// An archive that has been looked into.
#[derive(Clone)]
pub struct Archive {
    pub path: PathBuf,
    pub parts: Vec<PathBuf>,
    pub kind: Kind,
    /// a TAR inside a compressed stream
    pub packed_tar: bool,
    pub entries: Vec<Entry>,
    /// character set used for names without one, and whether we guessed it
    pub charset: Option<names::Charset>,
    pub comment: String,
    /// file sizes of all parts together
    pub bytes: u64,
}

impl Archive {
    pub fn unpacked(&self) -> Option<u64> {
        self.entries.iter().filter(|e| !e.dir).map(|e| e.size).sum()
    }
    pub fn files(&self) -> usize {
        self.entries.iter().filter(|e| !e.dir).count()
    }
    pub fn encrypted(&self) -> bool {
        self.entries.iter().any(|e| e.encrypted)
    }
    pub fn set_charset(&mut self, c: names::Charset) {
        self.charset = Some(c);
        for e in &mut self.entries {
            if let Some(r) = &e.raw { e.name = names::tidy(&c.decode(r)); }
        }
    }
    /// The archive's name without its ending(s).
    pub fn stem(&self) -> String {
        stem_of(&self.path)
    }
    /// The one folder or file everything is in, if there is just one.
    pub fn single_root(&self) -> Option<&str> {
        let mut root = None;
        for e in &self.entries {
            let r = e.name.split('/').next().unwrap_or("");
            match root {
                None => root = Some(r),
                Some(x) if x == r => {}
                _ => return None,
            }
        }
        root
    }
}

pub const ENDINGS: &[&str] = &[".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".zip", ".zipx", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst", ".cab", ".iso", ".jar", ".apk", ".cbz", ".cbr"];

pub fn stem_of(p: &Path) -> String {
    let mut s = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let low = |s: &str| s.to_ascii_lowercase();
    if let Some((a, n)) = s.rsplit_once('.') {
        if n.len() >= 3 && n.bytes().all(|b| b.is_ascii_digit()) { s = a.to_string(); }
    }
    if let Some(e) = ENDINGS.iter().find(|e| low(&s).ends_with(**e)) { s.truncate(s.len() - e.len()); }
    if let Some((a, n)) = s.rsplit_once('.') {
        if low(n).strip_prefix("part").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) { s = a.to_string(); }
    }
    if s.is_empty() { "archive".into() } else { s }
}

/// Looks like an archive by its name (the content decides when it is opened).
pub fn looks_like_archive(p: &Path) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    ENDINGS.iter().any(|e| n.ends_with(e)) || n.rsplit_once('.').is_some_and(|(a, x)| x.len() == 3 && x.bytes().all(|b| b.is_ascii_digit()) && ENDINGS.iter().any(|e| a.ends_with(e)))
}

// ------------------------------------------------------------------ files in several parts

/// Several files read as one.
pub struct Joined {
    parts: Vec<(File, u64)>,
    pos: u64,
    len: u64,
}

impl Joined {
    pub fn open(paths: &[PathBuf]) -> io::Result<Joined> {
        let mut parts = Vec::new();
        let mut len = 0;
        for p in paths {
            let f = File::open(p)?;
            let n = f.metadata()?.len();
            parts.push((f, n));
            len += n;
        }
        Ok(Joined { parts, pos: 0, len })
    }
}

impl Read for Joined {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        let mut at = self.pos;
        for (f, n) in &mut self.parts {
            if at < *n {
                f.seek(SeekFrom::Start(at))?;
                let want = (buf.len() as u64).min(*n - at) as usize;
                let k = f.read(&mut buf[..want])?;
                self.pos += k as u64;
                return Ok(k);
            }
            at -= *n;
        }
        Ok(0)
    }
}

impl Seek for Joined {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
        };
        if p < 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "before the start")); }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

pub type Src = io::BufReader<Joined>;

pub fn source(parts: &[PathBuf]) -> Res<Src> {
    Ok(io::BufReader::with_capacity(256 * 1024, Joined::open(parts)?))
}

/// All parts of x.zip.001 (any part may be given), or x.z01 … x.zip; else just the file.
pub fn parts_of(p: &Path) -> Res<Vec<PathBuf>> {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if let Some((base, num)) = name.rsplit_once('.') {
        if num.len() >= 3 && num.len() <= 5 && num.bytes().all(|b| b.is_ascii_digit()) {
            let mk = |i: u32| p.with_file_name(format!("{base}.{i:0w$}", w = num.len()));
            let given: u32 = num.parse().unwrap_or(1);
            let first = if mk(0).is_file() && !mk(1).is_file() { 0 } else { 1 };
            let mut v = Vec::new();
            for i in first.. {
                let q = mk(i);
                if q.is_file() { v.push(q); continue; }
                if i <= given { return Err(Fail::MissingPart(q.file_name().unwrap_or_default().to_string_lossy().into())); }
                break;
            }
            return Ok(v);
        }
        let ext = num.to_ascii_lowercase();
        let z = ext.strip_prefix('z').filter(|d| d.len() == 2 && d.bytes().all(|b| b.is_ascii_digit()));
        if ext == "zip" || z.is_some() {
            let mut v = Vec::new();
            for i in 1..1000 {
                match [format!("{base}.z{i:02}"), format!("{base}.Z{i:02}")].iter().map(|n| p.with_file_name(n)).find(|q| q.is_file()) {
                    Some(q) => v.push(q),
                    None => break,
                }
            }
            if !v.is_empty() || z.is_some() {
                let last = [p.with_file_name(format!("{base}.zip")), p.with_file_name(format!("{base}.ZIP"))].into_iter().find(|q| q.is_file());
                match last {
                    Some(l) => v.push(l),
                    None => return Err(Fail::MissingPart(format!("{base}.zip"))),
                }
                return Ok(v);
            }
        }
    }
    Ok(vec![p.to_path_buf()])
}

/// What a file is, from its first bytes.
pub fn detect(parts: &[PathBuf]) -> Res<Kind> {
    let mut s = source(parts)?;
    let mut b = Vec::new();
    (&mut s).take(512).read_to_end(&mut b)?;
    let has = |m: &[u8]| b.starts_with(m);
    if has(b"PK\x03\x04") || has(b"PK\x05\x06") || has(b"PK\x07\x08") || has(b"PK00PK\x03\x04") { return Ok(Kind::Zip); }
    if has(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) { return Ok(Kind::SevenZ); }
    if has(b"Rar!\x1a\x07") || has(b"RE~^") { return Ok(Kind::Rar); }
    if has(&[0x1F, 0x8B]) { return Ok(Kind::Gz); }
    if has(b"BZh") { return Ok(Kind::Bz2); }
    if has(&[0xFD, b'7', b'z', b'X', b'Z', 0]) { return Ok(Kind::Xz); }
    if has(&[0x28, 0xB5, 0x2F, 0xFD]) { return Ok(Kind::Zst); }
    if has(b"MSCF") { return Ok(Kind::Cab); }
    if is_tar(&b) { return Ok(Kind::Tar); }
    for at in [0x8001u64, 0x8801, 0x9001] {
        let mut m = [0u8; 5];
        if s.seek(SeekFrom::Start(at)).is_ok() && s.read_exact(&mut m).is_ok() && (&m == b"CD001" || &m == b"BEA01" || &m == b"NSR02" || &m == b"NSR03") { return Ok(Kind::Iso); }
    }
    // a self-extracting or damaged ZIP: something in front of it, or only its end is left
    if zip::ZipArchive::new(source(parts)?).is_ok_and(|z| !z.is_empty()) { return Ok(Kind::Zip); }
    Err(Fail::Unsupported(String::new()))
}

/// 512 bytes that can be the header of a TAR entry: the checksum in it must fit.
pub fn is_tar(b: &[u8]) -> bool {
    if b.len() < 512 || b[0] == 0 { return false; }
    let sum: u32 = b[..512].iter().enumerate().map(|(i, x)| if (148..156).contains(&i) { 32 } else { *x as u32 }).sum();
    let txt: String = b[148..156].iter().map(|c| *c as char).filter(|c| c.is_digit(8)).collect();
    u32::from_str_radix(&txt, 8).is_ok_and(|n| n == sum)
}

#[cfg(test)]
mod tests;

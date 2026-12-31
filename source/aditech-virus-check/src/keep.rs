//! The quarantine. A file is stored scrambled, so that it can neither be started nor alarm another
//! scanner, and goes back byte for byte. Nothing is ever deleted without a click on "delete".

use crate::engine::{hex, sha_of};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept { pub id: String, pub from: PathBuf, pub what: String, pub size: u64, pub sha: String, pub at: i64 }

fn dir(h: &Path) -> PathBuf { h.join("quarantine") }
const KEY: &[u8] = b"Aditech Virus Check keeps this file asleep";

fn turn(from: &mut dyn Read, to: &mut dyn Write, clear_in: bool) -> io::Result<(u64, String)> {
    let (mut b, mut n, mut h) = (vec![0u8; 1 << 18], 0u64, Sha256::new());
    loop {
        let k = from.read(&mut b)?;
        if k == 0 { return Ok((n, hex(&h.finalize()))); }
        if clear_in { h.update(&b[..k]); }
        for (i, x) in b[..k].iter_mut().enumerate() { *x ^= KEY[((n + i as u64) % KEY.len() as u64) as usize]; }
        if !clear_in { h.update(&b[..k]); }
        to.write_all(&b[..k])?;
        n += k as u64;
    }
}

pub fn list(h: &Path) -> Vec<Kept> {
    let mut v: Vec<Kept> = std::fs::read_dir(dir(h)).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()).collect();
    v.sort_by_key(|k| std::cmp::Reverse(k.at));
    v
}

/// Copies, checks the copy, and only then takes the original away. If that fails the copy goes again.
pub fn put(h: &Path, p: &Path, what: &str) -> io::Result<Kept> {
    std::fs::create_dir_all(dir(h))?;
    let sha0 = sha_of(p)?;
    let at = chrono::Utc::now();
    let id = format!("{}-{}", at.format("%Y%m%d%H%M%S%3f"), &sha0[..12]);
    let (bin, note) = (dir(h).join(format!("{id}.kept")), dir(h).join(format!("{id}.json")));
    let done = (|| {
        let mut o = BufWriter::new(std::fs::File::create_new(&bin)?);
        let (size, sha) = turn(&mut BufReader::new(std::fs::File::open(p)?), &mut o, true)?;
        o.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        let back = turn(&mut BufReader::new(std::fs::File::open(&bin)?), &mut io::sink(), false)?;
        if back != (size, sha.clone()) || sha != sha0 { return Err(io::Error::other("copy differs")); }
        let k = Kept { id: id.clone(), from: std::path::absolute(p)?, what: what.into(), size, sha, at: at.timestamp() };
        std::fs::write(&note, serde_json::to_vec_pretty(&k)?)?;
        writable(p);
        std::fs::remove_file(p)?;
        Ok(k)
    })();
    if done.is_err() { let _ = std::fs::remove_file(&bin); let _ = std::fs::remove_file(&note); }
    done
}

/// Back to where it was, or beside it when another file has that name now.
pub fn back(h: &Path, k: &Kept) -> io::Result<PathBuf> {
    let bin = dir(h).join(format!("{}.kept", k.id));
    if let Some(d) = k.from.parent() { std::fs::create_dir_all(d)?; }
    let (stem, ext) = (k.from.file_stem().unwrap_or_default().to_string_lossy().to_string(), k.from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    let (mut to, mut n) = (k.from.clone(), 1);
    let f = loop {
        match std::fs::File::create_new(&to) { Ok(f) => break f, Err(e) if e.kind() == io::ErrorKind::AlreadyExists => { n += 1; to = k.from.with_file_name(format!("{stem} ({n}){ext}")); } Err(e) => return Err(e) }
    };
    let mut o = BufWriter::new(f);
    let r = turn(&mut BufReader::new(std::fs::File::open(&bin)?), &mut o, false).and_then(|x| { o.flush()?; Ok(x) });
    match r {
        Ok((_, sha)) if sha == k.sha => { drop(o); forget(h, k)?; Ok(to) }
        r => { drop(o); let _ = std::fs::remove_file(&to); Err(r.err().unwrap_or_else(|| io::Error::other("the stored file is damaged"))) }
    }
}

pub fn forget(h: &Path, k: &Kept) -> io::Result<()> {
    std::fs::remove_file(dir(h).join(format!("{}.kept", k.id)))?;
    std::fs::remove_file(dir(h).join(format!("{}.json", k.id)))
}

/// Clears read-only, hidden and system: a file with those cannot be removed.
pub fn writable(p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `w` ends with 0
        unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(w.as_ptr(), windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL); }
    }
    #[cfg(not(windows))]
    let _ = p;
}

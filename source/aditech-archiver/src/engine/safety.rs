//! Names and sizes in an archive come from a stranger.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Danger {
    /// a program that pretends to be a picture or document: "photo.jpg.exe"
    Disguised,
    /// tries to be written outside the folder
    Escapes,
    /// something that runs when opened
    Program,
}

const RUNS: &[&str] = &["exe", "scr", "com", "pif", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msp", "lnk", "reg", "cpl", "jar", "url", "chm", "appx", "msix", "scf", "iqy"];
const LOOKS: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "mp3", "mp4", "avi", "mkv", "mov", "wav", "zip", "rar", "7z", "html", "htm"];

pub fn danger(name: &str) -> Option<Danger> {
    if escapes(name) { return Some(Danger::Escapes); }
    let last = name.rsplit('/').next().unwrap_or(name);
    // characters that turn the text around: "photo\u{202E}gpj.exe" is shown as "photoexe.jpg"
    let turned = last.chars().any(|c| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'));
    let low = last.trim_end_matches(['.', ' ']).to_lowercase();
    let (stem, ext) = low.rsplit_once('.')?;
    if !RUNS.contains(&ext.trim()) { return None; }
    let inner = stem.trim_end().rsplit_once('.').map(|(_, e)| e.trim());
    if turned || inner.is_some_and(|e| LOOKS.contains(&e)) || stem.contains("     ") { return Some(Danger::Disguised); }
    Some(Danger::Program)
}

fn escapes(name: &str) -> bool {
    let n = name.replace('\\', "/");
    n.starts_with('/') || n.split('/').any(|p| p == "..") || n.as_bytes().get(1) == Some(&b':') && n.as_bytes()[0].is_ascii_alphabetic()
}

const RESERVED: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "CONIN$", "CONOUT$"];

/// One part of a path that Windows can store.
pub fn clean_part(p: &str) -> String {
    let mut s: String = p.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') { '_' } else { c }).collect();
    s.truncate(s.trim_end_matches(['.', ' ']).len());
    let head = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if s.is_empty() || RESERVED.contains(&head.as_str()) { s.insert(0, '_'); }
    // Windows allows 255 UTF-16 units; keep the ending
    if s.encode_utf16().count() > 240 {
        let ext = s.rsplit_once('.').map(|(_, e)| e.to_string()).filter(|e| e.chars().count() <= 12);
        let head: String = s.chars().take(110).collect();
        s = match ext { Some(e) => format!("{head}~.{e}"), None => format!("{head}~") };
    }
    s
}

/// Where an entry goes, always inside `base`. None = it tries to get out.
pub fn place(base: &Path, name: &str) -> Option<PathBuf> {
    if escapes(name) { return None; }
    let mut out = base.to_path_buf();
    let mut any = false;
    for p in name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        out.push(clean_part(p));
        any = true;
    }
    any.then_some(out)
}

/// "name.ext", or "name (2).ext" when that is taken.
pub fn free_name(p: &Path) -> PathBuf {
    if !p.exists() { return p.to_path_buf(); }
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|i| p.with_file_name(format!("{stem} ({i}){ext}"))).find(|q| !q.exists()).unwrap()
}

/// Packs so well that it is probably meant to fill the disk.
pub fn suspicious_size(packed: u64, unpacked: u64) -> bool {
    unpacked > 2 << 30 && unpacked / packed.max(1) > 200
}

/// Free bytes on the disk that holds `p`.
#[cfg(windows)]
pub fn free_space(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut d = p.to_path_buf();
    while !d.exists() { d = d.parent()?.to_path_buf(); }
    let w: Vec<u16> = d.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `w` ends with 0 and `free` is a valid place for the answer
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}
#[cfg(not(windows))]
pub fn free_space(_: &Path) -> Option<u64> {
    None
}

/// "This file came from the internet": Windows keeps that note beside a file, and Office and
/// SmartScreen look at it. Files that come out of a downloaded archive get the same note.
#[cfg(windows)]
pub fn web_mark(archive: &Path) -> Option<Vec<u8>> {
    let mut s = archive.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    std::fs::read(s).ok().filter(|b| b.len() < 8192)
}
#[cfg(not(windows))]
pub fn web_mark(_: &Path) -> Option<Vec<u8>> {
    None
}
pub fn put_web_mark(file: &Path, mark: &[u8]) {
    if cfg!(windows) {
        let mut s = file.as_os_str().to_owned();
        s.push(":Zone.Identifier");
        let _ = std::fs::write(s, mark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_names() {
        assert_eq!(danger("รูป.jpg.exe"), Some(Danger::Disguised));
        assert_eq!(danger("a/photo\u{202E}gpj.exe"), Some(Danger::Disguised));
        assert_eq!(danger("invoice.pdf          .scr"), Some(Danger::Disguised));
        assert_eq!(danger("setup.exe"), Some(Danger::Program));
        assert_eq!(danger("aditech-v1.2.exe"), Some(Danger::Program));
        for n in ["../x", "a/../../x", "/etc/x", "C:/x", "C:x", "a\\..\\..\\x", "\\\\srv\\x"] { assert_eq!(danger(n), Some(Danger::Escapes), "{n}"); assert_eq!(place(Path::new("/b"), n), None, "{n}"); }
        assert_eq!(danger("รายงาน.pdf"), None);
        assert_eq!(danger("no ending"), None);
        let p = |n: &str| place(Path::new("b"), n).unwrap().to_string_lossy().replace('\\', "/");
        assert_eq!(p("a/./con.txt"), "b/a/_con.txt");
        assert_eq!(p("what?.txt"), "b/what_.txt");
        assert_eq!(p("notes:stream"), "b/notes_stream");
        assert_eq!(p("end. . "), "b/end");
        assert!(place(Path::new("b"), "./").is_none());
        assert!(clean_part(&("ก".repeat(300) + ".docx")).ends_with(".docx"));
    }
}

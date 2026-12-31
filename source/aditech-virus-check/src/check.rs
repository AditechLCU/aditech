//! Which files are looked at, and the things a virus list does not tell: names that lie, programs that
//! wear the coat of a picture, shortcuts that start a script from a USB stick.

use crate::engine::{self, Way};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq)]
pub enum Find {
    /// ClamAV's name for it
    Virus(String),
    DoubleName,
    HiddenProgram,
    ScriptLink,
    AutoRun,
}
impl Find { pub fn sure(&self) -> bool { matches!(self, Find::Virus(_)) } }

#[derive(Clone, Debug)]
pub struct Hit { pub path: PathBuf, pub what: Find, pub size: u64 }

#[derive(Default, Clone, Debug)]
pub struct Report {
    pub files: u64,
    pub again: u64,
    pub bytes: u64,
    pub hits: Vec<Hit>,
    pub unread: Vec<(PathBuf, String)>,
    /// files moved to quarantine since
    pub put: usize,
    /// files left when the engine ended and did not start again, and why
    pub cut: Option<(usize, engine::Fail)>,
    pub big: Vec<PathBuf>,
    pub stopped: bool,
    pub secs: u64,
}

/// Files found clean before, by path, size and date, for one version of the virus list.
#[derive(Default, Serialize, Deserialize)]
pub struct Known { pub list: u32, pub engine: String, pub files: HashMap<String, (u64, u64)> }

const PROGRAM: &[&str] = &["exe", "scr", "com", "bat", "cmd", "pif", "msi", "js", "jse", "vbs", "vbe", "wsf", "hta", "ps1", "lnk", "jar"];
const PAPER: &[&str] = &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "jpg", "jpeg", "png", "gif", "mp3", "mp4", "mkv", "avi", "csv"];

fn ext(n: &str) -> String { n.rsplit_once('.').map(|(_, e)| e.trim().to_lowercase()).unwrap_or_default() }

pub fn double_name(name: &str) -> bool {
    let l = name.to_lowercase();
    let mut p = l.rsplit('.').map(str::trim);
    let (last, before) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
    // Windows' own shortcuts to documents are called "report.pdf.lnk"
    last != "lnk" && PROGRAM.contains(&last) && PAPER.contains(&before) && p.next().is_some()
}

/// A shortcut that starts a script or a command instead of a program or a document.
pub fn script_link(b: &[u8]) -> bool {
    if b.len() < 76 || b[..4] != [0x4c, 0, 0, 0] { return false; }
    let low: Vec<u8> = b.iter().map(u8::to_ascii_lowercase).collect();
    ["cmd.exe", "wscript", "cscript", "powershell", "mshta", "rundll32", "regsvr32"].iter().any(|w| {
        let wide: Vec<u8> = w.bytes().flat_map(|c| [c, 0]).collect();
        low.windows(w.len()).any(|x| x == w.as_bytes()) || low.windows(wide.len()).any(|x| x == wide)
    })
}

/// `usb`: the file lies on a removable drive, where a shortcut to a script has no good reason to be.
pub fn odd(p: &Path, usb: bool) -> Option<Find> {
    let name = p.file_name()?.to_string_lossy().to_string();
    if double_name(&name) { return Some(Find::DoubleName); }
    let e = ext(&name);
    let start = |n: u64| -> Option<Vec<u8>> { let mut v = vec![]; std::fs::File::open(p).ok()?.take(n).read_to_end(&mut v).ok()?; Some(v) };
    if PAPER.contains(&e.as_str()) && e != "txt" && start(2)? == b"MZ" { return Some(Find::HiddenProgram); }
    if usb && e == "lnk" && script_link(&start(64 * 1024)?) { return Some(Find::ScriptLink); }
    if usb && name.eq_ignore_ascii_case("autorun.inf") {
        let t = String::from_utf8_lossy(&start(16 * 1024)?).to_lowercase().replace('\0', "");
        if t.lines().any(|l| { let l = l.trim(); ["open", "shellexecute", "shell\\"].iter().any(|k| l.starts_with(k)) && l.contains('=') }) { return Some(Find::AutoRun); }
    }
    None
}

/// The files under the places given, each once; links are not followed.
pub fn gather(places: &[PathBuf], own: &Path, w: &Way) -> Vec<(PathBuf, u64)> {
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    let skip = |p: &Path| p.starts_with(own) || p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("$RECYCLE.BIN") || n.eq_ignore_ascii_case("System Volume Information"));
    for place in places {
        for e in walkdir::WalkDir::new(place).follow_links(false).into_iter().filter_entry(|e| !skip(e.path())).flatten() {
            if w.stop.load(Relaxed) { return out; }
            // what the user pointed at itself may be a link
            let t = e.file_type();
            if !(t.is_file() || t.is_symlink() && e.depth() == 0) { continue; }
            let Ok(m) = std::fs::metadata(e.path()) else { continue };
            if m.is_file() && !online_only(&m) && seen.insert(e.path().to_path_buf()) {
                out.push((e.path().to_path_buf(), m.len()));
                if out.len() % 512 == 0 { w.say(&e.path().to_string_lossy()); }
            }
        }
    }
    out
}

/// OneDrive files that are only in the cloud: reading one would download it.
fn online_only(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; m.file_attributes() & (0x0040_0000 | 0x0004_0000 | 0x1000) != 0 }
    #[cfg(not(windows))]
    { let _ = m; false }
}

fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64))
}

/// Looks at all of `files`. If the engine ends on the way (out of memory, or a file it cannot take),
/// `again` starts it once more and the rest is looked at. `fine`: SHA-256 of files the user called safe.
pub fn run(mut port: u16, mut files: Vec<(PathBuf, u64)>, usb: bool, known: &mut Known, fine: &HashSet<String>, w: &Way, again: &mut dyn FnMut() -> engine::Res<u16>) -> Report {
    let at = std::time::Instant::now();
    w.total.store(files.len() as u64, Relaxed);
    w.done.store(0, Relaxed);
    let mut r = Report::default();
    for round in 0.. {
        let (held, rest) = pass(port, &files, usb, known, fine, w, &mut r);
        if r.stopped || held.is_empty() && rest.is_empty() { break; }
        files = rest;
        // the files in hand get one more chance; the second time they may be what ends the engine
        if round == 0 { files.extend(held); }
        else { r.unread.extend(held.into_iter().map(|f| (f.0, "ClamAV".to_string()))); }
        if files.is_empty() { break; }
        match if round < 4 { again() } else { Err(engine::Fail::Memory) } {
            Ok(p) => port = p,
            Err(engine::Fail::Cancelled) => { r.stopped = true; break; }
            Err(e) => { r.cut = Some((files.len(), e)); break; }
        }
    }
    r.hits.sort_by_key(|h| (!h.what.sure(), h.path.clone()));
    r.secs = at.elapsed().as_secs();
    r
}

type Files = Vec<(PathBuf, u64)>;
/// One go with several hands. Gives back the files in hand when the engine ended, and those not reached.
fn pass(port: u16, files: &[(PathBuf, u64)], usb: bool, known: &mut Known, fine: &HashSet<String>, w: &Way, sum: &mut Report) -> (Files, Files) {
    let (r, old) = (Mutex::new(sum), Mutex::new(std::mem::take(&mut known.files)));
    let held = Mutex::new(Files::new());
    let gone = std::sync::atomic::AtomicBool::new(false);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let hands = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 5) - 1;
    std::thread::scope(|s| for _ in 0..hands {
        s.spawn(|| loop {
            if gone.load(Relaxed) { break; }
            let i = next.fetch_add(1, Relaxed);
            let Some((p, size)) = files.get(i) else { break };
            if w.stop.load(Relaxed) { r.lock().unwrap().stopped = true; break; }
            w.say(&p.to_string_lossy());
            let key = p.to_string_lossy().to_string();
            let mark = stamp(p);
            let same = mark.is_some() && old.lock().unwrap().get(&key) == mark.as_ref();
            let mut err = None;
            let mut what = odd(p, usb);
            let big = *size > engine::BIGGEST;
            if !big && !same && *size > 0 {
                match engine::scan(port, p, &w.stop) { Ok(Some(v)) => what = Some(Find::Virus(v)), Ok(None) => {} Err(e) => err = Some(e) }
                if w.stop.load(Relaxed) && err.is_some() { r.lock().unwrap().stopped = true; break; }
                if err.is_some() && !engine::up(port) { gone.store(true, Relaxed); held.lock().unwrap().push((p.clone(), *size)); break; }
            }
            if what.is_some() && engine::sha_of(p).is_ok_and(|h| fine.contains(&h)) { what = None; }
            // only what the engine itself saw as clean, and that did not change meanwhile
            if what.is_none() && err.is_none() && !big && stamp(p) == mark { if let Some(m) = mark { old.lock().unwrap().insert(key, m); } }
            let mut r = r.lock().unwrap();
            if big { r.big.push(p.clone()); } else if err.is_none() { r.files += 1; r.bytes += size; }
            if same { r.again += 1; }
            if let Some(what) = what { r.hits.push(Hit { path: p.clone(), what, size: *size }); }
            if let Some(e) = err { r.unread.push((p.clone(), e)); }
            drop(r);
            w.done.fetch_add(1, Relaxed);
        });
    });
    known.files = old.into_inner().unwrap();
    let from = next.into_inner().min(files.len());
    (held.into_inner().unwrap(), if gone.into_inner() { files[from..].to_vec() } else { Files::new() })
}

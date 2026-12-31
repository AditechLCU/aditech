//! The downloads: the list on disk, which of them run now, and what happens when one ends.
//! The transfers themselves are done by the engine of Mister Download Manager (vendor/mdm-engine).

use mdm_engine::{
    download::State as Phase, limiter::Limiter, naming, remotezip, state, Destination, Download, Error, Options, Proxy, Request, Snapshot,
};
use reqwest::header::{HeaderMap, HeaderValue, COOKIE, REFERER};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

pub type Id = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Status {
    Waiting,
    Running,
    Paused,
    Done,
    Failed(Why),
}

/// Why a download stopped, for a sentence in the user's language and the button that helps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Why {
    NewLink,
    Offline,
    Busy,
    BotCheck,
    NoSpace(u64, u64),
    DiskFull,
    TooBig,
    Folder,
    Changed,
    Checksum,
    Certificate,
    Other(String),
}

impl Why {
    pub fn of(e: &Error) -> Why {
        match e {
            e if e.wants_new_address() => Why::NewLink,
            Error::BotCheck => Why::BotCheck,
            Error::Throttled(..) => Why::Busy,
            Error::NoSpace { needed, free } => Why::NoSpace(*needed, *free),
            Error::DiskFull => Why::DiskFull,
            Error::TooBigForDrive { .. } => Why::TooBig,
            Error::DestinationUnavailable(_) | Error::DriveGone | Error::PathTooLong(_) => Why::Folder,
            Error::FileChanged => Why::Changed,
            Error::ChecksumMismatch(_) => Why::Checksum,
            Error::Certificate(_) | Error::NoCertificates => Why::Certificate,
            e if e.transient() => Why::Offline,
            e => Why::Other(e.to_string()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    pub id: Id,
    pub url: Url,
    pub name: String,
    pub dir: PathBuf,
    /// where the finished file is or will be; None before the first start
    pub file: Option<PathBuf>,
    pub status: Status,
    pub size: Option<u64>,
    pub got: u64,
    pub added: i64,
    pub finished: Option<i64>,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    /// files picked out of a ZIP on the server; empty = the whole file
    #[serde(default)]
    pub pick: Vec<String>,
    #[serde(default)]
    pub picked: Vec<String>,
    /// hash the user gave
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(default)]
    pub warn: Option<Warn>,
    /// Sign-in cookies are kept in memory only, never written to disk.
    #[serde(skip)]
    pub cookie: Option<String>,
    #[serde(skip)]
    pub retried: u32,
    #[serde(skip)]
    pub retry_at: Option<Instant>,
}

/// Something about the finished file that deserves a second look.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Warn {
    /// `invoice.pdf.exe`
    DoubleName,
    /// a program inside a file that is called something else
    HiddenProgram,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub folder: PathBuf,
    pub sort: bool,
    pub at_once: usize,
    pub connections: u32,
    /// KB/s, 0 = no limit
    pub limit: u32,
    pub limit_on: bool,
    pub plan: bool,
    pub from: u16,
    pub to: u16,
    pub ask: bool,
    pub clipboard: bool,
    pub system_proxy: bool,
    pub token: String,
}

impl Default for Settings {
    fn default() -> Self {
        let folder = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).unwrap_or_else(|| ".".into());
        Settings { folder, sort: true, at_once: 3, connections: 8, limit: 1024, limit_on: false, plan: false, from: 1 * 60, to: 7 * 60, ask: true, clipboard: false, system_proxy: true, token: String::new() }
    }
}

/// What to do once everything is finished.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Then { Nothing, Close, Sleep, Off }

enum Job { File(Download), Zip(remotezip::Fetch) }
impl Job {
    fn snapshot(&self) -> Snapshot { match self { Job::File(d) => d.snapshot(), Job::Zip(z) => z.snapshot() } }
    fn cancel(&self) { match self { Job::File(d) => d.cancel(), Job::Zip(z) => z.cancel() } }
}

pub struct Live {
    job: Job,
    pub shot: Snapshot,
    /// bytes at a few moments, for the speed
    marks: std::collections::VecDeque<(Instant, u64)>,
    after: After,
}
#[derive(Clone, Copy, PartialEq)]
enum After { Pause, Wait, Remove(bool) }

impl Live {
    pub fn speed(&self) -> u64 {
        let (Some(a), Some(b)) = (self.marks.front(), self.marks.back()) else { return 0 };
        let s = (b.0 - a.0).as_secs_f64();
        if s < 0.4 { 0 } else { (b.1.saturating_sub(a.1) as f64 / s) as u64 }
    }
}

/// What a new download is started with.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct New {
    pub url: String,
    pub name: String,
    pub size: Option<u64>,
    pub referer: Option<String>,
    pub cookie: Option<String>,
    pub agent: Option<String>,
}

pub struct Core {
    pub rt: tokio::runtime::Runtime,
    pub set: Settings,
    pub tasks: Vec<Task>,
    pub live: HashMap<Id, Live>,
    pub then: Then,
    /// everything ended while `then` was chosen
    pub ended: bool,
    /// names that finished since the last look
    pub news: Vec<Id>,
    limiter: Arc<Limiter>,
    home: PathBuf,
    next: Id,
    dirty: bool,
    saved: Instant,
}

pub fn home() -> PathBuf {
    let b = std::env::var_os("APPDATA").map(PathBuf::from).or_else(dirs::config_dir).unwrap_or_else(std::env::temp_dir);
    b.join("Aditech").join("Download")
}

pub fn now() -> i64 { chrono::Utc::now().timestamp() }

/// The folder for a kind of file, by its extension.
pub fn kind(name: &str) -> &'static str {
    let e = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match e.as_str() {
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" | "cab" | "001" => "Compressed",
        "exe" | "msi" | "msix" | "appx" | "apk" | "dmg" | "deb" | "rpm" | "appimage" | "iso" | "img" => "Programs",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "csv" | "epub" | "odt" | "ods" | "odp" | "rtf" | "md" => "Documents",
        "mp3" | "flac" | "wav" | "m4a" | "ogg" | "opus" | "aac" | "wma" => "Music",
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "wmv" | "flv" | "ts" | "mpg" | "mpeg" => "Video",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "heic" | "psd" => "Pictures",
        _ => "",
    }
}

const PROGRAM: &[&str] = &["exe", "scr", "com", "bat", "cmd", "pif", "msi", "js", "jse", "vbs", "vbe", "wsf", "hta", "ps1", "lnk", "jar"];
const PAPER: &[&str] = &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "jpg", "jpeg", "png", "gif", "mp3", "mp4", "mkv", "avi", "csv"];

/// `name` is that of a program that wants to look like a document or a picture.
pub fn double_name(name: &str) -> bool {
    let l = name.to_lowercase();
    let mut p = l.rsplit('.').map(str::trim);
    let (last, before) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
    PROGRAM.contains(&last) && PAPER.contains(&before) && p.next().is_some()
}

pub fn look(file: &Path) -> Option<Warn> {
    let name = file.file_name()?.to_string_lossy().to_string();
    if double_name(&name) { return Some(Warn::DoubleName); }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if !PAPER.contains(&ext.as_str()) { return None; }
    let mut head = [0u8; 2];
    std::io::Read::read_exact(&mut std::fs::File::open(file).ok()?, &mut head).ok()?;
    (&head == b"MZ").then_some(Warn::HiddenProgram)
}

/// Tells Windows that the file came from the internet, as browsers do, so its checks still work.
fn mark(file: &Path, url: &Url) {
    #[cfg(windows)]
    {
        let mut p = file.as_os_str().to_owned();
        p.push(":Zone.Identifier");
        let mut u = url.clone();
        // no sign-in details or keys in the note
        let _ = u.set_password(None);
        let _ = u.set_username("");
        u.set_query(None);
        let _ = std::fs::write(p, format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={u}\r\n"));
    }
    #[cfg(not(windows))]
    let _ = (file, url);
}

/// One address out of what was typed or copied.
pub fn address(s: &str) -> Option<Url> {
    let s = s.trim().trim_matches(['"', '\'', '<', '>']);
    if s.contains(char::is_whitespace) || s.len() > 8000 { return None; }
    let u = Url::parse(s).ok().or_else(|| (s.contains('.') && s.contains('/') && !s.contains("://")).then(|| Url::parse(&format!("https://{s}")).ok()).flatten())?;
    (mdm_engine::supported(&u) && u.host_str().is_some()).then_some(u)
}

/// All addresses in a text, each once. `file[01-12].zip` becomes twelve addresses.
pub fn addresses(text: &str) -> Vec<Url> {
    let mut out: Vec<Url> = vec![];
    for w in text.split(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"') {
        for s in series(w) {
            if let Some(u) = address(&s) { if !out.contains(&u) { out.push(u); } }
        }
        if out.len() >= 2000 { break; }
    }
    out
}

fn series(s: &str) -> Vec<String> {
    let whole = || vec![s.to_string()];
    let (Some(a), Some(b)) = (s.find('['), s.find(']')) else { return whole() };
    if b < a || !s.contains("://") { return whole(); }
    let Some((x, y)) = s[a + 1..b].split_once('-') else { return whole() };
    let (Ok(i), Ok(j)) = (x.parse::<u32>(), y.parse::<u32>()) else { return whole() };
    if i > j || j - i >= 1000 { return whole(); }
    (i..=j).map(|n| format!("{}{:0w$}{}", &s[..a], n, &s[b + 1..], w = x.len())).collect()
}

impl Core {
    pub fn open(home: PathBuf) -> Core {
        let _ = std::fs::create_dir_all(&home);
        let read = |f: &str| std::fs::read_to_string(home.join(f)).ok();
        let mut set: Settings = read("settings.json").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if set.token.len() < 32 {
            let mut b = [0u8; 24];
            let _ = getrandom::fill(&mut b);
            set.token = b.iter().map(|x| format!("{x:02x}")).collect();
        }
        let mut tasks: Vec<Task> = match read("downloads.json") {
            None => vec![],
            Some(s) => serde_json::from_str(&s).unwrap_or_else(|_| {
                // never lose a list that cannot be read: keep it beside the new one
                let _ = std::fs::rename(home.join("downloads.json"), home.join(format!("downloads-unreadable-{}.json", now())));
                vec![]
            }),
        };
        // what ran when the program ended goes on by itself
        for t in &mut tasks { if t.status == Status::Running { t.status = Status::Waiting; } }
        let _ = state::keep_states_in(home.join("resume"));
        let next = tasks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        let limiter = Arc::new(Limiter::new(None));
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("runtime");
        let mut c = Core { rt, set, tasks, live: HashMap::new(), then: Then::Nothing, ended: false, news: vec![], limiter, home, next, dirty: false, saved: Instant::now() };
        c.apply();
        c
    }

    /// After a change in the settings.
    pub fn apply(&mut self) {
        self.set.at_once = self.set.at_once.clamp(1, 10);
        self.set.connections = self.set.connections.clamp(1, 32);
        self.limiter.set((self.set.limit_on && self.set.limit > 0).then(|| self.set.limit as u64 * 1024));
        write(&self.home.join("settings.json"), &self.set);
    }

    pub fn save(&mut self) {
        write(&self.home.join("downloads.json"), &self.tasks);
        self.dirty = false;
        self.saved = Instant::now();
    }

    pub fn get(&self, id: Id) -> Option<&Task> { self.tasks.iter().find(|t| t.id == id) }
    pub fn get_mut(&mut self, id: Id) -> Option<&mut Task> { self.dirty = true; self.tasks.iter_mut().find(|t| t.id == id) }

    pub fn options(&self) -> Options {
        Options {
            max_connections: self.set.connections,
            proxy: if self.set.system_proxy { Proxy::System } else { Proxy::None },
            global: Some(self.limiter.clone()),
            ..Options::default()
        }
    }

    pub fn headers(referer: Option<&str>, cookie: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in [(REFERER, referer), (COOKIE, cookie)] {
            if let Some(v) = v.and_then(|v| HeaderValue::from_str(v).ok()) { h.insert(k, v); }
        }
        h
    }

    pub fn folder_for(&self, name: &str) -> PathBuf {
        let k = kind(name);
        if self.set.sort && !k.is_empty() { self.set.folder.join(k) } else { self.set.folder.clone() }
    }

    /// The same address in the list already.
    pub fn same(&self, u: &Url) -> Option<Id> { self.tasks.iter().find(|t| t.url == *u && t.pick.is_empty()).map(|t| t.id) }

    pub fn add(&mut self, url: Url, name: String, dir: PathBuf, n: &New) -> Id {
        let id = self.next;
        self.next += 1;
        let name = if name.trim().is_empty() { naming::address_name(&url) } else { naming::sanitize(&name) };
        self.tasks.insert(0, Task { id, url, name, dir, file: None, status: Status::Waiting, size: n.size, got: 0, added: now(), finished: None, referer: n.referer.clone(), agent: n.agent.clone(), pick: vec![], picked: vec![], hash: None, warn: None, cookie: n.cookie.clone(), retried: 0, retry_at: None });
        self.save();
        id
    }

    /// Inside the hours the user allowed.
    pub fn in_hours(&self) -> bool {
        use chrono::Timelike;
        let n = chrono::Local::now();
        !self.set.plan || within((n.hour() * 60 + n.minute()) as u16, self.set.from, self.set.to)
    }

    fn start(&mut self, id: Id) {
        let opts = self.options();
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) else { return };
        let mut o = Options { expected_size: t.size.filter(|_| t.file.is_none()), checksum: t.hash.as_deref().and_then(mdm_engine::verify::Hash::parse), ..opts };
        if let Some(a) = &t.agent { o.speak_as(a.clone()); }
        let headers = Core::headers(t.referer.as_deref(), t.cookie.as_deref());
        let _ = std::fs::create_dir_all(&t.dir);
        let _in = self.rt.enter();
        let job = if !t.pick.is_empty() {
            let folder = t.file.get_or_insert_with(|| naming::unique_path(&t.dir, t.name.strip_suffix(".zip").unwrap_or(&t.name))).clone();
            let _ = std::fs::create_dir_all(&folder);
            let base = folder.clone();
            let sink: remotezip::Sink = Box::new(move |e, r| {
                let mut p = base.clone();
                for part in e.parts() { p.push(naming::sanitize(part)); }
                if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
                let tmp = p.with_file_name(format!("{}.part", p.file_name().unwrap_or_default().to_string_lossy()));
                let done = std::fs::File::create(&tmp).and_then(|mut f| std::io::copy(r, &mut f)).and_then(|_| std::fs::rename(&tmp, &p));
                if let Err(e) = done { let _ = std::fs::remove_file(&tmp); return Err(e); }
                Ok(p)
            });
            Job::Zip(remotezip::Fetch::start(t.url.clone(), headers, o, remotezip::Pick { files: t.pick.clone(), done: t.picked.clone(), size: None, folder }, sink))
        } else if let Some(f) = &t.file {
            let req = Request { url: t.url.clone(), headers, dest: Destination::Free(f.clone()) };
            Job::File(Download::resume_or_start(state::state_path(f), req, o, None, t.got))
        } else {
            let req = Request { url: t.url.clone(), headers, dest: Destination::Free(naming::destination(&t.dir, &t.name)) };
            Job::File(Download::start(req, o))
        };
        t.status = Status::Running;
        t.retry_at = None;
        let shot = job.snapshot();
        self.live.insert(id, Live { job, shot, marks: Default::default(), after: After::Pause });
        self.dirty = true;
    }

    pub fn pause(&mut self, id: Id) {
        if let Some(l) = self.live.get_mut(&id) { l.after = After::Pause; l.job.cancel(); }
        else if let Some(t) = self.get_mut(id) { if !matches!(t.status, Status::Done) { t.status = Status::Paused; t.retry_at = None; } }
    }
    pub fn resume(&mut self, id: Id) {
        if self.live.contains_key(&id) { return; }
        if let Some(t) = self.get_mut(id) { if t.status != Status::Done { t.status = Status::Waiting; t.retried = 0; t.retry_at = None; } }
    }
    /// Takes it off the list; `files`: and off the disk.
    pub fn remove(&mut self, id: Id, files: bool) {
        if let Some(l) = self.live.get_mut(&id) { l.after = After::Remove(files); l.job.cancel(); return; }
        if let Some(i) = self.tasks.iter().position(|t| t.id == id) {
            let t = self.tasks.remove(i);
            clean(&t, files);
            self.save();
        }
    }
    /// Downloads the file again from the start.
    pub fn again(&mut self, id: Id) {
        if self.live.contains_key(&id) { return; }
        if let Some(t) = self.get_mut(id) {
            if t.status != Status::Done { let mut u = t.clone(); u.status = Status::Paused; clean(&u, false); }
            t.file = None; t.got = 0; t.picked.clear(); t.warn = None; t.finished = None; t.size = None;
            t.status = Status::Waiting; t.retried = 0;
        }
    }
    pub fn swap(&mut self, id: Id, up: bool) {
        let Some(i) = self.tasks.iter().position(|t| t.id == id) else { return };
        // the list shows the newest first, and the oldest waiting one starts first
        let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < self.tasks.len()) };
        if let Some(j) = j { self.tasks.swap(i, j); self.dirty = true; }
    }

    /// Another address for the same file: what is on the disk stays and the rest comes from there.
    pub fn new_link(&mut self, id: Id, url: Url, n: Option<&New>) {
        let Some(t) = self.get_mut(id) else { return };
        if let Some(f) = &t.file {
            let p = state::state_path(f);
            if let Ok(mut s) = state::ResumeState::load(&p) { s.go_on_from(url.clone()); let _ = s.write(&p); }
        }
        t.url = url;
        if let Some(n) = n { t.cookie = n.cookie.clone(); t.referer = n.referer.clone(); t.agent = n.agent.clone(); }
        t.status = Status::Waiting;
        t.retried = 0;
        self.save();
    }

    /// A stopped download that waits for a new address and is the same file as the one the browser offers.
    pub fn waits_for(&self, n: &New) -> Option<Id> {
        self.tasks.iter().find(|t| t.status == Status::Failed(Why::NewLink) && t.got > 0 && n.size.is_some() && t.size == n.size && t.name.eq_ignore_ascii_case(&naming::sanitize(&n.name))).map(|t| t.id)
    }

    /// Looks at what runs, starts what may start. Called a few times a second.
    pub fn tick(&mut self) {
        let at = Instant::now();
        let ids: Vec<Id> = self.live.keys().copied().collect();
        for id in ids {
            let Some(l) = self.live.get_mut(&id) else { continue };
            l.shot = l.job.snapshot();
            if l.shot.state == Phase::Downloading {
                if l.marks.back().is_none_or(|m| at - m.0 > Duration::from_millis(250)) { l.marks.push_back((at, l.shot.downloaded)); }
                while l.marks.len() > 2 && at - l.marks[0].0 > Duration::from_secs(5) { l.marks.pop_front(); }
            }
            let (s, after) = (l.shot.clone(), l.after);
            if let Job::Zip(z) = &l.job {
                let done = z.done();
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) { for (n, _) in done { if !t.picked.contains(&n) { t.picked.push(n); } } }
            }
            let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) else { l.job.cancel(); self.live.remove(&id); continue };
            if s.size.is_some() { t.size = s.size; }
            if s.downloaded > 0 || s.state == Phase::Downloading { t.got = s.downloaded; }
            if t.pick.is_empty() {
                if let Some(f) = &s.file {
                    if t.file.as_ref() != Some(f) { self.dirty = true; }
                    t.file = Some(f.clone());
                    if let Some(n) = f.file_name() { t.name = n.to_string_lossy().into(); }
                }
            }
            match s.state {
                Phase::Done => {
                    t.status = Status::Done;
                    t.finished = Some(now());
                    t.retried = 0;
                    if t.size.is_none() { t.size = Some(t.got); }
                    if let Some(f) = t.file.clone().filter(|f| f.is_file()) { t.warn = look(&f); mark(&f, &t.url); }
                    self.live.remove(&id);
                    self.news.push(id);
                    self.dirty = true;
                    if self.then != Then::Nothing && self.live.is_empty() && !self.tasks.iter().any(|t| t.status == Status::Waiting) { self.ended = true; }
                    if let After::Remove(files) = after { self.remove(id, files); }
                    self.saved = at - Duration::from_secs(60);
                }
                Phase::Failed | Phase::Cancelled => {
                    self.live.remove(&id);
                    self.dirty = true;
                    match (after, s.failure) {
                        (After::Remove(files), _) => { t.status = Status::Paused; self.remove(id, files); }
                        (After::Wait, _) => t.status = Status::Waiting,
                        (After::Pause, Some(e)) if s.state == Phase::Failed => {
                            // the network comes back: try again by itself, for about an hour
                            if e.transient() && t.retried < 60 {
                                t.retried += 1;
                                t.retry_at = Some(at + Duration::from_secs((5 * t.retried as u64).min(60)));
                                t.status = Status::Waiting;
                            } else {
                                t.status = Status::Failed(Why::of(&e));
                            }
                        }
                        _ => t.status = Status::Paused,
                    }
                }
                _ => {}
            }
        }
        if self.in_hours() {
            while self.live.len() < self.set.at_once {
                let Some(id) = self.tasks.iter().rev().find(|t| t.status == Status::Waiting && t.retry_at.is_none_or(|r| r <= at)).map(|t| t.id) else { break };
                self.start(id);
            }
        } else {
            for l in self.live.values_mut() { if l.after == After::Pause && !matches!(l.shot.state, Phase::Stopping | Phase::Completing | Phase::Verifying) { l.after = After::Wait; l.job.cancel(); } }
        }
        if self.dirty && at - self.saved > Duration::from_secs(3) || !self.live.is_empty() && at - self.saved > Duration::from_secs(15) { self.save(); }
    }

    /// Everything stops and is written down.
    pub fn close(&mut self) {
        for l in self.live.values() { l.job.cancel(); }
        let until = Instant::now() + Duration::from_secs(4);
        while Instant::now() < until && self.live.values().any(|l| !matches!(l.job.snapshot().state, Phase::Done | Phase::Failed | Phase::Cancelled)) { std::thread::sleep(Duration::from_millis(30)); }
        for (id, l) in &self.live {
            let s = l.job.snapshot();
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == *id) {
                if t.pick.is_empty() { if let Some(f) = s.file { t.file = Some(f); } }
                if s.state == Phase::Done { t.status = Status::Done; t.finished = Some(now()); }
            }
        }
        self.save();
    }

    pub fn speed(&self) -> u64 { self.live.values().map(Live::speed).sum() }
}

/// Between two times of the day; the end may be on the next day.
pub fn within(n: u16, from: u16, to: u16) -> bool {
    if from == to { true } else if from < to { n >= from && n < to } else { n >= from || n < to }
}

fn clean(t: &Task, files: bool) {
    let Some(f) = &t.file else { return };
    if t.pick.is_empty() {
        if t.status == Status::Done { if files { let _ = std::fs::remove_file(f); } return; }
        let _ = std::fs::remove_file(naming::part_path(f));
        let _ = std::fs::remove_file(state::state_path(f));
    } else if files {
        // only what this download took out of the ZIP
        for n in &t.picked { let _ = std::fs::remove_file(n.split('/').fold(f.clone(), |p, x| p.join(naming::sanitize(x)))); }
        let _ = std::fs::remove_dir(f);
    }
}

fn write<T: Serialize>(p: &Path, v: &T) {
    let Ok(s) = serde_json::to_vec_pretty(v) else { return };
    let tmp = p.with_extension("new");
    if std::fs::write(&tmp, s).is_ok() { let _ = std::fs::rename(&tmp, p); }
}

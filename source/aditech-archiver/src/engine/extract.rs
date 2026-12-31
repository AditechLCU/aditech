//! Unpacks safely: nothing outside the folder, nothing overwritten without asking, no half files.

use super::read::{stream_err, walk, Sink};
use super::*;
use std::collections::HashSet;
use std::io::Write;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Existing { KeepBoth, Overwrite, Skip }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Into_ {
    /// one folder or file inside: right here; many: in a folder named after the archive
    Smart,
    Here,
    OwnFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skipped { Escapes, Link, Exists }

#[derive(Debug, Default)]
pub struct Report {
    pub folder: PathBuf,
    /// the one file or folder that came out, to show it in Explorer
    pub show: Option<PathBuf>,
    pub files: usize,
    pub bytes: u64,
    pub skipped: Vec<(String, Skipped)>,
    pub bad: Vec<(String, Fail)>,
}

/// The folder an archive is unpacked into.
pub fn folder_for(a: &Archive, parent: &Path, how: Into_) -> PathBuf {
    let own = || safety::free_name(&parent.join(safety::clean_part(&a.stem())));
    match how {
        Into_::Here => parent.to_path_buf(),
        Into_::OwnFolder => own(),
        Into_::Smart => match a.single_root() {
            Some(r) if !r.is_empty() && !parent.join(safety::clean_part(r)).exists() => parent.to_path_buf(),
            _ => own(),
        },
    }
}

struct Shared<'a> {
    a: &'a Archive,
    ctx: &'a Ctx,
    /// None = only test
    plan: Option<Vec<Option<PathBuf>>>,
    pick: Option<&'a HashSet<usize>>,
    mark: Option<Vec<u8>>,
    replace: bool,
    files: AtomicUsize,
    bytes: AtomicU64,
    bad: Mutex<Vec<(String, Fail)>>,
}

struct Out<'a> {
    s: &'a Shared<'a>,
    buf: Vec<u8>,
}

impl Shared<'_> {
    /// While an existing file is being replaced the new one has another name.
    fn work_path(&self, p: &Path) -> PathBuf {
        if self.replace && p.exists() {
            let mut n = p.file_name().unwrap_or_default().to_owned();
            n.push(".adt-new");
            safety::free_name(&p.with_file_name(n))
        } else {
            p.to_path_buf()
        }
    }
    fn finish(&self, i: usize, work: &Path, p: &Path) -> Res<()> {
        if let Some(t) = self.a.entries[i].modified.filter(|t| *t > 0) {
            if let Ok(f) = File::options().write(true).open(work) { let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(t as u64)); }
        }
        if let Some(m) = &self.mark { safety::put_web_mark(work, m); }
        if work != p { std::fs::rename(work, p)?; }
        Ok(())
    }
}

impl Sink for Out<'_> {
    fn wants(&mut self, i: usize) -> bool {
        !self.s.a.entries[i].link && self.s.pick.is_none_or(|p| p.contains(&i)) && self.s.plan.as_ref().is_none_or(|p| p[i].is_some())
    }
    fn stop(&self) -> bool {
        self.s.ctx.cancel.load(Ordering::Relaxed)
    }
    fn file(&mut self, i: usize, r: &mut dyn Read) -> Res<()> {
        let s = self.s;
        let e = &s.a.entries[i];
        s.ctx.name(&e.name);
        let to = s.plan.as_ref().and_then(|p| p[i].clone());
        let work = to.as_ref().map(|p| s.work_path(p));
        let mut w = match &work {
            Some(p) => {
                if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
                Some(File::create(p)?)
            }
            None => None,
        };
        let mut n = 0u64;
        let mut next_look = 256 << 20;
        let r = (|| loop {
            s.ctx.check()?;
            let k = match r.read(&mut self.buf) { Ok(k) => k, Err(e) if e.kind() == io::ErrorKind::Interrupted => continue, Err(e) => return Err(stream_err(e)) };
            if k == 0 {
                return if e.size.is_some_and(|z| n < z) && s.a.kind != Kind::Zip { Err(Fail::Damaged(String::new())) } else { Ok(()) };
            }
            n += k as u64;
            if e.size.is_some_and(|z| n > z) { return Err(Fail::Bomb); }
            // the size was not known before: do not fill the disk
            if e.size.is_none() && n > next_look {
                next_look += 256 << 20;
                if let Some(free) = work.as_ref().and_then(|p| safety::free_space(p)).filter(|f| *f < 1 << 30) { return Err(Fail::NoSpace { need: n, free }); }
            }
            if let Some(w) = &mut w { w.write_all(&self.buf[..k])?; }
            s.ctx.add(if e.size.is_some() { k as u64 } else { 0 });
        })();
        drop(w);
        match (r, &work, &to) {
            (Ok(()), w, t) => {
                if let (Some(w), Some(t)) = (w, t) { s.finish(i, w, t)?; }
                s.files.fetch_add(1, Ordering::Relaxed);
                s.bytes.fetch_add(n, Ordering::Relaxed);
                Ok(())
            }
            (Err(e), w, _) => {
                if let Some(w) = w { let _ = std::fs::remove_file(w); }
                Err(e)
            }
        }
    }
    fn rar_path(&mut self, i: usize) -> Res<Option<PathBuf>> {
        let s = self.s;
        s.ctx.check()?;
        s.ctx.name(&s.a.entries[i].name);
        let Some(p) = s.plan.as_ref().and_then(|p| p[i].as_ref()) else { return Ok(None) };
        if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
        Ok(Some(s.work_path(p)))
    }
    fn rar_done(&mut self, i: usize, ok: bool) -> Res<()> {
        let s = self.s;
        let size = s.a.entries[i].size.unwrap_or(0);
        if let Some(p) = s.plan.as_ref().and_then(|p| p[i].as_ref()) {
            let mut n = p.file_name().unwrap_or_default().to_owned();
            n.push(".adt-new");
            let alt = p.with_file_name(n);
            let work = if s.replace && alt.exists() { alt } else { p.clone() };
            if ok { s.finish(i, &work, p)?; } else { let _ = std::fs::remove_file(work); }
        }
        if ok {
            s.ctx.add(size);
            s.files.fetch_add(1, Ordering::Relaxed);
            s.bytes.fetch_add(size, Ordering::Relaxed);
        }
        Ok(())
    }
    fn bad(&mut self, i: usize, e: Fail) -> Res<()> {
        match e {
            Fail::Damaged(_) | Fail::Bomb | Fail::Unsupported(_) => {
                self.s.bad.lock().unwrap().push((self.s.a.entries[i].name.clone(), e));
                Ok(())
            }
            e => Err(e),
        }
    }
}

fn run(s: &Shared, password: &str) -> Res<()> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let threads = if s.a.kind == Kind::Zip && s.a.files() > 1 && s.a.unpacked().unwrap_or(0) > 4 << 20 { cores } else { 1 };
    let one = |k: usize| walk(s.a, password, Some((k, threads)), &mut Out { s, buf: vec![0; 256 * 1024] });
    if threads == 1 {
        one(0)?;
    } else {
        std::thread::scope(|sc| {
            let all: Vec<_> = (0..threads).map(|k| sc.spawn(move || {
                let r = one(k);
                // one worker cannot go on: stop the others, its reason is what counts
                if r.is_err() { s.ctx.cancel.store(true, Ordering::Relaxed); }
                r
            })).collect();
            let out: Vec<Res<()>> = all.into_iter().map(|h| h.join().unwrap_or(Err(Fail::Damaged("thread".into())))).collect();
            match out.into_iter().filter_map(|r| r.err()).min_by_key(|e| *e == Fail::Cancelled) { Some(e) => Err(e), None => Ok(()) }
        })?;
    }
    s.ctx.check()
}

pub struct Job<'a> {
    pub folder: &'a Path,
    pub password: &'a str,
    /// None = everything
    pub pick: Option<&'a HashSet<usize>>,
    pub existing: Existing,
}

pub fn extract(a: &Archive, j: &Job, ctx: &Ctx) -> Res<Report> {
    let mut rep = Report { folder: j.folder.to_path_buf(), ..Default::default() };
    let wanted = |i: usize| j.pick.is_none_or(|p| p.contains(&i));
    let need: u64 = a.entries.iter().enumerate().filter(|(i, e)| !e.dir && wanted(*i)).filter_map(|(_, e)| e.size).sum();
    if let Some(free) = safety::free_space(j.folder).filter(|f| *f < need) { return Err(Fail::NoSpace { need, free }); }
    ctx.total.store(need, Ordering::Relaxed);
    let made = !j.folder.exists();
    std::fs::create_dir_all(j.folder)?;

    // every path is decided first, so two entries with one name cannot fight
    let mut taken: HashSet<String> = HashSet::new();
    let mut plan: Vec<Option<PathBuf>> = vec![None; a.entries.len()];
    for (i, e) in a.entries.iter().enumerate() {
        if !wanted(i) { continue; }
        let Some(mut p) = safety::place(j.folder, &e.name) else { rep.skipped.push((e.name.clone(), Skipped::Escapes)); continue };
        if e.link { rep.skipped.push((e.name.clone(), Skipped::Link)); continue; }
        if e.dir { std::fs::create_dir_all(&p)?; continue; }
        let key = |p: &Path| p.to_string_lossy().to_lowercase();
        let used = |p: &Path, t: &HashSet<String>| t.contains(&key(p));
        if p.exists() && j.existing == Existing::Skip { rep.skipped.push((e.name.clone(), Skipped::Exists)); continue; }
        if used(&p, &taken) || (p.exists() && (j.existing == Existing::KeepBoth || p.is_dir())) {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            p = (2..).map(|n| p.with_file_name(format!("{stem} ({n}){ext}"))).find(|q| !q.exists() && !used(q, &taken)).unwrap();
        }
        taken.insert(key(&p));
        plan[i] = Some(p);
    }
    let s = Shared { a, ctx, plan: Some(plan), pick: j.pick, mark: safety::web_mark(&a.path), replace: j.existing == Existing::Overwrite, files: 0.into(), bytes: 0.into(), bad: Default::default() };
    let r = run(&s, j.password);
    rep.files = s.files.into_inner();
    rep.bytes = s.bytes.into_inner();
    rep.bad = s.bad.into_inner().unwrap();
    if r.is_err() && made && rep.files == 0 {
        // leave nothing behind when nothing came out (only empty folders are removed)
        remove_empty(j.folder);
    }
    r?;
    rep.show = a.single_root().and_then(|n| safety::place(j.folder, n)).filter(|p| p.exists());
    Ok(rep)
}

fn remove_empty(d: &Path) {
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() { if e.file_type().is_ok_and(|t| t.is_dir()) { remove_empty(&e.path()); } }
    }
    let _ = std::fs::remove_dir(d);
}

/// Unpacks everything into nothing: is every file whole?
pub fn test(a: &Archive, password: &str, ctx: &Ctx) -> Res<Report> {
    ctx.total.store(a.unpacked().unwrap_or(0), Ordering::Relaxed);
    let s = Shared { a, ctx, plan: None, pick: None, mark: None, replace: false, files: 0.into(), bytes: 0.into(), bad: Default::default() };
    run(&s, password)?;
    Ok(Report { files: s.files.into_inner(), bytes: s.bytes.into_inner(), bad: s.bad.into_inner().unwrap(), ..Default::default() })
}

/// The first of these passwords that opens the archive ("" is tried first).
pub fn find_password(path: &Path, list: &[String], lang: &str, ctx: &Ctx) -> Res<(Archive, String)> {
    let mut last = Fail::Password;
    for p in std::iter::once("").chain(list.iter().map(|s| s.as_str()).filter(|s| !s.is_empty())) {
        ctx.check()?;
        let a = match open(path, p, lang, ctx) { Ok(a) => a, Err(Fail::Password) => continue, Err(e) => return Err(e) };
        if !a.encrypted() { return Ok((a, p.to_string())); }
        if p.is_empty() { continue; }
        match fits(&a, p) { Ok(true) => return Ok((a, p.to_string())), Ok(false) => {} Err(e) => last = e }
    }
    Err(last)
}

pub use super::read::open;

/// Unpacks the smallest locked file to see whether the password is right.
pub fn fits(a: &Archive, password: &str) -> Res<bool> {
    let Some((i, _)) = a.entries.iter().enumerate().filter(|(_, e)| e.encrypted && !e.dir && e.size != Some(0)).min_by_key(|(_, e)| e.size) else { return Ok(true) };
    let pick = HashSet::from([i]);
    let quiet = Ctx::default();
    let s = Shared { a, ctx: &quiet, plan: None, pick: Some(&pick), mark: None, replace: false, files: 0.into(), bytes: 0.into(), bad: Default::default() };
    match walk(a, password, None, &mut Out { s: &s, buf: vec![0; 64 * 1024] }) {
        // the old ZIP lock lets one wrong password in 256 through; then the content is rubbish
        Ok(()) => Ok(s.bad.lock().unwrap().is_empty()),
        Err(Fail::Password | Fail::Damaged(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

//! Makes archives: ZIP (each file on its own processor core), 7z, TAR and TAR.GZ/XZ/ZST.

use super::*;
use std::io::{BufReader, BufWriter, Write};
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format { Zip, SevenZ, Tar, TarGz, TarXz, TarZst }

impl Format {
    pub const ALL: [Format; 6] = [Format::Zip, Format::SevenZ, Format::TarZst, Format::TarXz, Format::TarGz, Format::Tar];
    pub fn ext(self) -> &'static str {
        match self { Format::Zip => "zip", Format::SevenZ => "7z", Format::Tar => "tar", Format::TarGz => "tar.gz", Format::TarXz => "tar.xz", Format::TarZst => "tar.zst" }
    }
    pub fn locks(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level { Store, Fast, Normal, Best }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    No,
    /// name.zip.001, .002 …: all parts are needed to open it
    Parts(u64),
    /// name-1.zip, name-2.zip …: every one opens by itself (ZIP only)
    Separate(u64),
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub inputs: Vec<PathBuf>,
    /// folder and name without the ending
    pub to: PathBuf,
    pub format: Format,
    pub level: Level,
    pub password: String,
    /// 7z: lock the file names too
    pub hide_names: bool,
    pub split: Split,
}

#[derive(Debug, Default)]
pub struct Made {
    pub files: Vec<PathBuf>,
    pub count: usize,
    pub from: u64,
    pub bytes: u64,
    /// links and files that could not be read
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone)]
struct Item {
    path: PathBuf,
    name: String,
    size: u64,
    dir: bool,
    time: Option<std::time::SystemTime>,
}

fn collect(inputs: &[PathBuf], avoid: &Path, ctx: &Ctx) -> Res<(Vec<Item>, Vec<String>)> {
    let (mut out, mut skipped) = (Vec::new(), Vec::new());
    let mut roots = std::collections::HashSet::new();
    for inp in inputs {
        let base = inp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "files".into());
        // two inputs with one name (a/x.txt and b/x.txt)
        let mut root = base.clone();
        let mut n = 2;
        while !roots.insert(root.to_lowercase()) {
            root = match base.rsplit_once('.').filter(|_| inp.is_file()) { Some((a, e)) => format!("{a} ({n}).{e}"), None => format!("{base} ({n})") };
            n += 1;
        }
        let mut todo = vec![(inp.clone(), root)];
        while let Some((p, name)) = todo.pop() {
            ctx.check()?;
            let Ok(m) = std::fs::symlink_metadata(&p) else { skipped.push(name); continue };
            if m.file_type().is_symlink() { skipped.push(name); continue; }
            if m.is_dir() {
                match std::fs::read_dir(&p) {
                    Ok(rd) => for e in rd.flatten() { todo.push((e.path(), format!("{name}/{}", e.file_name().to_string_lossy()))); },
                    Err(_) => { skipped.push(name); continue }
                }
                out.push(Item { path: p, name, size: 0, dir: true, time: m.modified().ok() });
            } else if m.is_file() && p != avoid {
                out.push(Item { path: p, name, size: m.len(), dir: false, time: m.modified().ok() });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((out, skipped))
}

/// Already packed inside: packing again costs time and saves nothing.
fn packed_already(name: &str) -> bool {
    const E: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "mp3", "m4a", "aac", "ogg", "opus", "wma", "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "zip", "7z", "rar", "gz", "bz2", "xz", "zst", "cab", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "apk", "jar", "woff2", "msix"];
    name.rsplit_once('.').is_some_and(|(_, e)| E.contains(&e.to_ascii_lowercase().as_str()))
}
fn is_program(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| ["exe", "dll", "sys", "ocx", "scr", "pyd", "node"].contains(&e.to_ascii_lowercase().as_str()))
}

// ------------------------------------------------------------------ output in parts

/// Writes one stream into files of at most `each` bytes. Can go back, as ZIP and 7z need.
struct Parts {
    base: PathBuf,
    each: u64,
    files: Vec<(File, PathBuf)>,
    pos: u64,
    len: u64,
}

impl Parts {
    fn new(base: &Path, each: u64) -> io::Result<Parts> {
        let mut p = Parts { base: base.to_path_buf(), each, files: vec![], pos: 0, len: 0 };
        p.grow()?;
        Ok(p)
    }
    fn grow(&mut self) -> io::Result<()> {
        let mut n = self.base.as_os_str().to_owned();
        if self.each != u64::MAX { n.push(format!(".{:03}", self.files.len() + 1)); }
        n.push(".adt-new");
        let f = File::options().read(true).write(true).create(true).truncate(true).open(&n)?;
        self.files.push((f, PathBuf::from(n)));
        Ok(())
    }
}
impl Write for Parts {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let i = (self.pos / self.each) as usize;
        while i >= self.files.len() { self.grow()?; }
        let at = self.pos % self.each;
        let n = (b.len() as u64).min(self.each - at) as usize;
        let f = &mut self.files[i].0;
        f.seek(SeekFrom::Start(at))?;
        let k = f.write(&b[..n])?;
        self.pos += k as u64;
        self.len = self.len.max(self.pos);
        Ok(k)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.files.iter_mut().try_for_each(|(f, _)| f.flush())
    }
}
impl Seek for Parts {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to { SeekFrom::Start(n) => n as i128, SeekFrom::End(n) => self.len as i128 + n as i128, SeekFrom::Current(n) => self.pos as i128 + n as i128 };
        self.pos = u64::try_from(p).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

/// Unfinished files; what is left when this goes away is deleted.
#[derive(Default, Clone)]
struct Leftovers(Arc<Mutex<Vec<PathBuf>>>);
impl Leftovers {
    fn add(&self, p: &Path) { self.0.lock().unwrap().push(p.to_path_buf()); }
    fn clear(&self) { for p in self.0.lock().unwrap().drain(..) { let _ = std::fs::remove_file(p); } }
}

/// Gives finished files their real names.
fn settle(files: Vec<PathBuf>, base: &Path) -> Res<Vec<PathBuf>> {
    let one = files.len() == 1;
    let mut out = Vec::new();
    for f in files {
        let s = f.to_string_lossy().to_string();
        let t = if one { base.to_path_buf() } else { PathBuf::from(s.trim_end_matches(".adt-new")) };
        std::fs::rename(&f, &t)?;
        out.push(t);
    }
    Ok(out)
}

struct Count<'a, R> {
    r: R,
    ctx: &'a Ctx,
}
impl<R: Read> Read for Count<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.ctx.cancel.load(Ordering::Relaxed) { return Err(io::Error::other("cancelled")); }
        let n = self.r.read(b)?;
        self.ctx.add(n as u64);
        Ok(n)
    }
}

pub fn create(p: &Plan, ctx: &Ctx) -> Res<Made> {
    let base = PathBuf::from(format!("{}.{}", p.to.display(), p.format.ext()));
    let base = free_archive_name(&base, p.format);
    let (items, skipped) = collect(&p.inputs, &base, ctx)?;
    if !items.iter().any(|i| !i.dir) && items.is_empty() { return Err(Fail::Nothing); }
    if let Some(d) = base.parent() { std::fs::create_dir_all(d)?; }
    let from: u64 = items.iter().map(|i| i.size).sum();
    ctx.total.store(from, Ordering::Relaxed);
    let left = Leftovers::default();
    let r = match (p.format, p.split) {
        (Format::Zip, Split::Separate(n)) => zips(p, &items, &base, n, ctx, &left),
        (_, s) => {
            let each = match s { Split::No => u64::MAX, Split::Parts(n) | Split::Separate(n) => n.max(64 * 1024) };
            single(p, &items, &base, each, ctx, &left)
        }
    };
    let cancelled = ctx.cancel.load(Ordering::Relaxed);
    match r {
        Ok(files) if !cancelled => {
            let bytes = files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
            Ok(Made { files, count: items.iter().filter(|i| !i.dir).count(), from, bytes, skipped })
        }
        r => {
            left.clear();
            Err(if cancelled { Fail::Cancelled } else { r.err().unwrap() })
        }
    }
}

/// name.zip, or name (2).zip; also free of name.zip.001 and name-1.zip.
fn free_archive_name(p: &Path, f: Format) -> PathBuf {
    let dir = p.parent().unwrap_or(Path::new(""));
    let full = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let stem = full.strip_suffix(&format!(".{}", f.ext())).unwrap_or(&full).to_string();
    let taken = |s: &str| dir.join(format!("{s}.{}", f.ext())).exists() || dir.join(format!("{s}.{}.001", f.ext())).exists() || dir.join(format!("{s}-1.{}", f.ext())).exists();
    let s = if taken(&stem) { (2..).map(|i| format!("{stem} ({i})")).find(|s| !taken(s)).unwrap() } else { stem };
    dir.join(format!("{s}.{}", f.ext()))
}

fn single(p: &Plan, items: &[Item], base: &Path, each: u64, ctx: &Ctx, left: &Leftovers) -> Res<Vec<PathBuf>> {
    let out = Parts::new(base, each)?;
    // remember every part, also those made later, by looking at the names
    left.add(&out.files[0].1);
    let done = |o: Parts| -> Vec<PathBuf> { o.files.into_iter().map(|(_, p)| p).collect() };
    let r = (|| -> Res<Parts> {
        match p.format {
            Format::Zip => {
                let mut z = zip::ZipWriter::new(BufWriter::with_capacity(1 << 20, out));
                zip_items(p, items, ctx, &mut |w| w.put(&mut z))?;
                z.finish().map_err(zerr)?.into_inner().map_err(|e| e.into_error().into())
            }
            Format::SevenZ => seven(p, items, ctx, out),
            _ => tarball(p, items, ctx, out),
        }
    })();
    match r {
        Ok(o) => settle(done(o), base),
        Err(e) => {
            for i in 2..10_000 {
                let q = PathBuf::from(format!("{}.{i:03}.adt-new", base.display()));
                if std::fs::remove_file(q).is_err() { break; }
            }
            Err(e)
        }
    }
}

// ------------------------------------------------------------------ ZIP

fn zerr(e: zip::result::ZipError) -> Fail {
    match e { zip::result::ZipError::Io(e) => Fail::Io(e.to_string()), e => Fail::Io(format!("ZIP: {e}")) }
}

fn zip_opts<'a>(p: &'a Plan, i: &Item) -> zip::write::FileOptions<'a, 'a, ()> {
    use zip::CompressionMethod as M;
    let store = p.level == Level::Store || i.dir || (p.level != Level::Best && packed_already(&i.name));
    let mut o = zip::write::SimpleFileOptions::default().compression_method(if store { M::Stored } else { M::Deflated }).large_file(i.size > 0xF000_0000);
    if !store { o = o.compression_level(Some(match p.level { Level::Fast => 3, Level::Best => 9, _ => 6 })); }
    if let Some(t) = i.time {
        use chrono::{Datelike, Timelike};
        let t: chrono::DateTime<chrono::Local> = t.into();
        if let Ok(t) = zip::DateTime::from_date_and_time(t.year().clamp(1980, 2107) as u16, t.month() as u8, t.day() as u8, t.hour() as u8, t.minute() as u8, t.second() as u8) { o = o.last_modified_time(t); }
    }
    if !p.password.is_empty() && !i.dir { o = o.with_aes_encryption(zip::AesMode::Aes256, &p.password); }
    o
}

/// One entry, ready to be written.
enum Ready<'a> {
    Dir(&'a Item, zip::write::FileOptions<'a, 'a, ()>),
    Small(zip::write::PreparedZipFile),
    /// a locked file: a ZIP in memory with just this entry, copied over as it is
    Locked(&'a Item, Vec<u8>),
    /// too big to hold in memory: packed while it is written
    Big(&'a Item, zip::write::FileOptions<'a, 'a, ()>, &'a Ctx),
}
impl Ready<'_> {
    fn put<W: Write + Seek>(self, z: &mut zip::ZipWriter<W>) -> Res<()> {
        match self {
            Ready::Dir(i, o) => z.add_directory(i.name.as_str(), o).map_err(zerr),
            Ready::Small(f) => z.add_prepared_file(f).map_err(zerr),
            Ready::Locked(_, v) => {
                let mut a = zip::ZipArchive::new(io::Cursor::new(v)).map_err(zerr)?;
                let f = a.by_index_raw(0).map_err(zerr)?;
                z.raw_copy_file(f).map_err(zerr)
            }
            Ready::Big(i, o, ctx) => {
                z.start_file(i.name.as_str(), o).map_err(zerr)?;
                io::copy(&mut Count { r: BufReader::with_capacity(1 << 20, File::open(&i.path)?), ctx }, z)?;
                Ok(())
            }
        }
    }
}

const SMALL: u64 = 32 << 20;

/// Packs small files side by side on all cores and hands them over in order.
fn zip_items<'a>(p: &'a Plan, items: &'a [Item], ctx: &'a Ctx, put: &mut dyn FnMut(Ready<'a>) -> Res<()>) -> Res<()> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
    let mut at = 0;
    while at < items.len() {
        // a batch: up to 128 MB of small files
        let (mut end, mut sum) = (at, 0);
        while end < items.len() && items[end].size <= SMALL && (sum == 0 || sum + items[end].size <= 4 * SMALL) && end - at < 4096 {
            sum += items[end].size;
            end += 1;
        }
        if end == at {
            ctx.name(&items[at].name);
            put(Ready::Big(&items[at], zip_opts(p, &items[at]), ctx))?;
            at += 1;
            continue;
        }
        let batch = &items[at..end];
        let next = AtomicUsize::new(0);
        let slots: Vec<Mutex<Option<Res<Ready<'a>>>>> = batch.iter().map(|_| Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..cores.min(batch.len()) {
                s.spawn(|| loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(i) = batch.get(k) else { break };
                    if ctx.cancel.load(Ordering::Relaxed) { break; }
                    let r = if i.dir { Ok(Ready::Dir(i, zip_opts(p, i))) } else {
                        ctx.name(&i.name);
                        (|| {
                            if !p.password.is_empty() {
                                let mut m = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
                                Ready::Big(i, zip_opts(p, i), ctx).put(&mut m)?;
                                return Ok(Ready::Locked(i, m.finish().map_err(zerr)?.into_inner()));
                            }
                            let mut f = zip::write::ZipFileBuilder::new(i.name.as_str(), zip_opts(p, i)).map_err(zerr)?;
                            io::copy(&mut Count { r: BufReader::with_capacity(1 << 17, File::open(&i.path).map_err(|e| Fail::Io(format!("{}: {e}", i.path.display())))?), ctx }, &mut f)?;
                            f.finish().map(Ready::Small).map_err(zerr)
                        })()
                    };
                    *slots[k].lock().unwrap() = Some(r);
                });
            }
        });
        for s in slots {
            ctx.check()?;
            put(s.into_inner().unwrap().ok_or(Fail::Cancelled)??)?;
        }
        at = end;
    }
    Ok(())
}

/// Several ZIP files that open by themselves, none bigger than `each`.
fn zips(p: &Plan, items: &[Item], base: &Path, each: u64, ctx: &Ctx, left: &Leftovers) -> Res<Vec<PathBuf>> {
    let stem = base.with_extension("");
    let name = |n: usize| PathBuf::from(format!("{}-{n}.zip.adt-new", stem.display()));
    // what a file adds beside its content: two headers, the name twice, time and lock fields
    let extra = |n: &str| 30 + 46 + 2 * n.len() as u64 + 96;
    struct Cur { z: zip::ZipWriter<BufWriter<File>>, used: u64, n: usize, files: usize }
    let mut cur: Option<Cur> = None;
    let (mut done, mut too_big, mut count) = (Vec::new(), Vec::new(), 0usize);
    let files: Vec<Item> = items.iter().filter(|i| !i.dir).cloned().collect();
    let empty_dirs: Vec<Item> = items.iter().filter(|d| d.dir && !items.iter().any(|x| x.name.len() > d.name.len() && x.name.starts_with(&d.name) && x.name.as_bytes()[d.name.len()] == b'/')).cloned().collect();
    let files: Vec<Item> = empty_dirs.into_iter().chain(files).collect();
    // a file that cannot get smaller than a part is known before any work
    for i in &files { if i.size > each && (p.level == Level::Store || packed_already(&i.name)) { too_big.push(i.name.clone()); } }
    if !too_big.is_empty() { return Err(Fail::TooBigForPart(too_big)); }
    zip_items(p, &files, ctx, &mut |r| {
        let (nm, r, len) = match r {
            Ready::Small(f) => (String::from_utf8_lossy(f.file_name_raw()).into_owned(), Ready::Small(f), None),
            Ready::Locked(i, v) => (i.name.clone(), Ready::Locked(i, v), None),
            Ready::Dir(i, o) => (i.name.clone(), Ready::Dir(i, o), Some(0)),
            // a big one: pack it into a file of its own to learn its size
            Ready::Big(i, o, c) => (i.name.clone(), Ready::Big(i, o, c), Some(u64::MAX)),
        };
        let open = |count: &mut usize| -> Res<Cur> {
            *count += 1;
            let q = name(*count);
            left.add(&q);
            Ok(Cur { z: zip::ZipWriter::new(BufWriter::with_capacity(1 << 20, File::create(&q)?)), used: 22, n: *count, files: 0 })
        };
        let close = |c: Cur, done: &mut Vec<PathBuf>| -> Res<()> {
            c.z.finish().map_err(zerr)?.flush()?;
            done.push(name(c.n));
            Ok(())
        };
        if len == Some(u64::MAX) {
            if let Some(c) = cur.take() { close(c, &mut done)?; }
            let mut c = open(&mut count)?;
            r.put(&mut c.z)?;
            let n = c.n;
            close(c, &mut done)?;
            if std::fs::metadata(name(n))?.len() > each { too_big.push(nm); }
            return Ok(());
        }
        let size = match &r { Ready::Small(f) => f.compressed_size(), Ready::Locked(_, v) => v.len() as u64, _ => 0 } + extra(&nm);
        if size + 22 > each { too_big.push(nm); return Ok(()); }
        if cur.as_ref().is_some_and(|c| c.used + size > each) { close(cur.take().unwrap(), &mut done)?; }
        if cur.is_none() { cur = Some(open(&mut count)?); }
        let c = cur.as_mut().unwrap();
        r.put(&mut c.z)?;
        c.used += size;
        c.files += 1;
        Ok(())
    })?;
    if let Some(c) = cur.take() {
        c.z.finish().map_err(zerr)?.flush()?;
        done.push(name(c.n));
    }
    if !too_big.is_empty() { return Err(Fail::TooBigForPart(too_big)); }
    settle(done, base)
}

// ------------------------------------------------------------------ 7z

/// Hands over (size, content) and remembers which file could not be opened.
struct Lazy<'a> {
    i: Option<&'a Item>,
    f: Option<Count<'a, File>>,
    ctx: &'a Ctx,
}
impl Read for Lazy<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if let Some(i) = self.i.take() {
            self.ctx.name(&i.name);
            self.f = Some(Count { r: File::open(&i.path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", i.path.display())))?, ctx: self.ctx });
        }
        let n = match &mut self.f { Some(f) => f.read(b)?, None => 0 };
        // thousands of files: close each as soon as it is read
        if n == 0 && !b.is_empty() { self.f = None; }
        Ok(n)
    }
}

fn seven(p: &Plan, items: &[Item], ctx: &Ctx, out: Parts) -> Res<Parts> {
    use sevenz_rust2::encoder_options as o;
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, SourceReader};
    let e7 = |e: sevenz_rust2::Error| Fail::Io(format!("7z: {e}"));
    let mut w = ArchiveWriter::new(out).map_err(e7)?;
    if !p.password.is_empty() { w.set_encrypt_header(p.hide_names); }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
    let (lv, dict) = match p.level { Level::Best => (9, 64 << 20), Level::Fast => (1, 1 << 20), _ => (5, 16 << 20) };
    let methods = |kind: u8| -> Vec<EncoderConfiguration> {
        let mut m: Vec<EncoderConfiguration> = Vec::new();
        if !p.password.is_empty() { m.push(o::AesEncoderOptions::new(p.password.as_str().into()).into()); }
        if kind == 0 { m.push(EncoderMethod::COPY.into()); return m; }
        // each core needs about 11 times the dictionary
        let threads = cores.min(if p.level == Level::Best { 4 } else { 8 });
        let mut l = if threads > 1 { o::Lzma2Options::from_level_mt(lv, threads, (dict as u64 * 4).max(4 << 20)) } else { o::Lzma2Options::from_level(lv) };
        l.set_dictionary_size(dict);
        m.push(l.into());
        if kind == 2 { m.push(EncoderMethod::BCJ_X86_FILTER.into()); }
        m
    };
    let kind = |i: &Item| if p.level == Level::Store || (p.level != Level::Best && packed_already(&i.name)) { 0 } else if is_program(&i.name) { 2 } else { 1 };
    let entry = |i: &Item| {
        let mut e = if i.dir { ArchiveEntry::new_directory(&i.name) } else { ArchiveEntry::new_file(&i.name) };
        if let Some(t) = i.time.and_then(|t| sevenz_rust2::NtTime::try_from(t).ok()) { e.last_modified_date = t; e.has_last_modified_date = true; }
        e.has_windows_attributes = true;
        e.windows_attributes = if i.dir { 0x10 } else { 0x20 };
        e
    };
    // like with like: files of one kind next to each other pack better
    let ext = |i: &Item| i.name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let mut files: Vec<&Item> = items.iter().filter(|i| !i.dir && i.size > 0).collect();
    files.sort_by_cached_key(|i| (kind(i), ext(i), i.name.clone()));
    let mut at = 0;
    while at < files.len() {
        ctx.check()?;
        let k = kind(files[at]);
        let (mut end, mut sum) = (at, 0u64);
        // blocks of up to 1 GB, so one file can be taken out without unpacking everything
        while end < files.len() && kind(files[end]) == k && (sum == 0 || sum + files[end].size <= 1 << 30) { sum += files[end].size; end += 1; }
        w.set_content_methods(methods(k));
        let es = files[at..end].iter().map(|i| entry(i)).collect();
        let rs = files[at..end].iter().map(|i| SourceReader::new(Lazy { i: Some(i), f: None, ctx })).collect();
        w.push_archive_entries(es, rs).map_err(|e| if ctx.cancel.load(Ordering::Relaxed) { Fail::Cancelled } else { e7(e) })?;
        at = end;
    }
    for i in items.iter().filter(|i| i.dir || i.size == 0) { w.push_archive_entry::<&[u8]>(entry(i), None).map_err(e7)?; }
    Ok(w.finish()?)
}

// ------------------------------------------------------------------ TAR

fn tarball(p: &Plan, items: &[Item], ctx: &Ctx, out: Parts) -> Res<Parts> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
    let out = BufWriter::with_capacity(1 << 20, out);
    let un = |b: BufWriter<Parts>| -> Res<Parts> { b.into_inner().map_err(|e| e.into_error().into()) };
    match p.format {
        Format::TarGz => {
            let l = match p.level { Level::Store => 0, Level::Fast => 1, Level::Normal => 6, Level::Best => 9 };
            un(tar_into(items, ctx, flate2::write::GzEncoder::new(out, flate2::Compression::new(l)))?.finish()?)
        }
        Format::TarXz => {
            let l = match p.level { Level::Store => 0, Level::Fast => 1, Level::Normal => 6, Level::Best => 9 };
            let s = liblzma::stream::MtStreamBuilder::new().preset(l).threads(cores.min(if l == 9 { 4 } else { 16 })).encoder().map_err(|e| Fail::Io(e.to_string()))?;
            un(tar_into(items, ctx, liblzma::write::XzEncoder::new_stream(out, s))?.finish()?)
        }
        Format::TarZst => {
            let l = match p.level { Level::Store | Level::Fast => 1, Level::Normal => 6, Level::Best => 19 };
            let mut e = zstd::stream::write::Encoder::new(out, l)?;
            let _ = e.multithread(cores);
            e.include_checksum(true)?;
            un(tar_into(items, ctx, e)?.finish()?)
        }
        _ => un(tar_into(items, ctx, out)?),
    }
}

fn tar_into<W: Write>(items: &[Item], ctx: &Ctx, w: W) -> Res<W> {
    let mut t = tar::Builder::new(w);
    for i in items {
        ctx.check()?;
        ctx.name(&i.name);
        let mut h = tar::Header::new_gnu();
        h.set_mtime(i.time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()));
        h.set_mode(if i.dir { 0o755 } else { 0o644 });
        if i.dir {
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
            t.append_data(&mut h, format!("{}/", i.name), io::empty())?;
        } else {
            // the size is in front of the content: a file that grows meanwhile is cut, one that shrinks is an error
            let f = File::open(&i.path)?;
            let size = f.metadata()?.len();
            h.set_size(size);
            let mut r = Count { r: BufReader::with_capacity(1 << 17, f), ctx }.take(size);
            t.append_data(&mut h, &i.name, &mut r)?;
            if r.limit() > 0 { return Err(Fail::Io(i.path.display().to_string())); }
        }
    }
    Ok(t.into_inner()?)
}

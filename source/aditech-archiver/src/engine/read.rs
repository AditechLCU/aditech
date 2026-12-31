//! Opens every kind of archive, and goes through its files one by one.

use super::*;
use chrono::TimeZone;

/// The files of a compressed stream: (reader, what the stream is).
fn unwrap_stream<'a>(parts: &[PathBuf], k: Kind) -> Res<Box<dyn Read + 'a>> {
    let s = source(parts)?;
    Ok(match k {
        Kind::Gz => Box::new(flate2::read::MultiGzDecoder::new(s)),
        Kind::Bz2 => Box::new(bzip2::read::MultiBzDecoder::new(s)),
        Kind::Xz => Box::new(XzAll { d: Some(xz(s)?) }),
        Kind::Zst => {
            let mut d = zstd::stream::read::Decoder::with_buffer(s)?;
            d.window_log_max(31)?;
            Box::new(d)
        }
        _ => Box::new(s),
    })
}

fn xz(s: Src) -> io::Result<liblzma::bufread::XzDecoder<Src>> {
    let th = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
    let st = liblzma::stream::MtStreamBuilder::new().threads(th).memlimit_threading(1 << 30).memlimit_stop(u64::MAX).decoder()?;
    Ok(liblzma::bufread::XzDecoder::new_stream(s, st))
}
/// An .xz file may hold several streams one after the other, each unpacked on all cores.
struct XzAll {
    d: Option<liblzma::bufread::XzDecoder<Src>>,
}
impl Read for XzAll {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        use io::BufRead;
        loop {
            let Some(d) = &mut self.d else { return Ok(0) };
            let n = d.read(b)?;
            if n > 0 || b.is_empty() { return Ok(n); }
            let mut s = self.d.take().unwrap().into_inner();
            // zeros may stand between streams
            loop {
                let f = s.fill_buf()?;
                if f.is_empty() { return Ok(0); }
                let k = f.iter().take_while(|c| **c == 0).count();
                if k == 0 { break; }
                s.consume(k);
            }
            self.d = Some(xz(s)?);
        }
    }
}

fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> Option<i64> {
    let t = chrono::NaiveDate::from_ymd_opt(y, mo, d)?.and_hms_opt(h, mi, s.min(59))?;
    chrono::Local.from_local_datetime(&t).earliest().map(|t| t.timestamp())
}
pub fn dos_time(v: u32) -> Option<i64> {
    local(1980 + (v >> 25) as i32, v >> 21 & 15, v >> 16 & 31, v >> 11 & 31, v >> 5 & 63, (v & 31) * 2)
}

fn seven(e: sevenz_rust2::Error) -> Fail {
    use sevenz_rust2::Error as E;
    match e {
        E::PasswordRequired | E::MaybeBadPassword(_) => Fail::Password,
        E::Unsupported(s) => Fail::Unsupported(format!("7z: {s}")),
        E::UnsupportedCompressionMethod(s) => Fail::Unsupported(format!("7z: {s}")),
        E::Io(e, _) => stream_err(e),
        e => Fail::Damaged(format!("7z: {e}")),
    }
}
fn zip_err(e: zip::result::ZipError) -> Fail {
    use zip::result::ZipError as E;
    match e {
        E::InvalidPassword => Fail::Password,
        E::UnsupportedArchive(s) if s.to_ascii_lowercase().contains("password") => Fail::Password,
        E::UnsupportedArchive(s) => Fail::Unsupported(format!("ZIP: {s}")),
        E::CompressionMethodNotSupported(n) => Fail::Unsupported(format!("ZIP #{n}")),
        E::Io(e) => stream_err(e),
        e => Fail::Damaged(format!("ZIP: {e}")),
    }
}
fn rar_err(e: unrar::error::UnrarError) -> Fail {
    use unrar::error::{Code, When};
    match e.code {
        Code::MissingPassword | Code::BadPassword => Fail::Password,
        // the next volume is not there
        Code::EOpen if e.when != When::Open => Fail::MissingPart(String::new()),
        Code::EOpen | Code::EWrite | Code::ECreate | Code::ERead | Code::EClose => Fail::Io(format!("RAR: {e}")),
        Code::UnknownFormat => Fail::Unsupported("RAR".into()),
        _ => Fail::Damaged(format!("RAR: {e}")),
    }
}
/// A read error while unpacking is almost always damage.
pub fn stream_err(e: io::Error) -> Fail {
    if e.to_string().to_ascii_lowercase().contains("password") { return Fail::Password; }
    match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied | io::ErrorKind::StorageFull => Fail::Io(e.to_string()),
        _ => Fail::Damaged(e.to_string()),
    }
}

/// Lists an archive. `lang` helps with names that do not say their character set.
pub fn open(path: &Path, password: &str, lang: &str, ctx: &Ctx) -> Res<Archive> {
    let mut parts = parts_of(path)?;
    let kind = detect(&parts)?;
    let bytes = parts.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
    let mut a = Archive { path: path.to_path_buf(), parts: parts.clone(), kind, packed_tar: false, entries: vec![], charset: None, comment: String::new(), bytes };
    match kind {
        Kind::Zip => {
            let mut z = match zip::ZipArchive::new(source(&parts)?) {
                Ok(z) => z,
                // a spanned set (.z01, .z02 … .zip) counts offsets per disc: read it from its parts
                Err(_) if parts.len() > 1 && parts[0].extension().is_some_and(|e| e.to_string_lossy().to_ascii_lowercase().starts_with('z')) => {
                    return Err(Fail::Unsupported("spanned".into()));
                }
                Err(e) => return Err(zip_err(e)),
            };
            a.comment = names::guess([z.comment()].into_iter(), lang).unwrap_or(names::Charset::Utf8).decode(z.comment());
            for i in 0..z.len() {
                if i % 1000 == 0 { ctx.check()?; }
                let f = z.by_index_raw(i).map_err(zip_err)?;
                let raw = f.name_raw().to_vec();
                // bit 11 = the name is UTF-8; a separate field can hold it too
                let better = f.extra_data_fields().find_map(|x| match x { zip::extra_fields::ExtraField::ExtendedTimestamp(t) => t.mod_time().map(|t| t as i64), _ => None });
                let unicode = unicode_path(&f.extra_data().unwrap_or_default(), &raw);
                let said = f.flags().as_u16() & 0x800 != 0 || raw.is_ascii();
                let modified = better.or_else(|| f.last_modified().and_then(|t| local(t.year() as i32, t.month() as u32, t.day() as u32, t.hour() as u32, t.minute() as u32, t.second() as u32)));
                let name = names::tidy(&unicode.clone().unwrap_or_else(|| String::from_utf8_lossy(&raw).into_owned()));
                a.entries.push(Entry { dir: f.is_dir() || raw.ends_with(b"\\"), name, raw: (!said && unicode.is_none()).then_some(raw), size: Some(f.size()), packed: Some(f.compressed_size()), link: f.is_symlink(), encrypted: f.encrypted(), modified });
            }
        }
        Kind::SevenZ => {
            let r = sevenz_rust2::ArchiveReader::new(source(&parts)?, password.into()).map_err(seven)?;
            for (i, f) in r.archive().files.iter().enumerate() {
                if f.is_anti_item { continue; }
                let t = u64::from(f.last_modified_date);
                a.entries.push(Entry { name: names::tidy(&f.name), raw: None, size: Some(f.size), packed: (f.compressed_size > 0).then_some(f.compressed_size), dir: f.is_directory, link: f.has_windows_attributes && (f.windows_attributes & 0x400 != 0 || f.windows_attributes >> 16 & 0xF000 == 0xA000), encrypted: r.archive().is_file_encrypted(i), modified: (f.has_last_modified_date && t > 0).then(|| (t / 10_000_000) as i64 - 11_644_473_600) });
            }
        }
        Kind::Rar => {
            let first = unrar::Archive::new(&parts[0]).as_first_part().filename().to_path_buf();
            if !first.is_file() { return Err(Fail::MissingPart(first.file_name().unwrap_or_default().to_string_lossy().into())); }
            parts = rar_parts(&first);
            a.bytes = parts.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
            a.parts = parts.clone();
            let pw = password.as_bytes().to_vec();
            let r = if password.is_empty() { unrar::Archive::new(&first) } else { unrar::Archive::with_password(&first, &pw) };
            let mut r = r.open_for_listing().map_err(rar_err)?;
            while let Some(h) = r.read_header().map_err(rar_err)? {
                ctx.check()?;
                let e = h.entry();
                a.entries.push(Entry { name: names::tidy(&rar_name(&e.filename.to_string_lossy())), raw: None, size: Some(e.unpacked_size), packed: None, dir: e.is_directory(), link: false, encrypted: e.is_encrypted(), modified: dos_time(e.file_time) });
                r = h.skip().map_err(rar_err)?;
            }
        }
        Kind::Tar | Kind::Gz | Kind::Bz2 | Kind::Xz | Kind::Zst => {
            let mut head = Vec::new();
            unwrap_stream(&parts, kind)?.take(512).read_to_end(&mut head).map_err(stream_err)?;
            a.packed_tar = kind != Kind::Tar && is_tar(&head);
            if kind == Kind::Tar || a.packed_tar {
                let mut t = tar::Archive::new(unwrap_stream(&parts, kind)?);
                for e in t.entries()? {
                    ctx.check()?;
                    // a cut-off TAR still shows what is before the cut
                    let e = match e { Ok(e) => e, Err(e) if a.entries.is_empty() => return Err(stream_err(e)), Err(_) => break };
                    a.entries.push(tar_entry(&e));
                }
            } else {
                a.entries.push(Entry { name: inner_name(&parts[0], kind), size: None, packed: Some(a.bytes), ..Default::default() });
            }
        }
        Kind::Cab => {
            let c = cab::Cabinet::new(source(&parts)?).map_err(|e| Fail::Damaged(format!("CAB: {e}")))?;
            for d in c.folder_entries() {
                for f in d.file_entries() {
                    let t = f.datetime().and_then(|t| local(t.year(), t.month() as u32, t.day() as u32, t.hour() as u32, t.minute() as u32, t.second() as u32));
                    a.entries.push(Entry { name: names::tidy(f.name()), size: Some(f.uncompressed_size() as u64), modified: t, ..Default::default() });
                }
            }
        }
        Kind::Iso => {
            for f in disc::files(&mut source(&parts)?)? {
                a.entries.push(Entry { name: names::tidy(&f.name), size: Some(f.size), packed: Some(f.size), dir: f.dir, modified: f.modified, ..Default::default() });
            }
        }
    }
    if let Some(c) = names::guess(a.entries.iter().filter_map(|e| e.raw.as_deref()), lang) { a.set_charset(c); }
    Ok(a)
}

fn tar_entry<R: Read>(e: &tar::Entry<'_, R>) -> Entry {
    let h = e.header();
    let raw = e.path_bytes().to_vec();
    let ty = h.entry_type();
    let utf8 = std::str::from_utf8(&raw).is_ok();
    Entry { name: names::tidy(&String::from_utf8_lossy(&raw)), raw: (!utf8).then_some(raw), size: Some(e.size()), packed: None, dir: ty.is_dir(), link: ty.is_symlink() || ty.is_hard_link(), encrypted: false, modified: h.mtime().ok().map(|t| t as i64) }
}

/// Info-ZIP's extra field 0x7075: the name in UTF-8, valid if it belongs to the plain name.
fn unicode_path(x: &[u8], raw: &[u8]) -> Option<String> {
    let mut i = 0;
    while i + 4 <= x.len() {
        let (id, n) = (u16::from_le_bytes([x[i], x[i + 1]]), u16::from_le_bytes([x[i + 2], x[i + 3]]) as usize);
        let d = x.get(i + 4..i + 4 + n)?;
        if id == 0x7075 && n > 5 && u32::from_le_bytes([d[1], d[2], d[3], d[4]]) == crc32fast::hash(raw) { return String::from_utf8(d[5..].to_vec()).ok(); }
        i += 4 + n;
    }
    None
}

fn inner_name(p: &Path, k: Kind) -> String {
    // the name stored in a .gz
    if k == Kind::Gz {
        if let Ok(f) = File::open(p) {
            let g = flate2::read::GzDecoder::new(f);
            if let Some(n) = g.header().and_then(|h| h.filename()).filter(|n| !n.is_empty()) {
                let n = names::guess([n].into_iter(), "").unwrap_or(names::Charset::Utf8).decode(n);
                return n.rsplit(['/', '\\']).next().unwrap_or("file").to_string();
            }
        }
    }
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into())
}

/// RAR on a Linux server without a language set stores each byte of the name as U+E000 + byte
/// after a U+FFFE: put the bytes together again.
fn rar_name(s: &str) -> String {
    if !s.contains('\u{FFFE}') { return s.to_string(); }
    let mut b = Vec::new();
    for c in s.chars().filter(|c| *c != '\u{FFFE}') {
        match c as u32 { n @ 0xE080..=0xE0FF => b.push(n as u8), _ => { let mut x = [0; 4]; b.extend(c.encode_utf8(&mut x).bytes()); } }
    }
    names::guess([&b[..]].into_iter(), "").unwrap_or(names::Charset::Utf8).decode(&b)
}

fn rar_parts(first: &Path) -> Vec<PathBuf> {
    let a = unrar::Archive::new(first);
    if !a.is_multipart() { return vec![first.to_path_buf()]; }
    let v: Vec<PathBuf> = (1..10_000).map_while(|i| a.nth_part(i).filter(|p| p.is_file())).collect();
    if v.is_empty() { vec![first.to_path_buf()] } else { v }
}

/// Receives the files one at a time.
pub trait Sink {
    /// false = this file is not wanted
    fn wants(&mut self, i: usize) -> bool;
    fn file(&mut self, i: usize, r: &mut dyn Read) -> Res<()>;
    /// RAR can only write to a path: where to (None = only check it), then `rar_done`.
    fn rar_path(&mut self, i: usize) -> Res<Option<PathBuf>>;
    fn rar_done(&mut self, i: usize, ok: bool) -> Res<()>;
    /// One file is broken: Ok = go on with the next.
    fn bad(&mut self, i: usize, e: Fail) -> Res<()>;
    fn stop(&self) -> bool;
}

/// Goes through the wanted files in the order that is fastest for this kind.
pub fn walk(a: &Archive, password: &str, only: Option<(usize, usize)>, s: &mut dyn Sink) -> Res<()> {
    match a.kind {
        Kind::Zip => {
            let mut z = zip::ZipArchive::new(source(&a.parts)?).map_err(zip_err)?;
            let (k, n) = only.unwrap_or((0, 1));
            for i in (k..a.entries.len().min(z.len())).step_by(n) {
                if s.stop() { return Ok(()); }
                if a.entries[i].dir || !s.wants(i) { continue; }
                let f = if password.is_empty() || !a.entries[i].encrypted { z.by_index(i) } else { z.by_index_decrypt(i, password.as_bytes()) };
                let r = match f {
                    Ok(mut f) => s.file(i, &mut f),
                    Err(e) => Err(zip_err(e)),
                };
                if let Err(e) = r { s.bad(i, e)?; }
            }
        }
        Kind::SevenZ => {
            let mut r = sevenz_rust2::ArchiveReader::new(source(&a.parts)?, password.into()).map_err(seven)?;
            r.set_thread_count(std::thread::available_parallelism().map_or(1, |n| n.get()) as u32);
            // entries come in block order, not in list order
            let mut at = std::collections::HashMap::new();
            for (i, f) in a.entries.iter().enumerate() { at.entry(f.name.clone()).or_insert_with(std::collections::VecDeque::new).push_back(i); }
            let mut fail = None;
            use sevenz_rust2::EntryDecision as D;
            let out = r.for_each_entries_with_decision(|e, rd| {
                if s.stop() { return Ok(D::Stop); }
                if e.is_anti_item { return Ok(D::Continue); }
                let Some(i) = at.get_mut(&names::tidy(&e.name)).and_then(|v| v.pop_front()) else { return Ok(D::Continue) };
                if e.is_directory || !s.wants(i) { return Ok(D::Continue); }
                if let Err(e) = s.file(i, rd) {
                    // the rest of a solid block depends on this one
                    let hard = matches!(e, Fail::Damaged(_));
                    if let Err(e) = s.bad(i, e) { fail = Some(e); return Ok(D::Stop); }
                    if hard { return Ok(D::SkipBlock); }
                }
                Ok(D::Continue)
            });
            if let Some(f) = fail { return Err(f); }
            out.map_err(seven)?;
        }
        Kind::Rar => {
            let pw = password.as_bytes().to_vec();
            let r = if password.is_empty() { unrar::Archive::new(&a.parts[0]) } else { unrar::Archive::with_password(&a.parts[0], &pw) };
            let mut r = r.open_for_processing().map_err(rar_err)?;
            let mut i = 0;
            while let Some(h) = r.read_header().map_err(rar_err)? {
                if s.stop() { return Ok(()); }
                let me = i;
                i += 1;
                if h.entry().is_directory() || me >= a.entries.len() || !s.wants(me) { r = h.skip().map_err(rar_err)?; continue; }
                let to = match s.rar_path(me) { Ok(t) => t, Err(e) => { s.bad(me, e)?; r = h.skip().map_err(rar_err)?; continue; } };
                let out = match &to { Some(p) => h.extract_to(p), None => h.test() };
                match out {
                    Ok(n) => { s.rar_done(me, true)?; r = n; }
                    Err(e) => {
                        s.rar_done(me, false)?;
                        // the library cannot go on after an error
                        s.bad(me, rar_err(e))?;
                        return Ok(());
                    }
                }
            }
        }
        Kind::Tar | Kind::Gz | Kind::Bz2 | Kind::Xz | Kind::Zst => {
            let mut rd = unwrap_stream(&a.parts, a.kind)?;
            if a.kind != Kind::Tar && !a.packed_tar {
                if s.wants(0) { if let Err(e) = s.file(0, &mut rd) { s.bad(0, e)?; } }
                return Ok(());
            }
            let mut t = tar::Archive::new(rd);
            for (i, e) in t.entries()?.enumerate() {
                if s.stop() { return Ok(()); }
                let mut e = e.map_err(stream_err)?;
                if i >= a.entries.len() || a.entries[i].dir || !s.wants(i) { continue; }
                if let Err(e) = s.file(i, &mut e) { s.bad(i, e)?; }
            }
        }
        Kind::Cab => {
            let mut c = cab::Cabinet::new(source(&a.parts)?).map_err(|e| Fail::Damaged(format!("CAB: {e}")))?;
            let raw: Vec<String> = c.folder_entries().flat_map(|d| d.file_entries().map(|f| f.name().to_string()).collect::<Vec<_>>()).collect();
            for (i, n) in raw.iter().enumerate() {
                if s.stop() { return Ok(()); }
                if !s.wants(i) { continue; }
                let r = match c.read_file(n) { Ok(mut f) => s.file(i, &mut f), Err(e) => Err(stream_err(e)) };
                if let Err(e) = r { s.bad(i, e)?; }
            }
        }
        Kind::Iso => {
            let mut src = source(&a.parts)?;
            for (i, f) in disc::files(&mut src)?.iter().enumerate() {
                if s.stop() { return Ok(()); }
                if f.dir || !s.wants(i) { continue; }
                if let Err(e) = s.file(i, &mut disc::DiscRead::new(&mut src, f)) { s.bad(i, e)?; }
            }
        }
    }
    Ok(())
}

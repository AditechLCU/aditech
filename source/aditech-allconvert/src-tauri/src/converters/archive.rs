//! Archive manager, pure Rust (no 7-Zip needed):
//! create ZIP (optionally AES-256), 7Z (optionally AES-256), TAR, TAR.GZ, TAR.BZ2, TAR.XZ, GZ/BZ2/XZ (single file);
//! extract all of those plus RAR, CAB and ISO; split into / join from multi-part volumes (.001, .002...).
//! Every extracted path goes through `security::safe_join` and the total size is capped (zip bombs).

use crate::engine::jobs::{JobCtx, TaskOutput};
use crate::security;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const CREATE: &[&str] = &["zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz", "gz", "bz2", "xz"];
pub const EXTRACT: &[&str] = &["zip", "7z", "tar", "tar.gz", "tgz", "tar.bz2", "tar.xz", "gz", "bz2", "xz", "rar", "cab", "iso"];

/// Unpacked output may be at most this many times the archive size (and at least 4 GB is allowed).
const BOMB_RATIO: u64 = 200;
const MIN_BUDGET: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 500_000;

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub packed: u64,
    pub dir: bool,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ArchiveOptions {
    /// "create" | "extract" | "list"
    pub op: String,
    /// create: one of CREATE
    pub format: String,
    /// 0 (store) .. 9 (max)
    pub level: u32,
    pub password: String,
    /// split the result into volumes of this many MB (0 = one file)
    pub split_mb: u64,
    /// create: archive file name (without extension); default from the first input
    pub name: String,
    /// extract: put each archive in its own folder (default true)
    pub own_folder: Option<bool>,
    pub output_dir: String,
}

// ------------------------------------------------------------------ type detection

/// Archive kind from content (and name for compound .tar.* types).
pub fn kind_of(p: &Path) -> Result<String, String> {
    let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let det = security::detect(p).map_err(|e| e.to_string())?;
    let k = match det.real_ext.as_str() {
        "gz" if name.ends_with(".tar.gz") || name.ends_with(".tgz") => "tar.gz",
        "bz2" if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") => "tar.bz2",
        "xz" if name.ends_with(".tar.xz") || name.ends_with(".txz") => "tar.xz",
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" | "3mf" | "jar" | "apk" => "zip",
        other => other,
    };
    if EXTRACT.contains(&k) {
        Ok(k.to_string())
    } else if name.ends_with(".tar") {
        Ok("tar".into())
    } else {
        Err(format!("not a supported archive ({})", if det.real_ext.is_empty() { "unknown" } else { &det.real_ext }))
    }
}

// ------------------------------------------------------------------ multi-part

/// "a.zip.001" -> ["a.zip.001", "a.zip.002", ...] (stops at the first gap)
pub fn volumes(first: &Path) -> Option<Vec<PathBuf>> {
    let name = first.file_name()?.to_string_lossy().to_string();
    let (base, num) = name.rsplit_once('.')?;
    if num.len() < 3 || !num.chars().all(|c| c.is_ascii_digit()) || num.parse::<u32>().ok()? != 1 {
        return None;
    }
    let mut v = Vec::new();
    for i in 1..10_000 {
        let p = first.with_file_name(format!("{base}.{:0w$}", i, w = num.len()));
        if !p.is_file() {
            break;
        }
        v.push(p);
    }
    Some(v)
}

/// Joins volumes into one temp file (needed because formats seek to their end).
fn join_volumes(parts: &[PathBuf], scratch: &Path) -> Result<PathBuf, String> {
    let first = parts[0].file_name().unwrap().to_string_lossy().to_string();
    let joined = scratch.join(first.rsplit_once('.').map(|x| x.0).unwrap_or("joined"));
    let mut out = BufWriter::new(File::create(&joined).map_err(|e| e.to_string())?);
    for p in parts {
        io::copy(&mut BufReader::new(File::open(p).map_err(|e| e.to_string())?), &mut out).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(joined)
}

/// Splits `file` into `size`-byte volumes `file.001`, `file.002`... and removes the original.
pub fn split(file: &Path, size: u64) -> Result<Vec<PathBuf>, String> {
    let total = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if size == 0 || total <= size {
        return Ok(vec![file.to_path_buf()]);
    }
    let mut src = BufReader::new(File::open(file).map_err(|e| e.to_string())?);
    let mut parts = Vec::new();
    let mut i = 1;
    loop {
        let p = PathBuf::from(format!("{}.{:03}", file.display(), i));
        let mut w = BufWriter::new(File::create(&p).map_err(|e| e.to_string())?);
        let n = io::copy(&mut (&mut src).take(size), &mut w).map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())?;
        if n == 0 {
            drop(w);
            let _ = std::fs::remove_file(&p);
            break;
        }
        parts.push(p);
        i += 1;
    }
    std::fs::remove_file(file).map_err(|e| e.to_string())?;
    Ok(parts)
}

// ------------------------------------------------------------------ listing

pub fn list(p: &Path, password: &str) -> Result<Vec<Entry>, String> {
    let kind = kind_of(p)?;
    let mut v = Vec::new();
    match kind.as_str() {
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(p).map_err(|e| e.to_string())?)).map_err(|e| format!("cannot read ZIP: {e}"))?;
            for i in 0..z.len() {
                let f = z.by_index_raw(i).map_err(|e| e.to_string())?;
                v.push(Entry { name: f.name().map(|n| n.to_string()).unwrap_or_default(), size: f.size(), packed: f.compressed_size(), dir: f.is_dir(), encrypted: f.encrypted() });
            }
        }
        "7z" => {
            let r = sevenz_rust2::ArchiveReader::open(p, sevenz_rust2::Password::from(password)).map_err(seven_err)?;
            for f in &r.archive().files {
                v.push(Entry { name: f.name.clone(), size: f.size, packed: f.compressed_size, dir: f.is_directory, encrypted: !password.is_empty() });
            }
        }
        "tar" | "tar.gz" | "tar.bz2" | "tar.xz" => {
            let mut t = tar::Archive::new(open_decompressed(p, &kind)?);
            for e in t.entries().map_err(|e| e.to_string())? {
                let e = e.map_err(|e| format!("cannot read TAR: {e}"))?;
                let name = e.path().map(|p| p.display().to_string()).unwrap_or_default();
                v.push(Entry { name, size: e.size(), packed: e.size(), dir: e.header().entry_type().is_dir(), encrypted: false });
                if v.len() > MAX_ENTRIES {
                    break;
                }
            }
        }
        "gz" | "bz2" | "xz" => {
            let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            v.push(Entry { name, size: 0, packed: size, dir: false, encrypted: false });
        }
        "rar" => {
            let mut a = unrar::Archive::new(&p.to_path_buf()).open_for_listing().map_err(|e| format!("cannot read RAR: {e}"))?;
            while let Some(h) = a.read_header().map_err(|e| format!("cannot read RAR: {e}"))? {
                let e = h.entry();
                v.push(Entry { name: e.filename.display().to_string(), size: e.unpacked_size, packed: 0, dir: e.is_directory(), encrypted: e.is_encrypted() });
                a = h.skip().map_err(|e| e.to_string())?;
            }
        }
        "cab" => {
            let c = cab::Cabinet::new(File::open(p).map_err(|e| e.to_string())?).map_err(|e| format!("cannot read CAB: {e}"))?;
            for folder in c.folder_entries() {
                for f in folder.file_entries() {
                    v.push(Entry { name: f.name().replace('\\', "/"), size: f.uncompressed_size() as u64, packed: 0, dir: false, encrypted: false });
                }
            }
        }
        "iso" => {
            for e in iso::read_tree(p)? {
                v.push(Entry { name: e.name, size: e.size, packed: e.size, dir: e.dir, encrypted: false });
            }
        }
        _ => return Err("unsupported archive".into()),
    }
    Ok(v)
}

fn seven_err(e: sevenz_rust2::Error) -> String {
    let s = e.to_string();
    if s.to_ascii_lowercase().contains("password") {
        "archive_password".into()
    } else {
        format!("cannot read 7Z: {s}")
    }
}

fn open_decompressed(p: &Path, kind: &str) -> Result<Box<dyn Read>, String> {
    let f = BufReader::new(File::open(p).map_err(|e| e.to_string())?);
    Ok(match kind {
        "tar.gz" | "gz" => Box::new(flate2::read::MultiGzDecoder::new(f)),
        "tar.bz2" | "bz2" => Box::new(bzip2::read::MultiBzDecoder::new(f)),
        "tar.xz" | "xz" => Box::new(liblzma::read::XzDecoder::new_multi_decoder(f)),
        _ => Box::new(f),
    })
}

// ------------------------------------------------------------------ extraction

/// Writes one stream to `dest`, counting bytes against `budget`.
fn write_entry(r: &mut dyn Read, dest: &Path, budget: &mut u64, ctx: Option<&JobCtx>) -> Result<u64, String> {
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut w = BufWriter::new(File::create(dest).map_err(|e| format!("cannot write {}: {e}", dest.display()))?);
    let mut buf = vec![0u8; 256 * 1024];
    let mut n = 0u64;
    loop {
        if let Some(c) = ctx {
            c.check()?;
        }
        let k = r.read(&mut buf).map_err(|e| {
            let s = e.to_string();
            if s.to_ascii_lowercase().contains("password") { "archive_password".to_string() } else { format!("archive is damaged: {s}") }
        })?;
        if k == 0 {
            break;
        }
        if (k as u64) > *budget {
            drop(w);
            let _ = std::fs::remove_file(dest);
            return Err("archive_bomb".into());
        }
        *budget -= k as u64;
        w.write_all(&buf[..k]).map_err(|e| e.to_string())?;
        n += k as u64;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(n)
}

#[derive(Debug, Serialize, Default)]
pub struct ExtractResult {
    pub folder: String,
    pub files: u64,
    pub bytes: u64,
    /// names refused because they tried to leave the folder or were links
    pub skipped: Vec<String>,
}

pub fn extract(src: &Path, dest_dir: &Path, password: &str, scratch: &Path, ctx: Option<&JobCtx>) -> Result<ExtractResult, String> {
    // multi-part: join first
    let joined;
    let src = match volumes(src) {
        Some(parts) if parts.len() > 1 => {
            joined = join_volumes(&parts, scratch)?;
            joined.as_path()
        }
        _ => src,
    };
    let kind = kind_of(src)?;
    let archive_size = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let mut budget = (archive_size.saturating_mul(BOMB_RATIO)).max(MIN_BUDGET);
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let mut r = ExtractResult { folder: dest_dir.display().to_string(), ..Default::default() };
    let step = |r: &ExtractResult, total: usize| {
        if let Some(c) = ctx {
            if total > 0 {
                c.progress((r.files as f32 / total as f32).min(0.99), "extracting");
            }
        }
    };
    // resolve a name or record it as skipped
    let target = |name: &str, r: &mut ExtractResult| -> Option<PathBuf> {
        match security::safe_join(dest_dir, name) {
            Ok(p) => Some(p),
            Err(_) => {
                r.skipped.push(name.to_string());
                None
            }
        }
    };
    match kind.as_str() {
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(src).map_err(|e| e.to_string())?)).map_err(|e| format!("cannot read ZIP: {e}"))?;
            let total = z.len();
            if total > MAX_ENTRIES {
                return Err("archive_bomb".into());
            }
            for i in 0..total {
                let mut f = if password.is_empty() {
                    z.by_index(i).map_err(|e| if e.to_string().to_ascii_lowercase().contains("password") { "archive_password".to_string() } else { e.to_string() })?
                } else {
                    z.by_index_decrypt(i, password.as_bytes()).map_err(|e| if matches!(e, zip::result::ZipError::InvalidPassword) { "archive_password".to_string() } else { e.to_string() })?
                };
                let name = f.name().map(|n| n.to_string()).unwrap_or_default();
                if f.is_symlink() {
                    r.skipped.push(name);
                    continue;
                }
                let Some(dest) = target(&name, &mut r) else { continue };
                if f.is_dir() {
                    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                    continue;
                }
                r.bytes += write_entry(&mut f, &dest, &mut budget, ctx)?;
                r.files += 1;
                step(&r, total);
            }
        }
        "7z" => {
            let mut a = sevenz_rust2::ArchiveReader::open(src, sevenz_rust2::Password::from(password)).map_err(seven_err)?;
            let total = a.archive().files.len();
            if total > MAX_ENTRIES {
                return Err("archive_bomb".into());
            }
            let mut err: Option<String> = None;
            let res = a.for_each_entries(|e, rd| {
                if let Some(d) = target(&e.name, &mut r) {
                    if e.is_directory {
                        let _ = std::fs::create_dir_all(&d);
                    } else {
                        match write_entry(rd, &d, &mut budget, ctx) {
                            Ok(n) => {
                                r.bytes += n;
                                r.files += 1;
                                step(&r, total);
                            }
                            Err(x) => {
                                err = Some(x);
                                return Ok(false);
                            }
                        }
                    }
                } else if !e.is_directory {
                    io::copy(rd, &mut io::sink())?;
                }
                Ok(true)
            });
            if let Some(e) = err {
                return Err(e);
            }
            res.map_err(seven_err)?;
        }
        "tar" | "tar.gz" | "tar.bz2" | "tar.xz" => {
            let mut t = tar::Archive::new(open_decompressed(src, &kind)?);
            for (n, e) in t.entries().map_err(|e| e.to_string())?.enumerate() {
                if n > MAX_ENTRIES {
                    return Err("archive_bomb".into());
                }
                let mut e = e.map_err(|e| format!("archive is damaged: {e}"))?;
                let name = e.path().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let ty = e.header().entry_type();
                if ty.is_symlink() || ty.is_hard_link() {
                    r.skipped.push(name);
                    continue;
                }
                let Some(dest) = target(&name, &mut r) else { continue };
                if ty.is_dir() {
                    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                } else if ty.is_file() {
                    r.bytes += write_entry(&mut e, &dest, &mut budget, ctx)?;
                    r.files += 1;
                    if let Some(c) = ctx {
                        c.progress(0.5, "extracting");
                    }
                }
            }
        }
        "gz" | "bz2" | "xz" => {
            let name = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
            let dest = security::unique_output(dest_dir, &name, "", None);
            let dest = PathBuf::from(dest.display().to_string().trim_end_matches('.'));
            let mut rd = open_decompressed(src, &kind)?;
            r.bytes += write_entry(&mut rd, &dest, &mut budget, ctx)?;
            r.files = 1;
        }
        "rar" => {
            let pb = src.to_path_buf();
            let pw = password.as_bytes().to_vec();
            let archive = if password.is_empty() { unrar::Archive::new(&pb) } else { unrar::Archive::with_password(&pb, &pw) };
            let mut a = archive.open_for_processing().map_err(|e| format!("cannot read RAR: {e}"))?;
            while let Some(h) = a.read_header().map_err(|e| rar_err(e.to_string()))? {
                if let Some(c) = ctx {
                    c.check()?;
                }
                let (name, is_file, unpacked) = {
                    let e = h.entry();
                    (e.filename.to_string_lossy().to_string(), e.is_file(), e.unpacked_size)
                };
                match target(&name, &mut r) {
                    Some(dest) if is_file => {
                        if unpacked > budget {
                            return Err("archive_bomb".into());
                        }
                        budget -= unpacked;
                        if let Some(d) = dest.parent() {
                            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                        }
                        a = h.extract_to(&dest).map_err(|e| rar_err(e.to_string()))?;
                        r.bytes += unpacked;
                        r.files += 1;
                    }
                    Some(dest) => {
                        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                        a = h.skip().map_err(|e| e.to_string())?;
                    }
                    None => a = h.skip().map_err(|e| e.to_string())?,
                }
            }
        }
        "cab" => {
            let mut c = cab::Cabinet::new(File::open(src).map_err(|e| e.to_string())?).map_err(|e| format!("cannot read CAB: {e}"))?;
            let names: Vec<String> = c.folder_entries().flat_map(|f| f.file_entries().map(|e| e.name().to_string()).collect::<Vec<_>>()).collect();
            let total = names.len();
            for name in names {
                let Some(dest) = target(&name.replace('\\', "/"), &mut r) else { continue };
                let mut rd = c.read_file(&name).map_err(|e| format!("archive is damaged: {e}"))?;
                r.bytes += write_entry(&mut rd, &dest, &mut budget, ctx)?;
                r.files += 1;
                step(&r, total);
            }
        }
        "iso" => {
            let entries = iso::read_tree(src)?;
            let total = entries.len();
            let mut f = File::open(src).map_err(|e| e.to_string())?;
            for e in entries {
                let Some(dest) = target(&e.name, &mut r) else { continue };
                if e.dir {
                    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                    continue;
                }
                f.seek(SeekFrom::Start(e.lba as u64 * 2048)).map_err(|e| e.to_string())?;
                let mut rd = (&mut f).take(e.size);
                r.bytes += write_entry(&mut rd, &dest, &mut budget, ctx)?;
                r.files += 1;
                step(&r, total);
            }
        }
        other => return Err(format!("cannot extract {other}")),
    }
    Ok(r)
}

fn rar_err(s: String) -> String {
    let l = s.to_ascii_lowercase();
    if l.contains("password") || l.contains("missing password") || l.contains("bad password") {
        "archive_password".into()
    } else {
        format!("cannot read RAR: {s}")
    }
}

// ------------------------------------------------------------------ creation

/// Every file under the inputs, with the name it gets inside the archive.
fn collect(inputs: &[PathBuf]) -> Result<Vec<(PathBuf, String)>, String> {
    let mut out = Vec::new();
    for inp in inputs {
        let base = inp.parent().unwrap_or(Path::new("")).to_path_buf();
        if inp.is_dir() {
            let mut stack = vec![inp.clone()];
            while let Some(d) = stack.pop() {
                let mut rd: Vec<_> = std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten().collect();
                rd.sort_by_key(|e| e.file_name());
                for e in rd {
                    let p = e.path();
                    let ft = e.file_type().map_err(|e| e.to_string())?;
                    if ft.is_symlink() {
                        continue;
                    }
                    if ft.is_dir() {
                        stack.push(p);
                    } else {
                        let rel = p.strip_prefix(&base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                        out.push((p, rel));
                    }
                }
            }
        } else if inp.is_file() {
            out.push((inp.clone(), inp.file_name().unwrap().to_string_lossy().to_string()));
        }
        if out.len() > MAX_ENTRIES {
            return Err("too many files".into());
        }
    }
    Ok(out)
}

pub fn create(inputs: &[PathBuf], o: &ArchiveOptions, default_dir: &str, ctx: Option<&JobCtx>) -> Result<Vec<PathBuf>, String> {
    let fmt = if o.format.is_empty() { "zip".to_string() } else { o.format.to_ascii_lowercase() };
    if !CREATE.contains(&fmt.as_str()) {
        return Err(format!("cannot create {fmt}"));
    }
    let files = collect(inputs)?;
    if files.is_empty() {
        return Err("nothing to compress".into());
    }
    if matches!(fmt.as_str(), "gz" | "bz2" | "xz") && files.len() != 1 {
        return Err("GZ, BZ2 and XZ hold a single file — choose TAR.GZ / TAR.BZ2 / TAR.XZ for several files".into());
    }
    if !o.password.is_empty() && !matches!(fmt.as_str(), "zip" | "7z") {
        return Err("only ZIP and 7Z can have a password".into());
    }
    let first = &inputs[0];
    let dir = if !o.output_dir.trim().is_empty() {
        PathBuf::from(o.output_dir.trim())
    } else if !default_dir.trim().is_empty() {
        PathBuf::from(default_dir)
    } else {
        first.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = if !o.name.trim().is_empty() {
        o.name.trim().to_string()
    } else if matches!(fmt.as_str(), "gz" | "bz2" | "xz") {
        files[0].1.clone()
    } else if inputs.len() == 1 {
        first.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "archive".into())
    } else {
        "archive".into()
    };
    let dest = security::unique_output(&dir, &stem, &fmt, None);
    let part = dest.with_extension(format!("{fmt}.part").replace("tar.", ""));
    let total: u64 = files.iter().map(|(p, _)| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut tick = |n: u64| {
        done += n;
        if let Some(c) = ctx {
            c.progress((done as f32 / total as f32).min(0.98), "compressing");
        }
    };
    let level = o.level.min(9);
    let res: Result<(), String> = (|| {
        match fmt.as_str() {
            "zip" => {
                let mut z = zip::ZipWriter::new(BufWriter::new(File::create(&part).map_err(|e| e.to_string())?));
                let method = if level == 0 { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
                for (p, name) in &files {
                    if let Some(c) = ctx {
                        c.check()?;
                    }
                    let mut opt = zip::write::SimpleFileOptions::default().compression_method(method).large_file(std::fs::metadata(p).map(|m| m.len() > 0xFFFF_0000).unwrap_or(false));
                    if level > 0 {
                        opt = opt.compression_level(Some(level as i64));
                    }
                    if let Ok(m) = std::fs::metadata(p).and_then(|m| m.modified()) {
                        let dt: chrono::DateTime<chrono::Local> = m.into();
                        if let Ok(t) = zip::DateTime::from_date_and_time(dt.format("%Y").to_string().parse().unwrap_or(1980), dt.format("%m").to_string().parse().unwrap_or(1), dt.format("%d").to_string().parse().unwrap_or(1), dt.format("%H").to_string().parse().unwrap_or(0), dt.format("%M").to_string().parse().unwrap_or(0), dt.format("%S").to_string().parse().unwrap_or(0)) {
                            opt = opt.last_modified_time(t);
                        }
                    }
                    if !o.password.is_empty() {
                        opt = opt.with_aes_encryption(zip::AesMode::Aes256, &o.password);
                    }
                    z.start_file(name, opt).map_err(|e| e.to_string())?;
                    let n = io::copy(&mut BufReader::new(File::open(p).map_err(|e| e.to_string())?), &mut z).map_err(|e| e.to_string())?;
                    tick(n);
                }
                z.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
            }
            "7z" => {
                let mut w = sevenz_rust2::ArchiveWriter::new(BufWriter::new(File::create(&part).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
                let mut methods: Vec<sevenz_rust2::EncoderConfiguration> = Vec::new();
                if !o.password.is_empty() {
                    methods.push(sevenz_rust2::encoder_options::AesEncoderOptions::new(sevenz_rust2::Password::from(o.password.as_str())).into());
                    w.set_encrypt_header(true);
                }
                methods.push(if level == 0 { sevenz_rust2::EncoderMethod::COPY.into() } else { sevenz_rust2::encoder_options::Lzma2Options::from_level(level).into() });
                w.set_content_methods(methods);
                for (p, name) in &files {
                    if let Some(c) = ctx {
                        c.check()?;
                    }
                    let entry = sevenz_rust2::ArchiveEntry::from_path(p, name.clone());
                    w.push_archive_entry(entry, Some(BufReader::new(File::open(p).map_err(|e| e.to_string())?))).map_err(|e| e.to_string())?;
                    tick(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
                }
                w.finish().map_err(|e| e.to_string())?;
            }
            "tar" | "tar.gz" | "tar.bz2" | "tar.xz" => {
                let f = BufWriter::new(File::create(&part).map_err(|e| e.to_string())?);
                let lv = if level == 0 { 1 } else { level };
                let w: Box<dyn Write> = match fmt.as_str() {
                    "tar.gz" => Box::new(flate2::write::GzEncoder::new(f, flate2::Compression::new(lv))),
                    "tar.bz2" => Box::new(bzip2::write::BzEncoder::new(f, bzip2::Compression::new(lv))),
                    "tar.xz" => Box::new(liblzma::write::XzEncoder::new(f, lv)),
                    _ => Box::new(f),
                };
                let mut t = tar::Builder::new(w);
                t.mode(tar::HeaderMode::Deterministic);
                for (p, name) in &files {
                    if let Some(c) = ctx {
                        c.check()?;
                    }
                    t.append_path_with_name(p, name).map_err(|e| e.to_string())?;
                    tick(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
                }
                // finish the tar stream, then the compressor (dropping writes the trailer)
                let mut inner = t.into_inner().map_err(|e| e.to_string())?;
                inner.flush().map_err(|e| e.to_string())?;
                drop(inner);
            }
            "gz" | "bz2" | "xz" => {
                let f = BufWriter::new(File::create(&part).map_err(|e| e.to_string())?);
                let lv = if level == 0 { 6 } else { level };
                let mut w: Box<dyn Write> = match fmt.as_str() {
                    "gz" => Box::new(flate2::write::GzEncoder::new(f, flate2::Compression::new(lv))),
                    "bz2" => Box::new(bzip2::write::BzEncoder::new(f, bzip2::Compression::new(lv))),
                    _ => Box::new(liblzma::write::XzEncoder::new(f, lv)),
                };
                let n = io::copy(&mut BufReader::new(File::open(&files[0].0).map_err(|e| e.to_string())?), &mut w).map_err(|e| e.to_string())?;
                w.flush().map_err(|e| e.to_string())?;
                drop(w);
                tick(n);
            }
            _ => unreachable!(),
        }
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    split(&dest, o.split_mb.saturating_mul(1024 * 1024))
}

// ------------------------------------------------------------------ jobs

pub fn extract_task(src: PathBuf, o: ArchiveOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let scratch = ctx.temp_dir()?;
        let parent = if !o.output_dir.trim().is_empty() {
            PathBuf::from(o.output_dir.trim())
        } else if !default_dir.is_empty() {
            PathBuf::from(&default_dir)
        } else {
            src.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        let dest = if o.own_folder.unwrap_or(true) {
            let mut stem = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "archive".into());
            for suf in [".001", ".tar.gz", ".tar.bz2", ".tar.xz", ".tgz", ".zip", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".cab", ".iso"] {
                if stem.to_ascii_lowercase().ends_with(suf) {
                    stem.truncate(stem.len() - suf.len());
                }
            }
            let d = security::unique_output(&parent, &stem, "", None);
            PathBuf::from(d.display().to_string().trim_end_matches('.'))
        } else {
            parent
        };
        let r = extract(&src, &dest, &o.password, &scratch, Some(ctx))?;
        Ok(TaskOutput { output: r.folder.clone(), bytes_out: r.bytes, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

pub fn create_task(inputs: Vec<PathBuf>, o: ArchiveOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let files = create(&inputs, &o, &default_dir, Some(ctx))?;
        let size: u64 = files.iter().map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)).sum();
        Ok(TaskOutput { output: files[0].display().to_string(), bytes_out: size, result: serde_json::json!({ "files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>() }) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(d: &Path) -> PathBuf {
        let root = d.join("photos");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.txt"), "hello ".repeat(1000)).unwrap();
        std::fs::write(root.join("sub/b.bin"), (0..50_000u32).map(|i| (i * 7 % 251) as u8).collect::<Vec<_>>()).unwrap();
        std::fs::write(root.join("sub/ไทย.txt"), "สวัสดี").unwrap();
        root
    }

    fn same_tree(a: &Path, b: &Path) {
        for rel in ["a.txt", "sub/b.bin", "sub/ไทย.txt"] {
            assert_eq!(std::fs::read(a.join(rel)).unwrap(), std::fs::read(b.join(rel)).unwrap(), "{rel}");
        }
    }

    #[test]
    fn every_format_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let src = tree(d.path());
        for fmt in ["zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz"] {
            let out = d.path().join(format!("out-{fmt}"));
            let o = ArchiveOptions { format: fmt.into(), level: 6, output_dir: out.display().to_string(), ..Default::default() };
            let files = create(&[src.clone()], &o, "", None).unwrap_or_else(|e| panic!("{fmt}: {e}"));
            assert_eq!(files.len(), 1);
            assert_eq!(kind_of(&files[0]).unwrap(), fmt, "{fmt}");
            let listed = list(&files[0], "").unwrap();
            assert!(listed.iter().any(|e| e.name.ends_with("sub/b.bin")), "{fmt}: {listed:?}");
            let x = d.path().join(format!("x-{fmt}"));
            let r = extract(&files[0], &x, "", d.path(), None).unwrap_or_else(|e| panic!("{fmt}: {e}"));
            assert_eq!(r.files, 3, "{fmt}");
            same_tree(&src, &x.join("photos"));
        }
        // single-file compressors
        for fmt in ["gz", "bz2", "xz"] {
            let o = ArchiveOptions { format: fmt.into(), ..Default::default() };
            let f = create(&[src.join("a.txt")], &o, "", None).unwrap();
            let x = d.path().join(format!("s-{fmt}"));
            extract(&f[0], &x, "", d.path(), None).unwrap();
            assert_eq!(std::fs::read(x.join("a.txt")).unwrap(), std::fs::read(src.join("a.txt")).unwrap());
        }
    }

    #[test]
    fn passwords() {
        let d = tempfile::tempdir().unwrap();
        let src = tree(d.path());
        for fmt in ["zip", "7z"] {
            let o = ArchiveOptions { format: fmt.into(), password: "s3cret ลับ".into(), ..Default::default() };
            let f = create(&[src.clone()], &o, "", None).unwrap();
            let bad = extract(&f[0], &d.path().join(format!("bad-{fmt}")), "wrong", d.path(), None);
            assert_eq!(bad.err().as_deref(), Some("archive_password"), "{fmt}");
            let ok = extract(&f[0], &d.path().join(format!("ok-{fmt}")), "s3cret ลับ", d.path(), None).unwrap();
            assert_eq!(ok.files, 3);
            same_tree(&src, &d.path().join(format!("ok-{fmt}")).join("photos"));
        }
        assert!(create(&[src], &ArchiveOptions { format: "tar".into(), password: "x".into(), ..Default::default() }, "", None).is_err());
    }

    #[test]
    fn split_and_join_volumes() {
        let d = tempfile::tempdir().unwrap();
        let src = tree(d.path());
        let o = ArchiveOptions { format: "zip".into(), level: 0, split_mb: 0, ..Default::default() };
        let one = create(&[src.clone()], &o, "", None).unwrap();
        let parts = split(&one[0], 10_000).unwrap();
        assert!(parts.len() >= 5);
        assert!(parts[0].to_string_lossy().ends_with(".zip.001"));
        assert_eq!(volumes(&parts[0]).unwrap().len(), parts.len());
        let x = d.path().join("joined");
        let r = extract(&parts[0], &x, "", d.path(), None).unwrap();
        assert_eq!(r.files, 3);
        same_tree(&src, &x.join("photos"));
    }

    #[test]
    fn traversal_and_symlinks_are_blocked() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("evil.zip");
        let mut z = zip::ZipWriter::new(File::create(&p).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("../../escaped.txt", o).unwrap();
        z.write_all(b"x").unwrap();
        z.start_file("ok/inside.txt", o).unwrap();
        z.write_all(b"y").unwrap();
        z.add_symlink("link", "/etc/passwd", o).unwrap();
        z.finish().unwrap();
        let x = d.path().join("x");
        let r = extract(&p, &x, "", d.path(), None).unwrap();
        assert_eq!(r.files, 1);
        assert!(r.skipped.iter().any(|s| s.contains("escaped")));
        assert!(r.skipped.iter().any(|s| s == "link"));
        assert!(!d.path().join("escaped.txt").exists());
        assert!(x.join("ok/inside.txt").exists());
    }

    #[test]
    fn zip_bomb_is_stopped() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("bomb.gz");
        // 64 MB of zeros compresses to ~64 KB: ratio ~1000 > BOMB_RATIO, but MIN_BUDGET allows 4 GB;
        // so test the budget directly with a tiny budget
        let mut w = flate2::write::GzEncoder::new(File::create(&p).unwrap(), flate2::Compression::best());
        w.write_all(&vec![0u8; 8 * 1024 * 1024]).unwrap();
        w.finish().unwrap();
        let mut budget = 1024 * 1024;
        let mut rd = open_decompressed(&p, "gz").unwrap();
        let e = write_entry(&mut rd, &d.path().join("out"), &mut budget, None).unwrap_err();
        assert_eq!(e, "archive_bomb");
        assert!(!d.path().join("out").exists());
    }

    #[test]
    fn iso_and_cab_extract() {
        let d = tempfile::tempdir().unwrap();
        let src = tree(d.path());
        // CAB via the cab crate's builder
        let cabp = d.path().join("t.cab");
        let mut b = cab::CabinetBuilder::new();
        b.add_folder(cab::CompressionType::MsZip).add_file("readme.txt");
        let mut w = b.build(File::create(&cabp).unwrap()).unwrap();
        while let Some(mut fw) = w.next_file().unwrap() {
            fw.write_all(b"cab works").unwrap();
        }
        w.finish().unwrap();
        let r = extract(&cabp, &d.path().join("cabx"), "", d.path(), None).unwrap();
        assert_eq!(r.files, 1);
        assert_eq!(std::fs::read_to_string(d.path().join("cabx/readme.txt")).unwrap(), "cab works");
        // ISO via genisoimage/xorriso when available
        let iso = d.path().join("t.iso");
        let made = ["genisoimage", "mkisofs"].iter().find_map(|t| which::which(t).ok()).map(|t| std::process::Command::new(t).args(["-quiet", "-R", "-J", "-o"]).arg(&iso).arg(&src).status().map(|s| s.success()).unwrap_or(false)).unwrap_or(false);
        if made {
            let r = extract(&iso, &d.path().join("isox"), "", d.path(), None).unwrap();
            assert!(r.files >= 2, "{r:?}");
        }
    }

    #[test]
    fn rar_test_archive() {
        // RAR cannot be created with free tools; use the unrar crate's own test data when present
        let base = std::env::var("CARGO_HOME").map(PathBuf::from).unwrap_or_else(|_| dirs::home_dir().unwrap().join(".cargo"));
        let Some(rar) = std::fs::read_dir(base.join("registry/src")).ok().and_then(|rd| rd.flatten().find_map(|e| {
            let p = e.path().join("unrar-0.5.8/data/solid.rar");
            p.exists().then_some(p)
        })) else {
            return;
        };
        let d = tempfile::tempdir().unwrap();
        assert_eq!(kind_of(&rar).unwrap(), "rar");
        let l = list(&rar, "").unwrap();
        assert!(!l.is_empty());
        let r = extract(&rar, &d.path().join("r"), "", d.path(), None).unwrap();
        assert!(r.files >= 1);
    }
}

/// Minimal ISO 9660 reader (Joliet names when present). Enough for extracting files from disc images.
pub mod iso {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    use std::path::Path;

    pub struct IsoEntry {
        pub name: String,
        pub lba: u32,
        pub size: u64,
        pub dir: bool,
    }

    fn sector(f: &mut File, lba: u32, len: usize) -> Result<Vec<u8>, String> {
        f.seek(SeekFrom::Start(lba as u64 * 2048)).map_err(|e| e.to_string())?;
        let mut b = vec![0u8; len];
        f.read_exact(&mut b).map_err(|_| "ISO image is truncated".to_string())?;
        Ok(b)
    }

    pub fn read_tree(p: &Path) -> Result<Vec<IsoEntry>, String> {
        let mut f = File::open(p).map_err(|e| e.to_string())?;
        let mut root: Option<(u32, u32, bool)> = None;
        for i in 16..64 {
            let vd = sector(&mut f, i, 2048)?;
            if &vd[1..6] != b"CD001" {
                return Err("not an ISO 9660 image".into());
            }
            let rec = &vd[156..190];
            let lba = u32::from_le_bytes(rec[2..6].try_into().unwrap());
            let len = u32::from_le_bytes(rec[10..14].try_into().unwrap());
            match vd[0] {
                1 if root.is_none() => root = Some((lba, len, false)),
                // Joliet: escape sequence %/@, %/C or %/E
                2 if vd[88] == 0x25 && vd[89] == 0x2F && matches!(vd[90], 0x40 | 0x43 | 0x45) => root = Some((lba, len, true)),
                255 => break,
                _ => {}
            }
        }
        let (lba, len, joliet) = root.ok_or("ISO has no file system")?;
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        walk(&mut f, lba, len, joliet, "", &mut out, &mut seen, 0)?;
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(f: &mut File, lba: u32, len: u32, joliet: bool, prefix: &str, out: &mut Vec<IsoEntry>, seen: &mut std::collections::HashSet<u32>, depth: u32) -> Result<(), String> {
        if depth > 64 || !seen.insert(lba) || len > 64 * 1024 * 1024 {
            return Ok(());
        }
        let data = sector(f, lba, len as usize)?;
        let mut i = 0usize;
        while i < data.len() {
            let rl = data[i] as usize;
            if rl == 0 {
                // records never cross sectors: jump to the next one
                i = (i / 2048 + 1) * 2048;
                continue;
            }
            if i + rl > data.len() || rl < 34 {
                break;
            }
            let r = &data[i..i + rl];
            let elba = u32::from_le_bytes(r[2..6].try_into().unwrap());
            let size = u32::from_le_bytes(r[10..14].try_into().unwrap());
            let flags = r[25];
            let nl = r[32] as usize;
            let raw = &r[33..(33 + nl).min(rl)];
            i += rl;
            if nl == 1 && (raw[0] == 0 || raw[0] == 1) {
                continue; // . and ..
            }
            let mut name = if joliet {
                String::from_utf16_lossy(&raw.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect::<Vec<_>>())
            } else {
                String::from_utf8_lossy(raw).to_string()
            };
            if let Some(k) = name.find(';') {
                name.truncate(k);
            }
            let name = name.trim_end_matches('.').to_string();
            let full = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let dir = flags & 2 != 0;
            out.push(IsoEntry { name: full.clone(), lba: elba, size: size as u64, dir });
            if dir {
                walk(f, elba, size, joliet, &full, out, seen, depth + 1)?;
            }
        }
        Ok(())
    }
}

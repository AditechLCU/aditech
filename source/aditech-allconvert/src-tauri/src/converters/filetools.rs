//! File management: folder sizes, duplicates, batch rename, metadata, compare,
//! temp cleaner, empty folders. Nothing is deleted without an explicit list
//! from the UI (which always shows a preview first), and deletes go to the
//! Recycle Bin.

use crate::engine::jobs::{JobCtx, TaskOutput};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 5_000_000;

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

/// Calls `f` for every file below `root` (symlinks are not followed).
fn walk(root: &Path, ctx: Option<&JobCtx>, f: &mut dyn FnMut(&Path, &fs::Metadata, &[PathBuf])) -> Result<usize, String> {
    let mut stack: Vec<(PathBuf, Vec<PathBuf>)> = vec![(root.to_path_buf(), vec![])];
    let mut seen = 0usize;
    while let Some((dir, chain)) = stack.pop() {
        if let Some(c) = ctx {
            c.check()?;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return Err("too_many_files".into());
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                let mut ch = chain.clone();
                ch.push(p.clone());
                stack.push((p, ch));
            } else if let Ok(m) = e.metadata() {
                f(&p, &m, &chain);
            }
        }
    }
    Ok(seen)
}

// ------------------------------------------------------------------ folder sizes

#[derive(Debug, Serialize, Clone)]
pub struct SizeItem {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub files: u64,
    pub dir: bool,
}

#[derive(Debug, Serialize)]
pub struct FolderReport {
    pub root: String,
    pub total: u64,
    pub files: u64,
    pub children: Vec<SizeItem>,
    pub largest: Vec<SizeItem>,
    pub by_ext: Vec<SizeItem>,
}

pub fn folder_scan(root: &Path, ctx: Option<&JobCtx>) -> Result<FolderReport, String> {
    if !root.is_dir() {
        return Err("not_a_folder".into());
    }
    let mut children: HashMap<PathBuf, SizeItem> = HashMap::new();
    let mut largest: Vec<SizeItem> = Vec::new();
    let mut by_ext: HashMap<String, (u64, u64)> = HashMap::new();
    let (mut total, mut files) = (0u64, 0u64);
    let mut n = 0u64;
    walk(root, ctx, &mut |p, m, chain| {
        let size = m.len();
        total += size;
        files += 1;
        n += 1;
        if n % 2000 == 0 {
            if let Some(c) = ctx {
                c.progress(0.5 * (1.0 - 1.0 / (1.0 + n as f32 / 20000.0)), "scanning");
            }
        }
        let top = chain.first().cloned().unwrap_or_else(|| p.to_path_buf());
        let e = children.entry(top.clone()).or_insert_with(|| SizeItem { name: name_of(&top), path: top.display().to_string(), size: 0, files: 0, dir: !chain.is_empty() });
        e.size += size;
        e.files += 1;
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let x = by_ext.entry(ext).or_default();
        x.0 += size;
        x.1 += 1;
        if largest.len() < 50 || size > largest.last().map(|l| l.size).unwrap_or(0) {
            largest.push(SizeItem { name: name_of(p), path: p.display().to_string(), size, files: 1, dir: false });
            largest.sort_by(|a, b| b.size.cmp(&a.size));
            largest.truncate(50);
        }
    })?;
    let mut ch: Vec<SizeItem> = children.into_values().collect();
    ch.sort_by(|a, b| b.size.cmp(&a.size));
    let mut ex: Vec<SizeItem> = by_ext.into_iter().map(|(k, (s, c))| SizeItem { name: if k.is_empty() { "—".into() } else { k }, path: String::new(), size: s, files: c, dir: false }).collect();
    ex.sort_by(|a, b| b.size.cmp(&a.size));
    ex.truncate(25);
    Ok(FolderReport { root: root.display().to_string(), total, files, children: ch, largest, by_ext: ex })
}

// ------------------------------------------------------------------ duplicates

#[derive(Debug, Serialize)]
pub struct DupGroup {
    pub size: u64,
    pub hash: String,
    pub files: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct DupReport {
    pub scanned: u64,
    pub groups: Vec<DupGroup>,
    /// bytes freed if every copy but one were removed
    pub wasted: u64,
}

fn hash_file(p: &Path, limit: Option<u64>, ctx: Option<&JobCtx>) -> Result<String, String> {
    let mut f = fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut left = limit.unwrap_or(u64::MAX);
    while left > 0 {
        if let Some(c) = ctx {
            c.check()?;
        }
        let want = buf.len().min(left as usize);
        let n = f.read(&mut buf[..want]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        left -= n as u64;
    }
    Ok(hex::encode(h.finalize()))
}

pub fn duplicates(roots: &[PathBuf], min_size: u64, ctx: Option<&JobCtx>) -> Result<DupReport, String> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut scanned = 0u64;
    for r in roots {
        let mut add = |p: &Path, m: &fs::Metadata| {
            if m.len() >= min_size.max(1) {
                let canon = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                if seen.insert(canon) {
                    by_size.entry(m.len()).or_default().push(p.to_path_buf());
                }
            }
            scanned += 1;
        };
        if r.is_dir() {
            walk(r, ctx, &mut |p, m, _| add(p, m))?;
        } else if let Ok(m) = fs::metadata(r) {
            add(r, &m);
        }
    }
    let cands: Vec<(u64, Vec<PathBuf>)> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    let total: usize = cands.iter().map(|(_, v)| v.len()).sum();
    let mut done = 0usize;
    let mut groups = Vec::new();
    for (size, files) in cands {
        // quick pass: first 64 KB
        let mut quick: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for f in files {
            done += 1;
            if let Some(c) = ctx {
                c.progress(0.1 + 0.85 * done as f32 / total.max(1) as f32, "comparing");
            }
            if let Ok(h) = hash_file(&f, Some(65536), ctx) {
                quick.entry(h).or_default().push(f);
            }
        }
        for (_, same) in quick.into_iter().filter(|(_, v)| v.len() > 1) {
            let mut full: HashMap<String, Vec<String>> = HashMap::new();
            for f in same {
                let h = if size <= 65536 { hash_file(&f, None, None) } else { hash_file(&f, None, ctx) };
                if let Ok(h) = h {
                    full.entry(h).or_default().push(f.display().to_string());
                }
            }
            for (hash, mut v) in full.into_iter().filter(|(_, v)| v.len() > 1) {
                v.sort();
                groups.push(DupGroup { size, hash, files: v });
            }
        }
    }
    groups.sort_by(|a, b| (b.size * (b.files.len() as u64 - 1)).cmp(&(a.size * (a.files.len() as u64 - 1))));
    let wasted = groups.iter().map(|g| g.size * (g.files.len() as u64 - 1)).sum();
    Ok(DupReport { scanned, groups, wasted })
}

// ------------------------------------------------------------------ batch rename

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct RenameRule {
    /// e.g. "{name}", "photo_{n:3}", "{date}_{name}"; empty = keep the name
    pub pattern: String,
    pub find: String,
    pub replace: String,
    pub case_sensitive: bool,
    /// "" | "lower" | "upper" | "title"
    pub case: String,
    pub start: u32,
    pub step: u32,
    /// "" keeps the extension; otherwise the new extension (without dot)
    pub ext: String,
    pub trim: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenamePlan {
    pub from: String,
    pub to: String,
    /// "" | "exists" | "duplicate" | "invalid" | "unchanged"
    pub problem: String,
}

fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut up = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if up {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            up = false;
        } else {
            out.push(c);
            up = true;
        }
    }
    out
}

fn replace_ci(s: &str, find: &str, rep: &str) -> String {
    if find.is_empty() {
        return s.to_string();
    }
    let ls = s.to_lowercase();
    let lf = find.to_lowercase();
    if ls.len() != s.len() {
        return s.replace(find, rep);
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(pos) = ls[i..].find(&lf) {
        out.push_str(&s[i..i + pos]);
        out.push_str(rep);
        i += pos + lf.len();
    }
    out.push_str(&s[i..]);
    out
}

pub fn new_name(p: &Path, rule: &RenameRule, index: u32) -> String {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let n = rule.start + index * rule.step.max(1);
    let date = fs::metadata(p).and_then(|m| m.modified()).ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string()).unwrap_or_default();
    let mut name = if rule.pattern.trim().is_empty() { stem.clone() } else { rule.pattern.clone() };
    name = name.replace("{name}", &stem).replace("{ext}", &ext).replace("{date}", &date);
    // {n} and {n:3}
    while let Some(s) = name.find("{n") {
        let Some(e) = name[s..].find('}') else { break };
        let inner = &name[s + 2..s + e];
        let width: usize = inner.trim_start_matches(':').parse().unwrap_or(0);
        name.replace_range(s..s + e + 1, &format!("{n:0width$}"));
    }
    if !rule.find.is_empty() {
        name = if rule.case_sensitive { name.replace(&rule.find, &rule.replace) } else { replace_ci(&name, &rule.find, &rule.replace) };
    }
    name = match rule.case.as_str() {
        "lower" => name.to_lowercase(),
        "upper" => name.to_uppercase(),
        "title" => title_case(&name),
        _ => name,
    };
    if rule.trim {
        name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let new_ext = if rule.ext.trim().is_empty() { ext } else { rule.ext.trim().trim_start_matches('.').to_string() };
    if new_ext.is_empty() {
        name
    } else {
        format!("{name}.{new_ext}")
    }
}

pub fn rename_preview(paths: &[PathBuf], rule: &RenameRule) -> Vec<RenamePlan> {
    let sources: HashSet<PathBuf> = paths.iter().cloned().collect();
    let mut targets: HashMap<String, usize> = HashMap::new();
    let mut plans: Vec<RenamePlan> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let nn = new_name(p, rule, i as u32);
            let clean = crate::security::clean_file_name(&nn);
            let to = p.with_file_name(&clean);
            let problem = if clean != nn || nn.trim().is_empty() {
                "invalid"
            } else if to == *p {
                "unchanged"
            } else if to.exists() && !sources.contains(&to) && !same_ci(&to, p) {
                "exists"
            } else {
                ""
            };
            *targets.entry(to.display().to_string().to_lowercase()).or_default() += 1;
            RenamePlan { from: p.display().to_string(), to: to.display().to_string(), problem: problem.into() }
        })
        .collect();
    for pl in &mut plans {
        if pl.problem.is_empty() && targets.get(&pl.to.to_lowercase()).copied().unwrap_or(0) > 1 {
            pl.problem = "duplicate".into();
        }
    }
    plans
}

fn same_ci(a: &Path, b: &Path) -> bool {
    a.display().to_string().to_lowercase() == b.display().to_string().to_lowercase()
}

#[derive(Debug, Serialize)]
pub struct RenameDone {
    pub renamed: usize,
    pub failed: Vec<(String, String)>,
}

/// Renames in two steps (to temporary names first) so swaps like a↔b work.
pub fn rename_apply(plans: &[RenamePlan]) -> RenameDone {
    let ok: Vec<&RenamePlan> = plans.iter().filter(|p| p.problem.is_empty()).collect();
    let mut failed = Vec::new();
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
    for (i, p) in ok.iter().enumerate() {
        let from = PathBuf::from(&p.from);
        let tmp = from.with_file_name(format!(".allconvert-rename-{}-{i}", std::process::id()));
        match fs::rename(&from, &tmp) {
            Ok(_) => staged.push((from, tmp, PathBuf::from(&p.to))),
            Err(e) => failed.push((p.from.clone(), e.to_string())),
        }
    }
    let mut renamed = 0;
    for (from, tmp, to) in staged {
        if to.exists() {
            let _ = fs::rename(&tmp, &from);
            failed.push((from.display().to_string(), "exists".into()));
            continue;
        }
        match fs::rename(&tmp, &to) {
            Ok(_) => renamed += 1,
            Err(e) => {
                let _ = fs::rename(&tmp, &from);
                failed.push((from.display().to_string(), e.to_string()));
            }
        }
    }
    RenameDone { renamed, failed }
}

// ------------------------------------------------------------------ metadata

#[derive(Debug, Serialize)]
pub struct MetaItem {
    pub group: String,
    pub key: String,
    pub value: String,
}

pub fn read_metadata(p: &Path, ffprobe: Option<&Path>) -> Result<Vec<MetaItem>, String> {
    let mut out = Vec::new();
    let det = crate::security::detect(p).map_err(|e| e.to_string())?;
    let m = fs::metadata(p).map_err(|e| e.to_string())?;
    let t = |r: std::io::Result<std::time::SystemTime>| r.ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
    out.push(MetaItem { group: "file".into(), key: "type".into(), value: det.real_ext.clone() });
    out.push(MetaItem { group: "file".into(), key: "size".into(), value: m.len().to_string() });
    out.push(MetaItem { group: "file".into(), key: "modified".into(), value: t(m.modified()) });
    out.push(MetaItem { group: "file".into(), key: "created".into(), value: t(m.created()) });
    let ext = det.real_ext.as_str();
    // EXIF (jpeg, tiff, png, webp, heic …)
    if let Ok(f) = fs::File::open(p) {
        let mut r = std::io::BufReader::new(f);
        if let Ok(ex) = exif::Reader::new().read_from_container(&mut r) {
            for f in ex.fields().take(400) {
                let v = f.display_value().with_unit(&ex).to_string();
                let v: String = v.chars().take(300).collect();
                out.push(MetaItem { group: format!("exif/{}", f.ifd_num), key: f.tag.to_string(), value: v });
            }
        }
    }
    if ext == "pdf" {
        if let Ok(doc) = lopdf::Document::load(p) {
            if let Ok(info) = doc.trailer.get(b"Info").and_then(|o| o.as_reference()).and_then(|r| doc.get_dictionary(r)) {
                for (k, v) in info.iter() {
                    let val = match v {
                        lopdf::Object::String(b, _) => decode_pdf_string(b),
                        other => format!("{other:?}"),
                    };
                    out.push(MetaItem { group: "pdf".into(), key: String::from_utf8_lossy(k).to_string(), value: val });
                }
            }
            out.push(MetaItem { group: "pdf".into(), key: "Pages".into(), value: doc.get_pages().len().to_string() });
        }
    }
    let cat = det.category;
    if matches!(cat, crate::security::Category::Video | crate::security::Category::Audio) {
        if let Some(fp) = ffprobe {
            if let Ok(info) = crate::converters::media::probe(fp, p) {
                out.push(MetaItem { group: "media".into(), key: "duration".into(), value: format!("{:.2}", info.duration) });
                out.push(MetaItem { group: "media".into(), key: "format".into(), value: info.format });
                for (k, v) in info.tags {
                    out.push(MetaItem { group: "tags".into(), key: k, value: v.as_str().map(String::from).unwrap_or_else(|| v.to_string()) });
                }
                for s in info.streams {
                    let desc = if s.kind == "video" { format!("{} {}×{} {:.2} fps", s.codec, s.width, s.height, s.fps) } else if s.kind == "audio" { format!("{} {} Hz {} ch", s.codec, s.sample_rate, s.channels) } else { s.codec };
                    out.push(MetaItem { group: "streams".into(), key: format!("#{} {}", s.index, s.kind), value: desc });
                }
            }
        }
    }
    if matches!(ext, "docx" | "xlsx" | "pptx") {
        if let Ok(f) = fs::File::open(p) {
            if let Ok(mut z) = zip::ZipArchive::new(f) {
                if let Ok(mut core) = z.by_name("docProps/core.xml") {
                    let mut s = String::new();
                    let _ = (&mut core).take(1_000_000).read_to_string(&mut s);
                    for (k, v) in simple_xml_fields(&s) {
                        out.push(MetaItem { group: "office".into(), key: k, value: v });
                    }
                }
            }
        }
    }
    Ok(out)
}

fn decode_pdf_string(b: &[u8]) -> String {
    if b.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        b.iter().map(|&c| c as char).collect()
    }
}

fn simple_xml_fields(s: &str) -> Vec<(String, String)> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(s);
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    while let Ok(ev) = r.read_event() {
        match ev {
            Event::Start(e) => cur = Some(AsRef::<str>::as_ref(&e.local_name()).to_string()),
            Event::Text(t) => {
                if let Some(k) = &cur {
                    let v = t.xml10_content().trim().to_string();
                    if !v.is_empty() {
                        out.push((k.clone(), v));
                    }
                }
            }
            Event::End(_) => cur = None,
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

/// Removes the document info and XMP metadata from a PDF (writes a copy).
pub fn strip_pdf_metadata(src: &Path, dest: &Path) -> Result<u64, String> {
    let mut doc = lopdf::Document::load(src).map_err(|e| e.to_string())?;
    if doc.is_encrypted() {
        return Err("pdf_password".into());
    }
    doc.trailer.remove(b"Info");
    if let Ok(root) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(cat) = doc.get_dictionary_mut(root) {
            cat.remove(b"Metadata");
        }
    }
    let mut buf = Vec::new();
    doc.save_to(&mut buf).map_err(|e| e.to_string())?;
    crate::converters::image::write_atomic(dest, &buf)?;
    Ok(buf.len() as u64)
}

/// Removes author / company / dates from an Office Open XML file (writes a copy).
pub fn strip_office_metadata(src: &Path, dest: &Path) -> Result<u64, String> {
    let f = fs::File::open(src).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            let name = e.name().map(|n| n.to_string()).unwrap_or_default();
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            if e.is_dir() {
                w.add_directory(name, opt).map_err(|e| e.to_string())?;
                continue;
            }
            let mut data = Vec::new();
            (&mut e).take(2_000_000_000).read_to_end(&mut data).map_err(|e| e.to_string())?;
            if name == "docProps/core.xml" {
                data = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"></cp:coreProperties>"#
                    .to_vec();
            } else if name == "docProps/app.xml" {
                let s = String::from_utf8_lossy(&data).to_string();
                let mut s2 = s.clone();
                for tag in ["Company", "Manager"] {
                    if let (Some(a), Some(b)) = (s2.find(&format!("<{tag}>")), s2.find(&format!("</{tag}>"))) {
                        if b > a {
                            s2.replace_range(a + tag.len() + 2..b, "");
                        }
                    }
                }
                data = s2.into_bytes();
            }
            use std::io::Write;
            w.start_file(name, opt).map_err(|e| e.to_string())?;
            w.write_all(&data).map_err(|e| e.to_string())?;
        }
        w.finish().map_err(|e| e.to_string())?;
    }
    let data = buf.into_inner();
    crate::converters::image::write_atomic(dest, &data)?;
    Ok(data.len() as u64)
}

// ------------------------------------------------------------------ compare

#[derive(Debug, Serialize)]
pub struct CompareResult {
    pub identical: bool,
    pub size_a: u64,
    pub size_b: u64,
    pub first_difference: Option<u64>,
    pub sha256_a: String,
    pub sha256_b: String,
    /// unified diff for text files (shortened)
    pub text_diff: Option<String>,
    pub lines_added: usize,
    pub lines_removed: usize,
}

pub fn compare(a: &Path, b: &Path, ctx: Option<&JobCtx>) -> Result<CompareResult, String> {
    let (sa, sb) = (fs::metadata(a).map_err(|e| e.to_string())?.len(), fs::metadata(b).map_err(|e| e.to_string())?.len());
    let mut fa = std::io::BufReader::new(fs::File::open(a).map_err(|e| e.to_string())?);
    let mut fb = std::io::BufReader::new(fs::File::open(b).map_err(|e| e.to_string())?);
    let (mut ha, mut hb) = (Sha256::new(), Sha256::new());
    let mut first = None;
    let mut off = 0u64;
    let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        if let Some(c) = ctx {
            c.check()?;
            c.progress(off as f32 / sa.max(sb).max(1) as f32, "comparing");
        }
        let na = read_full(&mut fa, &mut ba)?;
        let nb = read_full(&mut fb, &mut bb)?;
        ha.update(&ba[..na]);
        hb.update(&bb[..nb]);
        if first.is_none() {
            let n = na.min(nb);
            if let Some(i) = (0..n).find(|&i| ba[i] != bb[i]) {
                first = Some(off + i as u64);
            } else if na != nb {
                first = Some(off + n as u64);
            }
        }
        off += na.max(nb) as u64;
        if na == 0 && nb == 0 {
            break;
        }
    }
    let identical = first.is_none() && sa == sb;
    let mut r = CompareResult { identical, size_a: sa, size_b: sb, first_difference: first, sha256_a: hex::encode(ha.finalize()), sha256_b: hex::encode(hb.finalize()), text_diff: None, lines_added: 0, lines_removed: 0 };
    if !identical && sa <= 8 << 20 && sb <= 8 << 20 {
        if let (Ok(ta), Ok(tb)) = (String::from_utf8(fs::read(a).unwrap_or_default()), String::from_utf8(fs::read(b).unwrap_or_default())) {
            let diff = similar::TextDiff::from_lines(&ta, &tb);
            for ch in diff.iter_all_changes() {
                match ch.tag() {
                    similar::ChangeTag::Insert => r.lines_added += 1,
                    similar::ChangeTag::Delete => r.lines_removed += 1,
                    _ => {}
                }
            }
            let u = diff.unified_diff().context_radius(3).header(&name_of(a), &name_of(b)).to_string();
            let short: String = u.lines().take(2000).collect::<Vec<_>>().join("\n");
            r.text_diff = Some(short);
        }
    }
    Ok(r)
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> Result<usize, String> {
    let mut n = 0;
    while n < buf.len() {
        let k = r.read(&mut buf[n..]).map_err(|e| e.to_string())?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

// ------------------------------------------------------------------ temp + empty folders

#[derive(Debug, Serialize)]
pub struct CleanItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub dir: bool,
    /// days since last change
    pub age_days: u64,
}

fn dir_size(p: &Path) -> u64 {
    let mut s = 0;
    let _ = walk(p, None, &mut |_, m, _| s += m.len());
    s
}

/// Items directly inside the temp folders that are older than `min_age_days`.
pub fn scan_temp(roots: &[PathBuf], min_age_days: u64, ctx: Option<&JobCtx>) -> Result<Vec<CleanItem>, String> {
    let now = std::time::SystemTime::now();
    let mut out = Vec::new();
    for r in roots {
        let Ok(rd) = fs::read_dir(r) else { continue };
        for e in rd.flatten() {
            if let Some(c) = ctx {
                c.check()?;
            }
            let Ok(m) = e.metadata() else { continue };
            if e.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                continue;
            }
            let age = m.modified().ok().and_then(|t| now.duration_since(t).ok()).map(|d| d.as_secs() / 86400).unwrap_or(0);
            if age < min_age_days {
                continue;
            }
            let p = e.path();
            let size = if m.is_dir() { dir_size(&p) } else { m.len() };
            out.push(CleanItem { name: name_of(&p), path: p.display().to_string(), size, dir: m.is_dir(), age_days: age });
        }
    }
    out.sort_by(|a, b| b.size.cmp(&a.size));
    Ok(out)
}

/// Folders below `root` that contain no files at all (deepest first).
pub fn scan_empty(root: &Path, ctx: Option<&JobCtx>) -> Result<Vec<String>, String> {
    fn rec(d: &Path, out: &mut Vec<String>, ctx: Option<&JobCtx>, depth: u32) -> Result<bool, String> {
        if let Some(c) = ctx {
            c.check()?;
        }
        if depth > 200 {
            return Ok(false);
        }
        let Ok(rd) = fs::read_dir(d) else { return Ok(false) };
        let mut empty = true;
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else {
                empty = false;
                continue;
            };
            if ft.is_dir() && !ft.is_symlink() {
                if !rec(&e.path(), out, ctx, depth + 1)? {
                    empty = false;
                }
            } else {
                empty = false;
            }
        }
        if empty && depth > 0 {
            out.push(d.display().to_string());
        }
        Ok(empty)
    }
    if !root.is_dir() {
        return Err("not_a_folder".into());
    }
    let mut out = Vec::new();
    rec(root, &mut out, ctx, 0)?;
    Ok(out)
}

/// Deletes folders that are still empty (never touches a folder with files in it).
pub fn remove_empty(dirs: &[String]) -> (usize, Vec<(String, String)>) {
    let mut n = 0;
    let mut failed = Vec::new();
    for d in dirs {
        match fs::remove_dir(d) {
            Ok(_) => n += 1,
            Err(e) => failed.push((d.clone(), e.to_string())),
        }
    }
    (n, failed)
}

/// Paths that must never be deleted.
pub fn is_protected(p: &Path) -> bool {
    let Ok(c) = fs::canonicalize(p) else { return true };
    if c.parent().is_none() || c.components().count() <= 2 {
        return true; // drive or top-level folder
    }
    let s = c.display().to_string().to_lowercase().replace('/', "\\");
    let s = s.trim_start_matches(r"\\?\").to_string();
    const BAD: &[&str] = &[r"c:\windows", r"c:\program files", r"c:\program files (x86)", r"c:\programdata"];
    if BAD.iter().any(|b| s == *b || s.starts_with(&format!("{b}\\"))) {
        return true;
    }
    if let Some(h) = dirs::home_dir().and_then(|h| fs::canonicalize(h).ok()) {
        if c == h {
            return true;
        }
    }
    false
}

/// Moves files / folders to the Recycle Bin.
pub fn recycle(paths: &[String]) -> (usize, Vec<(String, String)>) {
    let mut n = 0;
    let mut failed = Vec::new();
    for p in paths {
        let pb = PathBuf::from(p);
        if !pb.exists() {
            failed.push((p.clone(), "not found".into()));
            continue;
        }
        if is_protected(&pb) {
            failed.push((p.clone(), "protected".into()));
            continue;
        }
        match to_recycle_bin(&pb) {
            Ok(_) => n += 1,
            Err(e) => failed.push((p.clone(), e)),
        }
    }
    (n, failed)
}

#[cfg(windows)]
fn to_recycle_bin(p: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
    let abs = fs::canonicalize(p).map_err(|e| e.to_string())?;
    let s = abs.display().to_string();
    let s = s.trim_start_matches(r"\\?\");
    // double-NUL terminated list
    let mut w: Vec<u16> = std::ffi::OsStr::new(s).encode_wide().collect();
    w.push(0);
    w.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = w.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted != 0 {
        return Err(format!("recycle bin error {r}"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn to_recycle_bin(p: &Path) -> Result<(), String> {
    // freedesktop trash (good enough for tests / Linux builds)
    let base = dirs::data_dir().ok_or("no data dir")?.join("Trash");
    let files = base.join("files");
    fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    let dest = crate::security::unique_output(&files, &p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), &p.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), None);
    fs::rename(p, &dest).or_else(|_| {
        if p.is_dir() {
            Err("cannot move folder".to_string())
        } else {
            fs::copy(p, &dest).map_err(|e| e.to_string())?;
            fs::remove_file(p).map_err(|e| e.to_string())
        }
    })
    .map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ jobs

pub fn json<T: Serialize>(v: &T) -> Result<serde_json::Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

pub fn folder_task(root: PathBuf) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let r = folder_scan(&root, Some(ctx))?;
        Ok(TaskOutput { output: String::new(), bytes_out: 0, result: json(&r)? })
    }
}

pub fn dup_task(roots: Vec<PathBuf>, min_size: u64) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let r = duplicates(&roots, min_size, Some(ctx))?;
        Ok(TaskOutput { output: String::new(), bytes_out: 0, result: json(&r)? })
    }
}

pub fn compare_task(a: PathBuf, b: PathBuf) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let r = compare(&a, &b, Some(ctx))?;
        Ok(TaskOutput { output: String::new(), bytes_out: 0, result: json(&r)? })
    }
}

/// Strips metadata from a PDF or Office file into "name-clean.ext".
pub fn strip_task(src: PathBuf, output_dir: String, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        ctx.progress(0.1, "cleaning");
        let ext = crate::security::detect(&src).map(|d| d.real_ext).map_err(|e| e.to_string())?;
        let dest = crate::converters::image::output_path(&src, &output_dir, &default_dir, &ext, "-clean")?;
        let n = match ext.as_str() {
            "pdf" => strip_pdf_metadata(&src, &dest)?,
            "docx" | "xlsx" | "pptx" => strip_office_metadata(&src, &dest)?,
            other => return Err(format!("metadata_unsupported:{other}")),
        };
        Ok(TaskOutput { output: dest.display().to_string(), bytes_out: n, result: serde_json::json!({"files": [dest.display().to_string()]}) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_dups_rename_compare_empty() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("a/b/c")).unwrap();
        fs::create_dir_all(r.join("e1/e2")).unwrap();
        fs::write(r.join("one.txt"), "hello\nworld\n").unwrap();
        fs::write(r.join("a/two.txt"), "hello\nworld\n").unwrap();
        fs::write(r.join("a/b/big.bin"), vec![7u8; 200_000]).unwrap();
        fs::write(r.join("a/b/c/big2.bin"), vec![7u8; 200_000]).unwrap();
        let mut near = vec![7u8; 200_000];
        near[150_000] = 8;
        fs::write(r.join("near.bin"), &near).unwrap();

        let rep = folder_scan(r, None).unwrap();
        assert_eq!(rep.files, 5);
        assert_eq!(rep.total, 12 * 2 + 600_000);
        assert_eq!(rep.children[0].name, "a");

        let dup = duplicates(&[r.to_path_buf()], 1, None).unwrap();
        assert_eq!(dup.groups.len(), 2, "{dup:?}");
        assert_eq!(dup.wasted, 200_000 + 12);

        let cmp = compare(&r.join("a/b/big.bin"), &r.join("near.bin"), None).unwrap();
        assert!(!cmp.identical);
        assert_eq!(cmp.first_difference, Some(150_000));
        fs::write(r.join("two2.txt"), "hello\nthere\nworld\n").unwrap();
        let cmp = compare(&r.join("one.txt"), &r.join("two2.txt"), None).unwrap();
        assert_eq!((cmp.lines_added, cmp.lines_removed), (1, 0));
        assert!(compare(&r.join("one.txt"), &r.join("a/two.txt"), None).unwrap().identical);

        let empty = scan_empty(r, None).unwrap();
        assert_eq!(empty.len(), 2, "{empty:?}");
        assert!(empty[0].ends_with("e2"));
        let (n, _) = remove_empty(&empty);
        assert_eq!(n, 2);

        // rename with swap + conflicts
        let x = r.join("x.txt");
        let y = r.join("y.txt");
        fs::write(&x, "x").unwrap();
        fs::write(&y, "y").unwrap();
        let rule = RenameRule { pattern: "file_{n:2}".into(), start: 1, step: 1, ..Default::default() };
        let plans = rename_preview(&[x.clone(), y.clone()], &rule);
        assert_eq!(plans[0].to, r.join("file_01.txt").display().to_string());
        assert!(plans.iter().all(|p| p.problem.is_empty()));
        assert_eq!(rename_apply(&plans).renamed, 2);
        assert_eq!(fs::read_to_string(r.join("file_02.txt")).unwrap(), "y");
        // swap names
        let swap = vec![
            RenamePlan { from: r.join("file_01.txt").display().to_string(), to: r.join("file_02.txt").display().to_string(), problem: String::new() },
            RenamePlan { from: r.join("file_02.txt").display().to_string(), to: r.join("file_01.txt").display().to_string(), problem: String::new() },
        ];
        assert_eq!(rename_apply(&swap).renamed, 2);
        assert_eq!(fs::read_to_string(r.join("file_01.txt")).unwrap(), "y");
        // conflict with an existing file
        let rule = RenameRule { pattern: "one".into(), ..Default::default() };
        let plans = rename_preview(&[r.join("file_01.txt")], &rule);
        assert_eq!(plans[0].problem, "exists");
        let rule = RenameRule { pattern: "same".into(), ..Default::default() };
        let plans = rename_preview(&[r.join("file_01.txt"), r.join("file_02.txt")], &rule);
        assert!(plans.iter().all(|p| p.problem == "duplicate"));
        let rule = RenameRule { find: "FILE".into(), replace: "Pic".into(), case: "upper".into(), ..Default::default() };
        assert_eq!(new_name(&r.join("file_01.txt"), &rule, 0), "PIC_01.txt");
        assert_eq!(title_case("hello big world"), "Hello Big World");
    }

    #[test]
    fn protected_paths() {
        assert!(is_protected(Path::new("/")));
        assert!(is_protected(&dirs::home_dir().unwrap()));
        assert!(is_protected(Path::new("/definitely/not/here")));
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("f.txt");
        fs::write(&f, "x").unwrap();
        assert!(!is_protected(&f));
    }

    #[test]
    fn office_and_pdf_metadata() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("m.docx");
        {
            let mut z = zip::ZipWriter::new(fs::File::create(&src).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            use std::io::Write;
            z.start_file("docProps/core.xml", o).unwrap();
            z.write_all(br#"<?xml version="1.0"?><cp:coreProperties xmlns:cp="x" xmlns:dc="y"><dc:creator>Somchai</dc:creator></cp:coreProperties>"#).unwrap();
            z.start_file("word/document.xml", o).unwrap();
            z.write_all(b"<w:document/>").unwrap();
            z.finish().unwrap();
        }
        let m = read_metadata(&src, None).unwrap();
        assert!(m.iter().any(|i| i.value == "Somchai"), "{m:?}");
        let out = d.path().join("m-clean.docx");
        strip_office_metadata(&src, &out).unwrap();
        let m = read_metadata(&out, None).unwrap();
        assert!(!m.iter().any(|i| i.value == "Somchai"));
    }
}

// ------------------------------------------------------------------ split / join (keeps the original)

/// `file` -> `file.001`, `file.002` … next to it. The original stays.
pub fn split_keep(file: &Path, size: u64, ctx: Option<&JobCtx>) -> Result<Vec<PathBuf>, String> {
    use std::io::Write;
    let total = fs::metadata(file).map_err(|e| e.to_string())?.len();
    if size == 0 || total <= size {
        return Err("split_too_small".into());
    }
    let parts = total.div_ceil(size);
    if parts > 9999 {
        return Err("split_too_many".into());
    }
    let mut src = std::io::BufReader::new(fs::File::open(file).map_err(|e| e.to_string())?);
    let name = name_of(file);
    let mut out = Vec::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    for i in 1..=parts {
        let p = file.with_file_name(format!("{name}.{i:03}"));
        if p.exists() {
            return Err(format!("exists: {}", p.display()));
        }
        let mut w = std::io::BufWriter::new(fs::File::create(&p).map_err(|e| e.to_string())?);
        out.push(p);
        let mut left = size.min(total - done);
        while left > 0 {
            if let Some(c) = ctx {
                if c.is_cancelled() {
                    drop(w);
                    out.iter().for_each(|p| {
                        let _ = fs::remove_file(p);
                    });
                    return Err(crate::engine::jobs::CANCELLED.into());
                }
                c.progress(done as f32 / total as f32, "splitting");
            }
            let want = left.min(buf.len() as u64) as usize;
            let n = src.read(&mut buf[..want]).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            left -= n as u64;
            done += n as u64;
        }
        w.flush().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// `a.bin.001` + `a.bin.002` … -> `a.bin` (or `a (2).bin` if it exists).
pub fn join_parts(parts: &[PathBuf], ctx: Option<&JobCtx>) -> Result<PathBuf, String> {
    use std::io::Write;
    let first = parts.first().ok_or("not_a_volume")?;
    let base = name_of(first);
    let base = base.rsplit_once('.').map(|x| x.0.to_string()).ok_or("not_a_volume")?;
    let bp = Path::new(&base);
    let stem = bp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(base.clone());
    let ext = bp.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let dir = first.parent().map(Path::to_path_buf).unwrap_or_default();
    let dest = if ext.is_empty() { crate::security::unique_output(&dir, &stem, "joined", None) } else { crate::security::unique_output(&dir, &stem, &ext, None) };
    let total: u64 = parts.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
    let tmp = dest.with_file_name(format!("{}.part", name_of(&dest)));
    let mut w = std::io::BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
    let mut done = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    for p in parts {
        let mut r = fs::File::open(p).map_err(|e| e.to_string())?;
        loop {
            if let Some(c) = ctx {
                if c.is_cancelled() {
                    drop(w);
                    let _ = fs::remove_file(&tmp);
                    return Err(crate::engine::jobs::CANCELLED.into());
                }
                c.progress(done as f32 / total.max(1) as f32, "joining");
            }
            let n = r.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
        }
    }
    w.flush().map_err(|e| e.to_string())?;
    drop(w);
    fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

#[cfg(test)]
mod split_tests {
    use super::*;
    #[test]
    fn split_then_join_keeps_original() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("data.bin");
        let data: Vec<u8> = (0..2_500_000u32).map(|i| (i * 7 % 251) as u8).collect();
        fs::write(&f, &data).unwrap();
        let parts = split_keep(&f, 1_000_000, None).unwrap();
        assert_eq!(parts.len(), 3);
        assert!(f.exists());
        let vols = crate::converters::archive::volumes(&parts[0]).unwrap();
        let j = join_parts(&vols, None).unwrap();
        assert_eq!(j.file_name().unwrap(), "data (2).bin");
        assert_eq!(fs::read(&j).unwrap(), data);
    }
}

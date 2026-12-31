//! Input validation, real file-type detection and safe output paths.
//!
//! Rules enforced here (used by every converter):
//! * a file's type comes from its content (magic bytes), never from the extension alone
//! * outputs never overwrite an existing file and never the source file
//! * paths built from untrusted names (e.g. archive entries) cannot escape their base folder

use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    #[error("file not found: {0}")]
    NotFound(String),
    #[error("not a regular file: {0}")]
    NotAFile(String),
    #[error("file is empty: {0}")]
    Empty(String),
    #[error("file is larger than the limit ({limit} bytes): {path}")]
    TooLarge { path: String, limit: u64 },
    #[error("cannot read file: {0}")]
    Unreadable(String),
    #[error("unsafe path: {0}")]
    UnsafePath(String),
}

/// Broad family a file belongs to; decides which tool can open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Image,
    Document,
    Audio,
    Video,
    Archive,
    Model3d,
    Font,
    Executable,
    Text,
    Other,
}

#[derive(Debug, Clone, Serialize)]
pub struct Detected {
    /// MIME type from the content (e.g. "image/png"); "application/octet-stream" if unknown
    pub mime: String,
    /// Usual extension for the detected content (lower case, no dot), empty if unknown
    pub real_ext: String,
    /// Extension in the file name (lower case, no dot)
    pub name_ext: String,
    pub category: Category,
    /// true when the name's extension does not match the content (renamed / disguised file)
    pub mismatch: bool,
    /// Short human description, English (UI translates by mime/category)
    pub description: String,
}

pub const HEADER_LEN: usize = 8192;

pub fn read_header(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; HEADER_LEN];
    let mut n = 0;
    while n < buf.len() {
        let r = f.read(&mut buf[n..])?;
        if r == 0 {
            break;
        }
        n += r;
    }
    buf.truncate(n);
    Ok(buf)
}

/// Checks the file exists, is a regular readable file, not empty and under `max_bytes` (0 = no limit).
pub fn validate_input(path: &Path, max_bytes: u64) -> Result<u64, SecurityError> {
    let p = path.display().to_string();
    let meta = std::fs::metadata(path).map_err(|_| SecurityError::NotFound(p.clone()))?;
    if !meta.is_file() {
        return Err(SecurityError::NotAFile(p));
    }
    if meta.len() == 0 {
        return Err(SecurityError::Empty(p));
    }
    if max_bytes > 0 && meta.len() > max_bytes {
        return Err(SecurityError::TooLarge { path: p, limit: max_bytes });
    }
    File::open(path).map_err(|_| SecurityError::Unreadable(p))?;
    Ok(meta.len())
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Extensions that mean the same content type (so "jpeg" vs "jpg" is not a mismatch).
fn same_family(a: &str, b: &str) -> bool {
    const GROUPS: &[&[&str]] = &[
        &["jpg", "jpeg", "jpe", "jfif"],
        &["tif", "tiff"],
        &["htm", "html"],
        &["heic", "heif"],
        &["mpg", "mpeg"],
        &["mp4", "m4v", "m4a", "mov", "3gp", "3g2"], // ISO-BMFF family; brand sniffing is approximate
        &["ogg", "oga", "ogv", "opus"],
        &["mkv", "webm"],
        &["gz", "tgz"],
        &["yml", "yaml"],
        &["md", "markdown", "txt", "text", "log", "csv", "tsv", "ini", "cfg"],
        &["docx", "xlsx", "pptx", "zip", "epub", "odt", "ods", "odp", "3mf", "jar", "apk"],
        &["doc", "xls", "ppt", "msi", "msg"],
        &["exe", "dll", "sys", "scr"],
        &["ts", "mts", "m2ts"],
        &["glb"],
    ];
    a == b || GROUPS.iter().any(|g| g.contains(&a) && g.contains(&b))
}

fn category_for(mime: &str, ext: &str) -> Category {
    let m = mime;
    if m.starts_with("image/") {
        return Category::Image;
    }
    if m.starts_with("audio/") {
        return Category::Audio;
    }
    if m.starts_with("video/") {
        return Category::Video;
    }
    if m.starts_with("font/") || m.contains("font") {
        return Category::Font;
    }
    if m.starts_with("model/") {
        return Category::Model3d;
    }
    match ext {
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "rtf" | "odt" | "ods" | "odp" | "epub" => Category::Document,
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "cab" | "iso" | "zst" => Category::Archive,
        "exe" | "dll" | "msi" | "elf" | "so" | "dylib" => Category::Executable,
        "obj" | "stl" | "fbx" | "glb" | "gltf" | "ply" | "3mf" | "dae" | "blend" => Category::Model3d,
        "txt" | "md" | "csv" | "json" | "xml" | "html" | "yaml" | "yml" | "svg" | "css" | "js" | "log" => Category::Text,
        _ => Category::Other,
    }
}

/// Content-based detection of text formats infer does not cover.
fn sniff_text(buf: &[u8]) -> Option<(&'static str, &'static str)> {
    let s = match std::str::from_utf8(buf) {
        Ok(s) => s,
        // the header may cut a multi-byte character in half at the very end
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => std::str::from_utf8(&buf[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    if s.chars().take(4096).any(|c| c == '\0') {
        return None;
    }
    let t = s.trim_start_matches('\u{feff}').trim_start();
    let low: String = t.chars().take(512).collect::<String>().to_ascii_lowercase();
    if low.starts_with("<svg") || (low.starts_with("<?xml") && low.contains("<svg")) {
        return Some(("image/svg+xml", "svg"));
    }
    if low.starts_with("<!doctype html") || low.starts_with("<html") {
        return Some(("text/html", "html"));
    }
    if low.starts_with("<?xml") || (low.starts_with('<') && low.contains("</")) {
        return Some(("application/xml", "xml"));
    }
    if low.starts_with("{\\rtf") {
        return Some(("application/rtf", "rtf"));
    }
    if (t.starts_with('{') || t.starts_with('[')) && looks_like_json(t) {
        return Some(("application/json", "json"));
    }
    if low.starts_with("solid ") && low.contains("facet") {
        return Some(("model/stl", "stl"));
    }
    if low.starts_with("ply\n") || low.starts_with("ply\r\n") {
        return Some(("model/ply", "ply"));
    }
    if low.lines().take(20).any(|l| l.starts_with("v ") || l.starts_with("vn ") || l.starts_with("mtllib")) && low.lines().take(40).any(|l| l.starts_with("v ")) {
        return Some(("model/obj", "obj"));
    }
    Some(("text/plain", "txt"))
}

fn looks_like_json(t: &str) -> bool {
    let first = t.chars().next().unwrap_or(' ');
    let rest = t[1..].trim_start();
    match first {
        '{' => rest.starts_with('"') || rest.starts_with('}'),
        '[' => rest.starts_with(['{', '[', '"', ']']) || rest.starts_with(|c: char| c.is_ascii_digit() || c == '-') || rest.starts_with("true") || rest.starts_with("false") || rest.starts_with("null"),
        _ => false,
    }
}

/// Detects what a file really is from its first bytes.
pub fn detect(path: &Path) -> std::io::Result<Detected> {
    let buf = read_header(path)?;
    let d = detect_bytes(&buf, &ext_of(path));
    // ISO 9660 keeps its signature at 32 KB, beyond the normal header read
    if d.real_ext.is_empty() || d.real_ext == "txt" {
        use std::io::{Seek, SeekFrom};
        let mut f = File::open(path)?;
        let mut sig = [0u8; 5];
        if f.seek(SeekFrom::Start(0x8001)).is_ok() && f.read_exact(&mut sig).is_ok() && &sig == b"CD001" {
            return Ok(detect_bytes_with("application/x-iso9660-image", "iso", &ext_of(path)));
        }
    }
    Ok(d)
}

fn detect_bytes_with(mime: &str, real: &str, name_ext: &str) -> Detected {
    let name_ext = name_ext.to_ascii_lowercase();
    Detected {
        mime: mime.into(),
        real_ext: real.into(),
        mismatch: !name_ext.is_empty() && !same_family(real, &name_ext),
        category: category_for(mime, real),
        description: describe(mime, real),
        name_ext,
    }
}

pub fn detect_bytes(buf: &[u8], name_ext: &str) -> Detected {
    let name_ext = name_ext.to_ascii_lowercase();
    let (mime, real_ext) = if let Some(k) = infer::get(buf) {
        (k.mime_type().to_string(), k.extension().to_string())
    } else if let Some((m, e)) = extra_magic(buf) {
        (m.to_string(), e.to_string())
    } else if let Some((m, e)) = sniff_text(buf) {
        (m.to_string(), e.to_string())
    } else {
        ("application/octet-stream".to_string(), String::new())
    };
    // OOXML/ODF/EPUB are zips: refine from the zip's first entry name
    let (mime, real_ext) = refine_zip(buf, mime, real_ext);
    // plain text: any text-ish extension is fine (csv, md, ini...)
    let text_ok = real_ext == "txt" && matches!(name_ext.as_str(), "txt" | "md" | "markdown" | "csv" | "tsv" | "log" | "ini" | "cfg" | "conf" | "yaml" | "yml" | "toml" | "css" | "js" | "ts" | "py" | "rs" | "bat" | "ps1" | "sh" | "srt" | "vtt" | "ass" | "json" | "xml" | "html" | "htm" | "sql" | "env" | "gitignore" | "");
    let mismatch = !real_ext.is_empty() && !name_ext.is_empty() && !text_ok && !same_family(&real_ext, &name_ext);
    let category = category_for(&mime, if real_ext.is_empty() { &name_ext } else { &real_ext });
    let description = describe(&mime, &real_ext);
    Detected { mime, real_ext, name_ext, category, mismatch, description }
}

/// Signatures `infer` does not know.
fn extra_magic(buf: &[u8]) -> Option<(&'static str, &'static str)> {
    let b = buf;
    if b.starts_with(b"glTF") {
        return Some(("model/gltf-binary", "glb"));
    }
    if b.starts_with(b"Kaydara FBX Binary") {
        return Some(("model/fbx", "fbx"));
    }
    if b.starts_with(b"BLENDER") {
        return Some(("application/x-blender", "blend"));
    }
    if b.starts_with(b"DDS ") {
        return Some(("image/vnd-ms.dds", "dds"));
    }
    if b.starts_with(b"#?RADIANCE") || b.starts_with(b"#?RGBE") {
        return Some(("image/vnd.radiance", "hdr"));
    }
    if b.starts_with(&[0x76, 0x2f, 0x31, 0x01]) {
        return Some(("image/x-exr", "exr"));
    }
    if b.starts_with(b"MThd") {
        return Some(("audio/midi", "mid"));
    }
    if b.starts_with(b"#!AMR") {
        return Some(("audio/amr", "amr"));
    }
    if b.starts_with(b"MSCF") {
        return Some(("application/vnd.ms-cab-compressed", "cab"));
    }
    if b.len() > 0x8006 && &b[0x8001..0x8006] == b"CD001" {
        return Some(("application/x-iso9660-image", "iso"));
    }
    // binary STL: 80-byte header + u32 triangle count, size = 84 + 50*n (can't verify size from header alone)
    None
}

fn refine_zip(buf: &[u8], mime: String, ext: String) -> (String, String) {
    if ext != "zip" {
        return (mime, ext);
    }
    // local file header: name at offset 30, length at 26
    if buf.len() > 30 {
        let n = u16::from_le_bytes([buf[26], buf[27]]) as usize;
        let name = String::from_utf8_lossy(&buf[30..(30 + n).min(buf.len())]).to_string();
        if name == "mimetype" {
            let extra = u16::from_le_bytes([buf[28], buf[29]]) as usize;
            let start = 30 + n + extra;
            let body = String::from_utf8_lossy(&buf[start.min(buf.len())..(start + 60).min(buf.len())]).to_string();
            for (m, e) in [
                ("application/epub+zip", "epub"),
                ("application/vnd.oasis.opendocument.text", "odt"),
                ("application/vnd.oasis.opendocument.spreadsheet", "ods"),
                ("application/vnd.oasis.opendocument.presentation", "odp"),
            ] {
                if body.starts_with(m) {
                    return (m.to_string(), e.to_string());
                }
            }
        }
        let hay = String::from_utf8_lossy(buf);
        if hay.contains("word/") {
            return ("application/vnd.openxmlformats-officedocument.wordprocessingml.document".into(), "docx".into());
        }
        if hay.contains("xl/") {
            return ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".into(), "xlsx".into());
        }
        if hay.contains("ppt/") {
            return ("application/vnd.openxmlformats-officedocument.presentationml.presentation".into(), "pptx".into());
        }
        if hay.contains("3D/3dmodel.model") {
            return ("model/3mf".into(), "3mf".into());
        }
    }
    (mime, ext)
}

fn describe(mime: &str, ext: &str) -> String {
    if ext.is_empty() {
        return "Unknown binary data".into();
    }
    format!("{} ({})", ext.to_ascii_uppercase(), mime)
}

/// Joins an untrusted relative path (e.g. an archive entry) onto `base`, refusing anything that
/// would land outside `base` (`..`, absolute paths, drive prefixes).
pub fn safe_join(base: &Path, untrusted: &str) -> Result<PathBuf, SecurityError> {
    let norm = untrusted.replace('\\', "/");
    let rel = Path::new(&norm);
    let mut out = base.to_path_buf();
    for c in rel.components() {
        match c {
            Component::Normal(p) => {
                let s = p.to_string_lossy();
                if s.contains(':') {
                    return Err(SecurityError::UnsafePath(untrusted.into()));
                }
                out.push(p)
            }
            Component::CurDir => {}
            _ => return Err(SecurityError::UnsafePath(untrusted.into())),
        }
    }
    if out == base {
        return Err(SecurityError::UnsafePath(untrusted.into()));
    }
    Ok(out)
}

/// Characters Windows does not allow in file names.
pub fn clean_file_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    let upper = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if s.is_empty() || RESERVED.contains(&upper.as_str()) {
        s = format!("_{s}");
    }
    s
}

/// An output path in `dir` named `stem.ext` that does not exist yet and is not `source`
/// ("name (2).ext", "name (3).ext", ... when taken).
pub fn unique_output(dir: &Path, stem: &str, ext: &str, source: Option<&Path>) -> PathBuf {
    let stem = clean_file_name(stem);
    let ext = ext.trim_start_matches('.');
    let make = |i: u32| {
        let name = if i == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({i}).{ext}") };
        dir.join(name)
    };
    let same = |p: &Path| source.map(|s| same_file(s, p)).unwrap_or(false);
    let mut i = 1;
    loop {
        let p = make(i);
        if !p.exists() && !same(&p) {
            return p;
        }
        i += 1;
    }
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_by_content_not_name() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        let d = detect_bytes(&png, "jpg");
        assert_eq!(d.real_ext, "png");
        assert_eq!(d.category, Category::Image);
        assert!(d.mismatch);
        assert!(!detect_bytes(&png, "png").mismatch);
    }

    #[test]
    fn jpeg_family_is_not_mismatch() {
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0];
        assert!(!detect_bytes(&jpg, "jpeg").mismatch);
        assert!(!detect_bytes(&jpg, "jpg").mismatch);
    }

    #[test]
    fn text_formats() {
        assert_eq!(detect_bytes(br#"{"a": 1}"#, "json").real_ext, "json");
        assert_eq!(detect_bytes(b"<svg xmlns='x'></svg>", "svg").real_ext, "svg");
        assert_eq!(detect_bytes(b"a,b\n1,2\n", "csv").category, Category::Text);
        assert!(!detect_bytes(b"a,b\n1,2\n", "csv").mismatch);
        assert_eq!(detect_bytes("สวัสดี ภาษาไทย".as_bytes(), "txt").real_ext, "txt");
    }

    #[test]
    fn exe_disguised_as_pdf_is_flagged() {
        let mut exe = b"MZ\x90\x00".to_vec();
        exe.resize(256, 0);
        let d = detect_bytes(&exe, "pdf");
        assert!(d.mismatch, "{d:?}");
    }

    #[test]
    fn safe_join_blocks_traversal() {
        let base = Path::new("/tmp/out");
        assert!(safe_join(base, "a/b.txt").is_ok());
        assert!(safe_join(base, "../evil.txt").is_err());
        assert!(safe_join(base, "a/../../evil.txt").is_err());
        assert!(safe_join(base, "/etc/passwd").is_err());
        assert!(safe_join(base, "C:\\Windows\\x.dll").is_err());
        assert!(safe_join(base, "..\\x").is_err());
    }

    #[test]
    fn unique_output_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photo.png");
        std::fs::write(&src, b"x").unwrap();
        let out = unique_output(dir.path(), "photo", "png", Some(&src));
        assert_eq!(out.file_name().unwrap(), "photo (2).png");
        let out2 = unique_output(dir.path(), "photo", "webp", Some(&src));
        assert_eq!(out2.file_name().unwrap(), "photo.webp");
    }

    #[test]
    fn clean_names() {
        assert_eq!(clean_file_name("a:b?c"), "a_b_c");
        assert_eq!(clean_file_name("CON"), "_CON");
        assert_eq!(clean_file_name("name. "), "name");
    }

    #[test]
    fn validate_rejects_empty_and_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let e = dir.path().join("e.txt");
        std::fs::write(&e, b"").unwrap();
        assert!(matches!(validate_input(&e, 0), Err(SecurityError::Empty(_))));
        assert!(matches!(validate_input(dir.path(), 0), Err(SecurityError::NotAFile(_))));
        let f = dir.path().join("f.txt");
        std::fs::write(&f, b"12345").unwrap();
        assert_eq!(validate_input(&f, 0).unwrap(), 5);
        assert!(matches!(validate_input(&f, 3), Err(SecurityError::TooLarge { .. })));
    }
}

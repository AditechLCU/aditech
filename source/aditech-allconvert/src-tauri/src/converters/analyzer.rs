//! File Analyzer: real type (from content), size, timestamps, MD5/SHA-1/SHA-256 (streamed, cancellable),
//! image dimensions and a structural integrity check for common formats.

use crate::engine::jobs::{JobCtx, TaskOutput};
use crate::security;
use md5::Md5;
use serde::Serialize;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Integrity {
    /// structure looks complete
    Ok,
    /// file is cut short or its structure is broken
    Damaged,
    /// no structural check exists for this type
    Unchecked,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub detected: security::Detected,
    pub modified: i64,
    pub created: i64,
    pub readonly: bool,
    pub hidden: bool,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub integrity: Integrity,
    /// machine-readable reason when damaged (UI translates)
    pub integrity_note: String,
}

const CHUNK: usize = 1 << 20;

pub fn analyze(path: &Path, max_bytes: u64, ctx: Option<&JobCtx>) -> Result<Analysis, String> {
    let size = security::validate_input(path, max_bytes).map_err(|e| e.to_string())?;
    let detected = security::detect(path).map_err(|e| format!("read error: {e}"))?;
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let ms = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);

    // hashes, streamed in 1 MB chunks so huge files never sit in RAM
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let (mut h5, mut h1, mut h256) = (Md5::new(), Sha1::new(), Sha256::new());
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    loop {
        if let Some(c) = ctx {
            c.check()?;
        }
        let n = f.read(&mut buf).map_err(|e| format!("read error: {e}"))?;
        if n == 0 {
            break;
        }
        h5.update(&buf[..n]);
        h1.update(&buf[..n]);
        h256.update(&buf[..n]);
        done += n as u64;
        if let Some(c) = ctx {
            c.progress(0.05 + 0.9 * (done as f32 / size.max(1) as f32), "hashing");
        }
    }
    let header = security::read_header(path).map_err(|e| e.to_string())?;
    let (width, height) = image_size(&header).map(|(w, h)| (Some(w), Some(h))).unwrap_or((None, None));
    let (integrity, integrity_note) = check_integrity(path, &detected.real_ext, size);
    Ok(Analysis {
        path: path.display().to_string(),
        name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        size,
        detected,
        modified: ms(meta.modified()),
        created: ms(meta.created()),
        readonly: meta.permissions().readonly(),
        hidden: is_hidden(path, &meta),
        md5: hex::encode(h5.finalize()),
        sha1: hex::encode(h1.finalize()),
        sha256: hex::encode(h256.finalize()),
        width,
        height,
        integrity,
        integrity_note,
    })
}

#[allow(unused_variables)]
fn is_hidden(path: &Path, meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        return meta.file_attributes() & 0x2 != 0;
    }
    #[cfg(not(windows))]
    path.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false)
}

fn tail(path: &Path, n: u64) -> Vec<u8> {
    let Ok(mut f) = File::open(path) else { return vec![] };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(n);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return vec![];
    }
    let mut v = Vec::new();
    let _ = f.read_to_end(&mut v);
    v
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Cheap structural checks: does the file end the way its format requires?
pub fn check_integrity(path: &Path, ext: &str, size: u64) -> (Integrity, String) {
    let ok = (Integrity::Ok, String::new());
    let bad = |why: &str| (Integrity::Damaged, why.to_string());
    match ext {
        "png" => {
            let t = tail(path, 12);
            if t.len() == 12 && &t[4..8] == b"IEND" { ok } else { bad("png_no_iend") }
        }
        "jpg" => {
            let t = tail(path, 4096);
            // trailing padding after EOI is common; EOI must exist near the end
            if contains(&t, &[0xFF, 0xD9]) { ok } else { bad("jpeg_no_eoi") }
        }
        "gif" => {
            let t = tail(path, 16);
            if t.iter().rev().take(16).any(|&b| b == 0x3B) { ok } else { bad("gif_no_trailer") }
        }
        "pdf" => {
            let t = tail(path, 2048);
            if contains(&t, b"%%EOF") { ok } else { bad("pdf_no_eof") }
        }
        "zip" | "docx" | "xlsx" | "pptx" | "epub" | "odt" | "ods" | "odp" | "3mf" | "jar" | "apk" => {
            let t = tail(path, 66_000);
            if contains(&t, &[0x50, 0x4B, 0x05, 0x06]) || contains(&t, &[0x50, 0x4B, 0x06, 0x06]) { ok } else { bad("zip_no_central_directory") }
        }
        "webp" | "wav" | "avi" => {
            // RIFF: declared size + 8 must fit in the file
            let h = security::read_header(path).unwrap_or_default();
            if h.len() >= 8 {
                let declared = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64 + 8;
                if declared <= size + 1 { ok } else { bad("riff_truncated") }
            } else {
                bad("riff_truncated")
            }
        }
        "bmp" => {
            let h = security::read_header(path).unwrap_or_default();
            if h.len() >= 6 {
                let declared = u32::from_le_bytes([h[2], h[3], h[4], h[5]]) as u64;
                if declared == 0 || declared <= size { ok } else { bad("bmp_truncated") }
            } else {
                bad("bmp_truncated")
            }
        }
        "glb" => {
            let h = security::read_header(path).unwrap_or_default();
            if h.len() >= 12 {
                let declared = u32::from_le_bytes([h[8], h[9], h[10], h[11]]) as u64;
                if declared <= size { ok } else { bad("glb_truncated") }
            } else {
                bad("glb_truncated")
            }
        }
        "json" => {
            if size > 64 * 1024 * 1024 {
                return (Integrity::Unchecked, String::new());
            }
            match std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
                Some(_) => ok,
                None => bad("json_invalid"),
            }
        }
        _ => (Integrity::Unchecked, String::new()),
    }
}

/// Pixel size from the header for PNG, GIF, BMP, WebP and JPEG.
pub fn image_size(b: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]));
    let le16 = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as u32);
    let le32 = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if b.starts_with(b"BM") {
        return Some((le32(18)?, (le32(22)? as i32).unsigned_abs()));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        match b.get(12..16)? {
            b"VP8X" => return Some((1 + (le32(24)? & 0xFFFFFF), 1 + (le32(27)? & 0xFFFFFF))),
            b"VP8L" => {
                let v = le32(21)?;
                return Some((1 + (v & 0x3FFF), 1 + ((v >> 14) & 0x3FFF)));
            }
            b"VP8 " => return Some((le16(26)? & 0x3FFF, le16(28)? & 0x3FFF)),
            _ => return None,
        }
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = b[i + 1];
            let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            // SOF0..SOF15 except DHT(C4), JPG(C8), DAC(CC)
            if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
                let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
                let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
                return Some((w, h));
            }
            i += 2 + len;
        }
    }
    None
}

/// The job wrapper used by the queue.
pub fn task(path: std::path::PathBuf, max_bytes: u64) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        ctx.progress(0.01, "reading");
        let a = analyze(&path, max_bytes, Some(ctx))?;
        ctx.progress(1.0, "done");
        Ok(TaskOutput { output: String::new(), bytes_out: 0, result: serde_json::to_value(&a).map_err(|e| e.to_string())? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_1x1() -> Vec<u8> {
        // valid 1x1 transparent PNG
        hex::decode("89504e470d0a1a0a0000000d4948445200000001000000010806000000\
1f15c4890000000d49444154789c6360000002000001e221bc330000000049454e44ae426082").unwrap()
    }

    #[test]
    fn analyzes_png_with_known_hashes() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("pixel.png");
        std::fs::write(&p, png_1x1()).unwrap();
        let a = analyze(&p, 0, None).unwrap();
        assert_eq!(a.detected.real_ext, "png");
        assert_eq!((a.width, a.height), (Some(1), Some(1)));
        assert_eq!(a.integrity, Integrity::Ok);
        let data = png_1x1();
        assert_eq!(a.sha256, hex::encode(Sha256::digest(&data)));
        assert_eq!(a.md5, hex::encode(Md5::digest(&data)));
    }

    #[test]
    fn truncated_png_is_damaged() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("cut.png");
        let v = png_1x1();
        std::fs::write(&p, &v[..v.len() - 10]).unwrap();
        let a = analyze(&p, 0, None).unwrap();
        assert_eq!(a.integrity, Integrity::Damaged);
        assert_eq!(a.integrity_note, "png_no_iend");
    }

    #[test]
    fn known_sha256_of_abc() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("abc.txt");
        std::fs::write(&p, b"abc").unwrap();
        let a = analyze(&p, 0, None).unwrap();
        assert_eq!(a.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(a.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(a.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(a.integrity, Integrity::Unchecked);
    }

    #[test]
    fn broken_json_and_zip() {
        let d = tempfile::tempdir().unwrap();
        let j = d.path().join("x.json");
        std::fs::write(&j, br#"{"a": [1, 2"#).unwrap();
        assert_eq!(check_integrity(&j, "json", 11).0, Integrity::Damaged);
        let z = d.path().join("x.zip");
        std::fs::write(&z, b"PK\x03\x04garbage-without-end").unwrap();
        assert_eq!(check_integrity(&z, "zip", 23).0, Integrity::Damaged);
    }

    #[test]
    fn jpeg_dimensions() {
        // SOI, APP0(len 16), SOF0(len 17) with h=480 w=640
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        b.extend_from_slice(&[0; 14]);
        b.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x03]);
        b.extend_from_slice(&[0; 20]);
        assert_eq!(image_size(&b), Some((640, 480)));
    }
}

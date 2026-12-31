//! Apple disk images (UDIF .dmg): reads the HFS+/APFS partition out of BaseSystem.dmg so it can be
//! written to a USB drive that Intel Macs boot from.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine as _;

#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    kind: u32,
    sectors: u64,
    offset: u64,
    length: u64,
}

pub struct Partition {
    pub name: String,
    pub apfs: bool,
    pub bytes: u64,
    chunks: Vec<Chunk>,
    base: u64,
}

fn be64(b: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(b[at..at + 8].try_into().unwrap())
}
fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

/// Parses one "mish" block table.
fn mish(data: &[u8]) -> Result<(u64, u64, Vec<Chunk>), String> {
    if data.len() < 204 || &data[0..4] != b"mish" {
        return Err("bad mish".into());
    }
    let count = be64(data, 16);
    let data_offset = be64(data, 24);
    let n = be32(data, 200) as usize;
    let mut chunks = Vec::with_capacity(n);
    for i in 0..n {
        let c = 204 + i * 40;
        if c + 40 > data.len() {
            return Err("short mish".into());
        }
        let kind = be32(data, c);
        if kind == 0xFFFF_FFFF {
            break;
        }
        if kind == 0x7FFF_FFFE {
            continue;
        }
        chunks.push(Chunk { kind, sectors: be64(data, c + 16), offset: be64(data, c + 24), length: be64(data, c + 32) });
    }
    Ok((count, data_offset, chunks))
}

/// Pulls (name, base64 data) pairs out of the blkx array of the property list.
fn blkx(xml: &str) -> Vec<(String, Vec<u8>)> {
    let Some(start) = xml.find("<key>blkx</key>") else { return vec![] };
    let rest = &xml[start..];
    let end = rest.find("</array>").unwrap_or(rest.len());
    let arr = &rest[..end];
    let mut out = vec![];
    for d in arr.split("<dict>").skip(1) {
        let get = |key: &str, tag: &str| -> Option<String> {
            let k = d.find(&format!("<key>{key}</key>"))?;
            let after = &d[k..];
            let s = after.find(&format!("<{tag}>"))? + tag.len() + 2;
            let e = after[s..].find(&format!("</{tag}>"))?;
            Some(after[s..s + e].to_string())
        };
        let name = get("Name", "string").or_else(|| get("CFName", "string")).unwrap_or_default();
        if let Some(data) = get("Data", "data") {
            let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(clean) {
                out.push((name.replace("&amp;", "&"), bytes));
            }
        }
    }
    out
}

pub fn is_dmg(p: &Path) -> bool {
    let Ok(mut f) = File::open(p) else { return false };
    let Ok(len) = f.seek(SeekFrom::End(0)) else { return false };
    if len < 512 {
        return false;
    }
    let mut k = [0u8; 4];
    f.seek(SeekFrom::Start(len - 512)).is_ok() && f.read_exact(&mut k).is_ok() && &k == b"koly"
}

/// Finds the macOS partition (HFS+ or APFS) in a .dmg.
pub fn open(p: &Path) -> Result<Partition, String> {
    let mut f = File::open(p).map_err(|e| e.to_string())?;
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut koly = [0u8; 512];
    f.seek(SeekFrom::Start(len.saturating_sub(512))).map_err(|e| e.to_string())?;
    f.read_exact(&mut koly).map_err(|e| e.to_string())?;
    if &koly[0..4] != b"koly" {
        return Err(crate::i18n::t("ไม่ใช่ไฟล์ .dmg ของ Apple").to_string());
    }
    let data_fork = be64(&koly, 0x18);
    let xml_off = be64(&koly, 0xD8);
    let xml_len = be64(&koly, 0xE0) as usize;
    let mut xml = vec![0u8; xml_len];
    f.seek(SeekFrom::Start(xml_off)).map_err(|e| e.to_string())?;
    f.read_exact(&mut xml).map_err(|e| e.to_string())?;
    let xml = String::from_utf8_lossy(&xml);
    for (name, data) in blkx(&xml) {
        let apfs = name.contains("Apple_APFS");
        if !(apfs || name.contains("Apple_HFS")) {
            continue;
        }
        let (count, data_offset, chunks) = mish(&data)?;
        return Ok(Partition { name, apfs, bytes: count * 512, chunks, base: data_fork + data_offset });
    }
    Err(crate::i18n::t("ไม่พบพาร์ทิชัน macOS ในไฟล์ .dmg").to_string())
}

/// Streams the unpacked partition, chunk by chunk.
pub struct PartReader {
    file: File,
    chunks: std::vec::IntoIter<Chunk>,
    base: u64,
    buf: Vec<u8>,
    pos: usize,
    pub consumed: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Partition {
    pub fn reader(&self, p: &Path) -> io::Result<PartReader> {
        Ok(PartReader { file: File::open(p)?, chunks: self.chunks.clone().into_iter(), base: self.base, buf: vec![], pos: 0, consumed: Default::default() })
    }
}

fn unpack(kind: u32, src: &[u8], out_len: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(out_len);
    match kind {
        0x0000_0001 => out.extend_from_slice(src),
        0x8000_0005 => {
            flate2::read::ZlibDecoder::new(src).read_to_end(&mut out)?;
        }
        0x8000_0006 => {
            bzip2::read::BzDecoder::new(src).read_to_end(&mut out)?;
        }
        0x8000_0007 => {
            lzfse_rust::decode_bytes(src, &mut out).map_err(|e| io::Error::other(format!("lzfse: {e:?}")))?;
        }
        0x8000_0008 => {
            let stream = xz2::stream::Stream::new_auto_decoder(u64::MAX, 0).map_err(io::Error::other)?;
            xz2::read::XzDecoder::new_stream(src, stream).read_to_end(&mut out)?;
        }
        other => return Err(io::Error::other(format!("unsupported dmg chunk type {other:#x}"))),
    }
    out.resize(out_len, 0);
    Ok(out)
}

impl Read for PartReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.pos >= self.buf.len() {
            let Some(c) = self.chunks.next() else { return Ok(0) };
            let len = (c.sectors * 512) as usize;
            self.buf = match c.kind {
                0x0000_0000 | 0x0000_0002 => vec![0u8; len],
                kind => {
                    let mut src = vec![0u8; c.length as usize];
                    self.file.seek(SeekFrom::Start(self.base + c.offset))?;
                    self.file.read_exact(&mut src)?;
                    self.consumed.fetch_add(c.length, std::sync::atomic::Ordering::Relaxed);
                    unpack(kind, &src, len)?
                }
            };
            self.pos = 0;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// A tiny UDIF file: zlib chunk, zero chunk, raw chunk.
    pub fn make_dmg(path: &Path) -> Vec<u8> {
        let a = vec![0x41u8; 1024];
        let b = vec![0u8; 512];
        let c: Vec<u8> = (0..512).map(|i| i as u8).collect();
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&a).unwrap();
        let za = z.finish().unwrap();
        let mut data = za.clone();
        data.extend_from_slice(&c);
        let mut m = vec![0u8; 204];
        m[0..4].copy_from_slice(b"mish");
        m[16..24].copy_from_slice(&4u64.to_be_bytes());
        m[200..204].copy_from_slice(&4u32.to_be_bytes());
        let mut chunk = |kind: u32, sector: u64, sectors: u64, off: u64, len: u64| {
            let mut e = vec![0u8; 40];
            e[0..4].copy_from_slice(&kind.to_be_bytes());
            e[8..16].copy_from_slice(&sector.to_be_bytes());
            e[16..24].copy_from_slice(&sectors.to_be_bytes());
            e[24..32].copy_from_slice(&off.to_be_bytes());
            e[32..40].copy_from_slice(&len.to_be_bytes());
            m.extend_from_slice(&e);
        };
        chunk(0x8000_0005, 0, 2, 0, za.len() as u64);
        chunk(0x0000_0000, 2, 1, 0, 0);
        chunk(0x0000_0001, 3, 1, za.len() as u64, 512);
        chunk(0xFFFF_FFFF, 4, 0, 0, 0);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&m);
        let xml = format!("<plist><dict><key>resource-fork</key><dict><key>blkx</key><array><dict><key>Data</key><data>\n{b64}\n</data><key>Name</key><string>disk image (Apple_HFS : 2)</string></dict></array></dict></dict></plist>");
        let mut file = data.clone();
        let xml_off = file.len() as u64;
        file.extend_from_slice(xml.as_bytes());
        let mut koly = vec![0u8; 512];
        koly[0..4].copy_from_slice(b"koly");
        koly[0xD8..0xE0].copy_from_slice(&xml_off.to_be_bytes());
        koly[0xE0..0xE8].copy_from_slice(&(xml.len() as u64).to_be_bytes());
        file.extend_from_slice(&koly);
        std::fs::write(path, file).unwrap();
        [a, b, c].concat()
    }

    #[test]
    fn read_partition() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("BaseSystem.dmg");
        let want = make_dmg(&p);
        assert!(is_dmg(&p));
        let part = open(&p).unwrap();
        assert!(!part.apfs);
        assert_eq!(part.bytes, 2048);
        let mut got = vec![];
        part.reader(&p).unwrap().read_to_end(&mut got).unwrap();
        assert_eq!(got, want);
    }
}

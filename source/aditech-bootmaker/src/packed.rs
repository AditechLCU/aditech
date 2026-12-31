//! Compressed disk images (.img.xz, .img.gz, .img.bz2, .zip) are unpacked on the fly while writing,
//! like Raspberry Pi Imager and balenaEtcher do. Progress follows the compressed bytes read.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pack {
    None,
    Gz,
    Xz,
    Bz2,
    Zip,
}

impl Pack {
    pub fn name(self) -> &'static str {
        match self {
            Pack::None => "",
            Pack::Gz => "gzip",
            Pack::Xz => "xz",
            Pack::Bz2 => "bzip2",
            Pack::Zip => "zip",
        }
    }
}

pub fn detect_head(h: &[u8]) -> Pack {
    if h.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0]) {
        Pack::Xz
    } else if h.starts_with(&[0x1F, 0x8B]) {
        Pack::Gz
    } else if h.starts_with(b"BZh") && h.len() > 3 && (b'1'..=b'9').contains(&h[3]) {
        Pack::Bz2
    } else if h.starts_with(b"PK\x03\x04") {
        Pack::Zip
    } else {
        Pack::None
    }
}

pub fn detect(p: &Path) -> Pack {
    let mut h = [0u8; 8];
    match File::open(p).and_then(|mut f| f.read(&mut h)) {
        Ok(n) => detect_head(&h[..n]),
        Err(_) => Pack::None,
    }
}

/// Counts bytes read from the underlying (compressed) file.
struct Counting<R> {
    inner: R,
    n: Arc<AtomicU64>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let k = self.inner.read(b)?;
        self.n.fetch_add(k as u64, Ordering::Relaxed);
        Ok(k)
    }
}

pub struct Opened {
    pub reader: Box<dyn Read + Send>,
    /// compressed bytes consumed so far
    pub consumed: Arc<AtomicU64>,
    /// compressed size (for progress)
    pub total: u64,
    /// unpacked size when known
    pub size: Option<u64>,
}

/// The disk image inside a zip: the biggest .img / .bin / .iso / .raw entry.
fn zip_entry(p: &Path) -> io::Result<(u64, u64, u64, bool)> {
    let f = File::open(p)?;
    let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(io::Error::other)?;
    let mut best: Option<(u64, u64, u64, bool)> = None;
    for i in 0..z.len() {
        let e = z.by_index_raw(i).map_err(io::Error::other)?;
        // an odd name must not hide the other files
        let Ok(name) = e.name().map(|n| n.to_ascii_lowercase()) else { continue };
        if e.is_dir() || !(name.ends_with(".img") || name.ends_with(".bin") || name.ends_with(".iso") || name.ends_with(".raw")) {
            continue;
        }
        let deflate = match e.compression() {
            zip::CompressionMethod::Stored => false,
            zip::CompressionMethod::Deflated => true,
            _ => continue,
        };
        if best.map(|b| e.size() > b.2).unwrap_or(true) {
            let Some(start) = e.data_start() else { continue };
            best = Some((start, e.compressed_size(), e.size(), deflate));
        }
    }
    best.ok_or_else(|| io::Error::other(crate::i18n::t("ไม่พบไฟล์อิมเมจ (.img / .bin / .iso) ในไฟล์ zip")))
}

pub fn open(p: &Path) -> io::Result<Opened> {
    let consumed = Arc::new(AtomicU64::new(0));
    let total = std::fs::metadata(p)?.len();
    let pack = detect(p);
    if pack == Pack::Zip {
        let (start, csize, size, deflate) = zip_entry(p)?;
        let mut f = File::open(p)?;
        f.seek(SeekFrom::Start(start))?;
        let raw = Counting { inner: BufReader::with_capacity(1 << 20, f.take(csize)), n: consumed.clone() };
        let reader: Box<dyn Read + Send> = if deflate { Box::new(flate2::read::DeflateDecoder::new(raw)) } else { Box::new(raw) };
        return Ok(Opened { reader, consumed, total: csize, size: Some(size) });
    }
    let raw = Counting { inner: BufReader::with_capacity(1 << 20, File::open(p)?), n: consumed.clone() };
    let (reader, size): (Box<dyn Read + Send>, Option<u64>) = match pack {
        Pack::None => (Box::new(raw), Some(total)),
        Pack::Gz => (Box::new(flate2::read::MultiGzDecoder::new(raw)), None),
        Pack::Xz => (Box::new(xz2::read::XzDecoder::new_multi_decoder(raw)), None),
        Pack::Bz2 => (Box::new(bzip2::read::MultiBzDecoder::new(raw)), None),
        Pack::Zip => unreachable!(),
    };
    Ok(Opened { reader, consumed, total, size })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn data() -> Vec<u8> {
        (0..300_000u32).flat_map(|i| (i % 977).to_le_bytes()).collect()
    }

    fn roundtrip(p: &Path, want: &[u8]) {
        let mut o = open(p).unwrap();
        let mut out = vec![];
        o.reader.read_to_end(&mut out).unwrap();
        assert_eq!(out, want);
        assert_eq!(o.consumed.load(Ordering::Relaxed), o.total);
    }

    #[test]
    fn formats() {
        let d = tempfile::tempdir().unwrap();
        let src = data();
        let raw = d.path().join("a.img");
        std::fs::write(&raw, &src).unwrap();
        assert_eq!(detect(&raw), Pack::None);
        roundtrip(&raw, &src);

        let gz = d.path().join("a.img.gz");
        let mut e = flate2::write::GzEncoder::new(File::create(&gz).unwrap(), flate2::Compression::fast());
        e.write_all(&src).unwrap();
        e.finish().unwrap();
        assert_eq!(detect(&gz), Pack::Gz);
        roundtrip(&gz, &src);

        let xz = d.path().join("a.img.xz");
        let mut e = xz2::write::XzEncoder::new(File::create(&xz).unwrap(), 1);
        e.write_all(&src).unwrap();
        e.finish().unwrap();
        assert_eq!(detect(&xz), Pack::Xz);
        roundtrip(&xz, &src);

        let bz = d.path().join("a.img.bz2");
        let mut e = bzip2::write::BzEncoder::new(File::create(&bz).unwrap(), bzip2::Compression::fast());
        e.write_all(&src).unwrap();
        e.finish().unwrap();
        assert_eq!(detect(&bz), Pack::Bz2);
        roundtrip(&bz, &src);

        let zp = d.path().join("a.zip");
        let mut z = zip::ZipWriter::new(File::create(&zp).unwrap());
        z.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"hello").unwrap();
        z.start_file("chromeos_recovery.bin", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        z.write_all(&src).unwrap();
        z.finish().unwrap();
        assert_eq!(detect(&zp), Pack::Zip);
        let o = open(&zp).unwrap();
        assert_eq!(o.size, Some(src.len() as u64));
        roundtrip(&zp, &src);
    }
}

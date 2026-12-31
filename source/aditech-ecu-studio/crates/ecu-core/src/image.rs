//! The flat memory picture of an ECU file.

use std::path::Path;

use crate::{formats, Error, Result};

/// Largest memory span we load (ECU flash files are usually 256 KB – 8 MB).
pub const MAX_SPAN: u64 = 64 << 20;

/// File format an image was read from (and is written back as).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Bin,
    IntelHex,
    SRecord,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Bin => "BIN",
            Format::IntelHex => "Intel HEX",
            Format::SRecord => "Motorola S-record",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Bin => "bin",
            Format::IntelHex => "hex",
            Format::SRecord => "s19",
        }
    }
}

/// A range of memory that the file really contains (HEX and S-record files can have gaps).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Segment {
    /// absolute start address
    pub start: u64,
    pub len: u64,
}

/// Flat memory picture: `data[i]` is the byte at address `base + i`.
/// Gaps between segments are filled with `fill` (0xFF, like erased flash).
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub format: Format,
    pub base: u64,
    pub data: Vec<u8>,
    pub segments: Vec<Segment>,
    pub fill: u8,
}

impl Image {
    /// A plain binary image starting at address 0.
    pub fn from_bin(data: Vec<u8>) -> Image {
        let len = data.len() as u64;
        Image { format: Format::Bin, base: 0, data, segments: vec![Segment { start: 0, len }], fill: 0xFF }
    }

    /// Builds a flat image from (address, bytes) records.
    pub fn from_records(format: Format, records: Vec<(u64, Vec<u8>)>) -> Result<Image> {
        let mut records: Vec<_> = records.into_iter().filter(|(_, d)| !d.is_empty()).collect();
        if records.is_empty() {
            return Err(Error::Empty);
        }
        records.sort_by_key(|(a, _)| *a);
        let base = records[0].0;
        let end = records.iter().map(|(a, d)| a + d.len() as u64).max().unwrap();
        let span = end - base;
        if span > MAX_SPAN {
            return Err(Error::TooLarge(span));
        }
        let mut data = vec![0xFFu8; span as usize];
        let mut segments: Vec<Segment> = vec![];
        for (addr, bytes) in &records {
            let at = (addr - base) as usize;
            data[at..at + bytes.len()].copy_from_slice(bytes);
            match segments.last_mut() {
                Some(s) if s.start + s.len >= *addr => {
                    let e = (s.start + s.len).max(addr + bytes.len() as u64);
                    s.len = e - s.start;
                }
                _ => segments.push(Segment { start: *addr, len: bytes.len() as u64 }),
            }
        }
        Ok(Image { format, base, data, segments, fill: 0xFF })
    }

    /// Reads a file and detects its format from the content.
    pub fn open(path: &Path) -> Result<Image> {
        let meta = std::fs::metadata(path)?;
        if meta.len() > MAX_SPAN * 3 {
            return Err(Error::TooLarge(meta.len()));
        }
        let bytes = std::fs::read(path)?;
        Self::parse(&bytes)
    }

    /// Detects the format of `bytes` and parses it.
    pub fn parse(bytes: &[u8]) -> Result<Image> {
        if bytes.is_empty() {
            return Err(Error::Empty);
        }
        match formats::detect(bytes) {
            Format::IntelHex => formats::ihex::parse(bytes),
            Format::SRecord => formats::srec::parse(bytes),
            Format::Bin => Ok(Image::from_bin(bytes.to_vec())),
        }
    }

    /// The file bytes in this image's format.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_format(self.format)
    }

    /// The file bytes in any format (BIN writes the whole flat span).
    pub fn to_format(&self, f: Format) -> Vec<u8> {
        match f {
            Format::Bin => self.data.clone(),
            Format::IntelHex => formats::ihex::write(self),
            Format::SRecord => formats::srec::write(self),
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Last address + 1.
    pub fn end(&self) -> u64 {
        self.base + self.data.len() as u64
    }

    /// Index into `data` for an absolute address.
    pub fn offset_of(&self, addr: u64) -> Option<usize> {
        (addr >= self.base && addr < self.end()).then(|| (addr - self.base) as usize)
    }

    /// Bytes that the file really contains (not gap filler).
    pub fn real_bytes(&self) -> u64 {
        self.segments.iter().map(|s| s.len).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_merge_and_gaps() {
        let img = Image::from_records(Format::IntelHex, vec![(0x1010, vec![3, 4]), (0x1000, vec![1, 2]), (0x1002, vec![9])]).unwrap();
        assert_eq!(img.base, 0x1000);
        assert_eq!(img.segments, vec![Segment { start: 0x1000, len: 3 }, Segment { start: 0x1010, len: 2 }]);
        assert_eq!(img.data.len(), 0x12);
        assert_eq!(img.data[3], 0xFF);
        assert_eq!(img.offset_of(0x1011), Some(0x11));
        assert_eq!(img.real_bytes(), 5);
        assert!(Image::from_records(Format::IntelHex, vec![(0, vec![1]), (MAX_SPAN + 5, vec![1])]).is_err());
    }
}

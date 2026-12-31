//! Intel HEX (record types 00–05).

use std::fmt::Write as _;

use super::hex_bytes;
use crate::{Error, Format, Image, Result};

pub fn parse(bytes: &[u8]) -> Result<Image> {
    let text = String::from_utf8_lossy(bytes);
    let mut upper: u64 = 0;
    let mut records = vec![];
    let mut ended = false;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let l = raw.trim();
        if l.is_empty() {
            continue;
        }
        if ended {
            break;
        }
        let Some(body) = l.strip_prefix(':') else {
            return Err(Error::Parse { line, msg: "a record must start with ':'".into() });
        };
        let b = hex_bytes(body, line)?;
        if b.len() < 5 || b.len() != b[0] as usize + 5 {
            return Err(Error::Parse { line, msg: "wrong record length".into() });
        }
        if b.iter().fold(0u8, |a, x| a.wrapping_add(*x)) != 0 {
            return Err(Error::Parse { line, msg: "record checksum is wrong".into() });
        }
        let n = b[0] as usize;
        let addr = u16::from_be_bytes([b[1], b[2]]) as u64;
        let data = &b[4..4 + n];
        match b[3] {
            0x00 => records.push((upper + addr, data.to_vec())),
            0x01 => ended = true,
            0x02 if n == 2 => upper = (u16::from_be_bytes([data[0], data[1]]) as u64) << 4,
            0x04 if n == 2 => upper = (u16::from_be_bytes([data[0], data[1]]) as u64) << 16,
            0x03 | 0x05 => {}
            t => return Err(Error::Parse { line, msg: format!("unknown record type {t:02X}") }),
        }
    }
    Image::from_records(Format::IntelHex, records)
}

fn record(out: &mut String, kind: u8, addr: u16, data: &[u8]) {
    let mut sum = data.len() as u8;
    sum = sum.wrapping_add((addr >> 8) as u8).wrapping_add(addr as u8).wrapping_add(kind);
    let _ = write!(out, ":{:02X}{:04X}{:02X}", data.len(), addr, kind);
    for b in data {
        let _ = write!(out, "{b:02X}");
        sum = sum.wrapping_add(*b);
    }
    let _ = writeln!(out, "{:02X}", sum.wrapping_neg());
}

/// Writes only the segments the image really contains, 16 bytes per line.
pub fn write(img: &Image) -> Vec<u8> {
    let mut out = String::new();
    let mut upper: Option<u64> = None;
    for seg in &img.segments {
        let mut addr = seg.start;
        let end = seg.start + seg.len;
        while addr < end {
            let hi = addr >> 16;
            if upper != Some(hi) {
                record(&mut out, 0x04, 0, &(hi as u16).to_be_bytes());
                upper = Some(hi);
            }
            // a line never crosses a 64 KB boundary
            let n = (end - addr).min(16).min(0x10000 - (addr & 0xFFFF));
            let at = (addr - img.base) as usize;
            record(&mut out, 0x00, addr as u16, &img.data[at..at + n as usize]);
            addr += n;
        }
    }
    record(&mut out, 0x01, 0, &[]);
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_file() {
        let f = b":020000040800F2\n:10000000000102030405060708090A0B0C0D0E0F78\n:00000001FF\n";
        let img = parse(f).unwrap();
        assert_eq!(img.base, 0x0800_0000);
        assert_eq!(img.data, (0u8..16).collect::<Vec<_>>());
        assert_eq!(write(&img), f.to_vec());
    }

    #[test]
    fn round_trip_with_gap_and_64k_cross() {
        let a: Vec<u8> = (0..40u8).collect();
        let img = Image::from_records(Format::IntelHex, vec![(0xFFF0, a.clone()), (0x2_0000, vec![7; 5])]).unwrap();
        let back = parse(&write(&img)).unwrap();
        assert_eq!(back, img);
    }

    #[test]
    fn bad_checksum() {
        assert!(matches!(parse(b":0100000001FF\n"), Err(Error::Parse { line: 1, .. })));
    }
}

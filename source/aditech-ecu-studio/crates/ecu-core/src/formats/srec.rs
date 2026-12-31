//! Motorola S-record (S0–S9).

use std::fmt::Write as _;

use super::hex_bytes;
use crate::{Error, Format, Image, Result};

pub fn parse(bytes: &[u8]) -> Result<Image> {
    let text = String::from_utf8_lossy(bytes);
    let mut records = vec![];
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let l = raw.trim();
        if l.is_empty() {
            continue;
        }
        if l.len() < 4 || !(l.starts_with('S') || l.starts_with('s')) {
            return Err(Error::Parse { line, msg: "a record must start with 'S'".into() });
        }
        let kind = l.as_bytes()[1];
        let b = hex_bytes(&l[2..], line)?;
        if b.is_empty() || b.len() != b[0] as usize + 1 {
            return Err(Error::Parse { line, msg: "wrong record length".into() });
        }
        let sum = b[..b.len() - 1].iter().fold(0u8, |a, x| a.wrapping_add(*x));
        if !sum != b[b.len() - 1] {
            return Err(Error::Parse { line, msg: "record checksum is wrong".into() });
        }
        let alen = match kind {
            b'1' | b'9' | b'5' | b'0' => 2,
            b'2' | b'8' | b'6' => 3,
            b'3' | b'7' => 4,
            _ => return Err(Error::Parse { line, msg: format!("unknown record type S{}", kind as char) }),
        };
        if b.len() < 2 + alen {
            return Err(Error::Parse { line, msg: "record too short".into() });
        }
        if matches!(kind, b'1' | b'2' | b'3') {
            let addr = b[1..1 + alen].iter().fold(0u64, |a, x| (a << 8) | *x as u64);
            records.push((addr, b[1 + alen..b.len() - 1].to_vec()));
        }
    }
    Image::from_records(Format::SRecord, records)
}

fn record(out: &mut String, kind: u8, alen: usize, addr: u64, data: &[u8]) {
    let count = (alen + data.len() + 1) as u8;
    let mut sum = count;
    let _ = write!(out, "S{}{:02X}", kind, count);
    for i in (0..alen).rev() {
        let b = (addr >> (i * 8)) as u8;
        sum = sum.wrapping_add(b);
        let _ = write!(out, "{b:02X}");
    }
    for b in data {
        sum = sum.wrapping_add(*b);
        let _ = write!(out, "{b:02X}");
    }
    let _ = writeln!(out, "{:02X}", !sum);
}

/// Writes S1/S2/S3 records (the smallest that fits the addresses), 16 bytes per line.
pub fn write(img: &Image) -> Vec<u8> {
    let top = img.segments.iter().map(|s| s.start + s.len).max().unwrap_or(0);
    let (kind, alen, term) = if top > 0x100_0000 { (3, 4, 7) } else if top > 0x1_0000 { (2, 3, 8) } else { (1, 2, 9) };
    let mut out = String::new();
    record(&mut out, 0, 2, 0, b"Aditech ECU Studio");
    for seg in &img.segments {
        let mut addr = seg.start;
        let end = seg.start + seg.len;
        while addr < end {
            let n = (end - addr).min(16);
            let at = (addr - img.base) as usize;
            record(&mut out, kind, alen, addr, &img.data[at..at + n as usize]);
            addr += n;
        }
    }
    record(&mut out, term, alen, 0, &[]);
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_records() {
        // classic example from the S-record format description
        let f = b"S00F000068656C6C6F202020202000003C\nS11F00007C0802A6900100049421FFF07C6C1B787C8C23783C6000003863000026\nS5030001FB\nS9030000FC\n";
        let img = parse(f).unwrap();
        assert_eq!(img.base, 0);
        assert_eq!(img.data.len(), 28);
        assert_eq!(&img.data[..4], &[0x7C, 0x08, 0x02, 0xA6]);
    }

    #[test]
    fn round_trip_all_sizes() {
        for base in [0x100u64, 0x8_0000, 0x8000_0000] {
            let img = Image::from_records(Format::SRecord, vec![(base, (0..50u8).collect()), (base + 0x200, vec![1, 2, 3])]).unwrap();
            assert_eq!(parse(&write(&img)).unwrap(), img);
        }
    }

    #[test]
    fn bad_checksum() {
        assert!(parse(b"S1050000010200\n").is_err());
    }
}

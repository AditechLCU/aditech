//! Generic, documented checksum algorithms over an address range.
//!
//! Manufacturer-specific checksum schemes are NOT built in: they are usually undocumented,
//! and a wrong "fix" makes an ECU refuse its software. The user describes the checksum
//! (algorithm, range, where it is stored); we only compute and compare what was described.

use crate::{Error, Image, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Algorithm {
    Sum8,
    Sum16Be,
    Sum16Le,
    Sum32Be,
    Sum32Le,
    Xor8,
    /// CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF
    Crc16Ccitt,
    /// CRC-16/ARC: poly 0x8005 reflected, init 0
    Crc16Arc,
    /// CRC-32 (IEEE 802.3, zip)
    Crc32,
}

pub const ALGORITHMS: [Algorithm; 9] = [
    Algorithm::Sum8,
    Algorithm::Sum16Be,
    Algorithm::Sum16Le,
    Algorithm::Sum32Be,
    Algorithm::Sum32Le,
    Algorithm::Xor8,
    Algorithm::Crc16Ccitt,
    Algorithm::Crc16Arc,
    Algorithm::Crc32,
];

impl Algorithm {
    pub fn name(self) -> &'static str {
        match self {
            Algorithm::Sum8 => "Sum 8-bit",
            Algorithm::Sum16Be => "Sum 16-bit words (big-endian)",
            Algorithm::Sum16Le => "Sum 16-bit words (little-endian)",
            Algorithm::Sum32Be => "Sum 32-bit words (big-endian)",
            Algorithm::Sum32Le => "Sum 32-bit words (little-endian)",
            Algorithm::Xor8 => "XOR 8-bit",
            Algorithm::Crc16Ccitt => "CRC-16/CCITT-FALSE",
            Algorithm::Crc16Arc => "CRC-16/ARC",
            Algorithm::Crc32 => "CRC-32",
        }
    }

    /// Result width in bytes.
    pub fn width(self) -> usize {
        match self {
            Algorithm::Sum8 | Algorithm::Xor8 => 1,
            Algorithm::Sum16Be | Algorithm::Sum16Le | Algorithm::Crc16Ccitt | Algorithm::Crc16Arc => 2,
            Algorithm::Sum32Be | Algorithm::Sum32Le | Algorithm::Crc32 => 4,
        }
    }
}

/// What is done to the result before it is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Finish {
    None,
    /// bitwise NOT
    OnesComplement,
    /// negation, so that the sum including the stored value is 0
    TwosComplement,
}

/// A checksum described by the user (or by an imported definition file).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spec {
    pub name: String,
    pub algorithm: Algorithm,
    /// absolute start address
    pub start: u64,
    /// absolute end address, exclusive
    pub end: u64,
    /// absolute address of the stored value
    pub store_at: u64,
    pub big_endian: bool,
    pub finish: Finish,
    /// leave the stored value's own bytes out of the calculation
    pub skip_store: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Match { value: u64 },
    Mismatch { stored: u64, computed: u64 },
}

fn crc16_ccitt(data: impl Iterator<Item = u8>) -> u64 {
    let mut crc: u16 = 0xFFFF;
    for b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc as u64
}

fn crc16_arc(data: impl Iterator<Item = u8>) -> u64 {
    let mut crc: u16 = 0;
    for b in data {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    crc as u64
}

fn words(bytes: &[u8], size: usize, big: bool) -> u64 {
    let mut sum: u64 = 0;
    for chunk in bytes.chunks(size) {
        let mut w = [0u8; 8];
        w[..chunk.len()].copy_from_slice(chunk);
        let v = if big {
            w[..size].iter().fold(0u64, |a, x| (a << 8) | *x as u64)
        } else {
            w[..size].iter().rev().fold(0u64, |a, x| (a << 8) | *x as u64)
        };
        sum = sum.wrapping_add(v);
    }
    sum
}

/// Raw algorithm over bytes (no finish step).
pub fn raw(alg: Algorithm, bytes: &[u8]) -> u64 {
    let mask = mask(alg.width());
    let v = match alg {
        Algorithm::Sum8 => bytes.iter().fold(0u64, |a, b| a.wrapping_add(*b as u64)),
        Algorithm::Xor8 => bytes.iter().fold(0u64, |a, b| a ^ *b as u64),
        Algorithm::Sum16Be => words(bytes, 2, true),
        Algorithm::Sum16Le => words(bytes, 2, false),
        Algorithm::Sum32Be => words(bytes, 4, true),
        Algorithm::Sum32Le => words(bytes, 4, false),
        Algorithm::Crc16Ccitt => crc16_ccitt(bytes.iter().copied()),
        Algorithm::Crc16Arc => crc16_arc(bytes.iter().copied()),
        Algorithm::Crc32 => crc32fast::hash(bytes) as u64,
    };
    v & mask
}

fn mask(width: usize) -> u64 {
    if width >= 8 {
        u64::MAX
    } else {
        (1u64 << (width * 8)) - 1
    }
}

fn range(img: &Image, s: &Spec) -> Result<(usize, usize, usize)> {
    let w = s.algorithm.width();
    let (Some(a), Some(st)) = (img.offset_of(s.start), img.offset_of(s.store_at)) else {
        return Err(Error::Other("checksum address is outside the file".into()));
    };
    let b = (s.end.saturating_sub(img.base) as usize).min(img.data.len());
    if s.end <= s.start || b <= a || st + w > img.data.len() {
        return Err(Error::Other("checksum range is not valid".into()));
    }
    Ok((a, b, st))
}

/// The value this checksum should have.
pub fn compute(img: &Image, s: &Spec) -> Result<u64> {
    let (a, b, st) = range(img, s)?;
    let w = s.algorithm.width();
    let bytes: std::borrow::Cow<[u8]> = if s.skip_store && st < b && st + w > a {
        let mut v = img.data[a..b].to_vec();
        for i in st.max(a)..(st + w).min(b) {
            v[i - a] = 0;
        }
        v.into()
    } else {
        img.data[a..b].into()
    };
    let v = raw(s.algorithm, &bytes);
    let m = mask(w);
    Ok(match s.finish {
        Finish::None => v,
        Finish::OnesComplement => !v & m,
        Finish::TwosComplement => v.wrapping_neg() & m,
    })
}

/// The value stored in the file.
pub fn stored(img: &Image, s: &Spec) -> Result<u64> {
    let (_, _, st) = range(img, s)?;
    let bytes = &img.data[st..st + s.algorithm.width()];
    Ok(if s.big_endian {
        bytes.iter().fold(0u64, |a, x| (a << 8) | *x as u64)
    } else {
        bytes.iter().rev().fold(0u64, |a, x| (a << 8) | *x as u64)
    })
}

pub fn check(img: &Image, s: &Spec) -> Result<Outcome> {
    let (stored, computed) = (stored(img, s)?, compute(img, s)?);
    Ok(if stored == computed { Outcome::Match { value: stored } } else { Outcome::Mismatch { stored, computed } })
}

/// Writes the computed value. The caller must have asked the user first.
pub fn fix(img: &mut Image, s: &Spec) -> Result<u64> {
    let v = compute(img, s)?;
    let (_, _, st) = range(img, s)?;
    let w = s.algorithm.width();
    for i in 0..w {
        let shift = if s.big_endian { (w - 1 - i) * 8 } else { i * 8 };
        img.data[st + i] = (v >> shift) as u8;
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_values() {
        let d = b"123456789";
        assert_eq!(raw(Algorithm::Crc16Ccitt, d), 0x29B1);
        assert_eq!(raw(Algorithm::Crc16Arc, d), 0xBB3D);
        assert_eq!(raw(Algorithm::Crc32, d), 0xCBF4_3926);
        assert_eq!(raw(Algorithm::Sum8, d), 0xDD);
        assert_eq!(raw(Algorithm::Sum16Be, &[0x12, 0x34, 0x01]), 0x1334);
        assert_eq!(raw(Algorithm::Sum16Le, &[0x12, 0x34, 0x01]), 0x3413);
        assert_eq!(raw(Algorithm::Xor8, &[1, 2, 4]), 7);
    }

    #[test]
    fn fix_then_match() {
        let mut img = Image::from_bin((0..64u8).collect());
        let s = Spec { name: "main".into(), algorithm: Algorithm::Sum16Be, start: 0, end: 64, store_at: 60, big_endian: true, finish: Finish::TwosComplement, skip_store: true };
        assert!(matches!(check(&img, &s).unwrap(), Outcome::Mismatch { .. }));
        let v = fix(&mut img, &s).unwrap();
        assert_eq!(check(&img, &s).unwrap(), Outcome::Match { value: v });
        // with two's complement, the 16-bit sum over the range is 0 again
        let mut z = img.data.clone();
        z[60..62].copy_from_slice(&[0, 0]);
        assert_eq!((raw(Algorithm::Sum16Be, &z) + v) & 0xFFFF, 0);
        let bad = Spec { store_at: 100, ..s };
        assert!(check(&img, &bad).is_err());
    }
}

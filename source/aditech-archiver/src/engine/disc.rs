//! Reads the file systems of disc images: UDF (Windows install discs) and ISO 9660 with
//! Joliet or Rock Ridge names.

use super::{Fail, Res};
use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};

const SEC: u64 = 2048;
const HOLE: u64 = u64::MAX;
const MAX_FILES: usize = 1_000_000;

#[derive(Debug, Clone, Default)]
pub struct DiscFile {
    pub name: String,
    pub size: u64,
    pub dir: bool,
    pub modified: Option<i64>,
    /// (offset in the image, length); HOLE = zeros
    pub extents: Vec<(u64, u64)>,
}

fn at<R: Read + Seek>(r: &mut R, off: u64, len: usize) -> Res<Vec<u8>> {
    if len > 256 << 20 { return Err(Fail::Damaged("ISO".into())); }
    r.seek(SeekFrom::Start(off))?;
    let mut b = Vec::new();
    r.take(len as u64).read_to_end(&mut b)?;
    if b.len() < len { return Err(Fail::Damaged("ISO".into())); }
    Ok(b)
}
fn u16l(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32l(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}
fn when(y: i32, mo: u8, d: u8, h: u8, mi: u8, s: u8, quarter_or_min: i32) -> Option<i64> {
    let t = chrono::NaiveDate::from_ymd_opt(y, mo as u32, d as u32)?.and_hms_opt(h as u32, mi as u32, s as u32)?;
    Some(t.and_utc().timestamp() - quarter_or_min as i64 * 60)
}

pub fn files<R: Read + Seek>(r: &mut R) -> Res<Vec<DiscFile>> {
    match udf(r) {
        Ok(v) if !v.is_empty() => Ok(v),
        Err(Fail::Io(e)) => Err(Fail::Io(e)),
        _ => iso(r),
    }
}

/// The content of one file.
pub struct DiscRead<'a, R> {
    r: &'a mut R,
    ext: &'a [(u64, u64)],
    i: usize,
    pos: u64,
    left: u64,
}
impl<'a, R: Read + Seek> DiscRead<'a, R> {
    pub fn new(r: &'a mut R, f: &'a DiscFile) -> Self {
        DiscRead { r, ext: &f.extents, i: 0, pos: 0, left: f.size }
    }
}
impl<R: Read + Seek> Read for DiscRead<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while let Some(&(off, len)) = self.ext.get(self.i) {
            if self.pos >= len { self.i += 1; self.pos = 0; continue; }
            let n = (buf.len() as u64).min(len - self.pos).min(self.left) as usize;
            if n == 0 { return Ok(0); }
            let k = if off == HOLE { buf[..n].fill(0); n } else {
                self.r.seek(SeekFrom::Start(off + self.pos))?;
                self.r.read(&mut buf[..n])?
            };
            if k == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
            self.pos += k as u64;
            self.left -= k as u64;
            return Ok(k);
        }
        if self.left > 0 { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(0) }
    }
}

// ------------------------------------------------------------------ ISO 9660

fn iso<R: Read + Seek>(r: &mut R) -> Res<Vec<DiscFile>> {
    let mut root: Option<(u32, u32, bool)> = None;
    for i in 16..64 {
        let vd = at(r, i * SEC, 2048)?;
        if &vd[1..6] != b"CD001" { break; }
        let (lba, len) = (u32l(&vd, 158), u32l(&vd, 166));
        match vd[0] {
            1 if root.is_none() => root = Some((lba, len, false)),
            2 if vd[88] == 0x25 && vd[89] == 0x2F && matches!(vd[90], 0x40 | 0x43 | 0x45) => root = Some((lba, len, true)),
            255 => break,
            _ => {}
        }
    }
    let (lba, len, joliet) = root.ok_or_else(|| Fail::Unsupported("ISO".into()))?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut todo = vec![(lba, len, String::new())];
    while let Some((lba, len, pre)) = todo.pop() {
        if !seen.insert(lba) || out.len() > MAX_FILES { continue; }
        let d = at(r, lba as u64 * SEC, len as usize)?;
        let mut i = 0;
        let mut more = false;
        while i < d.len() {
            let n = d[i] as usize;
            if n == 0 { i = (i / 2048 + 1) * 2048; continue; }
            if n < 34 || i + n > d.len() { break; }
            let e = &d[i..i + n];
            i += n;
            let nl = e[32] as usize;
            let raw = &e[33..(33 + nl).min(n)];
            if nl == 1 && raw[0] < 2 { continue; }
            let (off, size, flags) = (u32l(e, 2) as u64 * SEC, u32l(e, 10) as u64, e[25]);
            // a file over 4 GB is several records with the same name
            if more {
                if let Some(l) = out.last_mut() {
                    let l: &mut DiscFile = l;
                    l.extents.push((off, size));
                    l.size += size;
                }
                more = flags & 0x80 != 0;
                continue;
            }
            more = flags & 0x80 != 0;
            let mut name = if joliet {
                String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
            } else {
                let susp = &e[(33 + nl + (nl + 1) % 2).min(n)..];
                rock_ridge(susp).unwrap_or_else(|| String::from_utf8_lossy(raw).into_owned())
            };
            if let Some(k) = name.rfind(';') { name.truncate(k); }
            let name = format!("{pre}{}", name.trim_end_matches('.'));
            let dir = flags & 2 != 0;
            if dir { todo.push((u32l(e, 2), size as u32, format!("{name}/"))); }
            let t = &e[18..25];
            out.push(DiscFile { name, size: if dir { 0 } else { size }, dir, modified: when(1900 + t[0] as i32, t[1], t[2], t[3], t[4], t[5], t[6] as i8 as i32 * 15), extents: if dir { vec![] } else { vec![(off, size)] } });
        }
    }
    Ok(out)
}

/// The real name in the "NM" fields of a Rock Ridge record.
fn rock_ridge(mut s: &[u8]) -> Option<String> {
    let mut name: Option<Vec<u8>> = None;
    while s.len() >= 5 {
        let n = s[2] as usize;
        if n < 4 || n > s.len() { break; }
        if &s[..2] == b"NM" && s[4] & 6 == 0 { name.get_or_insert_default().extend_from_slice(&s[5..n]); }
        s = &s[n..];
    }
    name.map(|n| String::from_utf8_lossy(&n).into_owned())
}

// ------------------------------------------------------------------ UDF

enum Part {
    /// first byte of the partition
    Plain(u64),
    /// directories live in a file of their own (UDF 2.50)
    Meta(Vec<(u64, u64)>),
}
struct Udf {
    parts: Vec<Part>,
}
struct Node {
    dir: bool,
    size: u64,
    modified: Option<i64>,
    extents: Vec<(u64, u64)>,
}

impl Udf {
    fn offset(&self, part: u16, block: u32) -> Option<u64> {
        match self.parts.get(part as usize)? {
            Part::Plain(o) => Some(o + block as u64 * SEC),
            Part::Meta(x) => {
                let mut want = block as u64 * SEC;
                for (o, l) in x {
                    if want < *l { return Some(o + want); }
                    want -= l;
                }
                None
            }
        }
    }

    fn node<R: Read + Seek>(&self, r: &mut R, part: u16, block: u32) -> Res<Node> {
        let bad = || Fail::Damaged("UDF".into());
        let off = self.offset(part, block).ok_or_else(bad)?;
        let b = at(r, off, 2048)?;
        let (tag, t, ea, ad, data) = match u16l(&b, 0) {
            261 => (261, 84, u32l(&b, 168), u32l(&b, 172), 176),
            266 => (266, 92, u32l(&b, 208), u32l(&b, 212), 216),
            _ => return Err(bad()),
        };
        let _ = tag;
        let size = u64::from_le_bytes(b[56..64].try_into().unwrap());
        let start = data + ea as usize;
        let mut ads = b.get(start..start + ad as usize).ok_or_else(bad)?.to_vec();
        let kind = u16l(&b, 34) & 7;
        let mut extents = Vec::new();
        if kind == 3 {
            extents.push((off + start as u64, size));
        } else {
            let step = if kind == 0 { 8 } else { 16 };
            let mut total = 0u64;
            let mut i = 0;
            let mut hops = 0;
            while i + step <= ads.len() && total < size {
                let (len, blk) = (u32l(&ads, i), u32l(&ads, i + 4));
                let p = if kind == 0 { part } else { u16l(&ads, i + 8) };
                i += step;
                let (how, len) = (len >> 30, (len & 0x3FFF_FFFF) as u64);
                if len == 0 { break; }
                if how == 3 {
                    // the list goes on in another block
                    hops += 1;
                    if hops > 10_000 { return Err(bad()); }
                    let c = at(r, self.offset(p, blk).ok_or_else(bad)?, len.min(1 << 20) as usize)?;
                    let n = u32l(&c, 20) as usize;
                    ads = c.get(24..24 + n).ok_or_else(bad)?.to_vec();
                    i = 0;
                    continue;
                }
                let o = if how == 0 { self.offset(p, blk).ok_or_else(bad)? } else { HOLE };
                extents.push((o, len));
                total += len;
            }
        }
        // timestamp: zone in minutes in the low 12 bits, then year … second
        let z = (((u16l(&b, t) & 0xFFF) << 4) as i16 >> 4) as i32;
        let modified = when(u16l(&b, t + 2) as i32, b[t + 4], b[t + 5], b[t + 6], b[t + 7], b[t + 8], if z == -2047 { 0 } else { z });
        Ok(Node { dir: b[27] == 4, size, modified, extents })
    }
}

fn udf<R: Read + Seek>(r: &mut R) -> Res<Vec<DiscFile>> {
    let none = || Fail::Unsupported("UDF".into());
    let a = at(r, 256 * SEC, 512).map_err(|_| none())?;
    if u16l(&a, 0) != 2 { return Err(none()); }
    let (len, loc) = (u32l(&a, 16), u32l(&a, 20));
    let mut starts = std::collections::HashMap::new();
    let mut lvd = None;
    for i in 0..(len as u64 / SEC).min(64) {
        let d = at(r, (loc as u64 + i) * SEC, 2048)?;
        match u16l(&d, 0) {
            5 => { starts.insert(u16l(&d, 22), u32l(&d, 188) as u64 * SEC); }
            6 => lvd = Some(d),
            8 => break,
            _ => {}
        }
    }
    let l = lvd.ok_or_else(none)?;
    if u32l(&l, 212) != 2048 { return Err(none()); }
    let mut u = Udf { parts: Vec::new() };
    let mut i = 440;
    for _ in 0..u32l(&l, 268).min(8) {
        let (ty, n) = (*l.get(i).ok_or_else(none)?, *l.get(i + 1).ok_or_else(none)? as usize);
        if ty == 1 {
            u.parts.push(Part::Plain(*starts.get(&u16l(&l, i + 4)).ok_or_else(none)?));
        } else if l.get(i + 5..i + 28).is_some_and(|s| s.starts_with(b"*UDF Metadata Partition")) {
            let base = *starts.get(&u16l(&l, i + 38)).ok_or_else(none)?;
            let file = Udf { parts: vec![Part::Plain(base)] }.node(r, 0, u32l(&l, i + 40))?;
            u.parts.push(Part::Meta(file.extents));
        } else {
            return Err(none());
        }
        if n == 0 { break; }
        i += n;
    }
    let fsd = at(r, u.offset(u16l(&l, 256), u32l(&l, 252)).ok_or_else(none)?, 2048)?;
    if u16l(&fsd, 0) != 256 { return Err(none()); }
    let mut todo = vec![(u16l(&fsd, 408), u32l(&fsd, 404), String::new())];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while let Some((p, b, pre)) = todo.pop() {
        if !seen.insert((p, b)) || out.len() > MAX_FILES { continue; }
        let n = u.node(r, p, b)?;
        if n.size > 256 << 20 { return Err(Fail::Damaged("UDF".into())); }
        let f = DiscFile { size: n.size, extents: n.extents, ..Default::default() };
        let mut d = Vec::new();
        DiscRead::new(r, &f).read_to_end(&mut d)?;
        let mut i = 0;
        while i + 38 <= d.len() && u16l(&d, i) == 257 {
            let (flags, nl, iu) = (d[i + 18], d[i + 19] as usize, u16l(&d, i + 36) as usize);
            let (blk, part) = (u32l(&d, i + 24), u16l(&d, i + 28));
            let raw = d.get(i + 38 + iu..i + 38 + iu + nl).unwrap_or(&[]).to_vec();
            i += (38 + iu + nl).div_ceil(4) * 4;
            if flags & 0x0C != 0 || raw.is_empty() { continue; }
            let name = if raw[0] == 16 {
                String::from_utf16_lossy(&raw[1..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
            } else {
                raw[1..].iter().map(|c| *c as char).collect()
            };
            let name = format!("{pre}{name}");
            let c = u.node(r, part, blk)?;
            let dir = c.dir || flags & 2 != 0;
            if dir { todo.push((part, blk, format!("{name}/"))); }
            out.push(DiscFile { name, size: if dir { 0 } else { c.size }, dir, modified: c.modified, extents: if dir { vec![] } else { c.extents } });
        }
    }
    Ok(out)
}

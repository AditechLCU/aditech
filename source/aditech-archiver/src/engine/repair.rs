//! Pulls the good files out of a ZIP that will not open: cut off while downloading, its list of
//! contents gone, or bytes broken in the middle. Also reads .z01 + .zip sets.

use super::*;
use std::io::{BufRead, BufWriter, Write};

#[derive(Debug, Default)]
pub struct Saved {
    pub file: PathBuf,
    pub good: usize,
    pub bytes: u64,
    /// files that are there but broken
    pub lost: Vec<String>,
    /// locked files cannot be checked, so they are not copied
    pub locked: usize,
}

struct Head {
    raw: Vec<u8>,
    utf8: bool,
    method: u16,
    time: u32,
    crc: u32,
    packed: u64,
    size: u64,
    /// sizes and checksum come after the content
    later: bool,
    locked: bool,
    data: u64,
}

fn head<R: Read + Seek>(r: &mut R, at: u64) -> Option<Head> {
    r.seek(SeekFrom::Start(at)).ok()?;
    let mut h = [0u8; 30];
    r.read_exact(&mut h).ok()?;
    let w = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]);
    let d = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    let (flags, nl, xl) = (w(6), w(26) as usize, w(28) as usize);
    if !h.starts_with(b"PK\x03\x04") || nl == 0 || nl > 4096 || h[4] > 70 { return None; }
    let mut raw = vec![0; nl];
    let mut x = vec![0; xl];
    r.read_exact(&mut raw).ok()?;
    r.read_exact(&mut x).ok()?;
    if raw.contains(&0) { return None; }
    let (mut size, mut packed) = (d(22) as u64, d(18) as u64);
    let mut i = 0;
    while i + 4 <= x.len() {
        let (id, n) = (u16::from_le_bytes([x[i], x[i + 1]]), u16::from_le_bytes([x[i + 2], x[i + 3]]) as usize);
        let f = x.get(i + 4..i + 4 + n)?;
        if id == 1 {
            let q = |k: usize| f.get(k..k + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
            let mut k = 0;
            if size == 0xFFFF_FFFF { size = q(k)?; k += 8; }
            if packed == 0xFFFF_FFFF { packed = q(k)?; }
        }
        i += 4 + n;
    }
    Some(Head { raw, utf8: flags & 0x800 != 0, method: w(8), time: d(10), crc: d(14), packed, size, later: flags & 8 != 0, locked: flags & 1 != 0, data: at + 30 + (nl + xl) as u64 })
}

/// The next "PK\3\4" at or after `at`.
fn find(r: &mut Src, at: u64, ctx: &Ctx) -> Res<Option<u64>> {
    r.seek(SeekFrom::Start(at))?;
    let mut pos = at;
    let mut m = 0usize;
    const SIG: [u8; 4] = *b"PK\x03\x04";
    loop {
        ctx.check()?;
        let b = r.fill_buf()?;
        if b.is_empty() { return Ok(None); }
        for (i, c) in b.iter().enumerate() {
            m = if *c == SIG[m] { m + 1 } else if *c == SIG[0] { 1 } else { 0 };
            if m == 4 { return Ok(Some(pos + i as u64 - 3)); }
        }
        let n = b.len();
        r.consume(n);
        pos += n as u64;
    }
}

struct Hash<'a, W: Write> { w: &'a mut W, crc: crc32fast::Hasher, n: u64, max: u64 }
impl<W: Write> Write for Hash<'_, W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.n += b.len() as u64;
        if self.n > self.max { return Err(io::Error::other("too big")); }
        self.crc.update(b);
        self.w.write_all(b)?;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> { self.w.flush() }
}

/// Unpacks one entry into `tmp`. Some((size, end of its data)) if it is whole.
fn unpack(r: &mut Src, h: &Head, tmp: &mut File, len: u64) -> Option<(u64, u64)> {
    tmp.set_len(0).ok()?;
    tmp.rewind().ok()?;
    r.seek(SeekFrom::Start(h.data)).ok()?;
    let known = !(h.later && h.packed == 0);
    let mut w = Hash { w: &mut BufWriter::with_capacity(1 << 18, &mut *tmp), crc: crc32fast::Hasher::new(), n: 0, max: if known { h.size } else { 1 << 40 } };
    let end = match h.method {
        0 if known => {
            if io::copy(&mut r.take(h.packed), &mut w).ok()? != h.packed { return None; }
            h.data + h.packed
        }
        8 => {
            // deflate knows its own end
            let lim = if known { h.packed } else { len - h.data };
            let mut d = flate2::bufread::DeflateDecoder::new(r.take(lim));
            io::copy(&mut d, &mut w).ok()?;
            h.data + d.total_in()
        }
        9 | 12 | 14 | 93 | 95 | 98 if known => {
            let mut src = r.take(h.packed);
            match h.method {
                12 => io::copy(&mut bzip2::bufread::BzDecoder::new(&mut src), &mut w).ok()?,
                93 => io::copy(&mut zstd::stream::read::Decoder::with_buffer(&mut src).ok()?, &mut w).ok()?,
                95 => io::copy(&mut liblzma::bufread::XzDecoder::new(&mut src), &mut w).ok()?,
                _ => return None,
            };
            h.data + h.packed
        }
        _ => return None,
    };
    w.flush().ok()?;
    let (n, crc) = (w.n, w.crc.finalize());
    if !h.later || (known && h.crc != 0) { return (crc == h.crc && n == h.size).then_some((n, end)); }
    // checksum and sizes stand after the data, with or without their own mark
    r.seek(SeekFrom::Start(end)).ok()?;
    let mut t = [0u8; 8];
    r.read_exact(&mut t).ok()?;
    let c = if t.starts_with(b"PK\x07\x08") { &t[4..8] } else { &t[..4] };
    (u32::from_le_bytes(c.try_into().unwrap()) == crc).then_some((n, end))
}

pub fn salvage(path: &Path, lang: &str, ctx: &Ctx) -> Res<Saved> {
    let parts = parts_of(path)?;
    let mut r = source(&parts)?;
    let len = r.seek(SeekFrom::End(0))?;
    ctx.total.store(len, Ordering::Relaxed);
    let out = safety::free_name(&path.with_file_name(format!("{}-fixed.zip", stem_of(path))));
    let work = out.with_extension("zip.adt-new");
    let spool = out.with_extension("spool.adt-new");
    struct Gone(Vec<PathBuf>);
    impl Drop for Gone { fn drop(&mut self) { for p in &self.0 { let _ = std::fs::remove_file(p); } } }
    let _gone = Gone(vec![work.clone(), spool.clone()]);
    let mut tmp = File::options().read(true).write(true).create(true).truncate(true).open(&spool)?;
    let mut z = zip::ZipWriter::new(BufWriter::with_capacity(1 << 20, File::create(&work)?));
    let mut s = Saved::default();
    let mut names_seen = std::collections::HashSet::new();

    // first look at all names: together they tell the character set
    let mut raws = Vec::new();
    let mut at = 0;
    while let Some(p) = find(&mut r, at, ctx)? {
        at = p + 4;
        if let Some(h) = head(&mut r, p) {
            if !h.utf8 { raws.push(h.raw.clone()); }
            if !h.later || h.packed > 0 { at = (h.data + h.packed).min(len).max(at); if h.data + h.packed > len { at = p + 4; } }
        }
        if raws.len() > 100_000 { break; }
    }
    let cs = names::guess(raws.iter().map(|r| &r[..]), lang).unwrap_or(names::Charset::Utf8);

    at = 0;
    while let Some(p) = find(&mut r, at, ctx)? {
        ctx.done.store(p, Ordering::Relaxed);
        at = p + 4;
        let Some(h) = head(&mut r, p) else { continue };
        let name = names::tidy(&if h.utf8 { String::from_utf8_lossy(&h.raw).into_owned() } else { cs.decode(&h.raw) });
        ctx.name(&name);
        if h.raw.ends_with(b"/") || h.raw.ends_with(b"\\") { continue; }
        if h.locked { s.locked += 1; at = if h.data + h.packed <= len { h.data + h.packed } else { at }; continue; }
        match unpack(&mut r, &h, &mut tmp, len) {
            Some((n, end)) => {
                at = end.max(at);
                let mut nm = name.clone();
                let mut k = 2;
                while !names_seen.insert(nm.to_lowercase()) {
                    nm = match name.rsplit_once('.') { Some((a, e)) if !e.contains('/') => format!("{a} ({k}).{e}"), _ => format!("{name} ({k})") };
                    k += 1;
                }
                let mut o = zip::write::SimpleFileOptions::default().large_file(n > 0xF000_0000);
                if let Ok(t) = zip::DateTime::try_from(((h.time >> 16) as u16, h.time as u16)) { o = o.last_modified_time(t); }
                z.start_file(nm, o).map_err(|e| Fail::Io(e.to_string()))?;
                tmp.rewind()?;
                io::copy(&mut tmp, &mut z)?;
                s.good += 1;
                s.bytes += n;
            }
            None => s.lost.push(name),
        }
    }
    z.finish().map_err(|e| Fail::Io(e.to_string()))?.flush()?;
    drop(tmp);
    if s.good == 0 {
        return Err(if s.locked > 0 { Fail::Password } else { Fail::Nothing });
    }
    std::fs::rename(&work, &out)?;
    s.file = out;
    Ok(s)
}

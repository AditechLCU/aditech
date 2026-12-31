//! The real encryption: a password is stretched with Argon2id, then XChaCha20-Poly1305 locks the data.
//! Any change to the locked text or file (even one letter) makes unlocking fail instead of giving garbage.
//!
//! Text:  "ADC1." + base64url( salt[16] | nonce[24] | ciphertext+tag )
//! Files: header "ADCIPHER" | version | kind | salt[16] | nonce[19], then 1 MiB chunks (STREAM construction),
//!        the first chunk holds the original name.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use aead_stream::{DecryptorBE32, EncryptorBE32};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

pub const TEXT_PREFIX: &str = "ADC1.";
pub const FILE_EXT: &str = "adcipher";
const MAGIC: &[u8; 8] = b"ADCIPHER";
const FILE_VERSION: u8 = 1;
const CHUNK: usize = 1 << 20;
const TAG: usize = 16;
// not ErrorKind::Interrupted: io::copy and write_all silently retry those
const CANCELLED: &str = "aditech-cipher-cancelled";

#[derive(Debug, PartialEq)]
pub enum Error {
    /// wrong password, or the text / file was changed
    WrongPassword,
    /// not something Aditech Cipher made
    NotCipher,
    EmptyPassword,
    Cancelled,
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::WrongPassword => f.write_str(crate::i18n::t("รหัสผ่านไม่ถูกต้อง หรือข้อความ/ไฟล์ถูกแก้ไข")),
            Error::NotCipher => f.write_str(crate::i18n::t("ไม่ใช่ข้อความหรือไฟล์ที่เข้ารหัสด้วย Aditech Cipher")),
            Error::EmptyPassword => f.write_str(crate::i18n::t("กรุณาใส่รหัสผ่าน")),
            Error::Cancelled => f.write_str(crate::i18n::t("ยกเลิกแล้ว")),
            Error::Io(e) => f.write_str(e),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

/// 32-byte key from a password (Argon2id, 64 MiB, 3 passes).
fn derive(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, Error> {
    if password.is_empty() {
        return Err(Error::EmptyPassword);
    }
    let params = Params::new(64 * 1024, 3, 1, Some(32)).expect("valid argon2 params");
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| Error::Io(e.to_string()))?;
    Ok(key)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the system gives random numbers");
    b
}

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// Locks text with a password. The result is plain ASCII, safe to paste anywhere.
pub fn encrypt_text(plain: &str, password: &str) -> Result<String, Error> {
    let salt: [u8; 16] = random();
    let nonce: [u8; 24] = random();
    let key = derive(password, &salt)?;
    let cipher = XChaCha20Poly1305::new((&*key).into());
    let ct = cipher
        .encrypt(<&XNonce>::from(&nonce), Payload { msg: plain.as_bytes(), aad: TEXT_PREFIX.as_bytes() })
        .map_err(|_| Error::Io("encrypt".into()))?;
    let mut raw = Vec::with_capacity(40 + ct.len());
    raw.extend_from_slice(&salt);
    raw.extend_from_slice(&nonce);
    raw.extend_from_slice(&ct);
    Ok(format!("{TEXT_PREFIX}{}", B64.encode(raw)))
}

/// Finds the first "ADC1.…" block in any text (chat apps add spaces, line breaks or other words).
pub fn find_token(s: &str) -> Option<String> {
    let start = s.find(TEXT_PREFIX)?;
    let rest = &s[start + TEXT_PREFIX.len()..];
    // base64url characters; whitespace inside is ignored (some apps wrap long lines)
    let mut body = String::new();
    for c in rest.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            body.push(c);
        } else if c.is_whitespace() {
            continue;
        } else {
            break;
        }
    }
    Some(body)
}

pub fn looks_encrypted(s: &str) -> bool {
    s.contains(TEXT_PREFIX)
}

pub fn decrypt_text(text: &str, password: &str) -> Result<String, Error> {
    let body = find_token(text).ok_or(Error::NotCipher)?;
    let raw = B64.decode(body.trim_end_matches('=')).map_err(|_| Error::NotCipher)?;
    if raw.len() < 16 + 24 + TAG {
        return Err(Error::NotCipher);
    }
    let (salt, rest) = raw.split_at(16);
    let (nonce, ct) = rest.split_at(24);
    let nonce: &XNonce = nonce.try_into().expect("24 bytes");
    let key = derive(password, salt)?;
    let cipher = XChaCha20Poly1305::new((&*key).into());
    let plain = cipher
        .decrypt(nonce, Payload { msg: ct, aad: TEXT_PREFIX.as_bytes() })
        .map_err(|_| Error::WrongPassword)?;
    String::from_utf8(plain).map_err(|_| Error::WrongPassword)
}

// ------------------------------------------------------------------ password helpers

/// 0 (very weak) … 4 (very strong); a rough guess from length and kinds of characters.
pub fn strength(p: &str) -> u8 {
    if p.is_empty() {
        return 0;
    }
    let n = p.chars().count();
    let mut kinds = 0;
    if p.chars().any(|c| c.is_ascii_lowercase()) {
        kinds += 1;
    }
    if p.chars().any(|c| c.is_ascii_uppercase()) {
        kinds += 1;
    }
    if p.chars().any(|c| c.is_ascii_digit()) {
        kinds += 1;
    }
    if p.chars().any(|c| !c.is_ascii_alphanumeric()) {
        kinds += 1; // symbols and Thai letters
    }
    let all_same = p.chars().all(|c| Some(c) == p.chars().next());
    let lower = p.to_lowercase();
    let common = ["password", "123456", "qwerty", "11111", "iloveyou", "abc123"];
    if all_same || n < 6 || common.iter().any(|w| lower == *w || lower.trim_end_matches(|c: char| c.is_ascii_digit() || c == '!') == *w) {
        return 0;
    }
    // a well-known word inside lowers the score but does not ruin a long password
    let cap = if common.iter().any(|w| lower.contains(w)) { 2 } else { 4 };
    let score = match (n, kinds) {
        (n, k) if n >= 16 && k >= 3 => 4,
        (n, k) if n >= 12 && k >= 3 => 3,
        (n, _) if n >= 20 => 4,
        (n, k) if n >= 10 && k >= 2 => 2,
        (n, _) if n >= 14 => 2,
        _ => 1,
    };
    score.min(cap)
}

/// A random password that is easy to read aloud (no 0/O, 1/l/I).
pub fn generate_password(len: usize) -> String {
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789!@#$%&*?-";
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 1];
    while out.len() < len {
        getrandom::fill(&mut buf).expect("the system gives random numbers");
        // rejection sampling keeps every character equally likely
        if (buf[0] as usize) < 256 - 256 % ABC.len() {
            out.push(ABC[buf[0] as usize % ABC.len()] as char);
        }
    }
    out
}

// ------------------------------------------------------------------ files

pub struct Progress<'a> {
    pub cancel: &'a AtomicBool,
    pub report: &'a (dyn Fn(f32) + Sync),
}

struct Header {
    kind: u8,
    salt: [u8; 16],
    nonce: [u8; 19],
}

impl Header {
    fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(8 + 2 + 16 + 19);
        v.extend_from_slice(MAGIC);
        v.push(FILE_VERSION);
        v.push(self.kind);
        v.extend_from_slice(&self.salt);
        v.extend_from_slice(&self.nonce);
        v
    }
}

/// Buffers plaintext and seals it in CHUNK-sized pieces; the final piece is sealed by `finish`.
struct SealWriter<W: Write> {
    out: W,
    enc: Option<EncryptorBE32<XChaCha20Poly1305>>,
    buf: Vec<u8>,
    aad: Vec<u8>,
}

impl<W: Write> SealWriter<W> {
    fn flush_full(&mut self) -> io::Result<()> {
        // keep at least one byte back so the last chunk is never empty unless the whole input is
        while self.buf.len() > CHUNK {
            let rest = self.buf.split_off(CHUNK);
            let chunk = std::mem::replace(&mut self.buf, rest);
            let ct = self.enc.as_mut().unwrap().encrypt_next(Payload { msg: &chunk, aad: &self.aad }).map_err(|_| io::Error::other("encrypt"))?;
            self.out.write_all(&ct)?;
        }
        Ok(())
    }
    fn finish(mut self) -> io::Result<W> {
        self.flush_full()?;
        let ct = self.enc.take().unwrap().encrypt_last(Payload { msg: &self.buf, aad: &self.aad }).map_err(|_| io::Error::other("encrypt"))?;
        self.out.write_all(&ct)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for SealWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() > CHUNK {
            self.flush_full()?;
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Reads plaintext out of sealed chunks (implements Read so tar can unpack straight from it).
struct OpenReader<R: Read> {
    inp: R,
    dec: Option<DecryptorBE32<XChaCha20Poly1305>>,
    aad: Vec<u8>,
    next: Vec<u8>,
    plain: Vec<u8>,
    pos: usize,
    done: bool,
    total: u64,
    read: u64,
    failed: bool,
}

fn read_up_to(r: &mut impl Read, n: usize) -> io::Result<Vec<u8>> {
    let mut v = vec![0u8; n];
    let mut got = 0;
    while got < n {
        let k = r.read(&mut v[got..])?;
        if k == 0 {
            break;
        }
        got += k;
    }
    v.truncate(got);
    Ok(v)
}

impl<R: Read> OpenReader<R> {
    fn new(mut inp: R, dec: DecryptorBE32<XChaCha20Poly1305>, aad: Vec<u8>, total: u64) -> io::Result<Self> {
        let next = read_up_to(&mut inp, CHUNK + TAG)?;
        Ok(OpenReader { inp, dec: Some(dec), aad, next, plain: vec![], pos: 0, done: false, total, read: 0, failed: false })
    }
    /// Decrypts the next chunk into `plain`. Returns false at the end.
    fn advance(&mut self) -> io::Result<bool> {
        if self.done {
            return Ok(false);
        }
        let cur = std::mem::take(&mut self.next);
        if cur.len() < TAG {
            self.failed = true;
            return Err(io::Error::other("truncated"));
        }
        self.read += cur.len() as u64;
        let following = read_up_to(&mut self.inp, CHUNK + TAG)?;
        let res = if following.is_empty() {
            self.done = true;
            self.dec.take().unwrap().decrypt_last(Payload { msg: &cur, aad: &self.aad })
        } else {
            self.dec.as_mut().unwrap().decrypt_next(Payload { msg: &cur, aad: &self.aad })
        };
        self.next = following;
        match res {
            Ok(p) => {
                self.plain = p;
                self.pos = 0;
                Ok(true)
            }
            Err(_) => {
                self.failed = true;
                Err(io::Error::other("auth"))
            }
        }
    }
    fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            self.read as f32 / self.total as f32
        }
    }
}

impl<R: Read> Read for OpenReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.pos >= self.plain.len() {
            if !self.advance()? {
                return Ok(0);
            }
        }
        let n = out.len().min(self.plain.len() - self.pos);
        out[..n].copy_from_slice(&self.plain[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// `name.ext` -> `name (2).ext` … until free.
pub fn unique(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // keep ".tar.gz"-like double extensions together only for our own ext
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for i in 2..10_000 {
        let p = dir.join(format!("{stem} ({i}){ext}"));
        if !p.exists() {
            return p;
        }
    }
    path
}

fn dir_size(p: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                match e.file_type() {
                    Ok(t) if t.is_dir() => stack.push(e.path()),
                    Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                    _ => {}
                }
            }
        }
    }
    total
}

/// Counts bytes going through a writer to report progress and honour cancel.
struct Counting<'a, W: Write> {
    inner: W,
    done: u64,
    total: u64,
    p: &'a Progress<'a>,
}

impl<W: Write> Write for Counting<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.p.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other(CANCELLED));
        }
        let n = self.inner.write(data)?;
        self.done += n as u64;
        if self.total > 0 {
            (self.p.report)((self.done as f32 / self.total as f32).min(1.0));
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Locks a file or a whole folder into `<name>.adcipher` next to it (or in `out_dir`). Returns the new file.
pub fn encrypt_path(src: &Path, password: &str, out_dir: Option<&Path>, p: &Progress) -> Result<PathBuf, Error> {
    let meta = std::fs::metadata(src)?;
    let is_dir = meta.is_dir();
    let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "data".into());
    let dir = out_dir.map(Path::to_path_buf).or_else(|| src.parent().map(Path::to_path_buf)).unwrap_or_default();
    let dest = unique(dir.join(format!("{name}.{FILE_EXT}")));
    let part = dest.with_extension(format!("{FILE_EXT}.part"));
    let hdr = Header { kind: is_dir as u8, salt: random(), nonce: random() };
    let key = derive(password, &hdr.salt)?;
    let aad = hdr.bytes();
    let result = (|| -> Result<(), Error> {
        let mut out = BufWriter::new(File::create(&part)?);
        out.write_all(&aad)?;
        let enc = EncryptorBE32::from_aead(XChaCha20Poly1305::new((&*key).into()), (&hdr.nonce).into());
        let mut seal = SealWriter { out, enc: Some(enc), buf: Vec::with_capacity(CHUNK + 8192), aad: aad.clone() };
        // metadata: u16 name length + name
        let nb = name.as_bytes();
        seal.write_all(&(nb.len() as u16).to_le_bytes())?;
        seal.write_all(nb)?;
        let total = if is_dir { dir_size(src) } else { meta.len() };
        let mut counting = Counting { inner: seal, done: 0, total, p };
        if is_dir {
            let mut tb = tar::Builder::new(&mut counting);
            tb.follow_symlinks(false);
            tb.append_dir_all(&name, src).map_err(map_cancel)?;
            tb.finish().map_err(map_cancel)?;
        } else {
            let mut f = BufReader::new(File::open(src)?);
            io::copy(&mut f, &mut counting).map_err(map_cancel)?;
        }
        let seal = counting.inner;
        seal.finish()?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            std::fs::rename(&part, &dest)?;
            (p.report)(1.0);
            Ok(dest)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn map_cancel(e: io::Error) -> Error {
    if e.to_string().contains(CANCELLED) {
        Error::Cancelled
    } else {
        Error::Io(e.to_string())
    }
}

/// Reports progress while tar reads the unlocked stream.
struct ProgRead<'a, 'b, R: Read> {
    inner: R,
    done: u64,
    total: u64,
    p: &'a Progress<'b>,
}

impl<R: Read> Read for ProgRead<'_, '_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out)?;
        self.done += n as u64;
        if self.total > 0 {
            (self.p.report)((self.done as f32 / self.total as f32).min(0.99));
        }
        Ok(n)
    }
}

pub fn is_cipher_file(p: &Path) -> bool {
    let mut b = [0u8; 8];
    File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b == MAGIC
}

/// Unlocks a `.adcipher` file next to it (or in `out_dir`). Returns the restored file or folder.
pub fn decrypt_path(src: &Path, password: &str, out_dir: Option<&Path>, p: &Progress) -> Result<PathBuf, Error> {
    let total = std::fs::metadata(src)?.len();
    let mut f = BufReader::new(File::open(src)?);
    let mut head = [0u8; 8 + 2 + 16 + 19];
    if f.read_exact(&mut head).is_err() || &head[..8] != MAGIC {
        return Err(Error::NotCipher);
    }
    if head[8] != FILE_VERSION {
        return Err(Error::Io(crate::i18n::t("ไฟล์นี้มาจาก Aditech Cipher รุ่นใหม่กว่า กรุณาอัปเดตโปรแกรม").into()));
    }
    let kind = head[9];
    let salt = &head[10..26];
    let nonce: &[u8; 19] = head[26..45].try_into().expect("19 bytes");
    let key = derive(password, salt)?;
    let dec = DecryptorBE32::from_aead(XChaCha20Poly1305::new((&*key).into()), nonce.into());
    let mut r = OpenReader::new(f, dec, head.to_vec(), total.saturating_sub(head.len() as u64)).map_err(|_| Error::WrongPassword)?;
    // metadata
    let mut lenb = [0u8; 2];
    r.read_exact(&mut lenb).map_err(|_| Error::WrongPassword)?;
    let mut nameb = vec![0u8; u16::from_le_bytes(lenb) as usize];
    r.read_exact(&mut nameb).map_err(|_| Error::WrongPassword)?;
    let name = String::from_utf8_lossy(&nameb).to_string();
    // never trust a stored name with folders in it
    let name = Path::new(&name).file_name().map(|n| n.to_string_lossy().to_string()).filter(|n| !n.is_empty() && n != "..").unwrap_or_else(|| "restored".into());
    let dir = out_dir.map(Path::to_path_buf).or_else(|| src.parent().map(Path::to_path_buf)).unwrap_or_default();
    if kind == 1 {
        // folder: unpack into a temporary folder first so nothing half-done is left behind
        let tmp = unique(dir.join(format!(".{name}.unlocking")));
        std::fs::create_dir_all(&tmp)?;
        let result = (|| -> Result<PathBuf, Error> {
            let total = r.total;
            let mut ar = tar::Archive::new(ProgRead { inner: &mut r, done: 0, total, p });
            for entry in ar.entries().map_err(|_| Error::WrongPassword)? {
                if p.cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let mut e = entry.map_err(|_| Error::WrongPassword)?;
                // unpack_in refuses paths that escape the folder
                e.unpack_in(&tmp).map_err(|e| Error::Io(e.to_string()))?;
            }
            Ok(tmp.join(&name))
        })();
        let fail = result.is_err() || r.failed;
        (p.report)(r.fraction());
        match result {
            Ok(inner) if !fail && inner.exists() => {
                let dest = unique(dir.join(&name));
                std::fs::rename(&inner, &dest)?;
                let _ = std::fs::remove_dir_all(&tmp);
                (p.report)(1.0);
                Ok(dest)
            }
            Ok(_) => {
                let _ = std::fs::remove_dir_all(&tmp);
                Err(Error::WrongPassword)
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp);
                Err(if r.failed { Error::WrongPassword } else { e })
            }
        }
    } else {
        let dest = unique(dir.join(&name));
        let part = dest.with_file_name(format!("{}.part", dest.file_name().unwrap().to_string_lossy()));
        let result = (|| -> Result<(), Error> {
            let mut out = BufWriter::new(File::create(&part)?);
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                if p.cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let n = r.read(&mut buf).map_err(|_| Error::WrongPassword)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                (p.report)(r.fraction());
            }
            out.flush()?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                std::fs::rename(&part, &dest)?;
                (p.report)(1.0);
                Ok(dest)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog() -> (AtomicBool, impl Fn(f32) + Sync) {
        (AtomicBool::new(false), |_f: f32| {})
    }

    #[test]
    fn text_round_trip_thai_and_tamper() {
        let msg = "นัดเจอกันที่ร้านกาแฟ 3 โมงนะ ☕ Meet at 3";
        let enc = encrypt_text(msg, "รหัสลับ123").unwrap();
        assert!(enc.starts_with(TEXT_PREFIX));
        assert!(enc.is_ascii());
        assert_eq!(decrypt_text(&enc, "รหัสลับ123").unwrap(), msg);
        // chat apps wrap and add text around it
        let wrapped = format!("ถอดอันนี้ให้หน่อย\n{}\n{}  ขอบคุณ", &enc[..30], &enc[30..]);
        assert_eq!(decrypt_text(&wrapped, "รหัสลับ123").unwrap(), msg);
        assert_eq!(decrypt_text(&enc, "wrong"), Err(Error::WrongPassword));
        // flip one character
        let mut b: Vec<char> = enc.chars().collect();
        let i = b.len() - 5;
        b[i] = if b[i] == 'A' { 'B' } else { 'A' };
        let bad: String = b.into_iter().collect();
        assert_eq!(decrypt_text(&bad, "รหัสลับ123"), Err(Error::WrongPassword));
        assert_eq!(decrypt_text("hello", "x"), Err(Error::NotCipher));
        assert_eq!(encrypt_text("x", ""), Err(Error::EmptyPassword));
        // same text twice gives different output
        assert_ne!(encrypt_text(msg, "a").unwrap(), encrypt_text(msg, "a").unwrap());
    }

    #[test]
    fn strength_and_generator() {
        assert_eq!(strength("123456"), 0);
        assert_eq!(strength("password1"), 0);
        assert!(strength("Lcu-2026-Aditech!") >= 3);
        assert!(strength("MyPassword-is-long-2026") <= 2);
        assert!(strength("Tr0ub4dor&3xyzQ!") >= 3);
        let g = generate_password(20);
        assert_eq!(g.len(), 20);
        assert!(strength(&g) >= 3);
        assert_ne!(generate_password(20), g);
    }

    #[test]
    fn file_round_trip_sizes() {
        let d = tempfile::tempdir().unwrap();
        let (c, r) = prog();
        let p = Progress { cancel: &c, report: &r };
        for size in [0usize, 1, CHUNK - 3, CHUNK, CHUNK + 1, 3 * CHUNK + 17] {
            let src = d.path().join(format!("ไฟล์ {size}.bin"));
            let data: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
            std::fs::write(&src, &data).unwrap();
            let enc = encrypt_path(&src, "pw", None, &p).unwrap();
            assert!(is_cipher_file(&enc));
            std::fs::remove_file(&src).unwrap();
            let back = decrypt_path(&enc, "pw", None, &p).unwrap();
            assert_eq!(back.file_name().unwrap().to_string_lossy(), format!("ไฟล์ {size}.bin"));
            assert_eq!(std::fs::read(&back).unwrap(), data, "size {size}");
            assert_eq!(decrypt_path(&enc, "nope", None, &p).unwrap_err(), Error::WrongPassword);
            std::fs::remove_file(&back).unwrap();
            std::fs::remove_file(&enc).unwrap();
        }
    }

    #[test]
    fn tampered_and_truncated_files_fail_cleanly() {
        let d = tempfile::tempdir().unwrap();
        let (c, r) = prog();
        let p = Progress { cancel: &c, report: &r };
        let src = d.path().join("a.txt");
        std::fs::write(&src, vec![7u8; 2 * CHUNK + 100]).unwrap();
        let enc = encrypt_path(&src, "pw", None, &p).unwrap();
        let mut bytes = std::fs::read(&enc).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 1;
        let bad = d.path().join("bad.adcipher");
        std::fs::write(&bad, &bytes).unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        assert_eq!(decrypt_path(&bad, "pw", Some(&out), &p).unwrap_err(), Error::WrongPassword);
        // chop the last chunk off: must not pass as a shorter valid file
        let good = std::fs::read(&enc).unwrap();
        std::fs::write(&bad, &good[..good.len() - (CHUNK / 2)]).unwrap();
        assert!(decrypt_path(&bad, "pw", Some(&out), &p).is_err());
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0, "no half-written files left");
        std::fs::write(&bad, b"not ours").unwrap();
        assert_eq!(decrypt_path(&bad, "pw", Some(&out), &p).unwrap_err(), Error::NotCipher);
    }

    #[test]
    fn folder_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let (c, r) = prog();
        let p = Progress { cancel: &c, report: &r };
        let src = d.path().join("งานลับ");
        std::fs::create_dir_all(src.join("sub/deep")).unwrap();
        std::fs::write(src.join("a.txt"), "hello").unwrap();
        std::fs::write(src.join("sub/deep/b.bin"), vec![1u8; CHUNK + 5]).unwrap();
        let enc = encrypt_path(&src, "pw", None, &p).unwrap();
        let out = d.path().join("restore");
        std::fs::create_dir(&out).unwrap();
        let back = decrypt_path(&enc, "pw", Some(&out), &p).unwrap();
        assert_eq!(back, out.join("งานลับ"));
        assert_eq!(std::fs::read_to_string(back.join("a.txt")).unwrap(), "hello");
        assert_eq!(std::fs::read(back.join("sub/deep/b.bin")).unwrap().len(), CHUNK + 5);
        assert!(decrypt_path(&enc, "bad", Some(&out), &p).is_err());
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    }

    #[test]
    fn cancel_leaves_nothing() {
        let d = tempfile::tempdir().unwrap();
        let c = AtomicBool::new(true);
        let r = |_f: f32| {};
        let p = Progress { cancel: &c, report: &r };
        let src = d.path().join("big.bin");
        std::fs::write(&src, vec![0u8; 3 * CHUNK]).unwrap();
        assert_eq!(encrypt_path(&src, "pw", None, &p).unwrap_err(), Error::Cancelled);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    /// Text and files locked by version 2026.12.19 must open in every later version.
    #[test]
    fn opens_what_older_versions_made() {
        const TOKEN: &str = include_str!("../testdata/v1-text.txt");
        assert_eq!(decrypt_text(TOKEN, "รหัสเก่า-2026").unwrap(), "ข้อความจากรุ่นเก่า ☕ v1");
        let d = tempfile::tempdir().unwrap();
        let (c, r) = prog();
        let p = Progress { cancel: &c, report: &r };
        let f = d.path().join("x.adcipher");
        std::fs::write(&f, include_bytes!("../testdata/v1-file.adcipher")).unwrap();
        let back = decrypt_path(&f, "รหัสเก่า-2026", None, &p).unwrap();
        assert_eq!(back.file_name().unwrap().to_string_lossy(), "ไฟล์เก่า.txt");
        assert_eq!(std::fs::read_to_string(back).unwrap(), "เนื้อหาเดิม");
        // several chunks: too large to keep in the source, given by path
        if let Ok(big) = std::env::var("CIPHER_BIG_GOLDEN") {
            let back = decrypt_path(Path::new(&big), "big", Some(d.path()), &p).unwrap();
            let want: Vec<u8> = (0..3 * CHUNK + 17).map(|i| (i * 31 % 251) as u8).collect();
            assert!(std::fs::read(back).unwrap() == want);
            println!("big file opened");
        }
    }
}

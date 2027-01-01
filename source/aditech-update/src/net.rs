//! GET over HTTPS with WinHTTP (the proxy and certificates of Windows), and SHA-256.
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::*;

struct H(*mut c_void);
impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { WinHttpCloseHandle(self.0); } } } }
pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// Hands the body over in pieces: `each(piece, total or 0)`; false stops.
pub fn get(url: &str, each: &mut dyn FnMut(&[u8], u64) -> bool) -> Result<(), String> {
    let (tls, rest) = if let Some(r) = url.strip_prefix("https://") { (true, r) } else { (false, url.strip_prefix("http://").ok_or("url")?) };
    let (host, path) = rest.split_once('/').ok_or("url")?;
    let (host, port) = match host.split_once(':') { Some((h, p)) => (h, p.parse().map_err(|_| "url")?), None => (host, if tls { 443 } else { 80 }) };
    let e = |w: &str| format!("{w} {}", std::io::Error::last_os_error().raw_os_error().unwrap_or(0));
    // SAFETY: every text ends with 0 and lives through its call; handles are closed by H in the right order
    unsafe {
        let mut s = H(WinHttpOpen(wide("Aditech-Update/1").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if s.0.is_null() { s = H(WinHttpOpen(wide("Aditech-Update/1").as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0)); }
        if s.0.is_null() { return Err(e("open")); }
        WinHttpSetTimeouts(s.0, 15_000, 15_000, 30_000, 30_000);
        let c = H(WinHttpConnect(s.0, wide(host).as_ptr(), port, 0));
        if c.0.is_null() { return Err(e("connect")); }
        let r = H(WinHttpOpenRequest(c.0, wide("GET").as_ptr(), wide(&format!("/{path}")).as_ptr(), null(), null(), null(), WINHTTP_FLAG_REFRESH | if tls { WINHTTP_FLAG_SECURE } else { 0 }));
        if r.0.is_null() || WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(r.0, null_mut()) == 0 { return Err(e("send")); }
        let num = |q: u32| { let (mut v, mut n) = (0u32, 4u32); if WinHttpQueryHeaders(r.0, q | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut v as *mut u32 as _, &mut n, null_mut()) == 0 { 0 } else { v as u64 } };
        let code = num(WINHTTP_QUERY_STATUS_CODE);
        if code != 200 { return Err(format!("HTTP {code}")); }
        let total = num(WINHTTP_QUERY_CONTENT_LENGTH);
        let (mut b, mut have) = (vec![0u8; 1 << 16], 0u64);
        loop {
            let mut n = 0;
            if WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n) == 0 { return Err(e("read")); }
            if n == 0 { break; }
            have += n as u64;
            if !each(&b[..n as usize], total) { return Err("stopped".into()); }
        }
        if total > 0 && have != total { return Err("connection closed".into()); }
    }
    Ok(())
}

/// SHA-256 of what is fed, by Windows itself.
pub struct Sha(BCRYPT_HASH_HANDLE, bool);
impl Sha {
    pub fn new() -> Sha { let mut h: BCRYPT_HASH_HANDLE = null_mut(); let ok = unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, null_mut(), 0, null(), 0, 0) } == 0; Sha(h, ok) }
    pub fn add(&mut self, b: &[u8]) { self.1 &= unsafe { BCryptHashData(self.0, b.as_ptr(), b.len() as u32, 0) } == 0; }
    pub fn end(mut self) -> Option<String> { let mut o = [0u8; 32]; self.1 &= unsafe { BCryptFinishHash(self.0, o.as_mut_ptr(), 32, 0) } == 0; self.1.then(|| o.iter().map(|x| format!("{x:02x}")).collect()) }
}
impl Drop for Sha { fn drop(&mut self) { if !self.0.is_null() { unsafe { BCryptDestroyHash(self.0); } } } }

//! macOS Recovery for Intel Macs, downloaded straight from Apple's recovery server
//! (the same server a Mac uses for Internet Recovery).

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::disk::Job;
use crate::i18n::{t, tf};

pub struct Version {
    pub name: &'static str,
    board: &'static str,
    mlb: &'static str,
    os: &'static str,
}

/// Board IDs of Macs that shipped with each version (as used by Apple's Internet Recovery).
pub const VERSIONS: &[Version] = &[
    Version { name: "macOS (รุ่นล่าสุด)", board: "Mac-937A206F2EE63C01", mlb: "00000000000000000", os: "latest" },
    Version { name: "macOS Sequoia 15", board: "Mac-937A206F2EE63C01", mlb: "00000000000000000", os: "default" },
    Version { name: "macOS Sonoma 14", board: "Mac-226CB3C6A851A671", mlb: "00000000000000000", os: "default" },
    Version { name: "macOS Ventura 13", board: "Mac-4B682C642B45593E", mlb: "00000000000000000", os: "default" },
    Version { name: "macOS Monterey 12", board: "Mac-FFE5EF870D7BA81A", mlb: "00000000000000000", os: "default" },
    Version { name: "macOS Big Sur 11", board: "Mac-42FD25EABCABB274", mlb: "00000000000000000", os: "default" },
    Version { name: "macOS Catalina 10.15", board: "Mac-00BE6ED71E35EB86", mlb: "00000000000000000", os: "default" },
    Version { name: "macOS Mojave 10.14", board: "Mac-7BA5B2DFE22DDD8C", mlb: "00000000000KXPG00", os: "default" },
    Version { name: "macOS High Sierra 10.13", board: "Mac-7BA5B2D9E42DDD94", mlb: "00000000000J80300", os: "default" },
];

fn rand_hex(n: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut s = String::new();
    let mut i = 0u64;
    while s.len() < n {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i);
        s.push_str(&format!("{:016X}", h.finish()));
        i += 1;
    }
    s.truncate(n);
    s
}

fn agent() -> ureq::Agent {
    crate::download::agent_as("InternetRecovery/1.0")
}

pub struct Asset {
    pub dmg_url: String,
    pub dmg_token: String,
    pub list_url: String,
    pub list_token: String,
}

pub fn parse_reply(text: &str) -> Option<Asset> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}: ")).map(|v| v.trim().to_string()));
    Some(Asset { dmg_url: get("AU")?, dmg_token: get("AT")?, list_url: get("CU").unwrap_or_default(), list_token: get("CT").unwrap_or_default() })
}

pub fn ask_apple(v: &Version) -> Result<Asset, String> {
    let a = agent();
    let r = a.get("http://osrecovery.apple.com/").header("Connection", "close").call().map_err(|e| tf("เชื่อมต่อเซิร์ฟเวอร์ของ Apple ไม่ได้: {0}", &[e.to_string()]))?;
    let session = r.headers().get_all("Set-Cookie").iter().filter_map(|c| c.to_str().ok()).flat_map(|c| c.split("; ").map(str::to_string).collect::<Vec<_>>()).find(|c| c.starts_with("session")).ok_or_else(|| t("เซิร์ฟเวอร์ของ Apple ไม่ตอบรับ ลองใหม่อีกครั้ง").to_string())?;
    let body = format!("cid={}\nsn={}\nbid={}\nk={}\nfg={}\nos={}", rand_hex(16), v.mlb, v.board, rand_hex(64), rand_hex(64), v.os);
    let reply = a
        .post("http://osrecovery.apple.com/InstallationPayload/RecoveryImage")
        .header("Connection", "close")
        .header("Cookie", &session)
        .header("Content-Type", "text/plain")
        .send(&body)
        .map_err(|e| tf("เซิร์ฟเวอร์ของ Apple ไม่ให้ไฟล์: {0}", &[e.to_string()]))?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse_reply(&reply).ok_or_else(|| t("เซิร์ฟเวอร์ของ Apple ไม่ตอบรับ ลองใหม่อีกครั้ง").to_string())
}

/// Apple's .chunklist: SHA-256 of every piece of the .dmg.
pub fn parse_chunklist(b: &[u8]) -> Option<Vec<(u32, [u8; 32])>> {
    if b.len() < 36 || &b[0..4] != b"CNKL" {
        return None;
    }
    let count = u64::from_le_bytes(b[12..20].try_into().ok()?) as usize;
    let offset = u64::from_le_bytes(b[20..28].try_into().ok()?) as usize;
    let mut out = vec![];
    for i in 0..count {
        let at = offset + i * 36;
        let e = b.get(at..at + 36)?;
        out.push((u32::from_le_bytes(e[0..4].try_into().ok()?), e[4..36].try_into().ok()?));
    }
    Some(out)
}

pub fn download(v: &Version, folder: &Path, job: &Job) -> Result<PathBuf, String> {
    job.set_stage(t("ขอไฟล์ macOS Recovery จาก Apple"));
    let asset = ask_apple(v)?;
    let a = agent();
    let chunks = if asset.list_url.is_empty() {
        None
    } else {
        a.get(&asset.list_url).header("Cookie", &format!("AssetToken={}", asset.list_token)).call().ok().and_then(|r| {
            let mut b = vec![];
            r.into_body().into_reader().take(16 << 20).read_to_end(&mut b).ok()?;
            parse_chunklist(&b)
        })
    };
    let name: String = v.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' }).collect::<String>().trim_matches('-').to_string();
    let name = if name.is_empty() || !name.is_ascii() { "macOS".to_string() } else { name };
    let dest = folder.join(format!("{name}-Recovery.dmg"));
    let part = dest.with_extension("dmg.part");
    job.set_stage(tf("กำลังดาวน์โหลด {0}", &[v.name.to_string()]));
    let resp = a.get(&asset.dmg_url).header("Cookie", &format!("AssetToken={}", asset.dmg_token)).call().map_err(|e| tf("ดาวน์โหลดไม่ได้: {0}", &[e.to_string()]))?;
    let total: u64 = crate::download::content_length(&resp);
    let mut r = resp.into_body().into_reader();
    let mut out = File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    // check each chunk against Apple's list while downloading
    let mut idx = 0usize;
    let mut in_chunk = 0u32;
    let mut h = Sha256::new();
    let res = (|| -> Result<(), String> {
        loop {
            job.cancelled_pub()?;
            let n = r.read(&mut buf).map_err(|e| tf("การดาวน์โหลดขาดตอน: {0}", &[e.to_string()]))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            if let Some(list) = &chunks {
                let mut rest = &buf[..n];
                while !rest.is_empty() {
                    let Some((size, want)) = list.get(idx) else { return Err(t("ไฟล์ที่ดาวน์โหลดเสียหาย (SHA-256 ไม่ตรงกับเว็บทางการ) ลบทิ้งแล้ว ลองใหม่อีกครั้ง").to_string()) };
                    let take = ((size - in_chunk) as usize).min(rest.len());
                    h.update(&rest[..take]);
                    in_chunk += take as u32;
                    rest = &rest[take..];
                    if in_chunk == *size {
                        if h.finalize_reset().as_slice() != want {
                            return Err(t("ไฟล์ที่ดาวน์โหลดเสียหาย (SHA-256 ไม่ตรงกับเว็บทางการ) ลบทิ้งแล้ว ลองใหม่อีกครั้ง").to_string());
                        }
                        idx += 1;
                        in_chunk = 0;
                    }
                }
            }
            done += n as u64;
            job.set_progress(done, total);
        }
        out.flush().map_err(|e| e.to_string())
    })();
    drop(out);
    if let Err(e) = res {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        let r = "RU: x\nAU: http://oscdn.apple.com/content/BaseSystem.dmg\nAH: 1\nAT: expires=1~token\nCU: http://oscdn.apple.com/content/BaseSystem.chunklist\nCT: expires=2~token\n";
        let a = parse_reply(r).unwrap();
        assert!(a.dmg_url.ends_with("BaseSystem.dmg") && a.dmg_token == "expires=1~token" && a.list_token.starts_with("expires=2"));
        let mut cl = vec![0u8; 36];
        cl[0..4].copy_from_slice(b"CNKL");
        cl[12..20].copy_from_slice(&2u64.to_le_bytes());
        cl[20..28].copy_from_slice(&36u64.to_le_bytes());
        for i in 0..2u8 {
            let mut e = vec![0u8; 36];
            e[0..4].copy_from_slice(&1000u32.to_le_bytes());
            e[4] = i;
            cl.extend_from_slice(&e);
        }
        let l = parse_chunklist(&cl).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].1[0], 1);
        assert_eq!(rand_hex(64).len(), 64);
    }
}

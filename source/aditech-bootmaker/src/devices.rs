//! Images for devices other than PCs: Raspberry Pi (Raspberry Pi Imager's official list) and
//! Chromebooks (Google's recovery list).

use serde_json::Value;

use crate::i18n::{t, tf};

#[derive(Clone, Debug)]
pub struct Image {
    pub name: String,
    pub description: String,
    pub url: String,
    /// SHA-256 of the downloaded (compressed) file
    pub sha256: Option<String>,
    /// SHA-1 of the downloaded file (Chromebook list)
    pub sha1: Option<String>,
    pub size: u64,
    pub devices: Vec<String>,
    pub group: String,
}

// ------------------------------------------------------------------ Raspberry Pi

pub const PI_LIST: &str = "https://downloads.raspberrypi.com/os_list_imagingutility_v4.json";

/// Pi models with the device tags Raspberry Pi Imager uses.
pub const PI_MODELS: [(&str, &str); 6] = [
    ("Raspberry Pi 5", "pi5"),
    ("Raspberry Pi 500 / 400", "pi4"),
    ("Raspberry Pi 4", "pi4"),
    ("Raspberry Pi 3", "pi3"),
    ("Raspberry Pi Zero 2 W", "pi3"),
    ("Raspberry Pi 1 / 2 / Zero", "pi1"),
];

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0)
}

/// Flattens os_list (and nested subitems) into downloadable images. `fetch` loads subitems_url lists.
pub fn pi_images(root: &Value, fetch: &dyn Fn(&str) -> Option<Value>, depth: u32, group: &str, out: &mut Vec<Image>) {
    let Some(list) = root.get("os_list").or_else(|| root.get("subitems")).and_then(|x| x.as_array()) else { return };
    for it in list {
        let name = s(it, "name");
        if it.get("subitems").is_some() {
            pi_images(it, fetch, depth + 1, if group.is_empty() { &name } else { group }, out);
            continue;
        }
        let sub = s(it, "subitems_url");
        if !sub.is_empty() {
            if depth < 2 {
                if let Some(v) = fetch(&sub) {
                    pi_images(&v, fetch, depth + 1, if group.is_empty() { &name } else { group }, out);
                }
            }
            continue;
        }
        let url = s(it, "url");
        // skip "Erase", "Use custom" and other entries without a real image
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        let devices = it.get("devices").and_then(|d| d.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let sha = s(it, "image_download_sha256");
        out.push(Image {
            name,
            description: s(it, "description"),
            url,
            sha256: if sha.len() == 64 { Some(sha.to_lowercase()) } else { None },
            sha1: None,
            size: num(it, "image_download_size"),
            devices,
            group: group.to_string(),
        });
    }
}

/// Images that run on a model ("pi5" matches pi5-64bit and pi5-32bit). Images without a device list run everywhere.
pub fn for_model<'a>(all: &'a [Image], tag: &str) -> Vec<&'a Image> {
    all.iter().filter(|i| i.devices.is_empty() || i.devices.iter().any(|d| d.starts_with(&format!("{tag}-")) || d == tag)).collect()
}

pub fn load_pi() -> Result<Vec<Image>, String> {
    let get = |url: &str| -> Option<Value> { crate::download::get_text(url).ok().and_then(|t| serde_json::from_str(&t).ok()) };
    let root = get(PI_LIST).ok_or_else(|| tf("เชื่อมต่อ {0} ไม่ได้: {1}", &[PI_LIST.to_string(), "-".to_string()]))?;
    let mut out = vec![];
    pi_images(&root, &get, 0, "", &mut out);
    if out.is_empty() {
        return Err(t("โหลดรายการไม่สำเร็จ ลองใหม่อีกครั้ง").to_string());
    }
    Ok(out)
}

// ------------------------------------------------------------------ Chromebook

pub const CHROME_LIST: &str = "https://dl.google.com/dl/edgedl/chromeos/recovery/recovery.conf";

/// recovery.conf: blocks of key=value lines separated by blank lines.
pub fn parse_recovery_conf(text: &str) -> Vec<Image> {
    let mut out = vec![];
    for block in text.replace("\r\n", "\n").split("\n\n") {
        let mut name = String::new();
        let mut url = String::new();
        let mut sha1 = String::new();
        let mut size = 0u64;
        let mut maker = String::new();
        let mut desc = String::new();
        let mut hw = vec![];
        for l in block.lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            match k.trim() {
                "name" => name = v.trim().to_string(),
                "url" => url = v.trim().to_string(),
                "sha1" => sha1 = v.trim().to_lowercase(),
                "zipfilesize" => size = v.trim().parse().unwrap_or(0),
                "manufacturer" => maker = v.trim().to_string(),
                "desc" => desc = v.trim().to_string(),
                "hwidmatch" => hw.push(v.trim().trim_start_matches('^').split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_string()),
                _ => {}
            }
        }
        if name.is_empty() || !url.starts_with("http") {
            continue;
        }
        hw.retain(|h| !h.is_empty());
        hw.dedup();
        let description = if desc.is_empty() { hw.join(", ") } else { format!("{desc} · {}", hw.join(", ")) };
        out.push(Image { name, description, url, sha256: None, sha1: if sha1.len() == 40 { Some(sha1) } else { None }, size, devices: hw, group: maker });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn load_chromebooks() -> Result<Vec<Image>, String> {
    let text = crate::download::get_text(CHROME_LIST)?;
    let out = parse_recovery_conf(&text);
    if out.is_empty() {
        return Err(t("โหลดรายการไม่สำเร็จ ลองใหม่อีกครั้ง").to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_list() {
        let root: Value = serde_json::from_str(r#"{"imager":{},"os_list":[
          {"name":"Raspberry Pi OS (64-bit)","description":"Recommended","url":"https://x/a.img.xz","image_download_sha256":"AA00000000000000000000000000000000000000000000000000000000000000","image_download_size":1276028096,"devices":["pi5-64bit","pi4-64bit"]},
          {"name":"Other","subitems":[{"name":"Lite","url":"https://x/b.img.xz","image_download_size":"5","devices":["pi3-64bit"]},{"name":"Erase","url":"internal://format"}]},
          {"name":"Media","subitems_url":"https://x/media.json"}
        ]}"#).unwrap();
        let fetch = |u: &str| -> Option<Value> {
            if u.ends_with("media.json") {
                serde_json::from_str(r#"{"os_list":[{"name":"LibreELEC","url":"https://x/le.img.gz"}]}"#).ok()
            } else {
                None
            }
        };
        let mut out = vec![];
        pi_images(&root, &fetch, 0, "", &mut out);
        assert_eq!(out.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["Raspberry Pi OS (64-bit)", "Lite", "LibreELEC"]);
        assert_eq!(out[0].sha256.as_deref(), Some("aa00000000000000000000000000000000000000000000000000000000000000"));
        assert_eq!(out[1].size, 5);
        assert_eq!(out[2].group, "Media");
        assert_eq!(for_model(&out, "pi5").len(), 2);
        assert_eq!(for_model(&out, "pi3").len(), 2);
    }

    #[test]
    #[ignore]
    fn live_lists() {
        // files fetched with curl into ADITECH_LIVE (the test sandbox cannot use ureq's TLS)
        let dir = std::path::PathBuf::from(std::env::var("ADITECH_LIVE").unwrap());
        let root: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("pi.json")).unwrap()).unwrap();
        let mut pi = vec![];
        pi_images(&root, &|_| None, 0, "", &mut pi);
        let cb = parse_recovery_conf(&std::fs::read_to_string(dir.join("rc.conf")).unwrap());
        for (name, tag) in PI_MODELS {
            eprintln!("{name}: {}", for_model(&pi, tag).len());
        }
        eprintln!("pi total {} with sha {}", pi.len(), pi.iter().filter(|i| i.sha256.is_some()).count());
        for i in pi.iter().take(6) {
            eprintln!("  [{}] {} {} {:?}", i.group, i.name, i.url, i.devices);
        }
        eprintln!("chromebooks {} with sha1 {}", cb.len(), cb.iter().filter(|i| i.sha1.is_some()).count());
        for i in cb.iter().take(3) {
            eprintln!("  {} | {} | {}", i.name, i.description, i.url);
        }
        assert!(pi.len() > 20 && cb.len() > 100);
    }

    #[test]
    fn chromebooks() {
        let conf = "recovery_tool_version=0.9.2\n\nname=Acer Chromebook 11 (C720)\nmanufacturer=Acer\nhwidmatch=^PEPPY .*\nurl=https://dl.google.com/dl/edgedl/chromeos/recovery/chromeos_x_peppy.bin.zip\nsha1=ABCDEF0123456789ABCDEF0123456789ABCDEF01\nzipfilesize=1000\n\nname=Broken\nurl=\n";
        let l = parse_recovery_conf(conf);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].devices, ["PEPPY"]);
        assert_eq!(l[0].sha1.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef01"));
        assert_eq!(l[0].group, "Acer");
    }
}

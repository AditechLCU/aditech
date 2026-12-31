//! Downloads ISO files from the official sites and checks them against the official SHA-256 list.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::Sha256;

use crate::disk::Job;
use crate::i18n::{t, tf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cat {
    Windows,
    Popular,
    Ubuntu,
    Linux,
    Gaming,
    Server,
    Security,
    Rescue,
    Other,
}

pub const CATS: [Cat; 9] = [Cat::Windows, Cat::Popular, Cat::Ubuntu, Cat::Linux, Cat::Gaming, Cat::Server, Cat::Security, Cat::Rescue, Cat::Other];

impl Cat {
    pub fn name(self) -> &'static str {
        match self {
            Cat::Windows => "Windows",
            Cat::Popular => "Linux ยอดนิยม",
            Cat::Ubuntu => "ตระกูล Ubuntu",
            Cat::Linux => "Linux สายอื่น ๆ",
            Cat::Gaming => "สายเกม",
            Cat::Server => "เซิร์ฟเวอร์และ NAS",
            Cat::Security => "ความปลอดภัยและความเป็นส่วนตัว",
            Cat::Rescue => "กู้ข้อมูลและซ่อมเครื่อง",
            Cat::Other => "OS อื่น ๆ",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tag {
    Beginner,
    LikeWindows,
    LikeMac,
    Light,
    Gaming,
    Server,
    Security,
    Privacy,
    Rescue,
    Advanced,
    Trial,
    Stable,
    Newest,
    Nas,
    Firewall,
    Arm,
    Retro,
}

impl Tag {
    pub fn name(self) -> &'static str {
        match self {
            Tag::Beginner => "เหมาะกับมือใหม่",
            Tag::LikeWindows => "หน้าตาคล้าย Windows",
            Tag::LikeMac => "หน้าตาคล้าย Mac",
            Tag::Light => "เบา เครื่องเก่าก็ไหว",
            Tag::Gaming => "เล่นเกม",
            Tag::Server => "เซิร์ฟเวอร์",
            Tag::Security => "ทดสอบความปลอดภัย",
            Tag::Privacy => "เน้นความเป็นส่วนตัว",
            Tag::Rescue => "กู้ข้อมูล / ซ่อมเครื่อง",
            Tag::Advanced => "สำหรับคนชอบลอง",
            Tag::Trial => "ทดลองใช้ฟรีแบบจำกัดเวลา",
            Tag::Stable => "เสถียร ใช้ยาว",
            Tag::Newest => "ซอฟต์แวร์ใหม่ล่าสุด",
            Tag::Nas => "NAS / เก็บไฟล์",
            Tag::Firewall => "ไฟร์วอลล์ / เราเตอร์",
            Tag::Arm => "สำหรับเครื่อง ARM",
            Tag::Retro => "แปลกใหม่ / ย้อนยุค",
        }
    }
}

/// Where the file comes from.
#[derive(Clone, Copy, Debug)]
pub enum Src {
    /// opens the official download page (vendor does not allow direct downloads, or has many choices)
    Page(&'static str),
    /// Ubuntu style: newest LTS folder in `root`, then `sub`, a checksum list and the file whose name ends with `want`
    Lts { root: &'static str, sub: &'static str, sums: &'static str, want: &'static str },
    /// newest numbered folder in `root` (`major` = only whole numbers like 10, not 10.1)
    Newest { root: &'static str, major: bool, sub: &'static str, sums: &'static str, want: &'static str, has: &'static str },
    /// fixed folder with a checksum list
    Dir { base: &'static str, sums: &'static str, want: &'static str, has: &'static str },
    /// one file and its own .sha256
    Fixed { url: &'static str, sha: &'static str },
    /// Fedora edition folder ("Workstation")
    Fedora(&'static str),
    /// a direct link without an official checksum
    Url(&'static str),
}

pub struct Item {
    pub name: &'static str,
    pub cat: Cat,
    pub tags: &'static [Tag],
    pub src: Src,
}

use Tag::*;

macro_rules! flavour {
    ($name:expr, $dir:expr, $tags:expr) => {
        Item { name: $name, cat: Cat::Ubuntu, tags: $tags, src: Src::Lts { root: concat!("https://cdimage.ubuntu.com/", $dir, "/releases/"), sub: "release/", sums: "SHA256SUMS", want: "amd64.iso" } }
    };
}

pub static CATALOG: &[Item] = &[
    // Windows: Microsoft only hands out ISOs through its own pages
    Item { name: "Windows 11", cat: Cat::Windows, tags: &[Beginner], src: Src::Page("https://www.microsoft.com/software-download/windows11") },
    Item { name: "Windows 11 ARM64", cat: Cat::Windows, tags: &[Arm], src: Src::Page("https://www.microsoft.com/software-download/windows11arm64") },
    Item { name: "Windows 10", cat: Cat::Windows, tags: &[Stable], src: Src::Page("https://www.microsoft.com/software-download/windows10ISO") },
    Item { name: "Windows 11 Enterprise", cat: Cat::Windows, tags: &[Trial], src: Src::Page("https://www.microsoft.com/evalcenter/evaluate-windows-11-enterprise") },
    Item { name: "Windows 11 IoT Enterprise LTSC", cat: Cat::Windows, tags: &[Trial, Stable, Light], src: Src::Page("https://www.microsoft.com/evalcenter/evaluate-windows-11-iot-enterprise-ltsc") },
    Item { name: "Windows Server 2025", cat: Cat::Windows, tags: &[Trial, Server], src: Src::Page("https://www.microsoft.com/evalcenter/evaluate-windows-server-2025") },
    Item { name: "Windows Server 2022", cat: Cat::Windows, tags: &[Trial, Server], src: Src::Page("https://www.microsoft.com/evalcenter/evaluate-windows-server-2022") },
    // popular Linux
    Item { name: "Ubuntu Desktop (LTS)", cat: Cat::Popular, tags: &[Beginner, Stable], src: Src::Lts { root: "https://releases.ubuntu.com/", sub: "", sums: "SHA256SUMS", want: "desktop-amd64.iso" } },
    Item { name: "Linux Mint Cinnamon", cat: Cat::Popular, tags: &[Beginner, LikeWindows], src: Src::Newest { root: "https://mirrors.kernel.org/linuxmint/stable/", major: false, sub: "", sums: "sha256sum.txt", want: "cinnamon-64bit.iso", has: "" } },
    Item { name: "Linux Mint MATE", cat: Cat::Popular, tags: &[Beginner, Light], src: Src::Newest { root: "https://mirrors.kernel.org/linuxmint/stable/", major: false, sub: "", sums: "sha256sum.txt", want: "mate-64bit.iso", has: "" } },
    Item { name: "Linux Mint Xfce", cat: Cat::Popular, tags: &[Beginner, Light], src: Src::Newest { root: "https://mirrors.kernel.org/linuxmint/stable/", major: false, sub: "", sums: "sha256sum.txt", want: "xfce-64bit.iso", has: "" } },
    Item { name: "Fedora Workstation", cat: Cat::Popular, tags: &[Newest], src: Src::Fedora("Workstation") },
    Item { name: "Fedora KDE Plasma", cat: Cat::Popular, tags: &[Newest, LikeWindows], src: Src::Page("https://fedoraproject.org/kde/download") },
    Item { name: "Debian (netinst)", cat: Cat::Popular, tags: &[Stable, Server], src: Src::Dir { base: "https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/", sums: "SHA256SUMS", want: "amd64-netinst.iso", has: "" } },
    Item { name: "Debian Live GNOME", cat: Cat::Popular, tags: &[Stable], src: Src::Dir { base: "https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/", sums: "SHA256SUMS", want: "amd64-gnome.iso", has: "" } },
    Item { name: "Debian Live KDE", cat: Cat::Popular, tags: &[Stable, LikeWindows], src: Src::Dir { base: "https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/", sums: "SHA256SUMS", want: "amd64-kde.iso", has: "" } },
    Item { name: "Debian Live Xfce", cat: Cat::Popular, tags: &[Stable, Light], src: Src::Dir { base: "https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/", sums: "SHA256SUMS", want: "amd64-xfce.iso", has: "" } },
    Item { name: "Pop!_OS", cat: Cat::Popular, tags: &[Beginner, Gaming], src: Src::Page("https://system76.com/pop/download/") },
    Item { name: "Zorin OS", cat: Cat::Popular, tags: &[Beginner, LikeWindows], src: Src::Page("https://zorin.com/os/download/") },
    Item { name: "elementary OS", cat: Cat::Popular, tags: &[Beginner, LikeMac], src: Src::Page("https://elementary.io/") },
    Item { name: "Manjaro", cat: Cat::Popular, tags: &[Newest], src: Src::Page("https://manjaro.org/products/download/x86") },
    Item { name: "MX Linux", cat: Cat::Popular, tags: &[Light, Stable], src: Src::Page("https://mxlinux.org/download-links/") },
    Item { name: "openSUSE Tumbleweed", cat: Cat::Popular, tags: &[Newest], src: Src::Fixed { url: "https://download.opensuse.org/tumbleweed/iso/openSUSE-Tumbleweed-DVD-x86_64-Current.iso", sha: "https://download.opensuse.org/tumbleweed/iso/openSUSE-Tumbleweed-DVD-x86_64-Current.iso.sha256" } },
    Item { name: "openSUSE Leap", cat: Cat::Popular, tags: &[Stable], src: Src::Page("https://get.opensuse.org/leap/") },
    // Ubuntu family
    Item { name: "Ubuntu Server (LTS)", cat: Cat::Ubuntu, tags: &[Server, Stable], src: Src::Lts { root: "https://releases.ubuntu.com/", sub: "", sums: "SHA256SUMS", want: "live-server-amd64.iso" } },
    flavour!("Kubuntu (LTS)", "kubuntu", &[LikeWindows]),
    flavour!("Xubuntu (LTS)", "xubuntu", &[Light]),
    flavour!("Lubuntu (LTS)", "lubuntu", &[Light]),
    flavour!("Ubuntu MATE (LTS)", "ubuntu-mate", &[Light, Beginner]),
    flavour!("Ubuntu Budgie (LTS)", "ubuntu-budgie", &[LikeMac]),
    flavour!("Ubuntu Studio (LTS)", "ubuntustudio", &[Advanced]),
    flavour!("Ubuntu Cinnamon (LTS)", "ubuntucinnamon", &[LikeWindows]),
    flavour!("Edubuntu (LTS)", "edubuntu", &[Beginner]),
    flavour!("Ubuntu Kylin (LTS)", "ubuntukylin", &[LikeWindows]),
    Item { name: "Linux Lite", cat: Cat::Ubuntu, tags: &[Light, LikeWindows, Beginner], src: Src::Page("https://www.linuxliteos.com/download.php") },
    Item { name: "Peppermint OS", cat: Cat::Ubuntu, tags: &[Light], src: Src::Page("https://peppermintos.com/") },
    Item { name: "KDE neon", cat: Cat::Ubuntu, tags: &[Newest], src: Src::Page("https://neon.kde.org/download") },
    // other Linux
    Item { name: "Arch Linux", cat: Cat::Linux, tags: &[Advanced, Newest], src: Src::Dir { base: "https://geo.mirror.pkgbuild.com/iso/latest/", sums: "sha256sums.txt", want: "x86_64.iso", has: "archlinux-2" } },
    Item { name: "EndeavourOS", cat: Cat::Linux, tags: &[Newest], src: Src::Page("https://endeavouros.com/") },
    Item { name: "Garuda Linux", cat: Cat::Linux, tags: &[Gaming, Newest], src: Src::Page("https://garudalinux.org/editions") },
    Item { name: "AlmaLinux", cat: Cat::Linux, tags: &[Server, Stable], src: Src::Newest { root: "https://repo.almalinux.org/almalinux/", major: true, sub: "isos/x86_64/", sums: "CHECKSUM", want: ".iso", has: "dvd" } },
    Item { name: "Rocky Linux", cat: Cat::Linux, tags: &[Server, Stable], src: Src::Newest { root: "https://download.rockylinux.org/pub/rocky/", major: true, sub: "isos/x86_64/", sums: "CHECKSUM", want: ".iso", has: "dvd" } },
    Item { name: "CentOS Stream", cat: Cat::Linux, tags: &[Server], src: Src::Page("https://www.centos.org/download/") },
    Item { name: "Deepin", cat: Cat::Linux, tags: &[LikeMac, Beginner], src: Src::Page("https://www.deepin.org/en/download/") },
    Item { name: "Solus", cat: Cat::Linux, tags: &[Beginner], src: Src::Page("https://getsol.us/download/") },
    Item { name: "NixOS", cat: Cat::Linux, tags: &[Advanced], src: Src::Page("https://nixos.org/download/") },
    Item { name: "Void Linux", cat: Cat::Linux, tags: &[Advanced, Light], src: Src::Page("https://voidlinux.org/download/") },
    Item { name: "Gentoo", cat: Cat::Linux, tags: &[Advanced], src: Src::Page("https://www.gentoo.org/downloads/") },
    Item { name: "Alpine Linux", cat: Cat::Linux, tags: &[Light, Server, Advanced], src: Src::Page("https://alpinelinux.org/downloads/") },
    Item { name: "Slackware", cat: Cat::Linux, tags: &[Advanced, Retro], src: Src::Page("https://www.slackware.com/getslack/") },
    Item { name: "antiX", cat: Cat::Linux, tags: &[Light], src: Src::Page("https://antixlinux.com/download/") },
    Item { name: "Puppy Linux", cat: Cat::Linux, tags: &[Light], src: Src::Page("https://puppylinux-woof-ce.github.io/") },
    Item { name: "Tiny Core Linux", cat: Cat::Linux, tags: &[Light, Advanced], src: Src::Page("https://tinycorelinux.net/downloads.html") },
    // gaming
    Item { name: "Bazzite", cat: Cat::Gaming, tags: &[Gaming, Beginner], src: Src::Page("https://bazzite.gg/") },
    Item { name: "CachyOS", cat: Cat::Gaming, tags: &[Gaming, Newest], src: Src::Page("https://cachyos.org/download/") },
    Item { name: "Nobara", cat: Cat::Gaming, tags: &[Gaming], src: Src::Page("https://nobaraproject.org/") },
    Item { name: "Batocera", cat: Cat::Gaming, tags: &[Gaming, Retro], src: Src::Page("https://batocera.org/download") },
    // servers / NAS / firewall
    Item { name: "Proxmox VE", cat: Cat::Server, tags: &[Server], src: Src::Page("https://www.proxmox.com/en/downloads") },
    Item { name: "TrueNAS", cat: Cat::Server, tags: &[Nas], src: Src::Page("https://www.truenas.com/download/") },
    Item { name: "OpenMediaVault", cat: Cat::Server, tags: &[Nas, Light], src: Src::Page("https://www.openmediavault.org/download.html") },
    Item { name: "Unraid", cat: Cat::Server, tags: &[Nas, Trial], src: Src::Page("https://unraid.net/download") },
    Item { name: "OPNsense", cat: Cat::Server, tags: &[Firewall], src: Src::Page("https://opnsense.org/download/") },
    Item { name: "pfSense CE", cat: Cat::Server, tags: &[Firewall], src: Src::Page("https://www.pfsense.org/download/") },
    // security / privacy
    Item { name: "Kali Linux (installer)", cat: Cat::Security, tags: &[Security], src: Src::Dir { base: "https://cdimage.kali.org/current/", sums: "SHA256SUMS", want: "installer-amd64.iso", has: "" } },
    Item { name: "Kali Linux (live)", cat: Cat::Security, tags: &[Security], src: Src::Dir { base: "https://cdimage.kali.org/current/", sums: "SHA256SUMS", want: "live-amd64.iso", has: "" } },
    Item { name: "Parrot OS", cat: Cat::Security, tags: &[Security, Privacy], src: Src::Page("https://parrotsec.org/download/") },
    Item { name: "Tails", cat: Cat::Security, tags: &[Privacy], src: Src::Page("https://tails.net/install/") },
    Item { name: "Qubes OS", cat: Cat::Security, tags: &[Privacy, Advanced], src: Src::Page("https://www.qubes-os.org/downloads/") },
    Item { name: "BlackArch", cat: Cat::Security, tags: &[Security, Advanced], src: Src::Page("https://blackarch.org/downloads.html") },
    // rescue
    Item { name: "Hiren's BootCD PE", cat: Cat::Rescue, tags: &[Rescue, LikeWindows], src: Src::Page("https://www.hirensbootcd.org/download/") },
    Item { name: "SystemRescue", cat: Cat::Rescue, tags: &[Rescue], src: Src::Page("https://www.system-rescue.org/Download/") },
    Item { name: "GParted Live", cat: Cat::Rescue, tags: &[Rescue], src: Src::Page("https://gparted.org/download.php") },
    Item { name: "Clonezilla", cat: Cat::Rescue, tags: &[Rescue], src: Src::Page("https://clonezilla.org/downloads.php") },
    Item { name: "Rescuezilla", cat: Cat::Rescue, tags: &[Rescue, Beginner], src: Src::Page("https://rescuezilla.com/download") },
    Item { name: "Memtest86+", cat: Cat::Rescue, tags: &[Rescue], src: Src::Page("https://www.memtest.org/") },
    // other operating systems
    Item { name: "ChromeOS Flex", cat: Cat::Other, tags: &[Light, Beginner], src: Src::Page("https://chromeenterprise.google/os/chromeosflex/") },
    Item { name: "Bliss OS (Android)", cat: Cat::Other, tags: &[Gaming, Retro], src: Src::Page("https://blissos.org/") },
    Item { name: "FreeBSD", cat: Cat::Other, tags: &[Server, Advanced], src: Src::Page("https://www.freebsd.org/where/") },
    Item { name: "GhostBSD", cat: Cat::Other, tags: &[Beginner, Advanced], src: Src::Page("https://www.ghostbsd.org/download") },
    Item { name: "OpenBSD", cat: Cat::Other, tags: &[Security, Advanced], src: Src::Page("https://www.openbsd.org/faq/faq4.html#Download") },
    Item { name: "NetBSD", cat: Cat::Other, tags: &[Advanced, Retro], src: Src::Page("https://www.netbsd.org/releases/") },
    Item { name: "Haiku", cat: Cat::Other, tags: &[Retro, Light], src: Src::Page("https://www.haiku-os.org/get-haiku/") },
    Item { name: "ReactOS", cat: Cat::Other, tags: &[Retro, LikeWindows], src: Src::Page("https://reactos.org/download/") },
    Item { name: "FreeDOS", cat: Cat::Other, tags: &[Retro, Light], src: Src::Page("https://www.freedos.org/download/") },
    Item { name: "KolibriOS", cat: Cat::Other, tags: &[Retro, Light], src: Src::Page("https://kolibrios.org/en/download") },
];

fn agent() -> ureq::Agent {
    agent_as("Aditech-BootMaker")
}

pub fn agent_as(user_agent: &str) -> ureq::Agent {
    use std::time::Duration;
    // rustls marks ring as deprecated only because it has no post-quantum key exchange yet
    #[allow(deprecated)]
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()));
    // lets the live tests run behind a proxy with its own certificate
    #[cfg(test)]
    let tls = match std::env::var("SSL_CERT_FILE").ok().and_then(|f| std::fs::read(f).ok()) {
        Some(pem) => tls.root_certs(ureq::tls::RootCerts::from(ureq::tls::parse_pem(&pem).filter_map(|i| match i {
            Ok(ureq::tls::PemItem::Certificate(c)) => Some(c),
            _ => None,
        }))),
        None => tls,
    };
    // the 60 seconds are for each read, not for the whole file: an ISO takes much longer
    ureq::Agent::config_builder()
        .tls_config(tls.build())
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .user_agent(user_agent)
        .build()
        .into()
}

/// Size the server announced, 0 if it did not.
pub fn content_length(r: &ureq::http::Response<ureq::Body>) -> u64 {
    r.headers().get("Content-Length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn get_text(url: &str) -> Result<String, String> {
    agent().get(url).call().map_err(|e| tf("เชื่อมต่อ {0} ไม่ได้: {1}", &[url.to_string(), e.to_string()]))?.body_mut().read_to_string().map_err(|e| e.to_string())
}

/// Folder names in an Apache/nginx listing (href="24.04/" -> "24.04").
pub fn listing_dirs(html: &str) -> Vec<String> {
    html.split("href=\"").skip(1).filter_map(|s| s.split('"').next()).filter(|h| h.ends_with('/') && !h.starts_with('/') && !h.starts_with('.') && !h.contains("://")).map(|h| h.trim_end_matches('/').to_string()).collect()
}

fn ver_key(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Highest version folder that `keep` accepts.
pub fn newest(dirs: &[String], keep: impl Fn(&str) -> bool) -> Option<String> {
    dirs.iter().filter(|d| d.chars().all(|c| c.is_ascii_digit() || c == '.') && !d.is_empty() && keep(d)).max_by_key(|d| ver_key(d)).cloned()
}

/// Ubuntu LTS: even year, April (24.04, 26.04 ...). Point releases like 24.04.3 are folders too; take the base.
fn lts(d: &str) -> bool {
    let p: Vec<&str> = d.split('.').collect();
    p.len() == 2 && p[1] == "04" && p[0].parse::<u32>().map(|y| y % 2 == 0).unwrap_or(false)
}

/// Finds "hash  name" (sha256sum style) or "SHA256 (name) = hash" (Fedora style) for the file whose name matches.
pub fn pick_checksum(text: &str, want: impl Fn(&str) -> bool) -> Option<(String, String)> {
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("SHA256 (") {
            if let Some((name, hash)) = rest.split_once(") = ") {
                if want(name) {
                    return Some((name.to_string(), hash.trim().to_lowercase()));
                }
            }
            continue;
        }
        let mut it = l.split_whitespace();
        if let (Some(hash), Some(name)) = (it.next(), it.next()) {
            let name = name.trim_start_matches('*');
            if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) && want(name) {
                return Some((name.to_string(), hash.to_lowercase()));
            }
        }
    }
    None
}

pub struct Found {
    pub url: String,
    pub file: String,
    pub sha256: String,
}

fn want_fn(want: &'static str, has: &'static str) -> impl Fn(&str) -> bool {
    move |n: &str| n.ends_with(want) && (has.is_empty() || n.contains(has)) && !n.contains("-latest-") && !n.contains("-boot") && !n.contains("minimal")
}

fn from_list(base: &str, sums: &str, want: impl Fn(&str) -> bool) -> Result<Found, String> {
    let text = get_text(&format!("{base}{sums}"))?;
    let (file, sha256) = pick_checksum(&text, want).ok_or_else(|| t("หาไฟล์ในรายการ checksum ไม่พบ").to_string())?;
    Ok(Found { url: format!("{base}{file}"), file, sha256 })
}

/// Looks up the newest release on the official site.
pub fn find(item: &Item) -> Result<Found, String> {
    match item.src {
        Src::Page(_) => Err("page".into()),
        Src::Url(url) => Ok(Found { url: url.to_string(), file: url.rsplit('/').next().unwrap_or("download.img").to_string(), sha256: String::new() }),
        Src::Lts { root, sub, sums, want } => {
            let v = newest(&listing_dirs(&get_text(root)?), lts).ok_or_else(|| tf("หารุ่นล่าสุดของ {0} ไม่พบ", &[item.name.to_string()]))?;
            from_list(&format!("{root}{v}/{sub}"), sums, want_fn(want, ""))
        }
        Src::Newest { root, major, sub, sums, want, has } => {
            let v = newest(&listing_dirs(&get_text(root)?), |d| !major || !d.contains('.')).ok_or_else(|| tf("หารุ่นล่าสุดของ {0} ไม่พบ", &[item.name.to_string()]))?;
            from_list(&format!("{root}{v}/{sub}"), sums, want_fn(want, has))
        }
        Src::Dir { base, sums, want, has } => from_list(base, sums, want_fn(want, has)),
        Src::Fixed { url, sha } => {
            let text = get_text(sha)?;
            let hash = text.split_whitespace().find(|w| w.len() == 64 && w.chars().all(|c| c.is_ascii_hexdigit())).ok_or_else(|| t("หาไฟล์ในรายการ checksum ไม่พบ").to_string())?;
            Ok(Found { url: url.to_string(), file: url.rsplit('/').next().unwrap_or("download.iso").to_string(), sha256: hash.to_lowercase() })
        }
        Src::Fedora(edition) => {
            let root = "https://dl.fedoraproject.org/pub/fedora/linux/releases/";
            let v = newest(&listing_dirs(&get_text(root)?), |d| !d.contains('.')).ok_or("Fedora?")?;
            let dir = format!("{root}{v}/{edition}/x86_64/iso/");
            let html = get_text(&dir)?;
            let sums = html.split("href=\"").skip(1).filter_map(|s| s.split('"').next()).find(|h| h.ends_with("CHECKSUM")).ok_or("Fedora CHECKSUM?")?.to_string();
            from_list(&dir, &sums, |n: &str| n.ends_with(".iso"))
        }
    }
}

/// Downloads with progress, checks SHA-256 (or SHA-1) and keeps the file only if it matches.
/// An empty `f.sha256` means the vendor publishes no checksum.
pub fn download(f: &Found, folder: &Path, job: &Job) -> Result<PathBuf, String> {
    download_checked(&f.url, &f.file, Some(f.sha256.as_str()).filter(|s| !s.is_empty()), None, folder, job)
}

pub fn download_checked(url: &str, file: &str, sha256: Option<&str>, sha1: Option<&str>, folder: &Path, job: &Job) -> Result<PathBuf, String> {
    use sha1::Digest as _;
    let file: String = file.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let dest = folder.join(&file);
    let part = folder.join(format!("{file}.part"));
    job.set_stage(tf("กำลังดาวน์โหลด {0}", &[file.clone()]));
    let resp = agent().get(url).call().map_err(|e| tf("ดาวน์โหลดไม่ได้: {0}", &[e.to_string()]))?;
    let total: u64 = crate::download::content_length(&resp);
    let mut r = resp.into_body().into_reader();
    let mut out = File::create(&part).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut h1 = sha1::Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    let res = (|| -> Result<(), String> {
        loop {
            job.cancelled_pub()?;
            let n = r.read(&mut buf).map_err(|e| tf("การดาวน์โหลดขาดตอน: {0}", &[e.to_string()]))?;
            if n == 0 {
                break;
            }
            if sha256.is_some() {
                h.update(&buf[..n]);
            }
            if sha1.is_some() {
                h1.update(&buf[..n]);
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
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
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let bad = sha256.map(|w| hex(&h.finalize()) != w.to_lowercase()).unwrap_or(false) || sha1.map(|w| hex(&h1.finalize()) != w.to_lowercase()).unwrap_or(false);
    if bad {
        let _ = std::fs::remove_file(&part);
        return Err(t("ไฟล์ที่ดาวน์โหลดเสียหาย (SHA-256 ไม่ตรงกับเว็บทางการ) ลบทิ้งแล้ว ลองใหม่อีกครั้ง").to_string());
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    job.set_stage(if sha256.is_some() || sha1.is_some() { t("ดาวน์โหลดเสร็จและตรวจ SHA-256 ผ่านแล้ว") } else { t("ดาวน์โหลดเสร็จแล้ว") });
    Ok(dest)
}

/// Steam Deck and other handheld gaming PCs.
pub static HANDHELD: &[Item] = &[
    Item { name: "SteamOS Recovery (Steam Deck)", cat: Cat::Gaming, tags: &[Gaming], src: Src::Url("https://steamdeck-images.steamos.cloud/recovery/steamdeck-repair-latest.img.bz2") },
    Item { name: "SteamOS (PC / Steam Machine / handheld)", cat: Cat::Gaming, tags: &[Gaming, Newest], src: Src::Page("https://help.steampowered.com/en/faqs/view/65B4-2AA3-5F37-4227") },
    Item { name: "Bazzite (ROG Ally, Legion Go, Steam Deck)", cat: Cat::Gaming, tags: &[Gaming, Beginner], src: Src::Page("https://bazzite.gg/") },
    Item { name: "CachyOS Handheld", cat: Cat::Gaming, tags: &[Gaming], src: Src::Page("https://cachyos.org/download/") },
    Item { name: "Windows 11", cat: Cat::Windows, tags: &[Gaming], src: Src::Page("https://www.microsoft.com/software-download/windows11") },
];

/// Devices that are not set up from a bootable USB drive: official how-to pages.
pub static OTHER_DEVICES: &[Item] = &[
    Item { name: "iPhone (Apple)", cat: Cat::Other, tags: &[Rescue], src: Src::Page("https://support.apple.com/iphone/restore") },
    Item { name: "iPad (Apple)", cat: Cat::Other, tags: &[Rescue], src: Src::Page("https://support.apple.com/ipad/restore") },
    Item { name: "Android: Google Pixel (Android Flash Tool)", cat: Cat::Other, tags: &[Rescue, Advanced], src: Src::Page("https://flash.android.com/") },
    Item { name: "PlayStation 5 / 4: reinstall system software", cat: Cat::Other, tags: &[Gaming, Rescue], src: Src::Page("https://www.playstation.com/support/hardware/reinstall-playstation-system-software-safe-mode/") },
    Item { name: "Xbox: offline system update (OSU1)", cat: Cat::Other, tags: &[Gaming, Rescue], src: Src::Page("https://support.xbox.com/help/hardware-network/console/offline-system-update") },
    Item { name: "Armbian (Orange Pi, Rock Pi, Odroid ...)", cat: Cat::Other, tags: &[Light, Advanced], src: Src::Page("https://www.armbian.com/download/") },
    Item { name: "LibreELEC (TV box / Kodi)", cat: Cat::Other, tags: &[Light, Beginner], src: Src::Page("https://libreelec.tv/downloads/") },
    Item { name: "Home Assistant OS", cat: Cat::Other, tags: &[Server], src: Src::Page("https://www.home-assistant.io/installation/") },
    Item { name: "OpenWrt (router)", cat: Cat::Other, tags: &[Firewall, Advanced], src: Src::Page("https://firmware-selector.openwrt.org/") },
];

pub fn downloads_folder() -> PathBuf {
    std::env::var("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")).unwrap_or_else(|_| std::env::temp_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file far over ureq's 10 MB default limit, with its checksum, from a server of our own.
    #[test]
    fn big_file_and_checksum() {
        use sha2::Digest as _;
        let data: std::sync::Arc<Vec<u8>> = std::sync::Arc::new((0..25_000_003u32).map(|i| (i % 253) as u8).collect());
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a.iso", srv.local_addr().unwrap());
        let d = data.clone();
        std::thread::spawn(move || {
            for s in srv.incoming().take(3) {
                let mut s = s.unwrap();
                let _ = s.read(&mut [0u8; 4096]);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", d.len());
                let _ = s.write_all(&d);
            }
        });
        let sha: String = Sha256::digest(&data[..]).iter().map(|x| format!("{x:02x}")).collect();
        let dir = tempfile::tempdir().unwrap();
        let job = Job::new();
        let p = download_checked(&url, "a.iso", Some(&sha), None, dir.path(), &job).unwrap();
        assert!(std::fs::read(&p).unwrap() == *data);
        std::fs::remove_file(&p).unwrap();
        assert_eq!(content_length(&agent().get(&url).call().unwrap()), data.len() as u64);
        // a wrong checksum leaves nothing behind
        assert!(download_checked(&url, "a.iso", Some(&"0".repeat(64)), None, dir.path(), &job).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// Looks up every distro on its real site: `cargo test live_find -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_find() {
        for i in CATALOG.iter().chain(HANDHELD).chain(OTHER_DEVICES).filter(|i| !matches!(i.src, Src::Page(_))) {
            match find(i) {
                Ok(f) => println!("OK   {} -> {} {}", i.name, f.file, &f.sha256.get(..12).unwrap_or("-")),
                Err(e) => println!("FAIL {} {e}", i.name),
            }
        }
        let a = crate::macrec::ask_apple(&crate::macrec::VERSIONS[1]).map(|a| (a.dmg_url, a.dmg_token.len()));
        println!("Apple {a:?}");
    }

    #[test]
    fn parsing() {
        let html = r#"<a href="22.04/">22.04/</a> <a href="24.04/">24.04/</a> <a href="24.04.3/">x</a> <a href="25.10/">x</a> <a href="noble/">x</a> <a href="../">up</a> <a href="https://x/">e</a>"#;
        let d = listing_dirs(html);
        assert_eq!(newest(&d, lts).unwrap(), "24.04");
        assert_eq!(newest(&d, |_| true).unwrap(), "25.10");
        let sums = "aaaa  x\n".to_string() + &"a".repeat(64) + " *ubuntu-24.04.3-live-server-amd64.iso\n" + &"b".repeat(64) + " *ubuntu-24.04.3-desktop-amd64.iso\n";
        assert_eq!(pick_checksum(&sums, |n| n.ends_with("desktop-amd64.iso")).unwrap(), ("ubuntu-24.04.3-desktop-amd64.iso".to_string(), "b".repeat(64)));
        let fed = format!("# comment\nSHA256 (Fedora-Workstation-Live-43-1.6.x86_64.iso) = {}\n", "C".repeat(64));
        assert_eq!(pick_checksum(&fed, |n| n.ends_with(".iso")).unwrap().1, "c".repeat(64));
        let arch = format!("{}  archlinux-2026.12.01-x86_64.iso\n{}  archlinux-x86_64.iso\n", "a".repeat(64), "a".repeat(64));
        assert_eq!(pick_checksum(&arch, want_fn("x86_64.iso", "archlinux-2")).unwrap().0, "archlinux-2026.12.01-x86_64.iso");
        let rocky = format!("SHA256 (Rocky-10-latest-x86_64-dvd.iso) = {0}\nSHA256 (Rocky-10.1-x86_64-boot.iso) = {0}\nSHA256 (Rocky-10.1-x86_64-dvd1.iso) = {0}\n", "d".repeat(64));
        assert_eq!(pick_checksum(&rocky, want_fn(".iso", "dvd")).unwrap().0, "Rocky-10.1-x86_64-dvd1.iso");
        assert!(CATALOG.len() > 70);
        for c in CATS {
            assert!(CATALOG.iter().any(|i| i.cat == c));
        }
    }
}

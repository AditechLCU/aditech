//! Everything the cleaner can clean, with its safety tier and an honest note.
use crate::clean::{Filter, Target};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tier {
    /// safe: caches, temp, logs, crash dumps
    Safe,
    /// works, but has a side effect the user should know about
    Advanced,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Files(Vec<Target>),
    RecycleBin,
    /// clear all Windows event logs (wevtutil)
    EventLogs,
    /// DISM component store cleanup (the supported way to shrink WinSxS)
    Dism { reset_base: bool },
    /// Windows.old, $Windows.~BT, $Windows.~WS via Windows' own cleanup (cleanmgr)
    PreviousWindows,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub tier: Tier,
    pub default_on: bool,
    pub kind: Kind,
    /// side effect / warning, shown in amber
    pub note: Option<&'static str>,
    /// processes that lock these files (warn the user to close them)
    pub apps: &'static [&'static str],
    /// folders shown in the "what's inside" tooltip
    pub show_paths: Vec<PathBuf>,
}

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

fn all_files(root: PathBuf) -> Target {
    Target { root, filter: Filter { recursive: true, ..Default::default() } }
}

fn older(root: PathBuf, hours: u64) -> Target {
    Target { root, filter: Filter { recursive: true, min_age_hours: hours, ..Default::default() } }
}

fn ext(root: PathBuf, exts: &[&'static str], recursive: bool) -> Target {
    Target { root, filter: Filter { recursive, exts: exts.to_vec(), ..Default::default() } }
}

fn named(root: PathBuf, names: &[&'static str]) -> Target {
    Target { root, filter: Filter { names: names.to_vec(), ..Default::default() } }
}

/// Browser profile folders ("Default", "Profile 1", "Guest Profile" …) inside a Chromium "User Data" folder.
fn chromium_profiles(user_data: &PathBuf) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(user_data) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if (n == "Default" || n.starts_with("Profile ") || n == "Guest Profile") && e.path().is_dir() {
                v.push(e.path());
            }
        }
    }
    v
}

fn chromium_caches(user_data: PathBuf, out: &mut Vec<Target>, show: &mut Vec<PathBuf>) {
    if !user_data.is_dir() {
        return;
    }
    show.push(user_data.clone());
    // only cache folders: passwords, bookmarks, history, cookies and extensions are not touched
    for p in chromium_profiles(&user_data) {
        for sub in ["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache"] {
            out.push(all_files(p.join(sub)));
        }
    }
    for sub in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"] {
        out.push(all_files(user_data.join(sub)));
    }
}

pub fn all() -> Vec<Item> {
    let win = env("SystemRoot").or_else(|| env("windir")).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let local = env("LOCALAPPDATA").unwrap_or_default();
    let roaming = env("APPDATA").unwrap_or_default();
    let pdata = env("ProgramData").unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let user_temp = env("TEMP").filter(|p| p.ends_with("Temp")).unwrap_or_else(|| local.join("Temp"));
    let locallow = local.parent().map(|p| p.join("LocalLow")).unwrap_or_default();

    let mut items = Vec::new();

    // ------------------------------------------------------------ safe
    items.push(Item {
        id: "temp",
        title: crate::i18n::t("ไฟล์ชั่วคราว (Temp)"),
        desc: crate::i18n::t("Temp ของผู้ใช้และของ Windows เฉพาะไฟล์ที่เก่ากว่า 1 วัน"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![older(user_temp.clone(), 24), older(win.join("Temp"), 24)]),
        note: None,
        apps: &[],
        show_paths: vec![user_temp.clone(), win.join("Temp")],
    });

    let mut br = Vec::new();
    let mut br_show = Vec::new();
    chromium_caches(local.join(r"Google\Chrome\User Data"), &mut br, &mut br_show);
    chromium_caches(local.join(r"Microsoft\Edge\User Data"), &mut br, &mut br_show);
    chromium_caches(local.join(r"BraveSoftware\Brave-Browser\User Data"), &mut br, &mut br_show);
    chromium_caches(local.join(r"Vivaldi\User Data"), &mut br, &mut br_show);
    let ff = local.join(r"Mozilla\Firefox\Profiles");
    if let Ok(rd) = std::fs::read_dir(&ff) {
        br_show.push(ff.clone());
        for e in rd.flatten() {
            br.push(all_files(e.path().join("cache2")));
            br.push(all_files(e.path().join("startupCache")));
        }
    }
    items.push(Item {
        id: "browser",
        title: crate::i18n::t("แคชเบราว์เซอร์"),
        desc: crate::i18n::t("Chrome · Edge · Brave · Vivaldi · Firefox เฉพาะแคช รหัสผ่าน บุ๊กมาร์ก ประวัติ และการล็อกอินไม่โดน"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(br),
        note: Some(crate::i18n::t("ปิดเบราว์เซอร์ก่อนจะล้างได้มากกว่า เว็บอาจโหลดช้าลงนิดหน่อยในครั้งแรก")),
        apps: &["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "firefox.exe"],
        show_paths: br_show,
    });

    items.push(Item {
        id: "inetcache",
        title: crate::i18n::t("แคชอินเทอร์เน็ตของ Windows"),
        desc: crate::i18n::t("INetCache ที่แอปของ Windows และ Office ใช้"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![all_files(local.join(r"Microsoft\Windows\INetCache"))]),
        note: None,
        apps: &[],
        show_paths: vec![local.join(r"Microsoft\Windows\INetCache")],
    });

    items.push(Item {
        id: "dumps",
        title: crate::i18n::t("ไฟล์ Crash Dump"),
        desc: crate::i18n::t("ไฟล์ที่ Windows และโปรแกรมเก็บไว้ตอนแครช (MEMORY.DMP, Minidump, CrashDumps, LiveKernelReports)"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![
            named(win.clone(), &["MEMORY.DMP"]),
            all_files(win.join("Minidump")),
            all_files(win.join("LiveKernelReports")),
            all_files(local.join("CrashDumps")),
        ]),
        note: None,
        apps: &[],
        show_paths: vec![win.join("MEMORY.DMP"), win.join("Minidump"), win.join("LiveKernelReports"), local.join("CrashDumps")],
    });

    items.push(Item {
        id: "wer",
        title: crate::i18n::t("รายงานข้อผิดพลาด (WER)"),
        desc: crate::i18n::t("รายงานแครชที่รอส่งให้ Microsoft"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![
            all_files(pdata.join(r"Microsoft\Windows\WER\ReportArchive")),
            all_files(pdata.join(r"Microsoft\Windows\WER\ReportQueue")),
            all_files(pdata.join(r"Microsoft\Windows\WER\Temp")),
            all_files(local.join(r"Microsoft\Windows\WER")),
        ]),
        note: None,
        apps: &[],
        show_paths: vec![pdata.join(r"Microsoft\Windows\WER"), local.join(r"Microsoft\Windows\WER")],
    });

    items.push(Item {
        id: "logs",
        title: crate::i18n::t("ไฟล์ Log ของ Windows"),
        desc: crate::i18n::t("Windows\\Logs (รวม WindowsUpdate, CBS), Panther, setupapi log, Diagnosis ETL"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![
            Target { root: win.join("Logs"), filter: Filter { recursive: true, exts: vec!["log", "etl", "cab", "txt", "old", "bak"], min_age_hours: 24, ..Default::default() } },
            ext(win.join("Panther"), &["log", "etl"], true),
            named(win.join("INF"), &["setupapi.dev.log", "setupapi.app.log", "setupapi.offline.log", "setupapi.setup.log"]),
            ext(pdata.join(r"Microsoft\Windows\Diagnosis\ETLLogs"), &["etl"], true),
        ]),
        note: None,
        apps: &[],
        show_paths: vec![win.join("Logs"), win.join("Panther"), win.join(r"INF\setupapi.dev.log"), pdata.join(r"Microsoft\Windows\Diagnosis")],
    });

    items.push(Item {
        id: "wu",
        title: crate::i18n::t("ไฟล์ดาวน์โหลดอัปเดต Windows"),
        desc: crate::i18n::t("SoftwareDistribution\\Download และแคช Delivery Optimization (อัปเดตที่ติดตั้งไปแล้ว)"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![
            older(win.join(r"SoftwareDistribution\Download"), 48),
            all_files(win.join(r"SoftwareDistribution\DeliveryOptimization")),
            all_files(win.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache")),
            all_files(pdata.join(r"Microsoft\Windows\DeliveryOptimization\Cache")),
        ]),
        note: Some(crate::i18n::t("ถ้ามีอัปเดตที่ยังโหลดค้างอยู่ Windows จะโหลดใหม่เอง")),
        apps: &[],
        show_paths: vec![win.join(r"SoftwareDistribution\Download"), win.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization")],
    });

    items.push(Item {
        id: "thumbs",
        title: crate::i18n::t("แคชรูปตัวอย่าง (Thumbnail)"),
        desc: crate::i18n::t("thumbcache ของ File Explorer"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(vec![
            Target { root: local.join(r"Microsoft\Windows\Explorer"), filter: Filter { prefix: Some("thumbcache_"), ..Default::default() } },
        ]),
        note: Some(crate::i18n::t("รูปตัวอย่างในโฟลเดอร์จะสร้างใหม่เองตอนเปิดดู")),
        apps: &[],
        show_paths: vec![local.join(r"Microsoft\Windows\Explorer")],
    });

    let app_caches = vec![
        all_files(roaming.join(r"discord\Cache")),
        all_files(roaming.join(r"discord\Code Cache")),
        all_files(roaming.join(r"discord\GPUCache")),
        all_files(local.join(r"Spotify\Data")),
        all_files(local.join(r"Steam\htmlcache")),
        all_files(roaming.join(r"Code\Cache")),
        all_files(roaming.join(r"Code\CachedData")),
        all_files(roaming.join(r"Code\Code Cache")),
        all_files(roaming.join(r"Code\GPUCache")),
        all_files(roaming.join(r"Code\logs")),
        all_files(roaming.join(r"Microsoft\Teams\Cache")),
        all_files(roaming.join(r"Microsoft\Teams\Code Cache")),
        all_files(roaming.join(r"Microsoft\Teams\GPUCache")),
        all_files(roaming.join(r"Zoom\data\Cache")),
    ];
    items.push(Item {
        id: "apps",
        title: crate::i18n::t("แคชของแอป"),
        desc: crate::i18n::t("Discord · Spotify · Steam · VS Code · Teams · Zoom เฉพาะแคช การตั้งค่าและบัญชีไม่โดน"),
        tier: Tier::Safe,
        default_on: true,
        kind: Kind::Files(app_caches),
        note: Some(crate::i18n::t("ปิดแอปเหล่านี้ก่อนจะล้างได้มากกว่า")),
        apps: &["discord.exe", "spotify.exe", "steam.exe", "code.exe", "teams.exe", "zoom.exe"],
        show_paths: vec![roaming.join("discord"), local.join("Spotify"), local.join("Steam"), roaming.join("Code")],
    });

    items.push(Item {
        id: "shader",
        title: crate::i18n::t("แคช Shader ของเกม / การ์ดจอ"),
        desc: crate::i18n::t("DirectX (D3DSCache) · NVIDIA · AMD · Intel มักใหญ่หลาย GB"),
        tier: Tier::Safe,
        default_on: false,
        kind: Kind::Files(vec![
            all_files(local.join("D3DSCache")),
            all_files(local.join(r"NVIDIA\DXCache")),
            all_files(local.join(r"NVIDIA\GLCache")),
            all_files(local.join(r"NVIDIA Corporation\NV_Cache")),
            all_files(locallow.join(r"NVIDIA\PerDriverVersion\DXCache")),
            all_files(local.join(r"AMD\DxCache")),
            all_files(local.join(r"AMD\DxcCache")),
            all_files(local.join(r"AMD\VkCache")),
            all_files(local.join(r"AMD\GLCache")),
            all_files(locallow.join(r"Intel\ShaderCache")),
        ]),
        note: Some(crate::i18n::t("เกมจะสร้างแคชใหม่ อาจกระตุกนิดหน่อยตอนเปิดเกมครั้งแรกหลังล้าง")),
        apps: &[],
        show_paths: vec![local.join("D3DSCache"), local.join("NVIDIA"), local.join("AMD")],
    });

    items.push(Item {
        id: "recycle",
        title: crate::i18n::t("ถังขยะ (Recycle Bin)"),
        desc: crate::i18n::t("ไฟล์ที่ลบไว้ในถังขยะทุกไดรฟ์"),
        tier: Tier::Safe,
        default_on: false,
        kind: Kind::RecycleBin,
        note: Some(crate::i18n::t("ลบถาวร กู้คืนไม่ได้ ตรวจในถังขยะก่อนว่าไม่มีไฟล์ที่ต้องการ")),
        apps: &[],
        show_paths: vec![],
    });

    // ------------------------------------------------------------ advanced
    items.push(Item {
        id: "prefetch",
        title: "Prefetch",
        desc: crate::i18n::t("ข้อมูลที่ Windows จำไว้เพื่อเปิดโปรแกรมให้เร็วขึ้น"),
        tier: Tier::Advanced,
        default_on: false,
        kind: Kind::Files(vec![ext(win.join("Prefetch"), &["pf"], false)]),
        note: Some(crate::i18n::t("ได้พื้นที่น้อย และเครื่องจะบูต/เปิดโปรแกรมช้าลงช่วงแรก ไม่แนะนำ เว้นแต่จะแก้ปัญหา")),
        apps: &[],
        show_paths: vec![win.join("Prefetch")],
    });

    items.push(Item {
        id: "eventlogs",
        title: crate::i18n::t("Event Logs ของ Windows"),
        desc: crate::i18n::t("บันทึกเหตุการณ์ทั้งหมดใน Event Viewer (System32\\winevt\\Logs)"),
        tier: Tier::Advanced,
        default_on: false,
        kind: Kind::EventLogs,
        note: Some(crate::i18n::t("ล้างแล้วจะดูย้อนหลังไม่ได้ว่าเครื่องเคยมีปัญหาอะไร ถ้าเป็นเครื่ององค์กรอาจขัดกฎการเก็บหลักฐาน")),
        apps: &[],
        show_paths: vec![win.join(r"System32\winevt\Logs")],
    });

    items.push(Item {
        id: "dism",
        title: crate::i18n::t("ล้าง WinSxS (Component Store)"),
        desc: crate::i18n::t("ใช้ DISM ของ Microsoft ลบไฟล์ระบบรุ่นเก่าที่อัปเดตทับไปแล้ว ปลอดภัยกว่าลบเองมาก"),
        tier: Tier::Advanced,
        default_on: false,
        kind: Kind::Dism { reset_base: false },
        note: Some(crate::i18n::t("ใช้เวลา 5–20 นาที ห้ามปิดเครื่องระหว่างทำ")),
        apps: &[],
        show_paths: vec![win.join("WinSxS")],
    });

    items.push(Item {
        id: "resetbase",
        title: crate::i18n::t("WinSxS แบบลึก (ResetBase)"),
        desc: crate::i18n::t("เหมือนข้อบน แต่ลบมากกว่า"),
        tier: Tier::Advanced,
        default_on: false,
        kind: Kind::Dism { reset_base: true },
        note: Some(crate::i18n::t("หลังทำ จะถอนอัปเดตที่ติดตั้งไปแล้วไม่ได้อีก ใช้เวลานาน")),
        apps: &[],
        show_paths: vec![win.join("WinSxS")],
    });

    let sysdrive = env("SystemDrive").map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy()))).unwrap_or_else(|| PathBuf::from(r"C:\"));
    items.push(Item {
        id: "oldwin",
        title: crate::i18n::t("Windows รุ่นก่อน (Windows.old)"),
        desc: crate::i18n::t("Windows.old · $Windows.~BT · $Windows.~WS ที่เหลือจากการอัปเกรด ใช้ตัวล้างของ Windows เอง"),
        tier: Tier::Advanced,
        default_on: false,
        kind: Kind::PreviousWindows,
        note: Some(crate::i18n::t("ลบแล้วย้อนกลับไป Windows รุ่นก่อนไม่ได้ ไฟล์เก่าที่ค้างอยู่ใน Windows.old จะหายด้วย")),
        apps: &[],
        show_paths: vec![sysdrive.join("Windows.old"), sysdrive.join("$Windows.~BT"), sysdrive.join("$Windows.~WS")],
    });

    items
}

/// Folders we deliberately never clean, with the reason (shown to the user).
pub fn never_clean() -> Vec<(&'static str, &'static str)> {
    vec![
        (crate::i18n::t("Windows\\WinSxS (ลบไฟล์เอง)"), crate::i18n::t("ไฟล์ระบบหลักของ Windows ลบเองแล้ว Windows อัปเดต/ซ่อมไม่ได้ ใช้ “ล้าง WinSxS” ซึ่งเรียก DISM แทน")),
        ("Windows\\Installer", crate::i18n::t("ใช้ตอนถอนหรือซ่อมโปรแกรม ลบแล้วถอนโปรแกรมไม่ได้")),
        ("System32\\DriverStore", crate::i18n::t("ไดรเวอร์ทั้งหมดของเครื่อง ลบแล้วอุปกรณ์อาจใช้ไม่ได้")),
        (crate::i18n::t("SoftwareDistribution ทั้งโฟลเดอร์ / DataStore"), crate::i18n::t("เป็นฐานข้อมูลอัปเดต ลบแล้วประวัติอัปเดตหายและอาจต้องโหลดใหม่ทั้งหมด (ล้างเฉพาะ Download ให้แล้ว)")),
        ("AppData\\Roaming · Local\\Packages · Local\\Programs", crate::i18n::t("การตั้งค่า บัญชี และตัวโปรแกรม ลบแล้วแอปหายหรือต้องตั้งค่าใหม่")),
        ("ProgramData", crate::i18n::t("ข้อมูลของโปรแกรมที่ติดตั้ง รวมถึงไลเซนส์และแอนตี้ไวรัส")),
        (crate::i18n::t("User Data ของเบราว์เซอร์ทั้งโฟลเดอร์"), crate::i18n::t("มีรหัสผ่าน บุ๊กมาร์ก และการล็อกอิน (ล้างเฉพาะแคชให้แล้ว)")),
        ("Downloads · Desktop · Documents · Pictures · Videos", crate::i18n::t("ไฟล์งานของคุณ ดูไฟล์ใหญ่แล้วเลือกลบเองได้ในแท็บ “ไฟล์ใหญ่” (ย้ายลงถังขยะ กู้คืนได้)")),
    ]
}

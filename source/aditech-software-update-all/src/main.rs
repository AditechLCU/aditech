// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod aditech;
mod sys;
mod winget;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2};
use sys::{Inventory, Vendor, WuUpdate};
use winget::Upgrade;

const APP_NAME: &str = "Aditech Software Update All";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

const BG: Color32 = Color32::from_rgb(13, 16, 22);
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
const MUTED: Color32 = Color32::from_rgb(140, 150, 170);
const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const BLUE: Color32 = Color32::from_rgb(96, 165, 250);
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);

#[derive(Clone, PartialEq, Debug, Default)]
enum Load {
    #[default]
    Idle,
    Loading,
    Done,
    Failed(String),
}

#[derive(Clone)]
struct Row<T> {
    item: T,
    pick: bool,
    busy: bool,
    /// (text, ok)
    status: Option<(String, bool)>,
}

impl<T> Row<T> {
    fn new(item: T, pick: bool) -> Self {
        Row { item, pick, busy: false, status: None }
    }
}

#[derive(Clone)]
struct VendorRow {
    v: Vendor,
    installed: Option<bool>,
    busy: bool,
    status: Option<(String, bool)>,
}

#[derive(Clone)]
struct AdRow {
    remote: aditech::Remote,
    local: Option<aditech::Local>,
    busy: bool,
    status: Option<(String, bool)>,
}

#[derive(Clone, Default)]
struct State {
    ad: Vec<AdRow>,
    ad_load: Load,
    apps: Vec<Row<Upgrade>>,
    apps_load: Load,
    no_winget: bool,
    wu: Vec<Row<WuUpdate>>,
    wu_load: Load,
    inv: Inventory,
    inv_load: Load,
    vendors: Vec<VendorRow>,
    /// what's being installed right now
    job: Option<String>,
    reboot: bool,
    scanned_at: Option<chrono::DateTime<chrono::Local>>,
    skip: Vec<String>,
}

type Shared = Arc<Mutex<State>>;

fn skip_file() -> std::path::PathBuf {
    std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Aditech").join("Software Update All").join("skip.txt")
}

fn load_skip() -> Vec<String> {
    std::fs::read_to_string(skip_file()).map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()).unwrap_or_default()
}

fn save_skip(v: &[String]) {
    let p = skip_file();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, v.join("\r\n"));
}

fn fmt_size(b: u64) -> String {
    if b >= 1_000_000_000 {
        format!("{:.1} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_000_000 {
        format!("{:.0} MB", b as f64 / 1_048_576.0)
    } else if b > 0 {
        format!("{:.0} KB", b as f64 / 1024.0)
    } else {
        String::new()
    }
}

/// 0 = driver, 1 = BIOS / firmware, 2 = Windows
fn wu_kind(u: &WuUpdate) -> u8 {
    if !u.is_driver {
        2
    } else if sys::is_firmware(u) {
        1
    } else {
        0
    }
}

fn is_gpu(u: &WuUpdate) -> bool {
    u.driver_class.eq_ignore_ascii_case("display") || u.title.to_lowercase().contains("display")
}

struct App {
    st: Shared,
    tab: usize,
    restore_point: bool,
    logo: Option<egui::TextureHandle>,
    admin: bool,
    confirm_reboot: bool,
    confirm_bitlocker: bool,
    bitlocker_msg: Option<(String, bool)>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let st: Shared = Arc::new(Mutex::new(State { skip: load_skip(), ..Default::default() }));
        let mut app = App { st, tab: 0, restore_point: true, logo: None, admin: is_admin(), confirm_reboot: false, confirm_bitlocker: false, bitlocker_msg: None };
        #[cfg(feature = "demo")]
        app.demo();
        #[cfg(not(feature = "demo"))]
        app.scan(cc.egui_ctx.clone());
        app
    }

    fn scan(&mut self, ctx: egui::Context) {
        {
            let mut s = self.st.lock().unwrap();
            if s.apps_load == Load::Loading || s.wu_load == Load::Loading || s.inv_load == Load::Loading || s.job.is_some() {
                return;
            }
            s.apps_load = Load::Loading;
            s.wu_load = Load::Loading;
            s.inv_load = Load::Loading;
            s.scanned_at = Some(chrono::Local::now());
        }
        self.st.lock().unwrap().ad_load = Load::Loading;
        // Aditech's own programs
        let (st, c) = (self.st.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut remote = Err(crate::i18n::t("ยังเข้าเว็บ Aditech ไม่ได้ (เน็ต หรือเว็บยังไม่เปิด)").to_string());
            for url in aditech::VERSIONS_URLS {
                let r = sys::powershell(aditech::PS_FETCH, &[("A_URL", url.to_string())]).and_then(|j| {
                    if j.contains("\"error\"") && !j.contains("\"apps\"") {
                        Err(crate::i18n::t("ยังเข้าเว็บ Aditech ไม่ได้ (เน็ต หรือเว็บยังไม่เปิด)").to_string())
                    } else {
                        aditech::parse_versions(&j)
                    }
                });
                let ok = r.is_ok();
                remote = r;
                if ok {
                    break;
                }
            }
            let locals: Vec<aditech::Local> = aditech::find_exes().iter().filter_map(|p| aditech::exe_info(p)).collect();
            // tidy up copies left from earlier self-updates
            for l in &locals {
                let _ = std::fs::remove_file(format!("{}.old", l.path.display()));
            }
            let mut s = st.lock().unwrap();
            match remote {
                Ok(remotes) => {
                    s.ad = remotes
                        .iter()
                        .map(|r| {
                            // newest copy on this PC
                            let local = locals.iter().filter(|l| aditech::match_app(l, std::slice::from_ref(r)).is_some()).max_by(|a, b| if aditech::newer(&a.version, &b.version) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less }).cloned();
                            AdRow { remote: r.clone(), local, busy: false, status: None }
                        })
                        .collect();
                    s.ad_load = Load::Done;
                }
                Err(e) => s.ad_load = Load::Failed(e),
            }
            c.request_repaint();
        });
        // apps (winget)
        let (st, c) = (self.st.clone(), ctx.clone());
        std::thread::spawn(move || {
            if sys::winget_path().is_none() {
                let mut s = st.lock().unwrap();
                s.no_winget = true;
                s.apps_load = Load::Failed(crate::i18n::t("ไม่พบ winget").into());
                c.request_repaint();
                return;
            }
            let r = sys::winget(&["upgrade", "--include-unknown", "--accept-source-agreements", "--disable-interactivity"]);
            let mut ups = match r {
                Ok((_, out)) => winget::parse_upgrades(&out),
                Err(e) => {
                    st.lock().unwrap().apps_load = Load::Failed(e);
                    c.request_repaint();
                    return;
                }
            };
            if ups.iter().any(|u| u.id.ends_with('…')) {
                let tmp = std::env::temp_dir().join("aditech-winget-export.json");
                let _ = sys::winget(&["export", "-o", &tmp.to_string_lossy(), "--accept-source-agreements", "--disable-interactivity"]);
                let known = winget::export_ids(&std::fs::read_to_string(&tmp).unwrap_or_default());
                winget::complete_ids(&mut ups, &known);
                let _ = std::fs::remove_file(tmp);
            }
            let mut s = st.lock().unwrap();
            let skip = s.skip.clone();
            s.apps = ups.into_iter().map(|u| {
                let pick = !u.explicit && !skip.contains(&u.id) && !u.id.ends_with('…');
                Row::new(u, pick)
            }).collect();
            s.apps_load = Load::Done;
            c.request_repaint();
        });
        // Windows Update (drivers + Windows)
        let (st, c) = (self.st.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = sys::powershell(sys::PS_SCAN_WU, &[]).and_then(|out| sys::parse_wu(&out));
            let mut s = st.lock().unwrap();
            match r {
                Ok(list) => {
                    s.wu = list.into_iter().map(|u| {
                        // BIOS / firmware never pre-ticked; GPU and optional drivers neither
                        let pick = match wu_kind(&u) {
                            1 => false,
                            0 => !is_gpu(&u) && !u.optional,
                            _ => !u.optional,
                        };
                        Row::new(u, pick)
                    }).collect();
                    s.wu_load = Load::Done;
                }
                Err(e) => s.wu_load = Load::Failed(e),
            }
            fix_driver_picks(&mut s);
            c.request_repaint();
        });
        // devices + vendor tools
        let (st, c) = (self.st.clone(), ctx);
        std::thread::spawn(move || {
            let r = sys::powershell(sys::PS_INVENTORY, &[]).and_then(|out| sys::parse_inventory(&out));
            match r {
                Ok(inv) => {
                    let vendors = sys::detect_vendors(&inv);
                    {
                        let mut s = st.lock().unwrap();
                        s.inv = inv;
                        s.vendors = vendors.into_iter().map(|v| VendorRow { v, installed: None, busy: false, status: None }).collect();
                        s.inv_load = Load::Done;
                        fix_driver_picks(&mut s);
                    }
                    c.request_repaint();
                    // which vendor tools are already installed
                    let ids: Vec<(usize, &'static str)> = st.lock().unwrap().vendors.iter().enumerate().filter_map(|(i, v)| v.v.winget.map(|w| (i, w))).collect();
                    for (i, id) in ids {
                        let installed = sys::winget(&["list", "--id", id, "--exact", "--accept-source-agreements", "--disable-interactivity"]).map(|(code, out)| code == 0 && out.contains(id)).ok();
                        st.lock().unwrap().vendors[i].installed = installed;
                        c.request_repaint();
                    }
                }
                Err(e) => {
                    st.lock().unwrap().inv_load = Load::Failed(e);
                    c.request_repaint();
                }
            }
        });
    }

    fn update_apps(&mut self, ctx: egui::Context) {
        let ids: Vec<(usize, String)> = {
            let mut s = self.st.lock().unwrap();
            if s.job.is_some() {
                return;
            }
            s.job = Some(crate::i18n::t("กำลังอัปเดตแอป").into());
            s.apps.iter().enumerate().filter(|(_, r)| r.pick && !r.busy).map(|(i, r)| (i, r.item.id.clone())).collect()
        };
        let st = self.st.clone();
        std::thread::spawn(move || {
            let total = ids.len();
            for (n, (i, id)) in ids.into_iter().enumerate() {
                {
                    let mut s = st.lock().unwrap();
                    s.apps[i].busy = true;
                    s.job = Some(crate::i18n::tf("กำลังอัปเดต {0} ({1}/{2})", &[(s.apps[i].item.name).to_string(), (n + 1).to_string(), (total).to_string()]));
                }
                ctx.request_repaint();
                let r = sys::winget(&["upgrade", "--id", &id, "--exact", "--silent", "--include-unknown", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]);
                let (ok, msg) = match r {
                    Ok((code, _)) => sys::winget_result(code),
                    Err(e) => (false, e),
                };
                let mut s = st.lock().unwrap();
                if msg.contains(crate::i18n::t("รีสตาร์ท")) {
                    s.reboot = true;
                }
                s.apps[i].busy = false;
                s.apps[i].pick = !ok;
                s.apps[i].status = Some((msg, ok));
            }
            st.lock().unwrap().job = None;
            ctx.request_repaint();
        });
    }

    /// kind: 0 drivers, 1 BIOS / firmware (extra checks), 2 Windows
    fn install_wu(&mut self, ctx: egui::Context, kind: u8) {
        let drivers = kind != 2;
        let picked: Vec<(usize, String)> = {
            let mut s = self.st.lock().unwrap();
            if s.job.is_some() {
                return;
            }
            let p: Vec<(usize, String)> = s.wu.iter().enumerate().filter(|(_, r)| r.pick && wu_kind(&r.item) == kind && r.status.as_ref().map_or(true, |x| !x.1)).map(|(i, r)| (i, r.item.id.clone())).collect();
            if p.is_empty() {
                return;
            }
            if kind == 1 {
                let (ok, why) = sys::bios_ready(&s.inv.bios);
                if !ok {
                    for (i, _) in &p {
                        s.wu[*i].status = Some((why.clone(), false));
                    }
                    return;
                }
            }
            for (i, _) in &p {
                s.wu[*i].busy = true;
                s.wu[*i].status = None;
            }
            s.job = Some(match kind { 0 => crate::i18n::t("กำลังเตรียมอัปเดตไดรเวอร์"), 1 => crate::i18n::t("กำลังเตรียมอัปเดต BIOS / เฟิร์มแวร์"), _ => crate::i18n::t("กำลังเตรียมอัปเดต Windows") }.into());
            p
        };
        let st = self.st.clone();
        let restore = drivers && self.restore_point;
        std::thread::spawn(move || {
            if restore {
                st.lock().unwrap().job = Some(crate::i18n::t("กำลังสร้างจุดคืนค่า (Restore Point)…").into());
                ctx.request_repaint();
                let r = sys::powershell(sys::PS_RESTORE_POINT, &[]).unwrap_or_default();
                let r = r.trim();
                if r != "ok" {
                    // don't install drivers without a way back unless the user turns the option off
                    let msg = if r == "disabled" { crate::i18n::t("System Restore ปิดอยู่ จึงยังไม่อัปเดต (เปิด System Restore หรือเอาติ๊ก “สร้างจุดคืนค่า” ออก)").to_string() } else { crate::i18n::tf("สร้างจุดคืนค่าไม่สำเร็จ จึงยังไม่อัปเดต: {0}", &[(r).to_string()]) };
                    let mut s = st.lock().unwrap();
                    for (i, _) in &picked {
                        s.wu[*i].busy = false;
                        s.wu[*i].status = Some((msg.clone(), false));
                    }
                    s.job = None;
                    ctx.request_repaint();
                    return;
                }
            }
            let file = std::env::temp_dir().join("aditech-updater-ids.txt");
            let _ = std::fs::write(&file, picked.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join("\r\n"));
            let total = picked.len();
            st.lock().unwrap().job = Some(crate::i18n::tf("กำลังดาวน์โหลดและติดตั้ง (0/{0})…", &[(total).to_string()]));
            ctx.request_repaint();
            let mut done = 0;
            let r = sys::powershell_stream(sys::PS_INSTALL_WU, &[("ADITECH_IDS", file.to_string_lossy().to_string())], |line| {
                let v: serde_json::Value = serde_json::from_str(line.trim().trim_start_matches('\u{feff}')).unwrap_or_default();
                let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false);
                let reboot = v.get("reboot").and_then(|x| x.as_bool()).unwrap_or(false);
                let msg = v.get("msg").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let mut s = st.lock().unwrap();
                if let Some((i, _)) = picked.iter().find(|p| p.1 == id) {
                    done += 1;
                    s.wu[*i].busy = false;
                    s.wu[*i].pick = !ok;
                    s.wu[*i].status = Some(if ok { (if reboot { crate::i18n::t("ติดตั้งแล้ว ต้องรีสตาร์ท").into() } else { crate::i18n::t("ติดตั้งแล้ว").into() }, true) } else { (crate::i18n::tf("ไม่สำเร็จ ({0})", &[(msg).to_string()]), false) });
                    if reboot {
                        s.reboot = true;
                    }
                    s.job = Some(crate::i18n::tf("กำลังดาวน์โหลดและติดตั้ง ({0}/{1})…", &[(done).to_string(), (total).to_string()]));
                } else if id.is_empty() && !msg.is_empty() {
                    for (i, _) in &picked {
                        if s.wu[*i].busy {
                            s.wu[*i].busy = false;
                            s.wu[*i].status = Some((crate::i18n::tf("ไม่สำเร็จ ({0})", &[(msg).to_string()]), false));
                        }
                    }
                }
                ctx.request_repaint();
            });
            let _ = std::fs::remove_file(&file);
            let mut s = st.lock().unwrap();
            for (i, _) in &picked {
                if s.wu[*i].busy {
                    s.wu[*i].busy = false;
                    s.wu[*i].status = Some((r.as_ref().err().cloned().unwrap_or_else(|| crate::i18n::t("ไม่ได้ติดตั้ง (Windows ไม่พบอัปเดตนี้แล้ว)").into()), false));
                }
            }
            s.job = None;
            ctx.request_repaint();
        });
    }

    /// Update (or install) Aditech programs, one after another.
    fn deploy_aditech(&mut self, ctx: egui::Context, list: Vec<usize>) {
        {
            let mut s = self.st.lock().unwrap();
            if s.job.is_some() || list.is_empty() {
                return;
            }
            s.job = Some(crate::i18n::t("กำลังเตรียม…").into());
        }
        let st = self.st.clone();
        std::thread::spawn(move || {
            for i in list {
                let (row, dest, fresh) = {
                    let mut s = st.lock().unwrap();
                    let row = s.ad[i].clone();
                    let fresh = row.local.is_none();
                    let dest = row.local.as_ref().map(|l| l.path.clone()).unwrap_or_else(|| aditech::install_path(&row.remote));
                    s.ad[i].busy = true;
                    s.job = Some(crate::i18n::tf("กำลัง{0} {1}", &[(if fresh { crate::i18n::t("ติดตั้ง") } else { crate::i18n::t("อัปเดต") }).to_string(), (row.remote.name).to_string()]));
                    (row, dest, fresh)
                };
                ctx.request_repaint();
                let envs = [
                    ("A_URL", row.remote.zip.clone()),
                    ("A_SHA", row.remote.sha256.clone()),
                    ("A_EXE", row.remote.exe.clone()),
                    ("A_DEST", dest.to_string_lossy().to_string()),
                    ("A_SHORTCUT", if fresh { "1".to_string() } else { "0".to_string() }),
                    ("A_NAME", row.remote.name.clone()),
                ];
                let out = sys::powershell(aditech::PS_DEPLOY, &envs).unwrap_or_else(|e| format!("error: {e}"));
                let ok = out.lines().any(|l| l.trim() == "ok");
                let is_self = std::env::current_exe().map(|p| p.to_string_lossy().eq_ignore_ascii_case(&dest.to_string_lossy())).unwrap_or(false);
                let msg = if ok {
                    if is_self {
                        crate::i18n::t("อัปเดตแล้ว ปิดแล้วเปิดโปรแกรมนี้ใหม่").to_string()
                    } else if fresh {
                        crate::i18n::t("ติดตั้งแล้ว อยู่ในเมนู Start").to_string()
                    } else {
                        crate::i18n::t("อัปเดตแล้ว").to_string()
                    }
                } else {
                    out.lines().find(|l| l.starts_with("error")).map(|l| match l.trim_start_matches("error:").trim() {
                        "BADHASH" => crate::i18n::t("ไฟล์ที่โหลดมาไม่ตรงกับที่ Aditech ประกาศไว้ จึงไม่ติดตั้ง").to_string(),
                        "NOEXE" => crate::i18n::t("ไม่พบตัวโปรแกรมในไฟล์ที่โหลดมา").to_string(),
                        other => other.to_string(),
                    }).unwrap_or_else(|| crate::i18n::t("ไม่สำเร็จ").into())
                };
                let mut s = st.lock().unwrap();
                s.ad[i].busy = false;
                if ok {
                    s.ad[i].local = Some(aditech::Local { path: dest, version: s.ad[i].remote.version.clone(), original: s.ad[i].remote.exe.clone() });
                }
                s.ad[i].status = Some((msg, ok));
            }
            st.lock().unwrap().job = None;
            ctx.request_repaint();
        });
    }

    fn install_vendor(&mut self, ctx: egui::Context, i: usize) {
        let id = {
            let mut s = self.st.lock().unwrap();
            if s.job.is_some() {
                return;
            }
            let Some(id) = s.vendors[i].v.winget else { return };
            s.vendors[i].busy = true;
            s.job = Some(crate::i18n::tf("กำลังติดตั้ง {0}", &[crate::i18n::t(s.vendors[i].v.tool).to_string()]));
            id
        };
        let st = self.st.clone();
        std::thread::spawn(move || {
            let r = sys::winget(&["install", "--id", id, "--exact", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]);
            let (ok, msg) = match r {
                Ok((code, _)) => {
                    let (ok, m) = sys::winget_result(code);
                    (ok, if ok { crate::i18n::t("ติดตั้งแล้ว เปิดโปรแกรมเพื่ออัปเดตอุปกรณ์").into() } else { m })
                }
                Err(e) => (false, e),
            };
            let mut s = st.lock().unwrap();
            s.vendors[i].busy = false;
            s.vendors[i].installed = Some(ok || s.vendors[i].installed == Some(true));
            s.vendors[i].status = Some((msg, ok));
            s.job = None;
            ctx.request_repaint();
        });
    }

    #[cfg(feature = "demo")]
    fn demo(&mut self) {
        let mut s = self.st.lock().unwrap();
        let apps = [
            ("Google Chrome", "Google.Chrome", "131.0.6778.86", "131.0.6778.140"),
            ("Discord", "Discord.Discord", "1.0.9170", "1.0.9175"),
            ("7-Zip 23.01 (x64)", "7zip.7zip", "23.01", "24.09"),
            ("VLC media player", "VideoLAN.VLC", "3.0.20", "3.0.21"),
            ("Microsoft Visual C++ 2015-2022 Redistributable (x64)", "Microsoft.VCRedist.2015+.x64", "14.40.33810.0", "14.42.34433.0"),
            ("Steam", "Valve.Steam", "2.10.91.91", "2.10.91.92"),
            ("Python 3.12.4", "Python.Python.3.12", "3.12.4", "3.12.8"),
        ];
        s.apps = apps.iter().map(|(n, i, v, a)| Row::new(Upgrade { name: n.to_string(), id: i.to_string(), version: v.to_string(), available: a.to_string(), source: "winget".into(), explicit: false }, true)).collect();
        s.apps[5].status = Some((crate::i18n::t("อัปเดตแล้ว").into(), true));
        s.apps[5].pick = false;
        s.apps_load = Load::Done;
        let names = [
            ("Aditech PC Spec", "AditechPCSpec.exe", Some("1.0.0"), crate::i18n::t("ดูสเปกเครื่องแบบละเอียดทุกชิ้น สุขภาพ SSD แบตเตอรี่ และเช็ค Windows 11")),
            ("Aditech Net Test", "AditechNetTest.exe", Some("0.9.0"), crate::i18n::t("วัดความเร็วเน็ต และ ping ตอนใช้งานหนัก พร้อม ping แบบสด")),
            ("Aditech Cleaner", "AditechCleaner.exe", Some("1.0.0"), crate::i18n::t("ล้างขยะแบบจัดเต็ม แต่ไม่แตะไฟล์ระบบและไฟล์งานของคุณ")),
            ("Aditech USB Lock", "AditechUSBLock.exe", None, crate::i18n::t("ล็อกแฟลชไดรฟ์ SD Card CD/DVD และมือถือ กันข้อมูลรั่ว")),
            ("Aditech FPS Overlay", "AditechFPSOverlay.exe", None, crate::i18n::t("แสดง FPS CPU RAM GPU ลอยทับบนเกม")),
        ];
        s.ad = names.iter().map(|(n, e, v, d)| AdRow {
            remote: aditech::Remote { id: e.to_string(), name: n.to_string(), exe: e.to_string(), version: "1.0.0".into(), zip: String::new(), sha256: String::new(), page: String::new(), short: d.to_string() },
            local: v.map(|v| aditech::Local { path: std::path::PathBuf::from(format!("C:\\Users\\Admin\\Desktop\\Aditech\\{e}")), version: v.to_string(), original: e.to_string() }),
            busy: false,
            status: None,
        }).collect();
        s.ad_load = Load::Done;
        let wu = |id: &str, t: &str, drv: bool, class: &str, hw: &str, date: &str, size: u64, opt: bool| WuUpdate { id: id.into(), title: t.into(), is_driver: drv, size, optional: opt, reboot: !drv, driver_class: class.into(), driver_model: String::new(), driver_mfr: String::new(), driver_date: date.into(), hwid: hw.into(), kb: vec![] };
        s.wu = vec![
            Row::new(wu("d1", "Intel Corporation - Display - 31.0.101.5590", true, "Display", "PCI\\VEN_8086&DEV_9BC8", "2024-06-12", 523_000_000, true), false),
            Row::new(wu("d2", "Realtek Semiconductor Corp. - Extension - 10.0.22621.31291", true, "Media", "HDAUDIO\\FUNC_01&VEN_10EC&DEV_0236", "2024-02-20", 4_100_000, false), true),
            Row::new(wu("d3", "Intel - System - 10.1.19376.8374", true, "System", "PCI\\VEN_8086&DEV_A3BA", "2023-09-04", 2_600_000, true), true),
            Row::new(wu("d4", "HP - Printer - 61.256.1.24", true, "Printer", "USBPRINT\\HPLaserJet_M15w", "2024-03-10", 38_000_000, true), true),
            Row::new(wu("f1", "Dell Inc. - Firmware - 1.31.0", true, "Firmware", "UEFI\\RES_{F8CF1E3B}", "2026-09-02", 31_000_000, false), false),
            Row::new(wu("w1", "2026-12 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems (KB5049999)", false, "", "", "", 812_000_000, false), true),
            Row::new(wu("w2", "Security Intelligence Update for Microsoft Defender Antivirus - KB2267602 (Version 1.421.1234.0)", false, "", "", "", 74_000_000, false), true),
            Row::new(wu("w3", "2026-12 .NET 8.0.12 Security Update for x64 Client (KB5050123)", false, "", "", "", 62_000_000, false), true),
        ];
        s.wu_load = Load::Done;
        let d = |n: &str, c: &str, m: &str, v: &str, date: &str, hw: &str, p: u32| sys::Device { name: n.into(), class: c.into(), manufacturer: m.into(), version: v.into(), date: date.into(), provider: m.into(), hwid: vec![hw.into()], problem: p };
        s.inv = Inventory {
            devices: vec![
                d("Intel(R) UHD Graphics 630", "DISPLAY", "Intel Corporation", "27.20.100.8681", "2020-09-01", "PCI\\VEN_8086&DEV_9BC8", 0),
                d("NVIDIA GeForce GTX 1650", "DISPLAY", "NVIDIA", "32.0.15.6094", "2024-08-14", "PCI\\VEN_10DE&DEV_1F82", 0),
                d("Realtek High Definition Audio", "MEDIA", "Realtek", "6.0.9235.1", "2021-08-25", "HDAUDIO\\FUNC_01&VEN_10EC&DEV_0236", 0),
                d("Intel(R) Wi-Fi 6 AX201 160MHz", "NET", "Intel Corporation", "23.60.0.10", "2024-06-04", "PCI\\VEN_8086&DEV_06F0", 0),
                d("Logitech G502 HERO", "MOUSE", "Logitech", "10.0.22621.1", "2006-06-21", "USB\\VID_046D&PID_C08B", 0),
                d("HID Keyboard Device", "KEYBOARD", "(Standard keyboards)", "10.0.22621.1", "2006-06-21", "HID\\VID_046D&PID_C33A", 0),
                d("HP LaserJet M15w", "PRINTER", "HP", "10.0.22621.1", "2006-06-21", "USBPRINT\\HPLaserJet_M15w", 0),
                d("PCI Simple Communications Controller", "", "", "", "", "PCI\\VEN_8086&DEV_A3BA", 28),
                d("Intel(R) Wireless Bluetooth(R)", "BLUETOOTH", "Intel Corporation", "23.60.0.1", "2024-06-04", "USB\\VID_8087&PID_0026", 0),
            ],
            pc_maker: "Dell Inc.".into(),
            pc_model: "OptiPlex 7080".into(),
            bios: sys::Bios { vendor: "Dell Inc.".into(), version: "1.19.0".into(), date: "2022-10-11".into(), board_maker: "Dell Inc.".into(), board_model: "0J37D7".into(), on_ac: None, battery: None, bitlocker: Some(true) },
        };
        s.vendors = sys::detect_vendors(&s.inv).into_iter().enumerate().map(|(i, v)| VendorRow { installed: v.winget.map(|_| i % 2 == 0), v, busy: false, status: None }).collect();
        s.inv_load = Load::Done;
        s.scanned_at = Some(chrono::Local::now());
        if let Ok(t) = std::env::var("DEMO_TAB") {
            self.tab = t.parse().unwrap_or(0);
        }
    }
}

/// A driver update for a device that has no driver at all should be ticked.
fn fix_driver_picks(s: &mut State) {
    if s.inv.devices.is_empty() || s.wu.is_empty() {
        return;
    }
    let ups: Vec<WuUpdate> = s.wu.iter().map(|r| r.item.clone()).collect();
    for d in s.inv.devices.iter().filter(|d| d.problem != 0) {
        if let Some(i) = sys::driver_for(d, &ups) {
            s.wu[i].pick = true;
        }
    }
}

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(16))
}

fn spinner_or(ui: &mut egui::Ui, load: &Load, f: impl FnOnce(&mut egui::Ui)) {
    match load {
        Load::Loading => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(ACCENT));
                ui.label(RichText::new(crate::i18n::t("กำลังตรวจ…")).color(MUTED));
            });
        }
        Load::Failed(e) => {
            ui.label(RichText::new(format!("⚠ {e}")).color(AMBER));
        }
        _ => f(ui),
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let s = self.st.lock().unwrap().clone();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, &ctx, &s);
            ui.add_space(10.0);
            self.summary(ui, &s);
            ui.add_space(10.0);
            let h = (ui.available_height() - 84.0).max(100.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                    0 => self.tab_apps(ui, &ctx, &s),
                    4 => self.tab_aditech(ui, &ctx, &s),
                    1 => self.tab_drivers(ui, &ctx, &s),
                    2 => self.tab_bios(ui, &ctx, &s),
                    _ => self.tab_windows(ui, &s),
                });
            });
            ui.add_space(8.0);
            self.bottom(ui, &ctx, &s);
        });
        if self.confirm_reboot {
            let mut close = false;
            egui::Window::new(RichText::new(crate::i18n::t("รีสตาร์ทเครื่อง")).strong()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(&ctx, |ui| {
                ui.label(crate::i18n::t("บันทึกงานที่เปิดอยู่ก่อน เครื่องจะรีสตาร์ทใน 10 วินาที"));
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::t("รีสตาร์ทเลย")).strong().color(DARK_ON_ACCENT)).fill(AMBER)).clicked() {
                        sys::restart_pc();
                        close = true;
                    }
                    if ui.button(crate::i18n::t("ยังก่อน")).clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.confirm_reboot = false;
            }
        }
        if self.confirm_bitlocker {
            let mut close = false;
            egui::Window::new(RichText::new(crate::i18n::t("พักการป้องกัน BitLocker")).strong()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(&ctx, |ui| {
                ui.set_max_width(460.0);
                ui.add(egui::Label::new(crate::i18n::t("ไดรฟ์ยังเข้ารหัสอยู่ตามเดิม แค่ไม่ถามรหัสกู้คืนในการรีสตาร์ทครั้งถัดไปครั้งเดียว แล้ว Windows จะเปิดการป้องกันกลับเอง (เหมือนที่โปรแกรมของ Dell/HP/Lenovo ทำก่อนอัปเดต BIOS)")).wrap());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::t("พักการป้องกัน 1 รีสตาร์ท")).strong().color(DARK_ON_ACCENT)).fill(AMBER)).clicked() {
                        let r = sys::powershell(sys::PS_SUSPEND_BITLOCKER, &[]).unwrap_or_else(|e| e);
                        self.bitlocker_msg = Some(if r.trim() == "ok" { (crate::i18n::t("พักการป้องกันแล้ว 1 รีสตาร์ท อัปเดต BIOS ได้เลย").into(), true) } else { (crate::i18n::tf("ทำไม่สำเร็จ: {0}", &[(r.trim()).to_string()]), false) });
                        close = true;
                    }
                    if ui.button(crate::i18n::t("ยกเลิก")).clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.confirm_bitlocker = false;
            }
        }
        let busy = s.job.is_some() || [&s.apps_load, &s.wu_load, &s.inv_load, &s.ad_load].iter().any(|l| **l == Load::Loading);
        ctx.request_repaint_after(if busy { Duration::from_millis(120) } else { Duration::from_secs(2) });
    }
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &State) {
        ui.horizontal(|ui| {
            let tex = self.logo.get_or_insert_with(|| {
                let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("icon");
                ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba), egui::TextureOptions::LINEAR)
            });
            ui.add(egui::Image::new(&*tex).fit_to_exact_size(Vec2::splat(44.0)));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("Aditech").size(22.0).strong().color(ACCENT));
                    ui.label(RichText::new("Software Update All").size(22.0).strong());
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                let pc = if s.inv.pc_maker.is_empty() { String::new() } else { format!("{} {} · ", s.inv.pc_maker, s.inv.pc_model) };
                let when = s.scanned_at.map(|t| crate::i18n::tf("ตรวจล่าสุด {0}", &[(t.format("%H:%M")).to_string()])).unwrap_or_default();
                ui.label(RichText::new(crate::i18n::tf("{0}อัปเดตแอป ไดรเวอร์ และ Windows ในที่เดียว · {1}", &[(pc).to_string(), (when).to_string()])).size(12.5).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker(ui);
                let scanning = [&s.apps_load, &s.wu_load, &s.inv_load].iter().any(|l| **l == Load::Loading);
                if ui.add_enabled(!scanning && s.job.is_none(), egui::Button::new(RichText::new(crate::i18n::t("⟳ ตรวจใหม่")).strong()).min_size(Vec2::new(110.0, 36.0))).clicked() {
                    self.scan(ctx.clone());
                }
                if !self.admin {
                    ui.label(RichText::new(crate::i18n::t("⚠ ไม่ได้เปิดแบบ Admin")).color(AMBER).size(12.5));
                }
            });
        });
    }

    fn summary(&mut self, ui: &mut egui::Ui, s: &State) {
        let apps = s.apps.iter().filter(|r| r.status.as_ref().map_or(true, |x| !x.1)).count();
        let drivers = s.wu.iter().filter(|r| wu_kind(&r.item) == 0 && r.status.as_ref().map_or(true, |x| !x.1)).count();
        let problems = s.inv.devices.iter().filter(|d| d.problem != 0).count();
        let win = s.wu.iter().filter(|r| !r.item.is_driver && r.status.as_ref().map_or(true, |x| !x.1)).count();
        let w = (ui.available_width() - 44.0) / 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let items: [(usize, &str, String, &Load, Color32, &str); 4] = [
                (0, crate::i18n::t("แอปพลิเคชัน"), format!("{apps}"), &s.apps_load, if apps > 0 { ACCENT } else { GREEN }, crate::i18n::t("มีรุ่นใหม่")),
                (1, crate::i18n::t("ไดรเวอร์"), format!("{drivers}"), &s.wu_load, if drivers > 0 { BLUE } else { GREEN }, crate::i18n::t("รุ่นใหม่")),
                (1, crate::i18n::t("อุปกรณ์มีปัญหา"), format!("{problems}"), &s.inv_load, if problems > 0 { RED } else { GREEN }, crate::i18n::t("ต้องแก้")),
                (3, "Windows", format!("{win}"), &s.wu_load, if win > 0 { AMBER } else { GREEN }, crate::i18n::t("รอติดตั้ง")),
            ];
            for (tab, title, num, load, col, sub) in items {
                let sel = self.tab == tab;
                let resp = egui::Frame::new().fill(if sel { PANEL_2 } else { PANEL }).stroke(Stroke::new(1.0, if sel { col.linear_multiply(0.7) } else { BORDER })).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(w - 30.0);
                    ui.add(egui::Label::new(RichText::new(title).color(MUTED).size(12.5)).truncate());
                    if *load == Load::Loading {
                        ui.add(egui::Spinner::new().size(26.0).color(col));
                    } else if matches!(load, Load::Failed(_)) {
                        ui.label(RichText::new("—").size(26.0).color(MUTED));
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(num).size(28.0).strong().color(col));
                            ui.add(egui::Label::new(RichText::new(sub).size(11.5).color(MUTED)).truncate());
                        });
                    }
                }).response.interact(Sense::click());
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, t) in [(0usize, crate::i18n::t("แอปพลิเคชัน")), (4, crate::i18n::t("แอป Aditech")), (1, crate::i18n::t("ไดรเวอร์ & อุปกรณ์")), (3, "Windows"), (2, crate::i18n::t("ไบออส / เฟิร์มแวร์"))] {
                let sel = self.tab == i;
                let b = egui::Button::new(RichText::new(t).size(14.5).strong().color(if sel { TEXT } else { MUTED }))
                    .fill(if sel { PANEL_2 } else { Color32::TRANSPARENT })
                    .stroke(if sel { Stroke::new(1.0, ACCENT.linear_multiply(0.7)) } else { Stroke::NONE })
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(0.0, 34.0));
                if ui.add(b).clicked() {
                    self.tab = i;
                }
            }
        });
    }

    fn status_label(ui: &mut egui::Ui, busy: bool, status: &Option<(String, bool)>) {
        if busy {
            ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
        } else if let Some((m, ok)) = status {
            ui.label(RichText::new(format!("{} {m}", if *ok { "✓" } else { "✕" })).size(12.5).color(if *ok { GREEN } else { RED }));
        }
    }

    fn tab_aditech(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &State) {
        let mut deploy = None;
        card().stroke(Stroke::new(1.0, ACCENT.linear_multiply(0.45))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let have = s.ad.iter().filter(|r| r.local.is_some()).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("โปรแกรมฟรีจาก Aditech")).size(16.0).strong().color(ACCENT));
                if s.ad_load == Load::Done {
                    ui.label(RichText::new(crate::i18n::tf("มีในเครื่อง {0} จาก {1} ตัว", &[(have).to_string(), (s.ad.len()).to_string()])).size(12.5).color(MUTED));
                }
            });
            ui.label(RichText::new(crate::i18n::t("โหลดจากเว็บ Aditech เท่านั้น และตรวจลายนิ้วมือไฟล์ (SHA-256) ก่อนติดตั้งทุกครั้ง")).size(12.0).color(MUTED));
            ui.add_space(4.0);
            spinner_or(ui, &s.ad_load, |ui| {
                for (i, r) in s.ad.iter().enumerate() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        // leave room on the right for the version and the button
                        let text_w = (ui.available_width() - 250.0).max(200.0);
                        ui.vertical(|ui| {
                            ui.set_max_width(text_w);
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(&r.remote.name).size(14.5).strong());
                            ui.add(egui::Label::new(RichText::new(&r.remote.short).size(12.0).color(MUTED)).wrap());
                            if let Some(l) = &r.local {
                                ui.label(RichText::new(l.path.display().to_string()).size(11.0).color(MUTED.linear_multiply(0.8)));
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.set_min_width(220.0);
                            if r.busy {
                                ui.add(egui::Spinner::new().color(ACCENT));
                            } else if let Some((m, ok)) = &r.status {
                                ui.label(RichText::new(format!("{} {m}", if *ok { "✓" } else { "✕" })).size(12.5).color(if *ok { GREEN } else { RED }));
                            } else {
                                match &r.local {
                                    Some(l) if aditech::newer(&r.remote.version, &l.version) => {
                                        if ui.add_enabled(s.job.is_none(), egui::Button::new(RichText::new(crate::i18n::t("อัปเดต")).strong().color(DARK_ON_ACCENT)).fill(ACCENT)).clicked() {
                                            deploy = Some(i);
                                        }
                                        ui.label(RichText::new(&r.remote.version).strong().color(ACCENT));
                                        ui.label(RichText::new("→").color(MUTED));
                                        ui.label(RichText::new(&l.version).color(MUTED));
                                    }
                                    Some(l) => {
                                        ui.label(RichText::new(crate::i18n::tf("✓ ล่าสุด ({0})", &[(l.version).to_string()])).color(GREEN).size(12.5));
                                    }
                                    None => {
                                        if ui.add_enabled(s.job.is_none(), egui::Button::new(crate::i18n::t("ติดตั้ง"))).on_hover_text(crate::i18n::t("ติดตั้งพร้อมทางลัดในเมนู Start")).clicked() {
                                            deploy = Some(i);
                                        }
                                        if ui.small_button(crate::i18n::t("รายละเอียด")).clicked() {
                                            sys::open_url(&r.remote.page);
                                        }
                                    }
                                }
                            }
                        });
                    });
                }
            });
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ไม่เจอโปรแกรมที่มีอยู่แล้ว?")).size(14.0).strong());
            ui.add(egui::Label::new(RichText::new(crate::i18n::t("โปรแกรมหาใน Desktop, Downloads, Documents, Program Files และโฟลเดอร์ข้าง ๆ ตัวมันเอง ถ้าเก็บไว้ที่อื่น ย้ายมาไว้ที่ใดที่หนึ่งเหล่านี้แล้วกด “ตรวจใหม่” หรือกด “ติดตั้ง” เพื่อลงตัวใหม่ไว้ในเมนู Start")).size(12.5).color(MUTED)).wrap());
        });
        if let Some(i) = deploy {
            self.deploy_aditech(ctx.clone(), vec![i]);
        }
    }

    fn tab_apps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &State) {
        let _ = ctx;
        if s.no_winget {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(crate::i18n::t("เครื่องนี้ยังไม่มี winget")).size(16.0).strong().color(AMBER));
                ui.add(egui::Label::new(RichText::new(crate::i18n::t("winget เป็นตัวติดตั้งแอปของ Microsoft มากับ Windows 11 อยู่แล้ว ส่วน Windows 10 ให้ติดตั้ง “App Installer” จาก Microsoft Store (ฟรี) แล้วกด “ตรวจใหม่”")).size(13.0)).wrap());
                if ui.add(egui::Button::new(RichText::new(crate::i18n::t("เปิด App Installer ใน Microsoft Store")).strong().color(DARK_ON_ACCENT)).fill(ACCENT)).clicked() {
                    sys::open_url("ms-windows-store://pdp/?productid=9NBLGGH4NNS1");
                }
            });
            return;
        }
        let mut toggle: Vec<(usize, bool)> = vec![];
        let mut skip_id: Option<String> = None;
        let mut unskip: Option<String> = None;
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("แอปที่มีรุ่นใหม่")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("ผ่าน winget ของ Microsoft · โหลดจากผู้พัฒนาโดยตรงและตรวจความถูกต้องของไฟล์")).size(12.5).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !s.apps.is_empty() && s.job.is_none() {
                        let all = s.apps.iter().filter(|r| !s.skip.contains(&r.item.id)).all(|r| r.pick);
                        if ui.small_button(if all { crate::i18n::t("ไม่เลือกเลย") } else { crate::i18n::t("เลือกทั้งหมด") }).clicked() {
                            for (i, r) in s.apps.iter().enumerate() {
                                if !s.skip.contains(&r.item.id) {
                                    toggle.push((i, !all));
                                }
                            }
                        }
                    }
                });
            });
            ui.add_space(4.0);
            spinner_or(ui, &s.apps_load, |ui| {
                let visible: Vec<(usize, &Row<Upgrade>)> = s.apps.iter().enumerate().filter(|(_, r)| !s.skip.contains(&r.item.id)).collect();
                if visible.is_empty() {
                    ui.label(RichText::new(crate::i18n::t("✓ แอปทั้งหมดเป็นรุ่นล่าสุดแล้ว")).color(GREEN).size(14.0));
                }
                for (i, r) in visible {
                    ui.separator();
                    ui.horizontal(|ui| {
                        let mut p = r.pick;
                        if ui.add_enabled(s.job.is_none(), egui::Checkbox::without_text(&mut p)).changed() {
                            toggle.push((i, p));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(&r.item.name).size(14.0).strong());
                            let extra = if r.item.explicit { crate::i18n::t(" · ต้องเลือกเอง (winget ไม่อัปเดตตัวนี้อัตโนมัติ)") } else { "" };
                            ui.label(RichText::new(format!("{}{extra}", r.item.id)).size(11.5).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if s.job.is_none() && r.status.is_none() && ui.add(egui::Button::new(RichText::new(crate::i18n::t("ข้ามตัวนี้")).size(11.5)).small()).on_hover_text(crate::i18n::t("ไม่ต้องอัปเดตแอปนี้ (เช่น ต้องใช้รุ่นเก่า)")).clicked() {
                                skip_id = Some(r.item.id.clone());
                            }
                            Self::status_label(ui, r.busy, &r.status);
                            ui.label(RichText::new(&r.item.available).strong().color(ACCENT).size(13.5));
                            ui.label(RichText::new("→").color(MUTED));
                            ui.label(RichText::new(&r.item.version).color(MUTED).size(13.5));
                        });
                    });
                }
            });
        });
        if !s.skip.is_empty() {
            ui.add_space(10.0);
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(crate::i18n::t("แอปที่เลือกข้ามไว้")).size(14.0).strong().color(MUTED));
                for id in &s.skip {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(id).size(12.5).color(MUTED));
                        if ui.small_button(crate::i18n::t("เลิกข้าม")).clicked() {
                            unskip = Some(id.clone());
                        }
                    });
                }
            });
        }
        let mut st = self.st.lock().unwrap();
        for (i, v) in toggle {
            st.apps[i].pick = v;
        }
        if let Some(id) = skip_id {
            if let Some(r) = st.apps.iter_mut().find(|r| r.item.id == id) {
                r.pick = false;
            }
            st.skip.push(id);
            save_skip(&st.skip);
        }
        if let Some(id) = unskip {
            st.skip.retain(|x| *x != id);
            save_skip(&st.skip);
        }
    }

    fn wu_rows(&mut self, ui: &mut egui::Ui, s: &State, kind: u8) -> Vec<(usize, bool)> {
        let drivers = kind != 2;
        let mut toggle = vec![];
        let rows: Vec<(usize, &Row<WuUpdate>)> = s.wu.iter().enumerate().filter(|(_, r)| wu_kind(&r.item) == kind).collect();
        if rows.is_empty() {
            ui.label(RichText::new(match kind { 0 => crate::i18n::t("✓ ไม่มีไดรเวอร์ใหม่จาก Windows Update"), 1 => crate::i18n::t("Windows Update ไม่มี BIOS ใหม่สำหรับเครื่องนี้"), _ => crate::i18n::t("✓ Windows เป็นรุ่นล่าสุดแล้ว") }).color(if kind == 1 { MUTED } else { GREEN }).size(14.0));
        }
        for (i, r) in rows {
            ui.separator();
            ui.horizontal(|ui| {
                let mut p = r.pick;
                if ui.add_enabled(s.job.is_none(), egui::Checkbox::without_text(&mut p)).changed() {
                    toggle.push((i, p));
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(&r.item.title).size(13.5).strong()).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if drivers {
                            let (cls, _) = sys::class_info(&r.item.driver_class);
                            if !cls.is_empty() {
                                ui.label(RichText::new(cls).size(11.5).color(BLUE));
                            }
                            if !r.item.driver_date.is_empty() {
                                ui.label(RichText::new(crate::i18n::tf("รุ่นวันที่ {0}", &[(r.item.driver_date).to_string()])).size(11.5).color(MUTED));
                            }
                        }
                        if r.item.optional {
                            ui.label(RichText::new(crate::i18n::t("ทางเลือก")).size(11.5).color(MUTED));
                        }
                        if r.item.reboot {
                            ui.label(RichText::new(crate::i18n::t("ต้องรีสตาร์ท")).size(11.5).color(AMBER));
                        }
                        if kind == 1 {
                            ui.label(RichText::new(crate::i18n::t("BIOS: เสียบสายชาร์จ ห้ามปิดเครื่องระหว่างอัปเดต")).size(11.5).color(AMBER));
                        }
                        if drivers && kind == 0 && is_gpu(&r.item) {
                            ui.label(RichText::new(crate::i18n::t("การ์ดจอ: Windows Update มักเก่ากว่าเว็บผู้ผลิต เทียบรุ่นก่อนติ๊ก")).size(11.5).color(AMBER));
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Self::status_label(ui, r.busy, &r.status);
                    ui.label(RichText::new(fmt_size(r.item.size)).color(MUTED).size(12.5));
                });
            });
        }
        toggle
    }

    fn tab_drivers(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &State) {
        let mut toggle = vec![];
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("ไดรเวอร์ใหม่จาก Windows Update")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("ผ่านการรับรองจาก Microsoft · รวมอัปเดตไดรเวอร์ “ทางเลือก” ที่ปกติซ่อนอยู่")).size(12.5).color(MUTED));
            });
            ui.add_space(4.0);
            spinner_or(ui, &s.wu_load, |ui| {
                toggle = self.wu_rows(ui, s, 0);
            });
            ui.add_space(4.0);
            ui.add_enabled(s.job.is_none(), egui::Checkbox::new(&mut self.restore_point, crate::i18n::t("สร้างจุดคืนค่า (Restore Point) ก่อนอัปเดตไดรเวอร์ ถ้าไดรเวอร์ใหม่มีปัญหาย้อนกลับได้")));
        });
        ui.add_space(10.0);
        // vendor tools
        let mut install: Option<usize> = None;
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("โปรแกรมของผู้ผลิต")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("เฟิร์มแวร์เมาส์/คีย์บอร์ด ไดรเวอร์การ์ดจอรุ่นล่าสุด และ BIOS ต้องอัปเดตผ่านโปรแกรมเหล่านี้")).size(12.5).color(MUTED));
            });
            ui.add_space(4.0);
            spinner_or(ui, &s.inv_load, |ui| {
                if s.vendors.is_empty() {
                    ui.label(RichText::new(crate::i18n::t("ไม่พบอุปกรณ์ที่ต้องใช้โปรแกรมของผู้ผลิตเพิ่ม")).color(MUTED));
                }
                for (i, v) in s.vendors.iter().enumerate() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(crate::i18n::t(v.v.tool)).size(14.0).strong());
                                ui.label(RichText::new(v.v.brand).size(11.5).color(BLUE));
                            });
                            ui.add(egui::Label::new(RichText::new(crate::i18n::t(v.v.what)).size(12.0).color(MUTED)).wrap());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if v.busy {
                                ui.add(egui::Spinner::new().color(ACCENT));
                            } else if let Some((m, ok)) = &v.status {
                                ui.label(RichText::new(m).size(12.0).color(if *ok { GREEN } else { RED }));
                            } else if v.v.winget.is_some() {
                                match v.installed {
                                    Some(true) => {
                                        ui.label(RichText::new(crate::i18n::t("✓ ติดตั้งแล้ว")).color(GREEN).size(12.5));
                                    }
                                    Some(false) => {
                                        if ui.add_enabled(s.job.is_none(), egui::Button::new(RichText::new(crate::i18n::t("ติดตั้ง")).strong().color(DARK_ON_ACCENT)).fill(ACCENT)).clicked() {
                                            install = Some(i);
                                        }
                                    }
                                    None => {
                                        ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                                    }
                                }
                            }
                            if ui.small_button(crate::i18n::t("เว็บทางการ")).clicked() {
                                sys::open_url(v.v.url);
                            }
                        });
                    });
                }
            });
        });
        if let Some(i) = install {
            self.install_vendor(ctx.clone(), i);
        }
        ui.add_space(10.0);
        // all devices
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("อุปกรณ์ทั้งหมดในเครื่อง")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::tf("{0} ชิ้น", &[(s.inv.devices.iter().filter(|d| sys::class_info(&d.class).1 >= 0).count()).to_string()])).size(12.5).color(MUTED));
            });
            ui.add_space(4.0);
            spinner_or(ui, &s.inv_load, |ui| {
                let ups: Vec<WuUpdate> = s.wu.iter().map(|r| r.item.clone()).collect();
                // problems first
                for d in s.inv.devices.iter().filter(|d| d.problem != 0) {
                    egui::Frame::new().fill(RED.linear_multiply(0.08)).stroke(Stroke::new(1.0, RED.linear_multiply(0.4))).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("⚠").color(RED).size(16.0));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(RichText::new(&d.name).strong());
                                ui.label(RichText::new(crate::i18n::tf("{0} (รหัส {1})", &[(sys::problem_text(d.problem)).to_string(), (d.problem).to_string()])).size(12.0).color(RED));
                                match sys::driver_for(d, &ups) {
                                    Some(_) => {
                                        ui.label(RichText::new(crate::i18n::t("✓ Windows Update มีไดรเวอร์ให้ ติ๊กไว้ด้านบนแล้ว")).size(12.0).color(GREEN));
                                    }
                                    None => {
                                        ui.label(RichText::new(crate::i18n::tf("รหัสอุปกรณ์: {0}", &[(d.hwid.first().cloned().unwrap_or_default()).to_string()])).size(11.5).color(MUTED));
                                    }
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if sys::driver_for(d, &ups).is_none() {
                                    if let Some(h) = d.hwid.first() {
                                        let short: String = h.split('&').take(2).collect::<Vec<_>>().join("&");
                                        if ui.button(crate::i18n::t("ค้นใน Microsoft Update Catalog")).on_hover_text(crate::i18n::t("แคตตาล็อกไดรเวอร์ทางการของ Microsoft ค้นด้วยรหัสอุปกรณ์")).clicked() {
                                            let q: String = short.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                                            sys::open_url(&format!("https://www.catalog.update.microsoft.com/Search.aspx?q={q}"));
                                        }
                                    }
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
                // grouped by class
                let mut groups: Vec<(i32, &str, Vec<&sys::Device>)> = Vec::new();
                for d in s.inv.devices.iter().filter(|d| d.problem == 0) {
                    let (name, order) = sys::class_info(&d.class);
                    if order < 0 {
                        continue;
                    }
                    match groups.iter_mut().find(|g| g.1 == name) {
                        Some(g) => g.2.push(d),
                        None => groups.push((order, name, vec![d])),
                    }
                }
                groups.sort_by_key(|g| g.0);
                for (_, name, devs) in groups {
                    let upd = devs.iter().filter(|d| sys::driver_for(d, &ups).is_some()).count();
                    let title = if upd > 0 { crate::i18n::tf("{0}  ({1})  · มีไดรเวอร์ใหม่ {2}", &[(name).to_string(), (devs.len()).to_string(), (upd).to_string()]) } else { format!("{name}  ({})", devs.len()) };
                    egui::CollapsingHeader::new(RichText::new(title).strong().color(if upd > 0 { BLUE } else { TEXT })).id_salt(name).default_open(upd > 0).show(ui, |ui| {
                        for d in devs {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.label(RichText::new(&d.name).size(13.0));
                                    ui.label(RichText::new(crate::i18n::tf("{0} · ไดรเวอร์ {1} · {2}", &[(if d.provider.is_empty() { &d.manufacturer } else { &d.provider }).to_string(), (d.version).to_string(), (d.date).to_string()])).size(11.5).color(MUTED));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if sys::driver_for(d, &ups).is_some() {
                                        ui.label(RichText::new(crate::i18n::t("มีรุ่นใหม่")).size(12.0).color(BLUE).strong());
                                    } else {
                                        ui.label(RichText::new("✓").size(12.0).color(GREEN));
                                    }
                                });
                            });
                        }
                    });
                }
            });
        });
        let mut st = self.st.lock().unwrap();
        for (i, v) in toggle {
            st.wu[i].pick = v;
        }
    }

    fn tab_bios(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &State) {
        let b = &s.inv.bios;
        let _ = ctx;
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("BIOS ตอนนี้")).size(16.0).strong());
            ui.add_space(4.0);
            spinner_or(ui, &s.inv_load, |ui| {
                egui::Grid::new("bios").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        ui.label(RichText::new(k).color(MUTED));
                        ui.label(RichText::new(if v.trim().is_empty() { "-".into() } else { v }).strong());
                        ui.end_row();
                    };
                    row(ui, crate::i18n::t("เครื่อง"), format!("{} {}", s.inv.pc_maker, s.inv.pc_model));
                    row(ui, crate::i18n::t("เมนบอร์ด"), format!("{} {}", b.board_maker, b.board_model));
                    row(ui, "BIOS", crate::i18n::tf("{0} · เวอร์ชัน {1}", &[(b.vendor).to_string(), (b.version).to_string()]));
                    let age = sys::bios_age_years(&b.date, chrono::Local::now().date_naive());
                    let age_txt = age.map(|a| crate::i18n::tf("{0}  (อายุ {1} ปี)", &[(b.date).to_string(), format!("{:.1}", a)])).unwrap_or_else(|| b.date.clone());
                    ui.label(RichText::new(crate::i18n::t("ออกเมื่อ")).color(MUTED));
                    ui.label(RichText::new(age_txt).strong().color(match age { Some(a) if a > 3.0 => AMBER, _ => TEXT }));
                    ui.end_row();
                });
                if sys::bios_age_years(&b.date, chrono::Local::now().date_naive()).map_or(false, |a| a > 3.0) {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(crate::i18n::t("BIOS เก่ากว่า 3 ปี ผู้ผลิตมักออกรุ่นใหม่ที่แก้ช่องโหว่ความปลอดภัยและรองรับซีพียู/แรมรุ่นใหม่ ลองเช็กด้านล่าง")).size(12.5).color(AMBER)).wrap());
                }
            });
        });
        ui.add_space(10.0);
        // readiness
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ความพร้อมก่อนอัปเดต BIOS")).size(16.0).strong());
            ui.add_space(4.0);
            let check = |ui: &mut egui::Ui, ok: Option<bool>, title: &str, detail: &str| {
                ui.horizontal(|ui| {
                    let (t, c) = match ok { Some(true) => ("✓", GREEN), Some(false) => ("✕", RED), None => ("•", MUTED) };
                    ui.label(RichText::new(t).color(c).strong().size(15.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new(title).strong());
                        ui.label(RichText::new(detail).size(12.0).color(MUTED));
                    });
                });
            };
            match (b.on_ac, b.battery) {
                (None, None) => check(ui, Some(true), crate::i18n::t("ไฟเลี้ยง"), crate::i18n::t("คอมตั้งโต๊ะ: ระวังไฟดับระหว่างอัปเดต ถ้ามี UPS ยิ่งดี")),
                (ac, bat) => {
                    check(ui, ac, crate::i18n::t("เสียบสายชาร์จ"), if ac == Some(true) { crate::i18n::t("เสียบอยู่") } else { crate::i18n::t("ต้องเสียบสายชาร์จตลอดการอัปเดต") });
                    check(ui, bat.map(|p| p >= 30), &crate::i18n::tf("แบตเตอรี่ {0}%", &[(bat.unwrap_or(0)).to_string()]), crate::i18n::t("ควรมีอย่างน้อย 30%"));
                }
            }
            match b.bitlocker {
                Some(true) => {
                    check(ui, Some(false), crate::i18n::t("BitLocker เปิดอยู่"), crate::i18n::t("หลังอัปเดต BIOS เครื่องจะถามรหัสกู้คืน 48 หลัก ให้พักการป้องกันก่อน หรือเตรียมรหัสไว้ (account.microsoft.com/devices/recoverykey)"));
                    ui.horizontal(|ui| {
                        ui.add_space(26.0);
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::t("พักการป้องกัน BitLocker 1 รีสตาร์ท")).color(DARK_ON_ACCENT)).fill(AMBER)).clicked() {
                            self.confirm_bitlocker = true;
                        }
                        if let Some((m, ok)) = &self.bitlocker_msg {
                            ui.label(RichText::new(m).size(12.5).color(if *ok { GREEN } else { RED }));
                        }
                    });
                }
                Some(false) => check(ui, Some(true), "BitLocker", crate::i18n::t("ไม่ได้เปิด ไม่ต้องทำอะไร")),
                None => check(ui, None, "BitLocker", crate::i18n::t("ตรวจไม่ได้ (Windows Home มักไม่มี)")),
            }
            check(ui, None, crate::i18n::t("ระหว่างอัปเดต"), crate::i18n::t("ห้ามปิดเครื่อง ห้ามถอดปลั๊ก เครื่องอาจรีสตาร์ทหลายรอบและจอดับไปสักพัก เป็นเรื่องปกติ"));
        });
        ui.add_space(10.0);
        // sources
        let mut toggle = vec![];
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("1. BIOS จาก Windows Update")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("ผู้ผลิตเครื่องส่งผ่าน Microsoft (Dell, HP, Lenovo, Surface และบางรุ่นของ ASUS/Acer)")).size(12.5).color(MUTED));
            });
            ui.add_space(4.0);
            spinner_or(ui, &s.wu_load, |ui| {
                toggle = self.wu_rows(ui, s, 1);
            });
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("2. โปรแกรม / เว็บของผู้ผลิต")).size(16.0).strong());
            ui.add_space(4.0);
            spinner_or(ui, &s.inv_load, |ui| {
                let pc_tool = s.vendors.iter().find(|v| matches!(v.v.brand, "Dell" | "Lenovo" | "HP") && v.v.winget.is_some());
                if let Some(v) = pc_tool {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(crate::i18n::t(v.v.tool)).strong());
                            ui.label(RichText::new(crate::i18n::tf("{0} อัปเดต BIOS ให้ตรงรุ่นเครื่องพร้อมเช็กความปลอดภัย", &[(v.v.brand).to_string()])).size(12.0).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(match v.installed { Some(true) => crate::i18n::t("✓ ติดตั้งแล้ว เปิดโปรแกรมแล้วกดตรวจอัปเดต"), Some(false) => crate::i18n::t("ติดตั้งได้ที่แท็บ “ไดรเวอร์ & อุปกรณ์”"), None => "" }).size(12.5).color(if v.installed == Some(true) { GREEN } else { MUTED }));
                        });
                    });
                } else if let Some((brand, url)) = sys::board_bios_link(&b.board_maker, &b.board_model) {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(crate::i18n::tf("หน้า BIOS ของ {0} {1}", &[(brand).to_string(), (b.board_model).to_string()])).strong());
                            ui.add(egui::Label::new(RichText::new(crate::i18n::t("คอมประกอบเอง: โหลด BIOS จากเว็บผู้ผลิตเมนบอร์ด แล้วอัปเดตผ่านเมนู BIOS (เช่น ASUS EZ Flash, MSI M-Flash, GIGABYTE Q-Flash) ตามคู่มือของรุ่นนั้น")).size(12.0).color(MUTED)).wrap());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new(crate::i18n::t("เปิดหน้า BIOS")).strong().color(DARK_ON_ACCENT)).fill(ACCENT)).clicked() {
                                sys::open_url(&url);
                            }
                        });
                    });
                } else if let Some(v) = s.vendors.iter().find(|v| v.v.what.contains("BIOS")) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}: {}", crate::i18n::t(v.v.tool), crate::i18n::t(v.v.what))).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(crate::i18n::t("เว็บทางการ")).clicked() {
                                sys::open_url(v.v.url);
                            }
                        });
                    });
                } else {
                    ui.label(RichText::new(crate::i18n::t("ไม่รู้จักผู้ผลิตเมนบอร์ดนี้ ค้นชื่อรุ่นเมนบอร์ดด้านบน + “BIOS” บนเว็บผู้ผลิตโดยตรง")).color(MUTED));
                }
            });
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ทำไมโปรแกรมไม่แฟลช BIOS เอง")).size(14.0).strong());
            ui.add(egui::Label::new(RichText::new(crate::i18n::t("ตัวแฟลช BIOS ของผู้ผลิตเช็กรุ่นบอร์ด ไฟเลี้ยง และกู้คืนเองได้ถ้ามีปัญหา โปรแกรมกลางที่แฟลชแทนคือสาเหตุอันดับต้น ๆ ที่ทำให้เมนบอร์ดเสีย Aditech Software Update All จึงส่งต่อให้ Windows Update หรือโปรแกรมของผู้ผลิตเท่านั้น")).size(12.5).color(MUTED)).wrap());
        });
        let mut st = self.st.lock().unwrap();
        for (i, v) in toggle {
            st.wu[i].pick = v;
        }
    }

    fn tab_windows(&mut self, ui: &mut egui::Ui, s: &State) {
        let mut toggle = vec![];
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("อัปเดต Windows")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("อัปเดตความปลอดภัย ระบบ Defender และ .NET จาก Windows Update")).size(12.5).color(MUTED));
            });
            ui.add_space(4.0);
            spinner_or(ui, &s.wu_load, |ui| {
                toggle = self.wu_rows(ui, s, 2);
            });
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ควรรู้")).size(14.0).strong());
            for t in [
                crate::i18n::t("อัปเดตใหญ่ (Cumulative Update) อาจใช้เวลานานและต้องรีสตาร์ท ควรบันทึกงานก่อน"),
                crate::i18n::t("อัปเดตที่เป็น “ทางเลือก” คือรุ่นทดลอง/พรีวิว ไม่ได้ติ๊กไว้ให้"),
                crate::i18n::t("ถ้าต้องการเลื่อนการอัปเดต ยังตั้งได้ใน Settings › Windows Update เหมือนเดิม"),
            ] {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("•").color(ACCENT));
                    ui.add(egui::Label::new(RichText::new(t).size(12.5).color(MUTED)).wrap());
                });
            }
        });
        let mut st = self.st.lock().unwrap();
        for (i, v) in toggle {
            st.wu[i].pick = v;
        }
    }

    fn bottom(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &State) {
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, if s.reboot { AMBER } else { BORDER })).corner_radius(CornerRadius::same(14)).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(job) = &s.job {
                    ui.add(egui::Spinner::new().size(22.0).color(ACCENT));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(job).size(15.0).strong().color(ACCENT));
                        ui.label(RichText::new(crate::i18n::t("ใช้งานเครื่องต่อได้ แต่อย่าเพิ่งปิดโปรแกรมหรือปิดเครื่อง")).size(12.5).color(MUTED));
                    });
                    return;
                }
                let (n, size, label, enabled) = match self.tab {
                    4 => {
                        let n = s.ad.iter().filter(|r| r.local.as_ref().map_or(false, |l| aditech::newer(&r.remote.version, &l.version)) && r.status.as_ref().map_or(true, |x| !x.1)).count();
                        (n, 0u64, crate::i18n::t("อัปเดตโปรแกรม Aditech ทั้งหมด"), n > 0)
                    }
                    0 => {
                        let n = s.apps.iter().filter(|r| r.pick && !s.skip.contains(&r.item.id)).count();
                        (n, 0u64, crate::i18n::t("อัปเดตแอปที่เลือก"), n > 0)
                    }
                    t => {
                        let kind = match t { 1 => 0u8, 2 => 1, _ => 2 };
                        let sel: Vec<&Row<WuUpdate>> = s.wu.iter().filter(|r| r.pick && wu_kind(&r.item) == kind && r.status.as_ref().map_or(true, |x| !x.1)).collect();
                        let ready = kind != 1 || sys::bios_ready(&s.inv.bios).0;
                        (sel.len(), sel.iter().map(|r| r.item.size).sum(), match kind { 0 => crate::i18n::t("อัปเดตไดรเวอร์ที่เลือก"), 1 => crate::i18n::t("อัปเดต BIOS ที่เลือก"), _ => crate::i18n::t("ติดตั้งอัปเดต Windows ที่เลือก") }, !sel.is_empty() && ready)
                    }
                };
                ui.vertical(|ui| {
                    if s.reboot {
                        ui.label(RichText::new(crate::i18n::t("อัปเดตเสร็จแล้ว ต้องรีสตาร์ทเครื่องเพื่อให้มีผล")).size(15.0).strong().color(AMBER));
                    } else {
                        let sz = if size > 0 { crate::i18n::tf(" · ดาวน์โหลด {0}", &[(fmt_size(size)).to_string()]) } else { String::new() };
                        let head = if self.tab == 4 { if n > 0 { crate::i18n::tf("โปรแกรม Aditech มีรุ่นใหม่ {0} ตัว", &[(n).to_string()]) } else { crate::i18n::t("โปรแกรม Aditech ในเครื่องเป็นรุ่นล่าสุดแล้ว").to_string() } } else { crate::i18n::tf("เลือกไว้ {0} รายการ{1}", &[(n).to_string(), (sz).to_string()]) };
                        ui.label(RichText::new(head).size(16.0).strong());
                    }
                    ui.label(RichText::new(crate::i18n::t("ติดตั้งแบบเงียบ ๆ ทีละรายการ ถ้ารายการไหนไม่สำเร็จจะบอกเหตุผล")).size(12.5).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(enabled, egui::Button::new(RichText::new(label).size(15.0).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(0.0, 44.0)).corner_radius(CornerRadius::same(10))).clicked() {
                        match self.tab {
                            4 => {
                                let list: Vec<usize> = s.ad.iter().enumerate().filter(|(_, r)| r.local.as_ref().map_or(false, |l| aditech::newer(&r.remote.version, &l.version)) && r.status.as_ref().map_or(true, |x| !x.1)).map(|(i, _)| i).collect();
                                self.deploy_aditech(ctx.clone(), list);
                            }
                            0 => self.update_apps(ctx.clone()),
                            1 => self.install_wu(ctx.clone(), 0),
                            2 => self.install_wu(ctx.clone(), 1),
                            _ => self.install_wu(ctx.clone(), 2),
                        }
                    }
                    if s.reboot && ui.add(egui::Button::new(RichText::new(crate::i18n::t("รีสตาร์ท")).strong()).min_size(Vec2::new(0.0, 44.0))).clicked() {
                        self.confirm_reboot = true;
                    }
                });
            });
        });
    }
}

fn is_admin() -> bool {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0
    }
    #[cfg(not(windows))]
    {
        cfg!(feature = "demo")
    }
}

fn setup_style(ctx: &egui::Context) {
    crate::i18n::apply_fonts(ctx);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(10, 12, 17);
    v.faint_bg_color = PANEL_2;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.noninteractive, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.inactive.bg_fill = PANEL_2;
    v.widgets.inactive.weak_bg_fill = PANEL_2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 46, 60);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.linear_multiply(0.6));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(10.0, 6.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
    });
}

// ---------------------------------------------------------------------------
// Startup: OpenGL first, then wgpu, then a message box.
// ---------------------------------------------------------------------------

const RENDERER_ENV: &str = "ADITECH_SUA_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-software-update-all-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{}] {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn show_error(msg: &str) {
    let text = crate::i18n::tf("{0} เปิดหน้าต่างไม่ได้\n\n{1}\n\nบันทึกรายละเอียดไว้ที่:\n{2}", &[(APP_NAME).to_string(), (msg).to_string(), (log_path().display()).to_string()]);
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (wide(&text), wide(APP_NAME));
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
    }
    #[cfg(not(target_os = "windows"))]
    eprintln!("{text}");
}

fn relaunch_with_fallback() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    std::process::Command::new(exe).args(std::env::args().skip(1)).env(RENDERER_ENV, "wgpu").spawn().is_ok()
}

fn main() {
    aditech_update::start("sua", "Aditech Software Update All", env!("ADITECH_VERSION"));
    i18n::init();
    let use_glow = !(std::env::var(RENDERER_ENV).map(|v| v == "wgpu").unwrap_or(false) || std::env::args().any(|a| a == "--dx"));
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().name() != Some("main") {
            log_error(&format!("worker thread panic: {info}"));
            return;
        }
        let msg = format!("{} renderer crashed: {info}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if use_glow && relaunch_with_fallback() {
            std::process::exit(0);
        }
        show_error(&msg);
        std::process::exit(1);
    }));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(Arc::new(eframe::icon_data::from_png_bytes(ICON_PNG).unwrap_or_default()))
            .with_inner_size([1060.0, 800.0])
            .with_min_inner_size([760.0, 560.0]),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    let result = eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    if let Err(e) = result {
        let msg = format!("{} renderer failed: {e}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if use_glow && relaunch_with_fallback() {
            return;
        }
        show_error(&msg);
    }
    std::process::exit(0);
}

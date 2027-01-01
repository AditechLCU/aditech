// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod clean;
mod items;
mod winops;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use clean::{fmt_bytes, Stats};
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2};
use items::{Item, Kind, Tier};

const APP_NAME: &str = "Aditech Cleaner";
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
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    Scanning,
    Ready,
    Cleaning,
    Done,
}

#[derive(Clone, Default)]
struct RowState {
    size: Option<u64>,
    files: u64,
    busy: bool,
    /// (text, ok)
    result: Option<(String, bool)>,
    /// running programs that hold these files
    open_apps: Vec<String>,
}

struct Work {
    phase: Phase,
    rows: Vec<RowState>,
    current: String,
    freed: u64,
    skipped: u64,
    started: Option<Instant>,
}

#[derive(Clone)]
struct BigFile {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
    pick: bool,
}

struct BigScan {
    busy: bool,
    files: Vec<BigFile>,
    folders: Vec<(String, PathBuf, Option<u64>)>,
    done: bool,
}

struct App {
    items: Vec<Item>,
    on: Vec<bool>,
    work: Arc<Mutex<Work>>,
    stop: Arc<AtomicBool>,
    big: Arc<Mutex<BigScan>>,
    tab: usize,
    confirm: bool,
    confirm_big: bool,
    logo: Option<egui::TextureHandle>,
    disk: Option<(u64, u64)>,
    disk_at: Instant,
    admin: bool,
    toast: Option<(String, Instant)>,
    lang_gen: usize,
}

/// Name shown for a personal folder, in the current language.
fn folder_label(dir: &str) -> &'static str {
    match dir {
        "Downloads" => crate::i18n::t("ดาวน์โหลด"),
        "Desktop" => crate::i18n::t("เดสก์ท็อป"),
        "Documents" => crate::i18n::t("เอกสาร"),
        "Pictures" => crate::i18n::t("รูปภาพ"),
        "Videos" => crate::i18n::t("วิดีโอ"),
        _ => crate::i18n::t("เพลง"),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let items = items::all();
        let on = items.iter().map(|i| i.default_on).collect();
        let rows = vec![RowState::default(); items.len()];
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
        let folders = ["Downloads", "Desktop", "Documents", "Pictures", "Videos", "Music"]
            .iter()
            .map(|d| (folder_label(d).to_string(), home.join(d), None))
            .collect();
        let mut app = App {
            items,
            on,
            work: Arc::new(Mutex::new(Work { phase: Phase::Idle, rows, current: String::new(), freed: 0, skipped: 0, started: None })),
            stop: Arc::new(AtomicBool::new(false)),
            big: Arc::new(Mutex::new(BigScan { busy: false, files: vec![], folders, done: false })),
            tab: 0,
            confirm: false,
            confirm_big: false,
            logo: None,
            disk: winops::disk_space(&winops::system_drive()),
            disk_at: Instant::now(),
            admin: winops::is_admin(),
            toast: None,
            lang_gen: crate::i18n::generation(),
        };
        #[cfg(feature = "demo")]
        app.demo();
        #[cfg(not(feature = "demo"))]
        app.scan(cc.egui_ctx.clone());
        app
    }

    #[cfg(feature = "demo")]
    fn demo(&mut self) {
        let sizes: [(&str, u64, u64); 15] = [
            ("temp", 2_140_000_000, 3120), ("browser", 1_870_000_000, 9400), ("inetcache", 96_000_000, 800), ("dumps", 1_310_000_000, 6),
            ("wer", 212_000_000, 41), ("logs", 486_000_000, 230), ("wu", 3_420_000_000, 180), ("thumbs", 154_000_000, 9),
            ("apps", 1_120_000_000, 5200), ("shader", 2_680_000_000, 1400), ("recycle", 4_900_000_000, 63), ("prefetch", 38_000_000, 260),
            ("eventlogs", 310_000_000, 0), ("dism", 0, 0), ("oldwin", 21_400_000_000, 0),
        ];
        let mut w = self.work.lock().unwrap();
        for (i, it) in self.items.iter().enumerate() {
            if let Some(s) = sizes.iter().find(|s| s.0 == it.id) {
                w.rows[i].size = if it.id == "dism" || it.id == "resetbase" { None } else { Some(s.1) };
                w.rows[i].files = s.2;
            }
            if it.id == "browser" {
                w.rows[i].open_apps = vec!["chrome.exe".into()];
            }
        }
        w.phase = Phase::Ready;
        drop(w);
        let mut b = self.big.lock().unwrap();
        let home = PathBuf::from(r"C:\Users\Admin");
        b.files = vec![
            ("Downloads\\Windows11_24H2_x64.iso", 6_250_000_000u64),
            (crate::i18n::t("Videos\\งานวันเกิด 2025.mp4"), 3_840_000_000),
            ("Downloads\\GTA San Andreas Backup.zip", 2_110_000_000),
            ("Documents\\VM\\Ubuntu.vdi", 1_960_000_000),
            (crate::i18n::t("Desktop\\ไฟล์ประชุม Q3.pptx"), 412_000_000),
            ("Downloads\\setup_office.exe", 348_000_000),
            ("Pictures\\RAW\\IMG_2041.CR3", 64_000_000),
        ]
        .into_iter()
        .map(|(p, s)| BigFile { path: home.join(p.replace('\\', std::path::MAIN_SEPARATOR_STR)), size: s, modified: SystemTime::now() - Duration::from_secs(86400 * 40), pick: false })
        .collect();
        let sizes = [15_800_000_000u64, 1_200_000_000, 3_900_000_000, 6_100_000_000, 8_700_000_000, 310_000_000];
        for (f, s) in b.folders.iter_mut().zip(sizes) {
            f.2 = Some(s);
        }
        b.done = true;
    }

    fn scan(&mut self, ctx: egui::Context) {
        let items = self.items.clone();
        let work = self.work.clone();
        let stop = self.stop.clone();
        stop.store(false, Ordering::SeqCst);
        {
            let mut w = work.lock().unwrap();
            w.phase = Phase::Scanning;
            w.started = Some(Instant::now());
            for r in w.rows.iter_mut() {
                *r = RowState::default();
            }
        }
        std::thread::spawn(move || {
            let running = winops::running_processes();
            for (i, it) in items.iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                {
                    let mut w = work.lock().unwrap();
                    w.rows[i].busy = true;
                    w.current = it.title.to_string();
                }
                ctx.request_repaint();
                let (size, files) = measure(it, &stop);
                let apps: Vec<String> = it.apps.iter().filter(|a| running.iter().any(|r| r == *a)).map(|a| a.to_string()).collect();
                let mut w = work.lock().unwrap();
                w.rows[i].size = size;
                w.rows[i].files = files;
                w.rows[i].busy = false;
                w.rows[i].open_apps = apps;
            }
            let mut w = work.lock().unwrap();
            w.phase = Phase::Ready;
            w.current.clear();
            ctx.request_repaint();
        });
    }

    fn clean(&mut self, ctx: egui::Context) {
        let picked: Vec<(usize, Item)> = self.items.iter().enumerate().filter(|(i, _)| self.on[*i]).map(|(i, it)| (i, it.clone())).collect();
        let work = self.work.clone();
        let stop = self.stop.clone();
        stop.store(false, Ordering::SeqCst);
        {
            let mut w = work.lock().unwrap();
            w.phase = Phase::Cleaning;
            w.freed = 0;
            w.skipped = 0;
            w.started = Some(Instant::now());
            for (i, _) in &picked {
                w.rows[*i].result = None;
            }
        }
        std::thread::spawn(move || {
            let drive = winops::system_drive();
            let mut log = vec![format!("=== {} ===", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"))];
            for (i, it) in picked {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                {
                    let mut w = work.lock().unwrap();
                    w.rows[i].busy = true;
                    w.current = it.title.to_string();
                }
                ctx.request_repaint();
                let (freed, skipped, msg, ok) = clean_item(&it, &stop, &drive, &work, &ctx);
                log.push(format!("{}: {} ({})", it.title, fmt_bytes(freed), msg));
                let mut w = work.lock().unwrap();
                w.rows[i].busy = false;
                w.rows[i].result = Some((msg, ok));
                w.rows[i].size = Some(0);
                w.freed += freed;
                w.skipped += skipped;
            }
            let freed = {
                let mut w = work.lock().unwrap();
                w.phase = Phase::Done;
                w.current.clear();
                w.freed
            };
            log.push(crate::i18n::tf("รวม: {0}", &[(fmt_bytes(freed)).to_string()]));
            write_history(&log.join("\r\n"));
            ctx.request_repaint();
        });
    }

    fn scan_big(&mut self, ctx: egui::Context) {
        let big = self.big.clone();
        let stop = self.stop.clone();
        stop.store(false, Ordering::SeqCst);
        big.lock().unwrap().busy = true;
        std::thread::spawn(move || {
            let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
            let folders: Vec<PathBuf> = big.lock().unwrap().folders.iter().map(|f| f.1.clone()).collect();
            for (i, f) in folders.iter().enumerate() {
                let s = if f.is_dir() { Some(clean::dir_size(f, &stop)) } else { None };
                big.lock().unwrap().folders[i].2 = s;
                ctx.request_repaint();
            }
            let files = clean::largest_files(&home, 50 * 1024 * 1024, &["AppData", "OneDrive", "node_modules", "$Recycle.Bin"], 100, &stop);
            let mut b = big.lock().unwrap();
            b.files = files.into_iter().map(|(path, size, modified)| BigFile { path, size, modified, pick: false }).collect();
            b.busy = false;
            b.done = true;
            ctx.request_repaint();
        });
    }
}

/// (size, files) that would be freed; size None = can't know beforehand
fn measure(it: &Item, stop: &AtomicBool) -> (Option<u64>, u64) {
    match &it.kind {
        Kind::Files(targets) => {
            let mut st = Stats::default();
            for t in targets {
                st += clean::run(t, false, stop);
            }
            (Some(st.bytes), st.files)
        }
        Kind::RecycleBin => winops::recycle_bin_size().map(|(b, n)| (Some(b), n)).unwrap_or((None, 0)),
        Kind::EventLogs => (Some(it.show_paths.first().map(|p| clean::dir_size(p, stop)).unwrap_or(0)), 0),
        Kind::Dism { .. } => (None, 0),
        Kind::PreviousWindows => {
            let s: u64 = it.show_paths.iter().filter(|p| p.is_dir()).map(|p| clean::dir_size(p, stop)).sum();
            (Some(s), 0)
        }
    }
}

/// returns (bytes freed, files skipped, message, ok)
fn clean_item(it: &Item, stop: &AtomicBool, drive: &PathBuf, work: &Arc<Mutex<Work>>, ctx: &egui::Context) -> (u64, u64, String, bool) {
    let free = || winops::disk_space(drive).map(|d| d.0).unwrap_or(0);
    match &it.kind {
        Kind::Files(targets) => {
            let mut st = Stats::default();
            for t in targets {
                st += clean::run(t, true, stop);
            }
            let msg = if st.skipped > 0 {
                crate::i18n::tf("ล้างแล้ว {0} · ข้าม {1} ไฟล์ที่เปิดใช้อยู่", &[(fmt_bytes(st.bytes)).to_string(), (st.skipped).to_string()])
            } else {
                crate::i18n::tf("ล้างแล้ว {0}", &[(fmt_bytes(st.bytes)).to_string()])
            };
            (st.bytes, st.skipped, msg, true)
        }
        Kind::RecycleBin => {
            let before = winops::recycle_bin_size().map(|x| x.0).unwrap_or(0);
            if winops::empty_recycle_bin() {
                (before, 0, crate::i18n::tf("เทถังขยะแล้ว {0}", &[(fmt_bytes(before)).to_string()]), true)
            } else {
                (0, 0, crate::i18n::t("เทถังขยะไม่สำเร็จ").into(), false)
            }
        }
        Kind::EventLogs => {
            let dir = it.show_paths.first().cloned().unwrap_or_default();
            let before = clean::dir_size(&dir, stop);
            let w = work.clone();
            let c = ctx.clone();
            let (ok, bad) = winops::clear_event_logs(&move |i, n| {
                w.lock().unwrap().current = format!("Event Logs {i}/{n}");
                c.request_repaint();
            });
            let after = clean::dir_size(&dir, stop);
            let freed = before.saturating_sub(after);
            (freed, 0, crate::i18n::tf("ล้าง {0} บันทึก{1} · ได้คืน {2}", &[(ok).to_string(), (if bad > 0 { crate::i18n::tf(" (ข้าม {0})", &[(bad).to_string()]) } else { String::new() }).to_string(), (fmt_bytes(freed)).to_string()]), ok > 0)
        }
        Kind::Dism { reset_base } => {
            let before = free();
            match winops::dism_cleanup(*reset_base) {
                Ok(()) => {
                    let freed = free().saturating_sub(before);
                    (freed, 0, crate::i18n::tf("เสร็จแล้ว ได้คืน {0}", &[(fmt_bytes(freed)).to_string()]), true)
                }
                Err(e) => (0, 0, e, false),
            }
        }
        Kind::PreviousWindows => {
            let before = free();
            match winops::clean_previous_windows() {
                Ok(()) => {
                    let freed = free().saturating_sub(before);
                    (freed, 0, crate::i18n::tf("เสร็จแล้ว ได้คืน {0}", &[(fmt_bytes(freed)).to_string()]), true)
                }
                Err(e) => (0, 0, e, false),
            }
        }
    }
}

fn write_history(text: &str) {
    use std::io::Write;
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Aditech").join("Cleaner");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("history.txt")) {
        let _ = writeln!(f, "{text}\r\n");
    }
}

// ---------------------------------------------------------------------------
// UI
// ---------------------------------------------------------------------------

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(16))
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let phase = self.work.lock().unwrap().phase;
        // Language changed: rebuild the text this window keeps
        if self.lang_gen != crate::i18n::generation() {
            self.lang_gen = crate::i18n::generation();
            if !matches!(phase, Phase::Scanning | Phase::Cleaning) {
                self.items = items::all();
            }
            for f in self.big.lock().unwrap().folders.iter_mut() {
                if let Some(d) = f.1.file_name().and_then(|n| n.to_str()) {
                    f.0 = folder_label(d).to_string();
                }
            }
        }
        if self.disk_at.elapsed() > Duration::from_secs(3) {
            self.disk = winops::disk_space(&winops::system_drive());
            self.disk_at = Instant::now();
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, &ctx);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, t) in [crate::i18n::t("ล้างขยะ"), crate::i18n::t("ไฟล์ใหญ่ & โฟลเดอร์ส่วนตัว"), crate::i18n::t("สิ่งที่ไม่ลบ และเหตุผล")].iter().enumerate() {
                    let sel = self.tab == i;
                    let b = egui::Button::new(RichText::new(*t).size(14.5).strong().color(if sel { TEXT } else { MUTED }))
                        .fill(if sel { PANEL_2 } else { Color32::TRANSPARENT })
                        .stroke(if sel { Stroke::new(1.0, ACCENT.linear_multiply(0.7)) } else { Stroke::NONE })
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(0.0, 36.0));
                    if ui.add(b).clicked() {
                        self.tab = i;
                    }
                }
            });
            ui.add_space(10.0);
            let bottom = if self.tab == 0 { 84.0 } else { 0.0 };
            let h = (ui.available_height() - bottom).max(100.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                    0 => self.tab_clean(ui),
                    1 => self.tab_big(ui, &ctx),
                    _ => self.tab_never(ui),
                });
            });
            if self.tab == 0 {
                ui.add_space(8.0);
                self.bottom_bar(ui, &ctx, phase);
            }
        });
        if self.confirm {
            self.confirm_window(&ctx);
        }
        if self.confirm_big {
            self.confirm_big_window(&ctx);
        }
        if let Some((msg, t)) = &self.toast {
            if t.elapsed() < Duration::from_millis(2500) {
                egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -110.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(PANEL_2).stroke(Stroke::new(1.0, ACCENT)).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 9)).show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).strong());
                    });
                });
            } else {
                self.toast = None;
            }
        }
        if matches!(phase, Phase::Scanning | Phase::Cleaning) || self.big.lock().unwrap().busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            ctx.request_repaint_after(Duration::from_secs(3));
        }
    }
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
                    ui.label(RichText::new("Cleaner").size(22.0).strong());
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                ui.label(RichText::new(crate::i18n::t("ล้างขยะแบบจัดเต็ม แต่ไม่แตะไฟล์ระบบและไฟล์งานของคุณ")).size(13.0).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker_with(ui, 260.0);
                if let Some((free, total)) = self.disk {
                    ui.vertical(|ui| {
                        ui.set_width(250.0);
                        let used = total.saturating_sub(free);
                        let frac = if total > 0 { used as f32 / total as f32 } else { 0.0 };
                        ui.label(RichText::new(crate::i18n::tf("ไดรฟ์ {0} ว่าง {1} จาก {2}", &[(winops::system_drive().display().to_string().trim_end_matches('\\')).to_string(), (fmt_bytes(free)).to_string(), (fmt_bytes(total)).to_string()])).size(12.5));
                        let (r, _) = ui.allocate_exact_size(Vec2::new(250.0, 10.0), Sense::hover());
                        ui.painter().rect_filled(r, CornerRadius::same(5), PANEL_2);
                        let mut f = r;
                        f.set_width(r.width() * frac);
                        ui.painter().rect_filled(f, CornerRadius::same(5), if frac > 0.9 { RED } else if frac > 0.75 { AMBER } else { ACCENT });
                    });
                }
                if !self.admin {
                    ui.label(RichText::new(crate::i18n::t("⚠ ไม่ได้เปิดแบบ Admin")).color(AMBER).size(12.5));
                }
            });
        });
    }

    fn tab_clean(&mut self, ui: &mut egui::Ui) {
        let w = self.work.lock().unwrap();
        let rows = w.rows.clone();
        let phase = w.phase;
        drop(w);
        let locked = matches!(phase, Phase::Scanning | Phase::Cleaning);
        for (tier, title, sub, color) in [
            (Tier::Safe, crate::i18n::t("ปลอดภัย"), crate::i18n::t("ล้างได้เลย ไม่กระทบโปรแกรมหรือไฟล์ของคุณ"), GREEN),
            (Tier::Advanced, crate::i18n::t("ขั้นสูง"), crate::i18n::t("ใช้ได้ แต่มีผลข้างเคียง อ่านหมายเหตุก่อนติ๊ก"), AMBER),
        ] {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, color);
                    ui.label(RichText::new(title).size(16.0).strong().color(color));
                    ui.label(RichText::new(sub).size(12.5).color(MUTED));
                    let tier_total: u64 = self.items.iter().enumerate().filter(|(i, it)| it.tier == tier && self.on[*i]).filter_map(|(i, _)| rows[i].size).sum();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tier_total > 0 {
                            ui.label(RichText::new(crate::i18n::tf("เลือกไว้ {0}", &[(fmt_bytes(tier_total)).to_string()])).color(color).strong());
                        }
                    });
                });
                ui.add_space(4.0);
                for (i, it) in self.items.iter().enumerate() {
                    if it.tier != tier {
                        continue;
                    }
                    let r = &rows[i];
                    ui.separator();
                    ui.horizontal_top(|ui| {
                        ui.add_enabled_ui(!locked, |ui| {
                            ui.checkbox(&mut self.on[i], "");
                        });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let title = ui.label(RichText::new(it.title).size(14.5).strong());
                            if !it.show_paths.is_empty() {
                                let paths: Vec<String> = it.show_paths.iter().map(|p| p.display().to_string()).collect();
                                title.on_hover_text(crate::i18n::tf("ตำแหน่ง:\n{0}", &[(paths.join("\n")).to_string()]));
                            }
                            ui.add(egui::Label::new(RichText::new(it.desc).size(12.5).color(MUTED)).wrap());
                            if let Some(n) = it.note {
                                ui.add(egui::Label::new(RichText::new(format!("⚠ {n}")).size(12.0).color(AMBER.linear_multiply(0.9))).wrap());
                            }
                            if !r.open_apps.is_empty() && r.result.is_none() {
                                ui.label(RichText::new(crate::i18n::tf("เปิดอยู่: {0} ปิดก่อนจะล้างได้ครบ", &[(r.open_apps.join(", ")).to_string()])).size(12.0).color(AMBER));
                            }
                            if let Some((msg, ok)) = &r.result {
                                ui.label(RichText::new(format!("{} {msg}", if *ok { "✓" } else { "✕" })).size(12.5).color(if *ok { GREEN } else { RED }));
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            ui.set_min_width(110.0);
                            if r.busy {
                                ui.add(egui::Spinner::new().size(16.0).color(ACCENT));
                            } else {
                                let (txt, col) = match (r.size, &it.kind) {
                                    (Some(0), _) if r.result.is_some() => ("—".to_string(), MUTED),
                                    (Some(0), _) => (crate::i18n::t("ว่าง").to_string(), MUTED),
                                    (Some(s), _) => (fmt_bytes(s), if self.on[i] { TEXT } else { MUTED }),
                                    (None, Kind::Dism { .. }) => (crate::i18n::t("รู้หลังล้าง").to_string(), MUTED),
                                    (None, _) => if phase == Phase::Idle { ("".to_string(), MUTED) } else { ("-".to_string(), MUTED) },
                                };
                                ui.label(RichText::new(txt).size(15.0).strong().color(col));
                            }
                        });
                    });
                }
            });
            ui.add_space(10.0);
        }
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, phase: Phase) {
        let w = self.work.lock().unwrap();
        let rows = w.rows.clone();
        let (freed, skipped, current, started) = (w.freed, w.skipped, w.current.clone(), w.started);
        drop(w);
        let selected: u64 = self.items.iter().enumerate().filter(|(i, _)| self.on[*i]).filter_map(|(i, _)| rows[i].size).sum();
        let n_sel = self.on.iter().filter(|b| **b).count();
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, if phase == Phase::Done { GREEN } else { BORDER })).corner_radius(CornerRadius::same(14)).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                match phase {
                    Phase::Scanning | Phase::Cleaning => {
                        ui.add(egui::Spinner::new().size(22.0).color(ACCENT));
                        ui.vertical(|ui| {
                            let secs = started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                            ui.label(RichText::new(if phase == Phase::Scanning { crate::i18n::t("กำลังสแกน…") } else { crate::i18n::t("กำลังล้าง…") }).size(16.0).strong().color(ACCENT));
                            ui.label(RichText::new(crate::i18n::tf("{0} · {1} วินาที", &[(current).to_string(), (secs).to_string()])).size(12.5).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(crate::i18n::t("หยุด")).min_size(Vec2::new(90.0, 40.0))).clicked() {
                                self.stop.store(true, Ordering::SeqCst);
                            }
                        });
                    }
                    _ => {
                        ui.vertical(|ui| {
                            if phase == Phase::Done {
                                ui.label(RichText::new(crate::i18n::tf("ล้างเสร็จ ได้พื้นที่คืน {0}", &[(fmt_bytes(freed)).to_string()])).size(18.0).strong().color(GREEN));
                                ui.label(RichText::new(if skipped > 0 { crate::i18n::tf("ข้าม {0} ไฟล์ที่โปรแกรมเปิดใช้อยู่ (ปกติ ไม่ต้องกังวล)", &[(skipped).to_string()]) } else { crate::i18n::t("ไม่มีไฟล์ที่ต้องข้าม").to_string() }).size(12.5).color(MUTED));
                            } else {
                                ui.label(RichText::new(crate::i18n::tf("เลือกไว้ {0} รายการ · ล้างได้ประมาณ {1}", &[(n_sel).to_string(), (fmt_bytes(selected)).to_string()])).size(17.0).strong());
                                ui.scope(|ui| { ui.set_max_width((ui.available_width() - 380.0).max(160.0)); ui.add(egui::Label::new(RichText::new(crate::i18n::t("ชี้ที่ชื่อรายการเพื่อดูว่าล้างโฟลเดอร์ไหน · ไฟล์ที่เปิดใช้อยู่จะข้ามให้อัตโนมัติ")).size(12.5).color(MUTED)).wrap()); });
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let can = n_sel > 0 && matches!(phase, Phase::Ready | Phase::Done);
                            if ui.add_enabled(can, egui::Button::new(RichText::new(crate::i18n::t("ล้างที่เลือก")).size(16.0).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(170.0, 46.0)).corner_radius(CornerRadius::same(10))).clicked() {
                                self.confirm = true;
                            }
                            if ui.add(egui::Button::new(RichText::new(crate::i18n::t("⟳ สแกนใหม่")).size(14.0)).min_size(Vec2::new(0.0, 46.0))).clicked() {
                                self.scan(ctx.clone());
                            }
                        });
                    }
                }
            });
        });
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let rows = self.work.lock().unwrap().rows.clone();
        let picked: Vec<(usize, &Item)> = self.items.iter().enumerate().filter(|(i, _)| self.on[*i]).collect();
        let advanced: Vec<&&Item> = picked.iter().map(|(_, it)| it).filter(|it| it.tier == Tier::Advanced || it.id == "recycle").collect();
        let mut go = false;
        let mut cancel = false;
        egui::Window::new(RichText::new(crate::i18n::t("ยืนยันการล้าง")).strong().size(16.0))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, ACCENT.linear_multiply(0.6))).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                for (i, it) in &picked {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").color(if it.tier == Tier::Advanced { AMBER } else { GREEN }));
                        ui.label(it.title);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(rows[*i].size.map(fmt_bytes).unwrap_or_else(|| "-".into())).color(MUTED));
                        });
                    });
                }
                if !advanced.is_empty() {
                    ui.add_space(8.0);
                    egui::Frame::new().fill(AMBER.linear_multiply(0.1)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                        ui.label(RichText::new(crate::i18n::t("รายการเหล่านี้ย้อนกลับไม่ได้:")).strong().color(AMBER));
                        for it in &advanced {
                            ui.add(egui::Label::new(RichText::new(format!("{} — {}", it.title, it.note.unwrap_or(""))).size(12.5)).wrap());
                        }
                    });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::t("ล้างเลย")).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(120.0, 36.0))).clicked() {
                        go = true;
                    }
                    if ui.add(egui::Button::new(crate::i18n::t("ยกเลิก")).min_size(Vec2::new(90.0, 36.0))).clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            self.confirm = false;
            self.clean(ctx.clone());
        }
        if cancel {
            self.confirm = false;
        }
    }

    fn tab_big(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let b = self.big.lock().unwrap();
        let (busy, done, folders) = (b.busy, b.done, b.folders.clone());
        drop(b);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("โฟลเดอร์ส่วนตัว")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("โปรแกรมไม่ลบให้อัตโนมัติ เพราะเป็นไฟล์ของคุณ")).size(12.5).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if busy {
                        ui.add(egui::Spinner::new().color(ACCENT));
                        ui.label(RichText::new(crate::i18n::t("กำลังหา…")).color(ACCENT));
                    } else if ui.add(egui::Button::new(RichText::new(if done { crate::i18n::t("⟳ หาใหม่") } else { crate::i18n::t("หาไฟล์ใหญ่") }).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(0.0, 34.0))).clicked() {
                        self.scan_big(ctx.clone());
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (t, p, s) in &folders {
                    egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t.as_str()).size(12.5).color(MUTED));
                            ui.label(RichText::new(s.map(fmt_bytes).unwrap_or_else(|| "-".into())).size(16.0).strong());
                            if ui.add(egui::Button::new(RichText::new(crate::i18n::t("เปิด")).size(11.5)).small()).clicked() {
                                winops::open_folder(p);
                            }
                        });
                    });
                }
            });
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let mut b = self.big.lock().unwrap();
            let n_pick = b.files.iter().filter(|f| f.pick).count();
            let pick_size: u64 = b.files.iter().filter(|f| f.pick).map(|f| f.size).sum();
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("ไฟล์ใหญ่ที่สุด (50 MB ขึ้นไป)")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::t("ติ๊กไฟล์ที่ไม่ใช้แล้ว ย้ายลงถังขยะได้ กู้คืนได้ถ้าเปลี่ยนใจ")).size(12.5).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(n_pick > 0, egui::Button::new(RichText::new(crate::i18n::tf("ย้ายลงถังขยะ ({0} · {1})", &[(n_pick).to_string(), (fmt_bytes(pick_size)).to_string()])).color(if n_pick > 0 { DARK_ON_ACCENT } else { MUTED })).fill(if n_pick > 0 { AMBER } else { PANEL_2 }).min_size(Vec2::new(0.0, 32.0))).clicked() {
                        self.confirm_big = true;
                    }
                });
            });
            ui.add_space(4.0);
            if b.files.is_empty() {
                ui.add_space(14.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(if done { crate::i18n::t("ไม่พบไฟล์ใหญ่กว่า 50 MB ในโฟลเดอร์ของคุณ") } else { crate::i18n::t("กด “หาไฟล์ใหญ่” เพื่อเริ่ม") }).color(MUTED)));
                ui.add_space(14.0);
            }
            let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Users\Admin"));
            for f in b.files.iter_mut() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut f.pick, "");
                    let rel = f.path.strip_prefix(&home).map(|p| p.display().to_string()).unwrap_or_else(|_| f.path.display().to_string());
                    let days = SystemTime::now().duration_since(f.modified).map(|d| d.as_secs() / 86400).unwrap_or(0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let name = f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        ui.label(RichText::new(name).size(13.5).strong());
                        ui.label(RichText::new(crate::i18n::tf("{0} · แก้ไขล่าสุด {1} วันก่อน", &[(rel).to_string(), (days).to_string()])).size(11.5).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::t("เปิดที่อยู่")).size(11.5)).small()).on_hover_text(crate::i18n::t("เปิดตำแหน่งไฟล์ใน File Explorer")).clicked() {
                            winops::show_in_explorer(&f.path);
                        }
                        ui.label(RichText::new(fmt_bytes(f.size)).size(14.0).strong());
                    });
                });
            }
        });
    }

    fn confirm_big_window(&mut self, ctx: &egui::Context) {
        let picked: Vec<BigFile> = self.big.lock().unwrap().files.iter().filter(|f| f.pick).cloned().collect();
        let mut go = false;
        let mut cancel = false;
        egui::Window::new(RichText::new(crate::i18n::t("ย้ายลงถังขยะ")).strong().size(16.0))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, AMBER.linear_multiply(0.6))).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                for f in &picked {
                    ui.label(RichText::new(format!("• {}  ({})", f.path.display(), fmt_bytes(f.size))).size(12.5));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::t("ไฟล์จะไปอยู่ในถังขยะ กู้คืนได้จนกว่าจะเทถังขยะ")).color(MUTED));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::t("ย้ายลงถังขยะ")).strong().color(DARK_ON_ACCENT)).fill(AMBER).min_size(Vec2::new(130.0, 36.0))).clicked() {
                        go = true;
                    }
                    if ui.add(egui::Button::new(crate::i18n::t("ยกเลิก")).min_size(Vec2::new(90.0, 36.0))).clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            let paths: Vec<PathBuf> = picked.iter().map(|f| f.path.clone()).collect();
            let ok = winops::to_recycle_bin(&paths);
            let mut b = self.big.lock().unwrap();
            if ok {
                b.files.retain(|f| !f.pick);
            }
            drop(b);
            self.toast = Some((if ok { crate::i18n::tf("ย้าย {0} ไฟล์ลงถังขยะแล้ว", &[(paths.len()).to_string()]) } else { crate::i18n::t("ย้ายไม่สำเร็จ บางไฟล์อาจเปิดใช้อยู่").into() }, Instant::now()));
            self.confirm_big = false;
        }
        if cancel {
            self.confirm_big = false;
        }
    }

    fn tab_never(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("โฟลเดอร์ที่โปรแกรมไม่ลบเด็ดขาด")).size(16.0).strong());
            ui.label(RichText::new(crate::i18n::t("โปรแกรมล้างขยะบางตัวลบพวกนี้เพื่อให้ตัวเลขดูเยอะ แต่ทำให้เครื่องพังหรือไฟล์หาย")).size(12.5).color(MUTED));
            ui.add_space(6.0);
            for (name, why) in items::never_clean() {
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("✕").color(RED).strong());
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(name).size(14.0).strong());
                        ui.add(egui::Label::new(RichText::new(why).size(12.5).color(MUTED)).wrap());
                    });
                });
            }
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ระบบป้องกันในโปรแกรม")).size(16.0).strong());
            ui.add_space(4.0);
            for t in [
                crate::i18n::t("ลบเฉพาะในโฟลเดอร์ที่กำหนดไว้ และมีตัวกันไม่ให้ลบ C:\\, C:\\Windows, System32 หรือโฟลเดอร์ผู้ใช้ทั้งก้อน"),
                crate::i18n::t("ไม่ตามทางลัดของโฟลเดอร์ (symlink / junction) จึงไม่หลุดไปลบที่อื่น"),
                crate::i18n::t("ไฟล์ที่โปรแกรมเปิดใช้อยู่จะข้ามไป ไม่บังคับลบ"),
                crate::i18n::t("Temp ลบเฉพาะไฟล์ที่เก่ากว่า 1 วัน ไม่ไปลบตัวติดตั้งที่กำลังทำงาน"),
                crate::i18n::t("WinSxS และ Windows.old ใช้เครื่องมือของ Microsoft เอง ไม่ลบไฟล์ตรง ๆ"),
                crate::i18n::t("บันทึกประวัติการล้างไว้ที่ %LOCALAPPDATA%\\Aditech\\Cleaner\\history.txt"),
            ] {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("✓").color(GREEN).strong());
                    ui.add(egui::Label::new(RichText::new(t).size(13.0)).wrap());
                });
            }
        });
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

const RENDERER_ENV: &str = "ADITECH_CLEANER_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-cleaner-error.txt")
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
    aditech_update::start("cleaner", "Aditech Cleaner", env!("ADITECH_VERSION"));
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
            .with_inner_size([1000.0, 780.0])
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

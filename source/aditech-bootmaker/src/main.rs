// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod devices;
mod disk;
mod dmg;
mod download;
mod gpt;
mod i18n;
mod image;
mod macrec;
mod multi;
mod optical;
mod packed;
mod setup;
mod tools;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};
use i18n::{t, tf};

pub const APP_NAME: &str = "Aditech BootMaker";
const VERSION: &str = env!("ADITECH_VERSION");
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");
const SITE: &str = "https://aditech-free.pages.dev/bootmaker.html";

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

fn spawn<T: Send + 'static>(ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}

#[derive(Clone, Copy, PartialEq)]
enum Device {
    Pc,
    Mac,
    Pi,
    Handheld,
    Chromebook,
    Other,
}

const DEVICES: [(Device, &str, &str); 6] = [
    (Device::Pc, "🖥", "PC / โน้ตบุ๊ก"),
    (Device::Mac, "🍎", "Mac"),
    (Device::Pi, "🍓", "Raspberry Pi"),
    (Device::Handheld, "🎮", "Steam Deck / เครื่องเกมพกพา"),
    (Device::Chromebook, "💻", "Chromebook"),
    (Device::Other, "📱", "อุปกรณ์อื่น ๆ"),
];

/// A list fetched from the internet once, in the background.
#[derive(Default)]
struct Loader {
    rx: Option<Receiver<Result<Vec<devices::Image>, String>>>,
    data: Option<Result<Vec<devices::Image>, String>>,
}

impl Loader {
    fn poll(&mut self, ctx: &egui::Context, load: fn() -> Result<Vec<devices::Image>, String>) {
        if self.data.is_none() && self.rx.is_none() {
            self.rx = Some(spawn(ctx, load));
        }
        if let Some(rx) = &self.rx {
            if let Ok(r) = rx.try_recv() {
                self.data = Some(r);
                self.rx = None;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Make,
    Multi,
    Download,
    Check,
    Backup,
    Disc,
}

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Make, "🚀", "สร้างแฟลชไดรฟ์บูต"),
    (Tab::Multi, "📚", "หลาย ISO ในลูกเดียว"),
    (Tab::Download, "⬇", "ดาวน์โหลด OS"),
    (Tab::Check, "🔍", "ตรวจแฟลชไดรฟ์"),
    (Tab::Backup, "💾", "สำรอง / ซ่อม"),
    (Tab::Disc, "◎", "CD / DVD"),
];

/// A single background operation (tools tabs). Only one runs at a time.
struct Task {
    tab: Tab,
    job: disk::Job,
    rx: Receiver<Result<String, String>>,
    started: Instant,
    /// file to offer as the new image afterwards (downloads, rips)
    then_image: Option<PathBuf>,
}

/// The "make" job: one Job per drive.
struct Making {
    drives: Vec<(disk::Disk, disk::Job)>,
    rx: Receiver<Vec<Result<(), String>>>,
    started: Instant,
    multi: bool,
}

enum Confirm {
    Make,
    Multi,
    Restore(PathBuf),
    Repair,
}

struct App {
    tab: Tab,
    disks: Vec<disk::Disk>,
    selected: Vec<u32>,
    one: Option<u32>,
    disks_job: Option<Receiver<Result<Vec<disk::Disk>, String>>>,
    disks_err: Option<String>,
    last_scan: Instant,
    // make
    image: Option<(PathBuf, image::Info)>,
    image_err: Option<String>,
    gpt: bool,
    label: String,
    verify: bool,
    win: setup::WinOptions,
    making: Option<Making>,
    make_result: Option<(Vec<(String, Result<(), String>)>, Duration, Vec<String>, bool)>,
    pending_download: Option<Arc<std::sync::Mutex<Option<PathBuf>>>>,
    // multi
    multi: Vec<multi::Entry>,
    // download
    dl_search: String,
    dl_cat: Option<download::Cat>,
    dl_folder: PathBuf,
    dl_device: Device,
    pi_model: usize,
    pi: Loader,
    chrome: Loader,
    sha_file: Option<PathBuf>,
    sha_expect: String,
    // check / backup
    repair_fs: tools::Fs,
    repair_label: String,
    // disc
    discs: Vec<optical::Drive>,
    disc_sel: Option<String>,
    discs_job: Option<Receiver<Result<Vec<optical::Drive>, String>>>,
    burn_iso: Option<PathBuf>,
    // shared
    task: Option<Task>,
    task_result: Option<(Tab, Result<String, String>)>,
    confirm: Option<Confirm>,
    toast: Option<(String, Instant, bool)>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let mut app = App {
            tab: Tab::Make,
            disks: vec![],
            selected: vec![],
            one: None,
            disks_job: None,
            disks_err: None,
            last_scan: Instant::now() - Duration::from_secs(60),
            image: None,
            image_err: None,
            gpt: false,
            label: String::new(),
            verify: true,
            win: setup::WinOptions { bypass_checks: true, local_account: true, skip_privacy: true, no_bitlocker: true, ..Default::default() },
            making: None,
            make_result: None,
            pending_download: None,
            multi: vec![],
            dl_search: String::new(),
            dl_cat: None,
            dl_folder: download::downloads_folder(),
            dl_device: Device::Pc,
            pi_model: 0,
            pi: Loader::default(),
            chrome: Loader::default(),
            sha_file: None,
            sha_expect: String::new(),
            repair_fs: tools::Fs::ExFat,
            repair_label: "USB".into(),
            discs: vec![],
            disc_sel: None,
            discs_job: None,
            burn_iso: None,
            task: None,
            task_result: None,
            confirm: None,
            toast: None,
        };
        if let Some(p) = std::env::args().skip(1).find(|a| !a.starts_with("--")) {
            app.set_image(PathBuf::from(p));
        }
        if let Ok(which) = std::env::var("ADITECH_DEMO") {
            app.demo(&which);
        }
        app
    }

    /// Screenshots for the website: ADITECH_DEMO=make|multi|download|check|backup|disc
    fn demo(&mut self, which: &str) {
        self.disks = vec![
            disk::Disk { number: 2, name: "SanDisk Ultra Flair".into(), size: 61_530_000_000, bus: "USB".into(), letters: "E".into(), sector: 512 },
            disk::Disk { number: 3, name: "Kingston DataTraveler".into(), size: 15_500_000_000, bus: "USB".into(), letters: "F".into(), sector: 512 },
        ];
        self.selected = vec![2];
        self.one = Some(2);
        self.last_scan = Instant::now() + Duration::from_secs(3600);
        self.image = Some((PathBuf::from("Win11_24H2_Thai_x64.iso"), image::Info { kind: image::Kind::Windows, label: "CCCOMA_X64FRE_TH-TH_DV9".into(), size: 5_800_000_000, is_iso: true, pack: packed::Pack::None }));
        self.label = "WIN11".into();
        self.win.user = "Palm".into();
        self.win.thai_region = true;
        self.win.debloat = true;
        self.multi = vec![
            multi::Entry { path: PathBuf::from("Win11_24H2_Thai_x64.iso"), kind: image::Kind::Windows },
            multi::Entry { path: PathBuf::from("ubuntu-24.04.3-desktop-amd64.iso"), kind: image::Kind::Raw },
            multi::Entry { path: PathBuf::from("linuxmint-22.2-cinnamon-64bit.iso"), kind: image::Kind::Raw },
        ];
        self.discs = vec![optical::Drive { letter: "G:".into(), name: "ASUS DRW-24D5MT".into(), loaded: true, size: 0, label: String::new() }];
        self.disc_sel = Some("G:".into());
        self.burn_iso = Some(PathBuf::from("ubuntu-24.04.3-desktop-amd64.iso"));
        // screenshots of the device lists use files saved beforehand (ADITECH_LIVE)
        if let Ok(dir) = std::env::var("ADITECH_LIVE") {
            let dir = PathBuf::from(dir);
            if let Some(root) = std::fs::read_to_string(dir.join("pi.json")).ok().and_then(|t| serde_json::from_str(&t).ok()) {
                let mut v = vec![];
                devices::pi_images(&root, &|_| None, 0, "", &mut v);
                self.pi.data = Some(Ok(v));
            }
            if let Ok(t) = std::fs::read_to_string(dir.join("rc.conf")) {
                self.chrome.data = Some(Ok(devices::parse_recovery_conf(&t)));
            }
        }
        self.dl_device = match which {
            "download-mac" => Device::Mac,
            "download-pi" => Device::Pi,
            "download-deck" => Device::Handheld,
            "download-chromebook" => Device::Chromebook,
            "download-other" => Device::Other,
            _ => Device::Pc,
        };
        self.tab = match which {
            "multi" => Tab::Multi,
            w if w.starts_with("download") => Tab::Download,
            "check" => Tab::Check,
            "backup" => Tab::Backup,
            "disc" => Tab::Disc,
            _ => Tab::Make,
        };
    }

    fn set_image(&mut self, p: PathBuf) {
        match image::inspect(&p) {
            Ok(info) => {
                let l = if info.label.is_empty() { p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { info.label.clone() };
                self.label = disk::fat_label(&l);
                self.image = Some((p, info));
                self.image_err = None;
                self.make_result = None;
            }
            Err(e) => self.image_err = Some(tf("เปิดไฟล์ไม่ได้: {0}", &[e.to_string()])),
        }
    }

    fn add_multi(&mut self, p: PathBuf) {
        match image::inspect(&p) {
            Ok(info) if info.is_iso => {
                if self.multi.len() < multi::MAX_ISOS && !self.multi.iter().any(|e| e.path == p) {
                    self.multi.push(multi::Entry { path: p, kind: info.kind });
                }
            }
            Ok(_) => self.toast(t("ใส่ได้เฉพาะไฟล์ .iso"), false),
            Err(e) => self.toast(e.to_string(), false),
        }
    }

    fn busy(&self) -> bool {
        self.task.is_some() || self.making.is_some()
    }

    fn toast(&mut self, m: impl Into<String>, good: bool) {
        self.toast = Some((m.into(), Instant::now(), good));
    }

    fn start_task(&mut self, ctx: &egui::Context, then_image: Option<PathBuf>, f: impl FnOnce(&disk::Job) -> Result<String, String> + Send + 'static) {
        let job = disk::Job::new();
        let j2 = job.clone();
        let rx = spawn(ctx, move || f(&j2));
        self.task_result = None;
        self.task = Some(Task { tab: self.tab, job, rx, started: Instant::now(), then_image });
    }

    fn disk(&self, n: Option<u32>) -> Option<disk::Disk> {
        n.and_then(|n| self.disks.iter().find(|d| d.number == n).cloned())
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.poll(&ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() && !self.busy() {
            match self.tab {
                Tab::Multi => dropped.into_iter().for_each(|p| self.add_multi(p)),
                Tab::Disc => self.burn_iso = dropped.into_iter().next(),
                Tab::Download => self.sha_file = dropped.into_iter().next(),
                _ => {
                    self.tab = Tab::Make;
                    self.set_image(dropped.into_iter().next().unwrap());
                }
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui);
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (tab, icon, label) in TABS {
                    let on = self.tab == tab;
                    let text = RichText::new(format!("{icon}  {}", t(label))).color(if on { DARK_ON_ACCENT } else { TEXT });
                    if ui.add(egui::Button::new(if on { text.strong() } else { text }).fill(if on { ACCENT } else { PANEL_2 }).corner_radius(CornerRadius::same(18))).clicked() {
                        self.tab = tab;
                    }
                }
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.tab {
                        Tab::Make => self.make_tab(ui),
                        Tab::Multi => self.multi_tab(ui),
                        Tab::Download => self.download_tab(ui),
                        Tab::Check => self.check_tab(ui),
                        Tab::Backup => self.backup_tab(ui),
                        Tab::Disc => self.disc_tab(ui),
                    }
                    self.task_panel(ui);
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{APP_NAME} {VERSION} · {}", t("โปรแกรมฟรีเพื่อมวลมนุษย์"))).size(11.5).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.link(RichText::new(t("เว็บไซต์")).size(11.5)).clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(SITE));
                        }
                    });
                });
            });
        });
        self.confirm_modal(&ctx);
        if let Some((msg, at, good)) = &self.toast {
            if at.elapsed() < Duration::from_millis(3500) {
                egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -28.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(if *good { GREEN } else { AMBER }).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).color(DARK_ON_ACCENT).strong());
                    });
                });
            } else {
                self.toast = None;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(if self.busy() { 150 } else { 1000 }));
    }
}

// ---------------------------------------------------------------- polling background work

impl App {
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.disks_job {
            if let Ok(r) = rx.try_recv() {
                self.disks_job = None;
                match r {
                    Ok(d) => {
                        self.selected.retain(|n| d.iter().any(|x| x.number == *n));
                        if self.selected.is_empty() {
                            if let Some(x) = d.first() {
                                self.selected.push(x.number);
                            }
                        }
                        if self.one.map(|n| !d.iter().any(|x| x.number == n)).unwrap_or(true) {
                            self.one = d.first().map(|x| x.number);
                        }
                        self.disks = d;
                        self.disks_err = None;
                    }
                    Err(e) => self.disks_err = Some(e),
                }
            }
        }
        if !self.busy() && self.disks_job.is_none() && self.confirm.is_none() && self.last_scan.elapsed() > Duration::from_secs(4) {
            self.last_scan = Instant::now();
            self.disks_job = Some(spawn(ctx, disk::list));
        }
        if let Some(rx) = &self.discs_job {
            if let Ok(r) = rx.try_recv() {
                self.discs_job = None;
                if let Ok(d) = r {
                    if self.disc_sel.as_ref().map(|s| !d.iter().any(|x| &x.letter == s)).unwrap_or(true) {
                        self.disc_sel = d.first().map(|x| x.letter.clone());
                    }
                    self.discs = d;
                }
            }
        }
        // make
        let mut done = None;
        if let Some(m) = &self.making {
            if let Ok(r) = m.rx.try_recv() {
                done = Some(r);
            }
        }
        if let Some(results) = done {
            let m = self.making.take().unwrap();
            let warnings: Vec<String> = m.drives.iter().flat_map(|(_, j)| j.status.lock().unwrap().log.iter().filter(|l| l.contains(t("คำเตือน"))).cloned().collect::<Vec<_>>()).collect();
            let named: Vec<(String, Result<(), String>)> = m.drives.iter().map(|(d, _)| d.title()).zip(results).collect();
            let ok = named.iter().all(|(_, r)| r.is_ok());
            self.toast(if ok { t("แฟลชไดรฟ์บูตพร้อมใช้แล้ว") } else { t("ไม่สำเร็จ ดูรายละเอียดในหน้าต่าง") }, ok);
            self.make_result = Some((named, m.started.elapsed(), warnings, m.multi));
            self.last_scan = Instant::now() - Duration::from_secs(60);
        }
        // tools
        let mut fin = None;
        if let Some(tk) = &self.task {
            if let Ok(r) = tk.rx.try_recv() {
                fin = Some(r);
            }
        }
        if let Some(r) = fin {
            let tk = self.task.take().unwrap();
            let downloaded = self.pending_download.take().and_then(|p| p.lock().unwrap().clone());
            if r.is_ok() {
                if let Some(p) = downloaded {
                    self.set_image(p);
                }
                if let Some(p) = tk.then_image {
                    if p.exists() {
                        self.set_image(p);
                    }
                }
            }
            self.toast(if r.is_ok() { t("เสร็จแล้ว") } else { t("ไม่สำเร็จ ดูรายละเอียดในหน้าต่าง") }, r.is_ok());
            self.task_result = Some((tk.tab, r));
            self.last_scan = Instant::now() - Duration::from_secs(60);
        }
    }
}

// ---------------------------------------------------------------- shared widgets

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18))
}

fn note(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(color.linear_multiply(0.12)).stroke(Stroke::new(1.0, color.linear_multiply(0.5))).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(color));
    });
}

fn step(ui: &mut egui::Ui, n: &str, title: &str) {
    ui.horizontal(|ui| {
        egui::Frame::new().fill(ACCENT).corner_radius(CornerRadius::same(11)).inner_margin(Margin::symmetric(7, 1)).show(ui, |ui| {
            ui.label(RichText::new(n).color(DARK_ON_ACCENT).strong());
        });
        ui.label(RichText::new(title).size(16.0).strong());
    });
    ui.add_space(4.0);
}

fn done_text(file: &str, hash: &str) -> String {
    if hash.is_empty() {
        tf("ดาวน์โหลด {0} เสร็จ (ผู้ผลิตไม่ได้ประกาศรหัสตรวจไฟล์) ไฟล์ถูกเลือกไว้ในหน้า \"สร้างแฟลชไดรฟ์บูต\" แล้ว", &[file.to_string()])
    } else {
        tf("ดาวน์โหลด {0} เสร็จ และ SHA-256 ตรงกับเว็บทางการ ({1}) ไฟล์ถูกเลือกไว้ในหน้า \"สร้างแฟลชไดรฟ์บูต\" แล้ว", &[file.to_string(), hash.to_string()])
    }
}

fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(BORDER).corner_radius(CornerRadius::same(9)).inner_margin(Margin::symmetric(7, 1)).show(ui, |ui| {
        ui.label(RichText::new(text).size(11.5).color(color));
    });
}

/// One catalog row. Returns true when its download button was clicked.
fn item_row(ui: &mut egui::Ui, it: &'static download::Item, busy: bool) -> bool {
    let mut start = false;
    egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(it.name).strong());
            for tg in it.tags {
                chip(ui, t(tg.name()), MUTED);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match it.src {
                download::Src::Page(url) => {
                    if ui.button(t("🌐 เปิดเว็บทางการ")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
                ref src => {
                    if ui.add_enabled(!busy, egui::Button::new(RichText::new(t("⬇ ดาวน์โหลด")).color(DARK_ON_ACCENT).strong()).fill(ACCENT)).clicked() {
                        start = true;
                    }
                    if matches!(src, download::Src::Url(_)) {
                        ui.label(RichText::new(t("ลิงก์ทางการ")).size(11.5).color(MUTED));
                    } else {
                        ui.label(RichText::new("✓ SHA-256").size(11.5).color(GREEN));
                    }
                }
            });
        });
    });
    ui.add_space(3.0);
    start
}

fn image_row(ui: &mut egui::Ui, img: &devices::Image, busy: bool) -> bool {
    let mut start = false;
    egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width() - 230.0);
                ui.label(RichText::new(&img.name).strong());
                if !img.description.is_empty() {
                    ui.label(RichText::new(&img.description).size(12.0).color(MUTED));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!busy, egui::Button::new(RichText::new(t("⬇ ดาวน์โหลด")).color(DARK_ON_ACCENT).strong()).fill(ACCENT)).clicked() {
                    start = true;
                }
                if img.sha256.is_some() {
                    ui.label(RichText::new("✓ SHA-256").size(11.5).color(GREEN));
                } else if img.sha1.is_some() {
                    ui.label(RichText::new("✓ SHA-1").size(11.5).color(GREEN));
                }
                if img.size > 0 {
                    ui.label(RichText::new(disk::human(img.size)).size(12.0).color(MUTED));
                }
            });
        });
    });
    ui.add_space(3.0);
    start
}

fn loading(ui: &mut egui::Ui, l: &Loader) -> bool {
    match &l.data {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("กำลังโหลดรายการจากเว็บทางการ…"));
            });
            true
        }
        Some(Err(e)) => {
            ui.label(RichText::new(tf("โหลดรายการไม่สำเร็จ: {0}", &[e.clone()])).color(RED));
            true
        }
        Some(Ok(_)) => false,
    }
}

fn matches_q(img: &devices::Image, q: &str) -> bool {
    q.is_empty() || img.name.to_lowercase().contains(q) || img.description.to_lowercase().contains(q) || img.group.to_lowercase().contains(q)
}

impl App {
    fn item_list(&mut self, ui: &mut egui::Ui, busy: bool, items: &'static [download::Item]) {
        let mut start = None;
        for it in items {
            if item_row(ui, it, busy) {
                start = Some(it);
            }
        }
        if let Some(it) = start {
            self.start_item(ui.ctx(), it);
        }
    }

    fn mac_list(&mut self, ui: &mut egui::Ui, busy: bool) {
        note(ui, t("Mac ที่ใช้ชิป Intel: ดาวน์โหลด macOS Recovery จากเซิร์ฟเวอร์ของ Apple โดยตรง แล้วเขียนลงแฟลชไดรฟ์ เสียบที่ Mac แล้วกดปุ่ม Option ค้างตอนเปิดเครื่อง เครื่อง Mac จะดาวน์โหลด macOS ตัวเต็มต่อเองตอนติดตั้ง (ต้องต่ออินเทอร์เน็ต)"), ACCENT);
        ui.add_space(4.0);
        let mut start = None;
        for v in macrec::VERSIONS {
            egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t(v.name)).strong());
                    chip(ui, "Intel Mac", MUTED);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!busy, egui::Button::new(RichText::new(t("⬇ ดาวน์โหลด")).color(DARK_ON_ACCENT).strong()).fill(ACCENT)).clicked() {
                            start = Some(v);
                        }
                        ui.label(RichText::new(t("ตรวจกับรายการของ Apple")).size(11.5).color(GREEN));
                    });
                });
            });
            ui.add_space(3.0);
        }
        if let Some(v) = start {
            self.start_mac(ui.ctx(), v);
        }
        ui.add_space(8.0);
        ui.label(RichText::new(t("Mac ที่ใช้ชิป Apple (M1 ขึ้นไป)")).strong());
        ui.label(RichText::new(t("Mac ชิป Apple บูตจากแฟลชไดรฟ์ที่ทำบน Windows ไม่ได้ ให้ใช้ macOS Recovery ที่มีในเครื่อง (กดปุ่มเปิดเครื่องค้างไว้) หรือทำตัวติดตั้งจาก Mac อีกเครื่อง")).color(MUTED));
        ui.horizontal(|ui| {
            if ui.button(t("🌐 วิธีติดตั้ง macOS ใหม่ (Apple)")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://support.apple.com/102655"));
            }
            if ui.button(t("🌐 วิธีทำตัวติดตั้งบน Mac (Apple)")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://support.apple.com/101578"));
            }
        });
    }

    fn pi_list(&mut self, ui: &mut egui::Ui, busy: bool) {
        self.pi.poll(ui.ctx(), devices::load_pi);
        ui.horizontal_wrapped(|ui| {
            ui.label(t("รุ่นบอร์ด"));
            for (i, (name, _)) in devices::PI_MODELS.iter().enumerate() {
                if ui.selectable_label(self.pi_model == i, *name).clicked() {
                    self.pi_model = i;
                }
            }
        });
        ui.add_space(4.0);
        if loading(ui, &self.pi) {
            return;
        }
        let Some(Ok(all)) = &self.pi.data else { return };
        let q = self.dl_search.trim().to_lowercase();
        let tag = devices::PI_MODELS[self.pi_model].1;
        let list: Vec<devices::Image> = devices::for_model(all, tag).into_iter().filter(|i| matches_q(i, &q)).cloned().collect();
        ui.label(RichText::new(tf("{0} รายการ จากรายการทางการของ Raspberry Pi Imager · เขียนไฟล์ .img.xz ลง SD Card ได้เลยไม่ต้องแตกไฟล์", &[list.len().to_string()])).color(MUTED));
        let mut start = None;
        let mut group = String::new();
        for img in &list {
            if img.group != group {
                group = img.group.clone();
                if !group.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&group).size(15.0).strong().color(ACCENT));
                }
            }
            if image_row(ui, img, busy) {
                start = Some(img.clone());
            }
        }
        if let Some(img) = start {
            self.start_image(ui.ctx(), img);
        }
    }

    fn chrome_list(&mut self, ui: &mut egui::Ui, busy: bool) {
        note(ui, t("ไฟล์กู้คืนของ Google สำหรับ Chromebook แต่ละรุ่น ค้นหาด้วยชื่อรุ่นหรือรหัสที่แสดงบนหน้าจอกู้คืนของเครื่อง เขียนลงแฟลชไดรฟ์แล้วเสียบตอนเครื่องขึ้นหน้า \"ChromeOS is missing or damaged\""), ACCENT);
        self.chrome.poll(ui.ctx(), devices::load_chromebooks);
        if loading(ui, &self.chrome) {
            return;
        }
        let Some(Ok(all)) = &self.chrome.data else { return };
        let q = self.dl_search.trim().to_lowercase();
        let list: Vec<&devices::Image> = all.iter().filter(|i| matches_q(i, &q) || i.devices.iter().any(|d| d.to_lowercase().contains(&q))).collect();
        ui.label(RichText::new(tf("พบ {0} รุ่น จากทั้งหมด {1} รุ่น", &[list.len().to_string(), all.len().to_string()])).color(MUTED));
        let mut start = None;
        for img in list.iter().take(150) {
            if image_row(ui, img, busy) {
                start = Some((*img).clone());
            }
        }
        if list.len() > 150 {
            ui.label(RichText::new(t("พิมพ์ชื่อรุ่นเพื่อค้นหาเพิ่ม")).color(MUTED));
        }
        if let Some(img) = start {
            self.start_image(ui.ctx(), img);
        }
    }
}

fn title(ui: &mut egui::Ui, text: &str, sub: &str) {
    ui.label(RichText::new(text).size(17.0).strong());
    ui.label(RichText::new(sub).color(MUTED));
    ui.add_space(8.0);
}

fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(DARK_ON_ACCENT).strong()).fill(ACCENT).min_size(Vec2::new(0.0, 36.0))).clicked()
}

fn danger(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(RED.linear_multiply(0.85)).min_size(Vec2::new(0.0, 36.0))).clicked()
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn speed(bytes: f64) -> String {
    format!("{}/s", disk::human(bytes as u64))
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let id = egui::Id::unique("logo");
            let tex = ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                let img = ::image::load_from_memory(ICON_PNG).map(|i| i.resize(96, 96, ::image::imageops::FilterType::Lanczos3).to_rgba8()).unwrap_or_default();
                let tx = ui.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img), Default::default());
                ui.ctx().data_mut(|d| d.insert_temp(id, tx.clone()));
                tx
            });
            ui.image((tex.id(), Vec2::splat(44.0)));
            ui.vertical(|ui| {
                ui.label(RichText::new(APP_NAME).size(22.0).strong());
                ui.label(RichText::new(t("PC เครื่องเดียว ทำแฟลชไดรฟ์บูตให้ได้ทุกอุปกรณ์")).color(MUTED));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                i18n::picker(ui);
            });
        });
    }

    /// Drive list. `many` = checkboxes (write several at once), else one choice into `self.one`.
    fn drive_picker(&mut self, ui: &mut egui::Ui, many: bool) {
        let busy = self.busy();
        ui.horizontal(|ui| {
            if self.disks.is_empty() {
                ui.label(RichText::new(t("ไม่พบแฟลชไดรฟ์ เสียบแฟลชไดรฟ์แล้วรอสักครู่")).color(AMBER));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!busy, egui::Button::new(t("🔄 รีเฟรช"))).clicked() {
                    self.last_scan = Instant::now() - Duration::from_secs(60);
                }
                if self.disks_job.is_some() {
                    ui.spinner();
                }
            });
        });
        ui.add_enabled_ui(!busy, |ui| {
            for d in self.disks.clone() {
                if many {
                    let mut on = self.selected.contains(&d.number);
                    if ui.checkbox(&mut on, d.title()).changed() {
                        if on {
                            self.selected.push(d.number);
                        } else {
                            self.selected.retain(|n| *n != d.number);
                        }
                    }
                } else {
                    ui.radio_value(&mut self.one, Some(d.number), d.title());
                }
            }
        });
        let hint = if many && self.disks.len() > 1 {
            t("เลือกได้หลายลูก ระบบจะเขียนทุกลูกพร้อมกัน · แสดงเฉพาะแฟลชไดรฟ์และ SD Card ดิสก์ที่มี Windows จะไม่แสดง")
        } else {
            t("แสดงเฉพาะแฟลชไดรฟ์และ SD Card เท่านั้น ฮาร์ดดิสก์ที่มี Windows จะไม่แสดงเพื่อป้องกันการลบผิดลูก")
        };
        ui.label(RichText::new(hint).size(12.0).color(MUTED));
        if let Some(e) = &self.disks_err {
            note(ui, &tf("อ่านรายชื่อไดรฟ์ไม่ได้: {0}", &[e.clone()]), RED);
        }
    }

    /// Progress and result of the single tools task, shown in the tab that started it.
    fn task_panel(&mut self, ui: &mut egui::Ui) {
        if let Some(tk) = &self.task {
            if tk.tab == self.tab {
                let st = tk.job.status.lock().unwrap();
                ui.add_space(10.0);
                ui.label(RichText::new(&st.stage).strong());
                if st.total > 0 {
                    ui.add(egui::ProgressBar::new(st.frac).show_percentage());
                    let secs = tk.started.elapsed().as_secs_f64().max(0.1);
                    ui.label(RichText::new(format!("{} / {} · {}", disk::human(st.bytes), disk::human(st.total), speed(st.bytes as f64 / secs))).size(12.0).color(MUTED));
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(t("กำลังทำงาน…")).color(MUTED));
                    });
                }
                drop(st);
                if ui.button(t("ยกเลิก")).clicked() {
                    tk.job.cancel.store(true, Ordering::Relaxed);
                }
            }
        }
        if let Some((tab, r)) = &self.task_result {
            if *tab == self.tab {
                ui.add_space(10.0);
                match r {
                    Ok(m) => note(ui, m, GREEN),
                    Err(e) => note(ui, e, RED),
                }
            }
        }
    }
}

// ---------------------------------------------------------------- tab: make

impl App {
    fn make_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        step(ui, "1", t("เลือกแฟลชไดรฟ์"));
        self.drive_picker(ui, true);
        ui.add_space(12.0);

        step(ui, "2", t("เลือกไฟล์ ISO หรืออิมเมจ"));
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(t("📂 เลือกไฟล์"))).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter(t("ไฟล์อิมเมจ"), &["iso", "img", "bin", "raw"]).add_filter(t("ทุกไฟล์"), &["*"]).pick_file() {
                    self.set_image(p);
                }
            }
            if ui.add_enabled(!busy, egui::Button::new(t("⬇ ดาวน์โหลด ISO"))).clicked() {
                self.tab = Tab::Download;
            }
            match &self.image {
                Some((p, info)) => {
                    ui.label(RichText::new(file_name(p)).strong());
                    ui.label(RichText::new(disk::human(info.size)).color(MUTED));
                }
                None => {
                    ui.label(RichText::new(t("หรือลากไฟล์มาวางในหน้าต่างนี้")).color(MUTED));
                }
            }
        });
        if let Some(e) = &self.image_err {
            note(ui, e, RED);
        }
        let Some((_, info)) = self.image.clone() else {
            self.make_progress(ui);
            return;
        };
        let (txt, col) = match info.kind {
            image::Kind::Windows => (t("ไฟล์ติดตั้ง Windows → คัดลอกลงแฟลชไดรฟ์แบบ FAT32 บูตได้ทั้งเครื่องเก่าและใหม่"), ACCENT),
            image::Kind::Raw if info.is_iso => (t("ISO แบบไฮบริด (เช่น Linux) → เขียนแบบทีละเซกเตอร์ เหมือนต้นฉบับทุกไบต์"), ACCENT),
            image::Kind::Raw if info.pack != packed::Pack::None => (t("ไฟล์อิมเมจแบบบีบอัด → แตกไฟล์และเขียนลงไดรฟ์ไปพร้อมกัน ไม่ต้องแตกไฟล์เอง"), ACCENT),
            image::Kind::Raw => (t("ไฟล์อิมเมจดิสก์ → เขียนแบบทีละเซกเตอร์"), ACCENT),
            image::Kind::MacDmg => (t("macOS Recovery → ทำแฟลชไดรฟ์บูตสำหรับ Mac ที่ใช้ชิป Intel (เครื่อง Mac จะดาวน์โหลด macOS ตัวเต็มต่อเองตอนติดตั้ง)"), ACCENT),
            image::Kind::FilesUefi => (t("ISO ทั่วไป → คัดลอกไฟล์ลงแฟลชไดรฟ์ บูตได้บนเครื่องแบบ UEFI"), AMBER),
        };
        ui.add_space(4.0);
        ui.label(RichText::new(format!("✓ {txt}")).color(col));
        ui.add_space(12.0);

        step(ui, "3", t("ตัวเลือก"));
        ui.add_enabled_ui(!busy, |ui| {
            if matches!(info.kind, image::Kind::Windows | image::Kind::FilesUefi) {
                ui.horizontal(|ui| {
                    ui.label(t("เครื่องที่จะใช้"));
                    ui.selectable_value(&mut self.gpt, false, t("ทั้งเครื่องเก่าและใหม่ (MBR · BIOS + UEFI)"));
                    ui.selectable_value(&mut self.gpt, true, t("เฉพาะเครื่องใหม่ (GPT · UEFI)"));
                });
                ui.horizontal(|ui| {
                    ui.label(t("ชื่อแฟลชไดรฟ์"));
                    ui.add(egui::TextEdit::singleline(&mut self.label).desired_width(160.0).char_limit(11));
                });
            } else {
                ui.checkbox(&mut self.verify, t("อ่านกลับมาตรวจหลังเขียนเสร็จ (แนะนำ ช้าขึ้นเล็กน้อย)"));
            }
            if info.kind == image::Kind::Windows {
                ui.add_space(6.0);
                ui.label(RichText::new(t("ตั้งค่าการติดตั้ง Windows")).strong());
                ui.checkbox(&mut self.win.bypass_checks, t("ข้ามการตรวจ TPM 2.0, Secure Boot และ RAM (ลง Windows 11 บนเครื่องรุ่นเก่าได้)"));
                ui.checkbox(&mut self.win.local_account, t("ใช้บัญชีในเครื่อง ไม่ต้องใช้บัญชี Microsoft และไม่ต้องต่อเน็ต"));
                if self.win.local_account {
                    ui.horizontal(|ui| {
                        ui.add_space(28.0);
                        ui.label(t("ชื่อผู้ใช้"));
                        ui.add(egui::TextEdit::singleline(&mut self.win.user).desired_width(180.0).hint_text(t("เว้นว่างให้ Windows ถาม")));
                    });
                }
                ui.checkbox(&mut self.win.skip_privacy, t("ตอบ \"ไม่\" กับคำถามความเป็นส่วนตัวทั้งหมดแล้วข้ามไป"));
                ui.checkbox(&mut self.win.no_bitlocker, t("ไม่ให้ Windows เปิด BitLocker เข้ารหัสดิสก์เอง"));
                ui.checkbox(&mut self.win.thai_region, t("ตั้งรูปแบบวันที่ ตัวเลข และแป้นพิมพ์ไทย เขตเวลากรุงเทพฯ"));
                ui.checkbox(&mut self.win.debloat, t("ลบแอปที่ติดมากับ Windows ที่คนส่วนใหญ่ไม่ใช้ (Clipchamp, News, Solitaire, Teams ฯลฯ)"));
                ui.add_space(6.0);
                ui.label(RichText::new(t("ไดรเวอร์ (ใช้ตอนหน้าติดตั้งมองไม่เห็นฮาร์ดดิสก์/SSD หรือไม่มีเน็ต)")).strong());
                ui.checkbox(&mut self.win.drivers_this_pc, t("นำไดรเวอร์ทั้งหมดจากเครื่องนี้ไปด้วย (ลงใหม่เครื่องเดิม)"));
                ui.horizontal(|ui| {
                    if ui.button(t("📁 เพิ่มโฟลเดอร์ไดรเวอร์ (.inf)")).clicked() {
                        if let Some(d) = rfd::FileDialog::new().pick_folder() {
                            self.win.drivers_dir = Some(d);
                        }
                    }
                    if let Some(d) = self.win.drivers_dir.clone() {
                        ui.label(RichText::new(file_name(&d)).strong());
                        if ui.small_button("✕").clicked() {
                            self.win.drivers_dir = None;
                        }
                    } else if ui.link(t("ไดรเวอร์ Intel RST/VMD สำหรับโน้ตบุ๊กรุ่นใหม่")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab("https://www.intel.com/content/www/us/en/download/849936/intel-rapid-storage-technology-driver-installation-software-with-intel-optane-memory-12th-to-15th-gen-platforms.html"));
                    }
                });
            }
        });
        ui.add_space(14.0);
        let ready = !busy && !self.selected.is_empty();
        let label = if self.selected.len() > 1 { tf("🚀 เริ่มสร้างแฟลชไดรฟ์บูต ({0} ลูก)", &[self.selected.len().to_string()]) } else { t("🚀 เริ่มสร้างแฟลชไดรฟ์บูต").to_string() };
        if ui.add_enabled(ready, egui::Button::new(RichText::new(label).color(DARK_ON_ACCENT).strong().size(15.0)).fill(ACCENT).min_size(Vec2::new(0.0, 40.0))).clicked() {
            self.confirm = Some(Confirm::Make);
        }
        self.make_progress(ui);
    }

    fn make_progress(&mut self, ui: &mut egui::Ui) {
        let here_multi = self.tab == Tab::Multi;
        if let Some(m) = self.making.as_ref().filter(|m| m.multi == here_multi) {
            ui.add_space(10.0);
            for (d, job) in &m.drives {
                let st = job.status.lock().unwrap();
                ui.label(RichText::new(format!("{} — {}", d.title(), st.stage)).strong());
                if st.total > 0 {
                    ui.add(egui::ProgressBar::new(st.frac).show_percentage());
                    let secs = m.started.elapsed().as_secs_f64().max(0.1);
                    ui.label(RichText::new(format!("{} / {}", disk::human(st.bytes), disk::human(st.total))).size(12.0).color(MUTED)).on_hover_text(speed(st.bytes as f64 / secs));
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(t("กำลังทำงาน… อย่าถอดแฟลชไดรฟ์")).color(MUTED));
                    });
                }
            }
            if ui.button(t("ยกเลิก")).clicked() {
                for (_, j) in &m.drives {
                    j.cancel.store(true, Ordering::Relaxed);
                }
            }
        }
        if let Some((rs, took, warnings, _)) = self.make_result.as_ref().filter(|r| r.3 == here_multi) {
            ui.add_space(10.0);
            let ok = rs.iter().all(|(_, r)| r.is_ok());
            if ok {
                note(ui, &tf("เสร็จเรียบร้อยใน {0} นาที {1} วินาที ถอดแฟลชไดรฟ์ไปเสียบเครื่องที่จะลงได้เลย แล้วกดปุ่มเลือกอุปกรณ์บูต (มักเป็น F12, F11, F8 หรือ Esc ตอนเปิดเครื่อง)", &[(took.as_secs() / 60).to_string(), (took.as_secs() % 60).to_string()]), GREEN);
            }
            for (name, r) in rs {
                if let Err(e) = r {
                    note(ui, &format!("{name}: {e}"), RED);
                }
            }
            for w in warnings {
                note(ui, w, AMBER);
            }
        }
    }
}

// ---------------------------------------------------------------- tab: several ISOs

impl App {
    fn multi_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        title(ui, t("หลาย ISO ในแฟลชไดรฟ์ลูกเดียว"), t("ใส่ Windows และ Linux หลายตัวไว้ในลูกเดียว ตอนบูตจะมีเมนูให้เลือก"));
        step(ui, "1", t("เลือกแฟลชไดรฟ์"));
        self.drive_picker(ui, false);
        ui.add_space(10.0);
        step(ui, "2", &tf("เพิ่มไฟล์ ISO (สูงสุด {0} ไฟล์)", &[multi::MAX_ISOS.to_string()]));
        let mut remove = None;
        let mut up = None;
        for (i, e) in self.multi.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}.", i + 1)).color(MUTED));
                ui.label(if e.kind == image::Kind::Windows { "🪟" } else { "🐧" });
                ui.label(RichText::new(file_name(&e.path)).strong());
                if let Ok(m) = std::fs::metadata(&e.path) {
                    ui.label(RichText::new(disk::human(m.len())).color(MUTED).size(12.0));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !busy && ui.small_button("✕").clicked() {
                        remove = Some(i);
                    }
                    if !busy && i > 0 && ui.small_button("▲").clicked() {
                        up = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.multi.remove(i);
        }
        if let Some(i) = up {
            self.multi.swap(i, i - 1);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && self.multi.len() < multi::MAX_ISOS, egui::Button::new(t("➕ เพิ่ม ISO"))).clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("ISO", &["iso"]).pick_files() {
                    for f in files {
                        self.add_multi(f);
                    }
                }
            }
            ui.label(RichText::new(t("หรือลากไฟล์ ISO หลายไฟล์มาวางพร้อมกัน")).color(MUTED));
        });
        ui.add_space(8.0);
        note(ui, t("ใช้ได้กับเครื่องแบบ UEFI (เครื่องตั้งแต่ประมาณปี 2012) และต้องปิด Secure Boot ใน BIOS ก่อนบูต ISO ที่บูตแบบ UEFI ไม่ได้จะใส่รวมไม่ได้ ถ้าต้องการบูตเครื่องเก่ามาก ให้ใช้หน้า \"สร้างแฟลชไดรฟ์บูต\" ทีละ ISO"), AMBER);
        ui.add_space(10.0);
        let ready = !busy && self.one.is_some() && !self.multi.is_empty();
        if primary(ui, t("🚀 สร้างแฟลชไดรฟ์หลาย ISO"), ready) {
            self.confirm = Some(Confirm::Multi);
        }
        self.make_progress(ui);
    }
}

// ---------------------------------------------------------------- tab: download

impl App {
    fn pc_list(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            if ui.selectable_label(self.dl_cat.is_none(), t("ทั้งหมด")).clicked() {
                self.dl_cat = None;
            }
            for c in download::CATS {
                let n = download::CATALOG.iter().filter(|i| i.cat == c).count();
                if ui.selectable_label(self.dl_cat == Some(c), format!("{} ({n})", t(c.name()))).clicked() {
                    self.dl_cat = Some(c);
                }
            }
        });
        ui.add_space(6.0);
        let q = self.dl_search.trim().to_lowercase();
        let mut start: Option<&'static download::Item> = None;
        let mut shown = 0;
        for c in download::CATS {
            if self.dl_cat.map(|x| x != c).unwrap_or(false) {
                continue;
            }
            let items: Vec<&'static download::Item> = download::CATALOG
                .iter()
                .filter(|i| i.cat == c)
                .filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q) || t(c.name()).to_lowercase().contains(&q) || i.tags.iter().any(|tg| t(tg.name()).to_lowercase().contains(&q)))
                .collect();
            if items.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            ui.label(RichText::new(t(c.name())).size(15.0).strong().color(ACCENT));
            for it in items {
                shown += 1;
                if item_row(ui, it, busy) {
                    start = Some(it);
                }
            }
        }
        if shown == 0 {
            ui.label(RichText::new(t("ไม่พบรายการที่ค้นหา")).color(MUTED));
        }
        ui.add_space(6.0);
        ui.label(RichText::new(t("Microsoft ไม่ให้ดาวน์โหลด Windows รุ่นเก่ากว่า Windows 10 อย่างเป็นทางการแล้ว ส่วน macOS ลงได้เฉพาะเครื่อง Mac ตามเงื่อนไขของ Apple")).size(12.0).color(MUTED));
        if let Some(it) = start {
            self.start_item(ui.ctx(), it);
        }
    }

    fn start_item(&mut self, ctx: &egui::Context, it: &'static download::Item) {
        {
            let folder = self.dl_folder.clone();
            let ctx = ctx.clone();
            let target = std::sync::Arc::new(std::sync::Mutex::new(None::<PathBuf>));
            let t2 = target.clone();
            self.start_task(&ctx, None, move |job| {
                job.set_stage(t("กำลังหารุ่นล่าสุดบนเว็บทางการ"));
                let found = download::find(it)?;
                let path = download::download(&found, &folder, job)?;
                *t2.lock().unwrap() = Some(path.clone());
                Ok(done_text(&found.file, &found.sha256))
            });
            self.pending_download = Some(target);
        }
    }

    /// Downloads an image from a device list and selects it on the Make page.
    fn start_image(&mut self, ctx: &egui::Context, img: devices::Image) {
        let folder = self.dl_folder.clone();
        let target = std::sync::Arc::new(std::sync::Mutex::new(None::<PathBuf>));
        let t2 = target.clone();
        self.start_task(ctx, None, move |job| {
            let file = img.url.rsplit('/').next().unwrap_or("image.img").split('?').next().unwrap_or("image.img").to_string();
            let path = download::download_checked(&img.url, &file, img.sha256.as_deref(), img.sha1.as_deref(), &folder, job)?;
            *t2.lock().unwrap() = Some(path);
            Ok(done_text(&file, img.sha256.as_deref().or(img.sha1.as_deref()).unwrap_or("")))
        });
        self.pending_download = Some(target);
    }

    fn start_mac(&mut self, ctx: &egui::Context, v: &'static macrec::Version) {
        let folder = self.dl_folder.clone();
        let target = std::sync::Arc::new(std::sync::Mutex::new(None::<PathBuf>));
        let t2 = target.clone();
        self.start_task(ctx, None, move |job| {
            let path = macrec::download(v, &folder, job)?;
            *t2.lock().unwrap() = Some(path.clone());
            Ok(tf("ดาวน์โหลด {0} จาก Apple เสร็จ ตรวจทุกส่วนกับรายการของ Apple ผ่านแล้ว ไฟล์ถูกเลือกไว้ในหน้า \"สร้างแฟลชไดรฟ์บูต\" แล้ว", &[file_name(&path)]))
        });
        self.pending_download = Some(target);
    }

    fn download_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        title(ui, t("ดาวน์โหลดระบบปฏิบัติการจากเว็บทางการ"), t("ใช้ PC เครื่องเดียวทำแฟลชไดรฟ์หรือ SD Card ให้อุปกรณ์ได้ทุกแบบ เลือกก่อนว่าจะทำให้อุปกรณ์อะไร"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (d, icon, name) in DEVICES {
                let on = self.dl_device == d;
                let b = egui::Button::new(RichText::new(format!("{icon}  {}", t(name))).size(14.5).color(if on { DARK_ON_ACCENT } else { TEXT }).strong())
                    .fill(if on { ACCENT } else { PANEL_2 })
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(0.0, 34.0));
                if ui.add(b).clicked() {
                    self.dl_device = d;
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if matches!(self.dl_device, Device::Pc | Device::Pi | Device::Chromebook) {
                ui.label("🔍");
                let hint = match self.dl_device {
                    Device::Pi => t("ค้นหา เช่น ubuntu, kodi, เกม"),
                    Device::Chromebook => t("ค้นหาชื่อรุ่น เช่น acer 314, PEPPY"),
                    _ => t("ค้นหา เช่น ubuntu, เกม, เบา"),
                };
                ui.add(egui::TextEdit::singleline(&mut self.dl_search).desired_width(240.0).hint_text(hint));
            }
            ui.label(t("บันทึกที่"));
            ui.label(RichText::new(self.dl_folder.display().to_string()).strong());
            if ui.add_enabled(!busy, egui::Button::new(t("เปลี่ยน"))).clicked() {
                if let Some(d) = rfd::FileDialog::new().set_directory(&self.dl_folder).pick_folder() {
                    self.dl_folder = d;
                }
            }
        });
        ui.add_space(4.0);
        match self.dl_device {
            Device::Pc => self.pc_list(ui, busy),
            Device::Mac => self.mac_list(ui, busy),
            Device::Pi => self.pi_list(ui, busy),
            Device::Handheld => {
                note(ui, t("SteamOS สำหรับ Steam Deck: ดาวน์โหลดอิมเมจกู้คืนจาก Valve แล้วเขียนลงแฟลชไดรฟ์ได้เลย ส่วน SteamOS สำหรับ PC ทั่วไปตอนนี้รองรับการ์ดจอ AMD เท่านั้น ยังไม่รองรับ Nvidia และต้องใช้ดิสก์เปล่า"), ACCENT);
                self.item_list(ui, busy, download::HANDHELD);
            }
            Device::Chromebook => self.chrome_list(ui, busy),
            Device::Other => {
                note(ui, t("อุปกรณ์เหล่านี้ไม่ได้ติดตั้งระบบจากแฟลชไดรฟ์บูต BootMaker จะพาไปยังหน้าวิธีการทางการของผู้ผลิต ส่วนการ์ด SD สำหรับบอร์ดเล็ก กล่องทีวี และเราเตอร์ ดาวน์โหลดไฟล์ .img มาแล้วเขียนด้วยหน้า \"สร้างแฟลชไดรฟ์บูต\" ได้เลย"), ACCENT);
                self.item_list(ui, busy, download::OTHER_DEVICES);
            }
        }
        ui.add_space(16.0);
        ui.separator();
        ui.label(RichText::new(t("ตรวจไฟล์ที่มีอยู่แล้ว (SHA-256)")).strong());
        ui.label(RichText::new(t("เทียบรหัส SHA-256 ของไฟล์กับที่เว็บผู้พัฒนาประกาศ เพื่อให้แน่ใจว่าไฟล์ไม่เสียและไม่ถูกแก้")).color(MUTED));
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(t("📂 เลือกไฟล์"))).clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    self.sha_file = Some(p);
                }
            }
            if let Some(p) = &self.sha_file {
                ui.label(RichText::new(file_name(p)).strong());
            }
        });
        ui.horizontal(|ui| {
            ui.label(t("รหัสจากเว็บ"));
            ui.add(egui::TextEdit::singleline(&mut self.sha_expect).desired_width(f32::INFINITY).hint_text(t("วางรหัส SHA-256 (ไม่ใส่ก็ได้ จะแสดงรหัสของไฟล์ให้)")).font(egui::TextStyle::Monospace));
        });
        if ui.add_enabled(!busy && self.sha_file.is_some(), egui::Button::new(t("🔍 ตรวจ"))).clicked() {
            let (p, expect) = (self.sha_file.clone().unwrap(), self.sha_expect.trim().to_lowercase());
            let ctx = ui.ctx().clone();
            self.start_task(&ctx, None, move |job| {
                let got = tools::sha256_file(&p, job)?;
                if expect.is_empty() {
                    Ok(format!("SHA-256: {got}"))
                } else if expect == got {
                    Ok(tf("ตรงกัน ไฟล์สมบูรณ์ ✓\n{0}", &[got]))
                } else {
                    Err(tf("ไม่ตรงกัน ไฟล์อาจเสียหรือถูกแก้ ควรดาวน์โหลดใหม่\nไฟล์: {0}\nเว็บ: {1}", &[got, expect]))
                }
            });
        }
    }
}

// ---------------------------------------------------------------- tab: check

impl App {
    fn check_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        title(ui, t("ตรวจแฟลชไดรฟ์ปลอมและวัดความเร็ว"), t("เขียนไฟล์ทดสอบเต็มพื้นที่ว่างแล้วอ่านกลับมาตรวจทุกไบต์ จับแฟลชไดรฟ์ที่โกงความจุ (เช่น ขาย 1 TB แต่จุจริง 32 GB) และวัดความเร็วอ่าน/เขียนจริง ไฟล์เดิมในแฟลชไดรฟ์ไม่ถูกลบ"));
        self.drive_picker(ui, false);
        ui.add_space(8.0);
        let d = self.disk(self.one);
        let letter = d.as_ref().and_then(|d| d.letters.chars().next());
        if d.is_some() && letter.is_none() {
            note(ui, t("แฟลชไดรฟ์นี้ยังไม่มีตัวอักษรไดรฟ์ (ยังไม่ได้ฟอร์แมต) ให้ใช้ \"ซ่อมแฟลชไดรฟ์\" ในหน้าสำรอง / ซ่อม ก่อน"), AMBER);
        }
        if primary(ui, t("🔍 เริ่มตรวจ (ใช้เวลาตามขนาดแฟลชไดรฟ์)"), !busy && letter.is_some()) {
            let l = letter.unwrap();
            let ctx = ui.ctx().clone();
            self.start_task(&ctx, None, move |job| {
                job.set_stage(t("อ่านพื้นที่ว่าง"));
                let free = tools::volume_free(l)?;
                let r = tools::check_volume(&PathBuf::from(format!("{l}:\\")), free, job)?;
                let speeds = tf("ความเร็วเขียน {0} · ความเร็วอ่าน {1}", &[speed(r.write_speed), speed(r.read_speed)]);
                match r.first_bad {
                    None => Ok(tf("ผ่าน ✓ ทดสอบ {0} ข้อมูลถูกต้องทุกไบต์ ไม่ใช่ของปลอม\n{1}", &[disk::human(r.tested), speeds])),
                    Some(at) => Err(tf("พบปัญหา ✕ ข้อมูลเสียตั้งแต่ตำแหน่ง {0} ความจุที่ใช้ได้จริงประมาณ {0} จาก {1} ที่ทดสอบ แฟลชไดรฟ์นี้อาจเป็นของปลอมหรือเสีย อย่าเก็บงานสำคัญ\n{2}", &[disk::human(at), disk::human(r.tested), speeds])),
                }
            });
        }
    }
}

// ---------------------------------------------------------------- tab: backup / repair

impl App {
    fn backup_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        title(ui, t("สำรอง กู้คืน และซ่อมแฟลชไดรฟ์"), t("เก็บแฟลชไดรฟ์ทั้งลูกเป็นไฟล์ .img เขียนกลับได้ทุกเมื่อ หรือซ่อมแฟลชไดรฟ์ที่ใช้งานแปลก ๆ หลังเขียน Linux ให้กลับเป็นปกติ"));
        self.drive_picker(ui, false);
        let d = self.disk(self.one);
        ui.add_space(10.0);
        ui.label(RichText::new(t("สำรองเป็นไฟล์อิมเมจ")).strong());
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && d.is_some(), egui::Button::new(t("💾 สำรองทั้งลูก"))).clicked() {
                let d = d.clone().unwrap();
                if let Some(dest) = rfd::FileDialog::new().add_filter("IMG", &["img"]).set_file_name(tools::default_backup_name(&d).to_string_lossy()).save_file() {
                    let ctx = ui.ctx().clone();
                    self.start_task(&ctx, None, move |job| {
                        tools::backup(&d, &dest, job)?;
                        Ok(tf("สำรองเสร็จ: {0}", &[dest.display().to_string()]))
                    });
                }
            }
            if ui.add_enabled(!busy && d.is_some(), egui::Button::new(t("♻ กู้คืนจากไฟล์ .img"))).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("IMG", &["img", "bin", "raw", "iso"]).pick_file() {
                    self.confirm = Some(Confirm::Restore(p));
                }
            }
        });
        ui.label(RichText::new(t("ไฟล์สำรองมีขนาดเท่าความจุแฟลชไดรฟ์ ต้องมีพื้นที่ในเครื่องพอ")).size(12.0).color(MUTED));
        ui.add_space(12.0);
        ui.label(RichText::new(t("ซ่อมแฟลชไดรฟ์ (ล้างทั้งหมดแล้วทำเป็นแฟลชไดรฟ์ปกติ)")).strong());
        ui.label(RichText::new(t("ใช้เมื่อความจุหายไป ขึ้นหลายไดรฟ์ ฟอร์แมตไม่ได้ หรือเพิ่งเขียน Linux แล้วอยากกลับมาใช้เก็บไฟล์")).size(12.0).color(MUTED));
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                ui.label(t("รูปแบบ"));
                ui.selectable_value(&mut self.repair_fs, tools::Fs::ExFat, t("exFAT (แนะนำ ใช้ได้ทุกที่ ไฟล์ใหญ่ได้)"));
                ui.selectable_value(&mut self.repair_fs, tools::Fs::Fat32, t("FAT32 (ทีวี/รถรุ่นเก่า ไฟล์ละไม่เกิน 4 GB)"));
                ui.selectable_value(&mut self.repair_fs, tools::Fs::Ntfs, "NTFS");
            });
            ui.horizontal(|ui| {
                ui.label(t("ชื่อแฟลชไดรฟ์"));
                ui.add(egui::TextEdit::singleline(&mut self.repair_label).desired_width(160.0).char_limit(11));
            });
        });
        if danger(ui, t("🛠 ซ่อมแฟลชไดรฟ์"), !busy && d.is_some()) {
            self.confirm = Some(Confirm::Repair);
        }
    }
}

// ---------------------------------------------------------------- tab: CD / DVD

impl App {
    fn disc_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        title(ui, t("เขียนและอ่านแผ่น CD / DVD"), t("เขียนไฟล์ ISO ลงแผ่นให้บูตได้ หรืออ่านแผ่นเก็บเป็นไฟล์ ISO ไว้ใช้กับแฟลชไดรฟ์"));
        if self.discs_job.is_none() && self.discs.is_empty() && !busy {
            self.discs_job = Some(spawn(ui.ctx(), optical::list));
        }
        ui.horizontal(|ui| {
            let sel = self.discs.iter().find(|d| Some(&d.letter) == self.disc_sel.as_ref()).map(|d| d.title()).unwrap_or_else(|| t("ไม่พบไดรฟ์ CD/DVD").to_string());
            egui::ComboBox::from_id_salt("disc").selected_text(sel).width((ui.available_width() - 110.0).max(240.0)).show_ui(ui, |ui| {
                for d in &self.discs {
                    ui.selectable_value(&mut self.disc_sel, Some(d.letter.clone()), d.title());
                }
            });
            if ui.add_enabled(!busy && self.discs_job.is_none(), egui::Button::new(t("🔄 รีเฟรช"))).clicked() {
                self.discs_job = Some(spawn(ui.ctx(), optical::list));
            }
            if self.discs_job.is_some() {
                ui.spinner();
            }
        });
        let drive = self.discs.iter().find(|d| Some(&d.letter) == self.disc_sel.as_ref()).cloned();
        ui.add_space(10.0);
        ui.label(RichText::new(t("เขียน ISO ลงแผ่น")).strong());
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(t("📂 เลือกไฟล์ ISO"))).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("ISO", &["iso"]).pick_file() {
                    self.burn_iso = Some(p);
                }
            }
            if let Some(p) = &self.burn_iso {
                ui.label(RichText::new(file_name(p)).strong());
                if let Ok(m) = std::fs::metadata(p) {
                    let sz = m.len();
                    ui.label(RichText::new(format!("{} · {}", disk::human(sz), if sz <= 700_000_000 { "CD / DVD" } else if sz <= 4_700_000_000 { "DVD" } else if sz <= 8_500_000_000 { "DVD DL" } else { "Blu-ray" })).color(MUTED));
                }
            }
        });
        if primary(ui, t("💿 เขียนลงแผ่น"), !busy && drive.is_some() && self.burn_iso.is_some()) {
            match optical::burn(self.burn_iso.as_ref().unwrap(), &drive.clone().unwrap().letter) {
                Ok(()) => self.toast(t("เปิดหน้าต่างเขียนแผ่นของ Windows แล้ว ติ๊ก \"Verify disc after burning\" แล้วกด Burn"), true),
                Err(e) => self.toast(e, false),
            }
        }
        ui.label(RichText::new(t("ใช้ตัวเขียนแผ่นที่ติดมากับ Windows ซึ่งเสถียรที่สุด หน้าต่างของ Windows จะเปิดขึ้นมาให้กด Burn")).size(12.0).color(MUTED));
        ui.add_space(12.0);
        ui.label(RichText::new(t("อ่านแผ่นเก็บเป็นไฟล์ ISO")).strong());
        if ui.add_enabled(!busy && drive.as_ref().map(|d| d.loaded && d.size > 0).unwrap_or(false), egui::Button::new(t("📀 สร้างไฟล์ ISO จากแผ่น"))).clicked() {
            let d = drive.clone().unwrap();
            let name = format!("{}.iso", if d.label.is_empty() { "disc".to_string() } else { d.label.clone() });
            if let Some(dest) = rfd::FileDialog::new().add_filter("ISO", &["iso"]).set_file_name(name).save_file() {
                let ctx = ui.ctx().clone();
                let then = Some(dest.clone());
                self.start_task(&ctx, then, move |job| {
                    optical::rip(&d, &dest, job)?;
                    Ok(tf("สร้างไฟล์ ISO เสร็จ: {0}", &[dest.display().to_string()]))
                });
            }
        }
    }
}

// ---------------------------------------------------------------- confirmation before erasing

impl App {
    fn confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(which) = &self.confirm else { return };
        let targets: Vec<disk::Disk> = match which {
            Confirm::Make => self.disks.iter().filter(|d| self.selected.contains(&d.number)).cloned().collect(),
            _ => self.disk(self.one).into_iter().collect(),
        };
        if targets.is_empty() {
            self.confirm = None;
            return;
        }
        let r = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new(if targets.len() > 1 { t("ลบข้อมูลทั้งหมดในแฟลชไดรฟ์เหล่านี้?") } else { t("ลบข้อมูลทั้งหมดในแฟลชไดรฟ์นี้?") }).size(18.0).strong().color(RED));
            ui.add_space(6.0);
            for d in &targets {
                egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(d.title()).strong());
                });
            }
            ui.add_space(6.0);
            ui.label(t("ไฟล์ทุกไฟล์และทุกพาร์ทิชันในแฟลชไดรฟ์นี้จะถูกลบถาวร กู้คืนไม่ได้ ถ้ามีงานสำคัญให้คัดลอกออกก่อน"));
            ui.add_space(10.0);
            let mut go = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(t("ลบและเริ่มเลย")).color(Color32::WHITE).strong()).fill(RED)).clicked() {
                    go = true;
                }
                if ui.button(t("ยกเลิก")).clicked() {
                    cancel = true;
                }
            });
            (go, cancel)
        });
        let (go, cancel) = r.inner;
        if cancel || r.should_close() {
            self.confirm = None;
            return;
        }
        if !go {
            return;
        }
        let which = self.confirm.take().unwrap();
        match which {
            Confirm::Make => {
                let (path, info) = self.image.clone().unwrap();
                let plans: Vec<(disk::Plan, disk::Job)> = targets
                    .iter()
                    .map(|d| (disk::Plan { disk: d.clone(), image: path.clone(), kind: info.kind, gpt: self.gpt, label: self.label.clone(), verify: self.verify, win: self.win.clone() }, disk::Job::new()))
                    .collect();
                let drives = plans.iter().map(|(p, j)| (p.disk.clone(), j.clone())).collect();
                let rx = spawn(ctx, move || disk::run_many(plans));
                self.make_result = None;
                self.making = Some(Making { drives, rx, started: Instant::now(), multi: false });
            }
            Confirm::Multi => {
                let d = targets[0].clone();
                let entries = self.multi.clone();
                let job = disk::Job::new();
                let j2 = job.clone();
                let d2 = d.clone();
                let rx = spawn(ctx, move || vec![multi::run(&d2, &entries, &j2)]);
                self.make_result = None;
                self.making = Some(Making { drives: vec![(d, job)], rx, started: Instant::now(), multi: true });
            }
            Confirm::Restore(p) => {
                let d = targets[0].clone();
                let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let plan = disk::Plan { disk: d.clone(), image: p, kind: image::Kind::Raw, gpt: false, label: String::new(), verify: true, win: Default::default() };
                let _ = size;
                self.start_task(ctx, None, move |job| {
                    disk::run_many(vec![(plan, job.clone())]).pop().unwrap_or(Ok(()))?;
                    Ok(t("กู้คืนเสร็จและตรวจข้อมูลแล้ว").to_string())
                });
            }
            Confirm::Repair => {
                let d = targets[0].clone();
                let (fs, label) = (self.repair_fs, self.repair_label.clone());
                self.start_task(ctx, None, move |job| {
                    let l = tools::repair(&d, fs, &label, job)?;
                    Ok(tf("ซ่อมเสร็จ แฟลชไดรฟ์พร้อมใช้ที่ไดรฟ์ {0}: ({1})", &[l.to_string(), fs.name().to_string()]))
                });
            }
        }
    }
}

// ---------------------------------------------------------------- style and startup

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
    v.hyperlink_color = ACCENT;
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

const RENDERER_ENV: &str = "ADITECH_BOOTMAKER_RENDERER";

fn log_path() -> PathBuf {
    std::env::temp_dir().join("aditech-bootmaker-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{}] {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn show_error(msg: &str) {
    let text = tf("{0} เปิดหน้าต่างไม่ได้\n\n{1}\n\nบันทึกรายละเอียดไว้ที่:\n{2}", &[APP_NAME.to_string(), msg.to_string(), log_path().display().to_string()]);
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
    aditech_update::start("bootmaker", "Aditech BootMaker", env!("ADITECH_VERSION"));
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
            .with_inner_size([980.0, 820.0])
            .with_min_inner_size([720.0, 560.0])
            .with_drag_and_drop(true),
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

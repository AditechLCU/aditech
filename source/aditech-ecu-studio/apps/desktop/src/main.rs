// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod doc;
mod i18n;
mod pages;
mod settings;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};
use i18n::{t, tf};
use ui::*;

pub const APP_NAME: &str = "Aditech ECU Studio";
pub const VERSION: &str = env!("ADITECH_VERSION");
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");
pub const SITE: &str = "https://aditech-free.pages.dev/ecu-studio.html";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Garage,
    Library,
    Database,
    Studio,
    Maps,
    Checksum,
    Dtc,
    Live,
    Advanced,
    Datalog,
    Dyno,
    Reports,
    Settings,
}

/// (page, icon, Thai label, shown in beginner mode)
pub const PAGES: [(Page, &str, &str, bool); 14] = [
    (Page::Dashboard, "🏠", "หน้าแรก", true),
    (Page::Garage, "🚗", "รถและงาน", true),
    (Page::Library, "🗄", "คลังไฟล์ ECU", true),
    (Page::Database, "🔍", "ฐานข้อมูล ECU", true),
    (Page::Studio, "🧾", "File Studio", true),
    (Page::Maps, "🗺", "แมป", true),
    (Page::Checksum, "✔", "Checksum", false),
    (Page::Dtc, "⚠", "รหัสปัญหา (DTC)", true),
    (Page::Live, "🔌", "อ่านจากรถ", true),
    (Page::Advanced, "🧪", "วินิจฉัยขั้นสูง (UDS)", false),
    (Page::Datalog, "📈", "Datalog", true),
    (Page::Dyno, "🏁", "Dyno", true),
    (Page::Reports, "📄", "รายงาน", true),
    (Page::Settings, "⚙", "ตั้งค่า", true),
];

pub struct App {
    pub page: Page,
    pub settings: settings::Settings,
    pub lib: Result<ecu_library::Library, String>,
    /// the file open in File Studio / Maps
    pub doc: Option<doc::Doc>,
    /// a second file to compare with
    pub cmp: Option<doc::Doc>,
    pub toast: Option<(String, Instant, bool)>,
    pub confirm: Option<ui::Confirm>,
    pub garage: pages::garage::State,
    pub library: pages::library::State,
    pub database: pages::database::State,
    pub studio: pages::studio::State,
    pub maps: pages::maps::State,
    pub checksum: pages::checksum::State,
    pub dtc: pages::dtc::State,
    pub live: pages::live::State,
    pub advanced: pages::advanced::State,
    pub datalog: pages::datalog::State,
    pub dyno: pages::dyno::State,
    pub reports: pages::reports::State,
    ctx: egui::Context,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let settings = settings::Settings::load();
        let lib = ecu_library::Library::open(&settings::data_dir()).map_err(|e| e.to_string());
        let mut app = App {
            page: Page::Dashboard,
            settings,
            lib,
            doc: None,
            cmp: None,
            toast: None,
            confirm: None,
            garage: Default::default(),
            library: Default::default(),
            database: Default::default(),
            studio: Default::default(),
            maps: Default::default(),
            checksum: Default::default(),
            dtc: Default::default(),
            live: Default::default(),
            advanced: Default::default(),
            datalog: Default::default(),
            dyno: Default::default(),
            reports: Default::default(),
            ctx: cc.egui_ctx.clone(),
        };
        app.maps.reload_sets();
        if let Ok(which) = std::env::var("ADITECH_DEMO") {
            pages::demo::setup(&mut app, &which);
        }
        app
    }

    /// Context for demo setups (set once the first frame runs).
    pub fn ctx_for_demo(&self) -> egui::Context {
        self.ctx.clone()
    }

    pub fn toast(&mut self, m: impl Into<String>, good: bool) {
        self.toast = Some((m.into(), Instant::now(), good));
    }

    pub fn pro(&self) -> bool {
        self.settings.pro
    }

    /// Opens a file into File Studio (and Maps), keeping a backup copy in the library first.
    pub fn open_file(&mut self, path: PathBuf) {
        match doc::Doc::open(&path) {
            Ok(mut d) => {
                let mut warn = None;
                if let Ok(lib) = &self.lib {
                    d.identify(lib);
                    if self.settings.auto_backup && d.lib_match_is_unknown() {
                        let e = ecu_library::FileEntry::new(ecu_library::Kind::Backup, &d.name);
                        match lib.add(&d.image, e) {
                            Ok(e) => d.backup_id = Some(e.id),
                            Err(e) => warn = Some(tf("เก็บสำเนาสำรองไม่สำเร็จ: {0}", &[e.to_string()])),
                        }
                    }
                    let _ = lib.log("file opened", &format!("{} ({})", path.display(), d.image.format.name()));
                }
                match warn {
                    Some(w) => self.toast(w, false),
                    None => self.toast(tf("เปิด {0} แล้ว", &[d.name.clone()]), true),
                }
                if let Some(tn) = &d.tune {
                    if self.toast.as_ref().is_some_and(|t| t.2) {
                        self.toast(tf("เปิดไฟล์จูน {0} แล้ว ดูแมปได้เลย", &[tn.tune.signature.clone()]), true);
                    }
                    self.page = Page::Maps;
                }
                self.doc = Some(d);
                self.studio.reset();
                if self.page != Page::Maps && self.page != Page::Checksum {
                    self.page = Page::Studio;
                }
            }
            Err(e) => self.toast(tf("เปิดไฟล์ไม่ได้: {0}", &[e]), false),
        }
    }

    pub fn open_compare(&mut self, path: PathBuf) {
        match doc::Doc::open(&path) {
            Ok(d) => {
                self.toast(tf("เปิดไฟล์เทียบ {0} แล้ว", &[d.name.clone()]), true);
                self.cmp = Some(d);
                self.studio.diff = None;
            }
            Err(e) => self.toast(tf("เปิดไฟล์ไม่ได้: {0}", &[e]), false),
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let id = egui::Id::unique("logo");
            let tex = ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                let img = ::image::load_from_memory(ICON_PNG).map(|i| i.resize(96, 96, ::image::imageops::FilterType::Lanczos3).to_rgba8()).unwrap_or_default();
                let tx = ui.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img), Default::default());
                ui.ctx().data_mut(|d| d.insert_temp(id, tx.clone()));
                tx
            });
            ui.image((tex.id(), Vec2::splat(36.0)));
            ui.vertical(|ui| {
                ui.label(RichText::new("ECU Studio").size(17.0).strong());
                ui.label(RichText::new("Aditech").size(11.5).color(MUTED));
            });
        });
        ui.add_space(12.0);
        for (p, icon, label, beginner) in PAGES {
            if !beginner && !self.pro() {
                continue;
            }
            let on = self.page == p;
            let text = RichText::new(format!("{icon}   {}", t(label))).size(14.0).color(if on { DARK_ON_ACCENT } else { TEXT });
            let b = egui::Button::new(if on { text.strong() } else { text })
                .fill(if on { ACCENT } else { Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(ui.available_width(), 34.0));
            if ui.add(b).clicked() {
                self.page = p;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("v{VERSION}")).size(11.0).color(MUTED));
            ui.label(RichText::new(t("โปรแกรมฟรีเพื่อมวลมนุษย์")).size(11.0).color(MUTED));
        });
    }

    fn topbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = PAGES.iter().find(|p| p.0 == self.page).map(|p| t(p.2)).unwrap_or("");
            ui.label(RichText::new(label).size(20.0).strong());
            if let Some(d) = &self.doc {
                ui.add_space(10.0);
                chip(ui, &format!("🧾 {}{}", d.name, if d.modified() { " •" } else { "" }), if d.modified() { AMBER } else { MUTED });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                i18n::picker(ui);
                ui.add_space(6.0);
                let pro = self.settings.pro;
                for (val, label) in [(true, t("มืออาชีพ")), (false, t("มือใหม่"))] {
                    let on = pro == val;
                    if ui.add(egui::Button::new(RichText::new(label).color(if on { DARK_ON_ACCENT } else { TEXT })).fill(if on { ACCENT } else { PANEL_2 }).corner_radius(CornerRadius::same(14))).clicked() {
                        self.settings.pro = val;
                        self.settings.save();
                        if !val && PAGES.iter().any(|p| p.0 == self.page && !p.3) {
                            self.page = Page::Dashboard;
                        }
                    }
                }
                ui.label(RichText::new(t("โหมด")).color(MUTED));
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in dropped {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "csv" | "tsv" | "txt" if self.page == Page::Dyno => self.dyno.load(&p),
                "csv" | "tsv" | "log" => {
                    self.datalog.load(&p);
                    self.page = Page::Datalog;
                }
                "xdf" | "json" => {
                    let msg = pages::maps::import(self, &p);
                    self.toast(msg.0, msg.1);
                    self.page = Page::Maps;
                }
                "ini" if self.doc.as_ref().is_some_and(|d| d.tune.is_some()) => {
                    let msg = pages::maps::import(self, &p);
                    self.toast(msg.0, msg.1);
                    self.page = Page::Maps;
                }
                "ecupack" => {
                    self.library.pending_import = Some(p);
                    self.page = Page::Library;
                }
                _ => self.open_file(p),
            }
        }
        self.live.poll(&ctx);
        self.advanced.poll(&ctx);
        if let Some((m, ok)) = self.database.poll() {
            self.toast(m, ok);
        }

        egui::Panel::left("nav").exact_size(206.0).frame(egui::Frame::new().fill(Color32::from_rgb(17, 20, 27)).inner_margin(Margin::same(12))).show(root, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(18, 14))).show(root, |ui| {
            self.topbar(ui);
            ui.add_space(8.0);
            match self.page {
                Page::Dashboard => pages::dashboard::show(self, ui),
                Page::Garage => pages::garage::show(self, ui),
                Page::Library => pages::library::show(self, ui),
                Page::Database => pages::database::show(self, ui),
                Page::Studio => pages::studio::show(self, ui),
                Page::Maps => pages::maps::show(self, ui),
                Page::Checksum => pages::checksum::show(self, ui),
                Page::Dtc => pages::dtc::show(self, ui),
                Page::Live => pages::live::show(self, ui),
                Page::Advanced => pages::advanced::show(self, ui),
                Page::Datalog => pages::datalog::show(self, ui),
                Page::Dyno => pages::dyno::show(self, ui),
                Page::Reports => pages::reports::show(self, ui),
                Page::Settings => pages::settings_page::show(self, ui),
            }
        });

        if let Some(c) = self.confirm.take() {
            if let Some(action) = ui::confirm_modal(&ctx, c, &mut self.confirm) {
                pages::run_action(self, action);
            }
        }
        if let Some((msg, at, good)) = &self.toast {
            if at.elapsed() < Duration::from_millis(4000) {
                egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(if *good { GREEN } else { AMBER }).corner_radius(CornerRadius::same(18)).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).color(DARK_ON_ACCENT).strong());
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(300));
            } else {
                self.toast = None;
            }
        }
        if self.live.active() || self.advanced.active() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.save();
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
        w.corner_radius = CornerRadius::same(7);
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
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

const RENDERER_ENV: &str = "ADITECH_ECU_RENDERER";

fn log_path() -> PathBuf {
    std::env::temp_dir().join("aditech-ecu-studio-error.txt")
}

pub fn log_error(msg: &str) {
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
    aditech_update::start("ecu", "Aditech ECU Studio", VERSION);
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
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0])
            .with_drag_and_drop(true),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    // a file given on the command line (or "Open with…") opens straight away
    // (a second one is opened to compare with)
    let mut files = std::env::args().skip(1).filter(|a| !a.starts_with("--")).map(PathBuf::from);
    let (start_file, compare_file) = (files.next(), files.next());
    let result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc);
            if let Some(p) = compare_file {
                app.open_compare(p);
            }
            if let Some(p) = start_file {
                app.open_file(p);
            }
            Ok(Box::new(app))
        }),
    );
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

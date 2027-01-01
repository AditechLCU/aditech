// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod crypto;
mod fun;
mod hotkey;
mod i18n;
mod media;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};
use hotkey::{Event, HotkeyStatus, Shared};
use i18n::{t, tf};
use image::RgbaImage;

pub const APP_NAME: &str = "Aditech Cipher";
const VERSION: &str = env!("ADITECH_VERSION");
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");
const SITE: &str = "https://aditech-free.pages.dev/cipher.html";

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

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Text,
    Fun,
    Qr,
    Picture,
    Files,
    Hotkeys,
}

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Text, "🔒", "ข้อความลับ"),
    (Tab::Fun, "🎲", "รหัสสนุก ๆ"),
    (Tab::Qr, "▦", "QR Code"),
    (Tab::Picture, "🖼", "ซ่อนในรูป"),
    (Tab::Files, "📁", "ไฟล์และโฟลเดอร์"),
    (Tab::Hotkeys, "⌨", "คีย์ลัด"),
];

/// A result coming back from a background thread.
type Job<T> = Option<Receiver<T>>;

fn spawn<T: Send + 'static>(ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}

fn poll<T>(job: &mut Job<T>) -> Option<T> {
    let r = job.as_ref()?.try_recv().ok()?;
    *job = None;
    Some(r)
}

struct FileProgress {
    index: usize,
    total: usize,
    frac: f32,
    name: String,
}

struct FileJob {
    progress: Arc<Mutex<FileProgress>>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Vec<(bool, String)>>,
}

struct App {
    tab: Tab,
    toast: Option<(String, Instant, bool)>,
    // secret text
    t_input: String,
    t_output: String,
    t_pw: String,
    t_show: bool,
    t_job: Job<Result<(bool, String), String>>,
    t_err: Option<String>,
    // fun
    f_code: fun::Code,
    f_input: String,
    f_shift: i32,
    f_key: String,
    f_thai: bool,
    f_decode: bool,
    // QR
    q_text: String,
    q_img: Option<(String, RgbaImage, egui::TextureHandle)>,
    q_read: Vec<String>,
    q_err: Option<String>,
    // picture
    p_path: Option<PathBuf>,
    p_img: Option<(RgbaImage, egui::TextureHandle)>,
    p_msg: String,
    p_pw: String,
    p_show: bool,
    p_found: Option<String>,
    p_err: Option<String>,
    p_job: Job<Result<Option<String>, String>>,
    // files
    items: Vec<PathBuf>,
    fl_pw: String,
    fl_pw2: String,
    fl_show: bool,
    fl_delete: bool,
    fl_confirm: bool,
    fl_job: Option<FileJob>,
    fl_log: Vec<(bool, String)>,
    // hotkeys
    shared: Arc<Shared>,
    h_pw: String,
    h_show: bool,
    h_on: bool,
    h_tray: bool,
    h_last: Option<String>,
    told_hidden: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let shared = Arc::new(Shared::default());
        let _ = shared.ctx.set(cc.egui_ctx.clone());
        hotkey::start(shared.clone(), ICON_PNG);
        let items: Vec<PathBuf> = std::env::args().skip(1).filter(|a| !a.starts_with("--")).map(PathBuf::from).filter(|p| p.exists()).collect();
        let mut app = App {
            tab: if items.is_empty() { Tab::Text } else { Tab::Files },
            toast: None,
            t_input: String::new(),
            t_output: String::new(),
            t_pw: String::new(),
            t_show: false,
            t_job: None,
            t_err: None,
            f_code: fun::Code::Morse,
            f_input: String::new(),
            f_shift: 3,
            f_key: String::new(),
            f_thai: false,
            f_decode: false,
            q_text: String::new(),
            q_img: None,
            q_read: vec![],
            q_err: None,
            p_path: None,
            p_img: None,
            p_msg: String::new(),
            p_pw: String::new(),
            p_show: false,
            p_found: None,
            p_err: None,
            p_job: None,
            items,
            fl_pw: String::new(),
            fl_pw2: String::new(),
            fl_show: false,
            fl_delete: false,
            fl_confirm: false,
            fl_job: None,
            fl_log: vec![],
            shared,
            h_pw: String::new(),
            h_show: false,
            h_on: false,
            h_tray: true,
            h_last: None,
            told_hidden: false,
        };
        // screenshots for the website: ADITECH_DEMO=text|fun|qr|picture|files|hotkeys
        if let Ok(demo) = std::env::var("ADITECH_DEMO") {
            app.demo(&cc.egui_ctx, &demo);
        }
        app
    }

    fn demo(&mut self, ctx: &egui::Context, which: &str) {
        let msg = "นัดกันวันเสาร์ 10 โมง ที่ร้านกาแฟเดิมนะ ☕";
        match which {
            "text" => {
                self.t_input = msg.into();
                self.t_pw = "Lcu-2026-Aditech!".into();
                self.t_output = crypto::encrypt_text(msg, &self.t_pw).unwrap_or_default();
            }
            "fun" => {
                self.tab = Tab::Fun;
                self.f_input = "SOS ช่วยด้วย".into();
            }
            "qr" => {
                self.tab = Tab::Qr;
                self.q_text = crypto::encrypt_text(msg, "pw").unwrap_or_default();
            }
            "picture" => {
                self.tab = Tab::Picture;
                let img = image::load_from_memory(ICON_PNG).map(|i| i.to_rgba8()).unwrap_or_default();
                let tex = texture(ctx, "pic", &img);
                self.p_img = Some((img, tex));
                self.p_path = Some(PathBuf::from("holiday.png"));
                self.p_msg = msg.into();
                self.p_pw = "Lcu-2026-Aditech!".into();
            }
            "files" => {
                self.tab = Tab::Files;
                let d = std::env::temp_dir().join("aditech-demo");
                let _ = std::fs::create_dir_all(d.join("งานลับ"));
                let _ = std::fs::write(d.join("สัญญาเช่า.pdf"), vec![0u8; 2_400_000]);
                let _ = std::fs::write(d.join("งานลับ/a.txt"), "x");
                self.items = vec![d.join("สัญญาเช่า.pdf"), d.join("งานลับ")];
                self.fl_pw = "Lcu-2026-Aditech!".into();
                self.fl_pw2 = self.fl_pw.clone();
            }
            "hotkeys" => {
                self.tab = Tab::Hotkeys;
                self.h_pw = "Lcu-2026-Aditech!".into();
            }
            _ => {}
        }
    }

    fn toast(&mut self, msg: impl Into<String>, good: bool) {
        self.toast = Some((msg.into(), Instant::now(), good));
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.handle_events(&ctx);
        self.handle_drops(&ctx);
        // close button: keep running in the tray while the hotkeys are on
        if ctx.input(|i| i.viewport().close_requested()) && self.h_tray && *self.shared.status.lock().unwrap() == HotkeyStatus::On && cfg!(windows) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            hotkey::hide_window();
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui);
            ui.add_space(10.0);
            self.tab_bar(ui);
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.tab {
                        Tab::Text => self.text_tab(ui),
                        Tab::Fun => self.fun_tab(ui),
                        Tab::Qr => self.qr_tab(ui),
                        Tab::Picture => self.picture_tab(ui),
                        Tab::Files => self.files_tab(ui),
                        Tab::Hotkeys => self.hotkey_tab(ui),
                    }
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
        self.delete_modal(&ctx);
        if let Some((msg, at, good)) = &self.toast {
            if at.elapsed() < Duration::from_millis(3500) {
                egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -28.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(if *good { GREEN } else { AMBER }).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).color(DARK_ON_ACCENT).strong());
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.toast = None;
            }
        }
    }
}

// ---------------------------------------------------------------- header, tabs, shared widgets

impl App {
    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let tex = ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(egui::Id::unique("logo")));
            let tex = tex.unwrap_or_else(|| {
                let img = image::load_from_memory(ICON_PNG).map(|i| i.resize(96, 96, image::imageops::FilterType::Lanczos3).to_rgba8()).unwrap_or_default();
                let t = ui.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img), Default::default());
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("logo"), t.clone()));
                t
            });
            ui.image((tex.id(), Vec2::splat(44.0)));
            ui.vertical(|ui| {
                ui.label(RichText::new(APP_NAME).size(22.0).strong());
                ui.label(RichText::new(t("ล็อกข้อความและไฟล์ด้วยรหัสผ่าน · รหัสสนุก ๆ · QR · ซ่อนข้อความในรูป")).color(MUTED));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                i18n::picker(ui);
                let st = *self.shared.status.lock().unwrap();
                if st == HotkeyStatus::On {
                    ui.label(RichText::new("⌨ Ctrl+Alt+E / D").color(GREEN).size(12.0)).on_hover_text(t("คีย์ลัดเปิดอยู่"));
                }
            });
        });
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (tab, icon, label) in TABS {
                let on = self.tab == tab;
                let text = RichText::new(format!("{icon}  {}", t(label))).color(if on { DARK_ON_ACCENT } else { TEXT });
                let b = egui::Button::new(if on { text.strong() } else { text }).fill(if on { ACCENT } else { PANEL_2 }).corner_radius(CornerRadius::same(18));
                if ui.add(b).clicked() {
                    self.tab = tab;
                }
            }
        });
    }
}

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18))
}

fn title(ui: &mut egui::Ui, text: &str, sub: &str) {
    ui.label(RichText::new(text).size(17.0).strong());
    if !sub.is_empty() {
        ui.label(RichText::new(sub).color(MUTED));
    }
    ui.add_space(8.0);
}

fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(DARK_ON_ACCENT).strong()).fill(ACCENT).min_size(Vec2::new(0.0, 34.0))).clicked()
}

fn note(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(color.linear_multiply(0.12)).stroke(Stroke::new(1.0, color.linear_multiply(0.5))).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(color));
    });
}

/// Password box with show/hide, a strength bar and a "make one for me" button.
fn password_field(ui: &mut egui::Ui, pw: &mut String, show: &mut bool, meter: bool) {
    ui.horizontal(|ui| {
        ui.label(t("รหัสผ่าน"));
        let w = (ui.available_width() - 190.0).max(160.0);
        ui.add(egui::TextEdit::singleline(pw).password(!*show).desired_width(w).hint_text(t("ตั้งรหัสผ่านที่จำได้")));
        if ui.button(if *show { "🙈" } else { "👁" }).on_hover_text(t("แสดง/ซ่อนรหัสผ่าน")).clicked() {
            *show = !*show;
        }
        if meter && ui.button(t("สุ่มรหัส")).on_hover_text(t("สร้างรหัสผ่านที่เดายากให้")).clicked() {
            *pw = crypto::generate_password(16);
            *show = true;
            ui.ctx().copy_text(pw.clone());
        }
    });
    if meter && !pw.is_empty() {
        let s = crypto::strength(pw);
        let (label, color) = match s {
            0 => (t("อ่อนมาก"), RED),
            1 => (t("อ่อน"), AMBER),
            2 => (t("พอใช้"), AMBER),
            3 => (t("แข็งแรง"), GREEN),
            _ => (t("แข็งแรงมาก"), GREEN),
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(180.0, 6.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(3), PANEL_2);
            let mut fill = rect;
            fill.set_width(rect.width() * (s as f32 + 1.0) / 5.0);
            ui.painter().rect_filled(fill, CornerRadius::same(3), color);
            ui.label(RichText::new(tf("ความแข็งแรง: {0}", &[label])).size(12.0).color(color));
        });
    }
}

fn texture(ctx: &egui::Context, name: &str, img: &RgbaImage) -> egui::TextureHandle {
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), egui::TextureOptions::NEAREST)
}

fn pick_image() -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter(t("รูปภาพ"), &["png", "jpg", "jpeg", "bmp", "webp"]).pick_file()
}

fn is_image(p: &std::path::Path) -> bool {
    p.extension().map(|e| ["png", "jpg", "jpeg", "bmp", "webp"].contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

// ---------------------------------------------------------------- events from the hotkey thread and dropped files

impl App {
    fn handle_events(&mut self, ctx: &egui::Context) {
        let events: Vec<Event> = std::mem::take(&mut *self.shared.events.lock().unwrap());
        for e in events {
            match e {
                Event::Done(m) => {
                    self.h_last = Some(t(m).to_string());
                    self.toast(t(m), true);
                }
                Event::Problem(m) => {
                    hotkey::show_window();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.h_last = Some(m.clone());
                    self.toast(m, false);
                }
                Event::Show => ctx.request_repaint(),
            }
        }
        // the switch follows the real state (e.g. another program owns the keys)
        let st = *self.shared.status.lock().unwrap();
        if st == HotkeyStatus::Taken && self.h_on {
            self.h_on = false;
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if dropped.is_empty() {
            return;
        }
        match self.tab {
            Tab::Qr if dropped.iter().any(|p| is_image(p)) => {
                let p = dropped.into_iter().find(|p| is_image(p)).unwrap();
                self.read_qr_file(p);
            }
            Tab::Picture if dropped.iter().any(|p| is_image(p)) => {
                let p = dropped.into_iter().find(|p| is_image(p)).unwrap();
                self.load_picture(ctx, p);
            }
            _ => {
                for p in dropped {
                    if !self.items.contains(&p) {
                        self.items.push(p);
                    }
                }
                self.tab = Tab::Files;
            }
        }
    }
}

// ---------------------------------------------------------------- tab: secret text

impl App {
    fn text_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(r) = poll(&mut self.t_job) {
            match r {
                Ok((enc, out)) => {
                    self.t_output = out;
                    self.t_err = None;
                    self.toast(if enc { t("เข้ารหัสแล้ว คัดลอกไปส่งได้เลย") } else { t("ถอดรหัสสำเร็จ") }, true);
                }
                Err(e) => {
                    self.t_output.clear();
                    self.t_err = Some(e);
                }
            }
        }
        title(ui, t("ข้อความลับ"), t("ล็อกข้อความด้วยรหัสผ่านแบบเดียวกับที่ใช้ในงานจริง (Argon2id + XChaCha20-Poly1305) คนที่มีรหัสผ่านและ Aditech Cipher เท่านั้นที่อ่านได้"));
        let locked = crypto::looks_encrypted(&self.t_input);
        ui.label(if locked { t("ข้อความที่เข้ารหัสไว้ (วางได้ทั้งข้อความ ไม่ต้องตัดส่วนอื่นออก)") } else { t("ข้อความที่ต้องการล็อก") });
        ui.add(egui::TextEdit::multiline(&mut self.t_input).desired_rows(6).desired_width(f32::INFINITY).hint_text(t("พิมพ์หรือวางข้อความที่นี่")));
        ui.add_space(6.0);
        password_field(ui, &mut self.t_pw, &mut self.t_show, !locked);
        ui.add_space(6.0);
        let busy = self.t_job.is_some();
        ui.horizontal(|ui| {
            let ready = !self.t_input.trim().is_empty() && !self.t_pw.is_empty() && !busy;
            let (enc_label, dec_label) = (t("🔒 เข้ารหัส"), t("🔓 ถอดรหัส"));
            let (first, second) = if locked { ((dec_label, false), (enc_label, true)) } else { ((enc_label, true), (dec_label, false)) };
            let mut run = None;
            if primary(ui, first.0, ready) {
                run = Some(first.1);
            }
            if ui.add_enabled(ready, egui::Button::new(second.0).min_size(Vec2::new(0.0, 34.0))).clicked() {
                run = Some(second.1);
            }
            if let Some(enc) = run {
                let (input, pw) = (self.t_input.clone(), self.t_pw.clone());
                self.t_job = Some(spawn(ui.ctx(), move || {
                    if enc {
                        crypto::encrypt_text(&input, &pw).map(|o| (true, o)).map_err(|e| e.to_string())
                    } else {
                        crypto::decrypt_text(&input, &pw).map(|o| (false, o)).map_err(|e| e.to_string())
                    }
                }));
            }
            if busy {
                ui.spinner();
                ui.label(RichText::new(t("กำลังทำงาน…")).color(MUTED));
            }
            if ui.button(t("วางจากคลิปบอร์ด")).clicked() {
                if let Ok(s) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    self.t_input = s;
                }
            }
            if ui.button(t("ล้าง")).clicked() {
                self.t_input.clear();
                self.t_output.clear();
                self.t_err = None;
            }
        });
        if let Some(e) = &self.t_err {
            ui.add_space(6.0);
            note(ui, e, RED);
        }
        if !self.t_output.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new(t("ผลลัพธ์")).strong());
            let mut out = self.t_output.clone();
            ui.add(egui::TextEdit::multiline(&mut out).desired_rows(4).desired_width(f32::INFINITY).interactive(true));
            ui.horizontal(|ui| {
                if primary(ui, t("📋 คัดลอก"), true) {
                    ui.ctx().copy_text(self.t_output.clone());
                    self.toast(t("คัดลอกแล้ว"), true);
                }
                if crypto::looks_encrypted(&self.t_output) && ui.button(t("ทำเป็น QR Code")).clicked() {
                    self.q_text = self.t_output.clone();
                    self.tab = Tab::Qr;
                }
                if crypto::looks_encrypted(&self.t_output) && ui.button(t("ซ่อนในรูป")).clicked() {
                    self.p_msg = self.t_input.clone();
                    self.p_pw = self.t_pw.clone();
                    self.tab = Tab::Picture;
                }
                if ui.button(t("ใช้ผลลัพธ์เป็นข้อความใหม่")).clicked() {
                    self.t_input = std::mem::take(&mut self.t_output);
                }
            });
        }
        ui.add_space(10.0);
        note(ui, t("ถ้าลืมรหัสผ่าน จะไม่มีใครเปิดได้อีก รวมถึง Aditech เอง ส่งรหัสผ่านให้ผู้รับคนละช่องทางกับข้อความ เช่น บอกด้วยเสียง"), AMBER);
    }
}

// ---------------------------------------------------------------- tab: fun codes

impl App {
    fn fun_tab(&mut self, ui: &mut egui::Ui) {
        title(ui, t("รหัสสนุก ๆ"), t("รหัสลับแบบโบราณไว้เล่นกับเพื่อน ส่งปริศนา หรือเรียนรู้ ใครรู้วิธีก็ถอดได้ อย่าใช้กับเรื่องสำคัญ"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for code in fun::ALL {
                if ui.selectable_label(self.f_code == code, t(code.name())).clicked() {
                    self.f_code = code;
                }
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(t(self.f_code.about())).color(MUTED));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !self.f_code.symmetric() {
                ui.selectable_value(&mut self.f_decode, false, t("เข้ารหัส"));
                ui.selectable_value(&mut self.f_decode, true, t("ถอดรหัส"));
                ui.add_space(12.0);
            }
            match self.f_code.need() {
                fun::Need::Shift => {
                    ui.label(t("เลื่อนกี่ตัว"));
                    ui.add(egui::DragValue::new(&mut self.f_shift).range(1..=43));
                }
                fun::Need::Key => {
                    ui.label(t("คำลับ"));
                    ui.add(egui::TextEdit::singleline(&mut self.f_key).desired_width(180.0).hint_text("LEMON / ลับ"));
                }
                fun::Need::None => {}
            }
            if self.f_code == fun::Code::Morse && self.f_decode {
                ui.checkbox(&mut self.f_thai, t("ถอดเป็นภาษาไทย"));
            }
        });
        ui.add_space(6.0);
        ui.add(egui::TextEdit::multiline(&mut self.f_input).desired_rows(5).desired_width(f32::INFINITY).hint_text(t("พิมพ์ข้อความที่นี่")));
        let res = if self.f_input.is_empty() {
            Ok(String::new())
        } else if self.f_decode && !self.f_code.symmetric() {
            fun::decode(self.f_code, &self.f_input, self.f_shift, &self.f_key, self.f_thai)
        } else {
            fun::encode(self.f_code, &self.f_input, self.f_shift, &self.f_key, self.f_thai)
        };
        ui.add_space(8.0);
        match res {
            Ok(out) => {
                ui.label(RichText::new(t("ผลลัพธ์")).strong());
                let mut shown = out.clone();
                ui.add(egui::TextEdit::multiline(&mut shown).desired_rows(5).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                ui.horizontal(|ui| {
                    if primary(ui, t("📋 คัดลอก"), !out.is_empty()) {
                        ui.ctx().copy_text(out.clone());
                        self.toast(t("คัดลอกแล้ว"), true);
                    }
                    if ui.add_enabled(!out.is_empty(), egui::Button::new(t("สลับ ผลลัพธ์ ↔ ข้อความ"))).clicked() {
                        if !self.f_decode {
                            self.f_thai = fun::has_thai(&self.f_input);
                        }
                        self.f_input = out;
                        if !self.f_code.symmetric() {
                            self.f_decode = !self.f_decode;
                        }
                    }
                });
            }
            Err(fun::FunError::NeedKey) => note(ui, t("ใส่คำลับเป็นตัวอักษร A–Z หรือ ก–ฮ อย่างน้อยหนึ่งตัว"), AMBER),
            Err(fun::FunError::BadInput) => note(ui, t("ข้อความนี้ไม่ใช่รหัสแบบที่เลือก ลองเลือกแบบอื่น"), AMBER),
        }
        ui.add_space(8.0);
        ui.label(RichText::new(t("⚠ รหัสสนุก ๆ ไม่ปลอดภัย ถ้าต้องการความลับจริงให้ใช้หน้า \"ข้อความลับ\"")).size(12.0).color(MUTED));
    }
}

// ---------------------------------------------------------------- tab: QR

impl App {
    fn read_qr_img(&mut self, img: &RgbaImage) {
        self.q_read = media::read_qr(img);
        self.q_err = if self.q_read.is_empty() { Some(t("ไม่พบ QR Code ในรูปนี้ ลองครอปให้เห็น QR ชัด ๆ").to_string()) } else { None };
    }

    fn read_qr_file(&mut self, p: PathBuf) {
        match image::open(&p) {
            Ok(img) => self.read_qr_img(&img.to_rgba8()),
            Err(e) => self.q_err = Some(tf("เปิดรูปไม่ได้: {0}", &[e.to_string()])),
        }
    }

    fn qr_tab(&mut self, ui: &mut egui::Ui) {
        title(ui, t("QR Code"), t("ทำข้อความ (หรือข้อความที่เข้ารหัสแล้ว) เป็น QR ให้เพื่อนสแกน หรืออ่าน QR จากรูป"));
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.label(RichText::new(t("สร้าง QR")).strong());
            ui.add(egui::TextEdit::multiline(&mut self.q_text).desired_rows(5).desired_width(f32::INFINITY).hint_text(t("ข้อความหรือลิงก์")));
            if crypto::looks_encrypted(&self.q_text) {
                ui.label(RichText::new(t("✓ ข้อความนี้เข้ารหัสแล้ว คนสแกนต้องมีรหัสผ่านถึงจะอ่านได้")).size(12.0).color(GREEN));
            }
            let need = self.q_img.as_ref().map(|(s, _, _)| s != &self.q_text).unwrap_or(true);
            if need {
                self.q_img = None;
                if !self.q_text.is_empty() {
                    match media::qr_image(&self.q_text, 8) {
                        Ok(img) => {
                            let tex = texture(ui.ctx(), "qr", &img);
                            self.q_img = Some((self.q_text.clone(), img, tex));
                        }
                        Err(e) => {
                            ui.label(RichText::new(e).color(AMBER));
                        }
                    }
                }
            }
            if let Some((_, img, tex)) = &self.q_img {
                let side = ui.available_width().min(280.0);
                ui.image((tex.id(), Vec2::splat(side)));
                if primary(ui, t("💾 บันทึกเป็นรูป PNG"), true) {
                    if let Some(p) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("Aditech-Cipher-QR.png").save_file() {
                        let p = if p.extension().is_none() { p.with_extension("png") } else { p };
                        match img.save(&p) {
                            Ok(()) => self.toast(t("บันทึกรูป QR แล้ว"), true),
                            Err(e) => self.toast(e.to_string(), false),
                        }
                    }
                }
            }
            let ui = &mut cols[1];
            ui.label(RichText::new(t("อ่าน QR จากรูป")).strong());
            ui.label(RichText::new(t("เลือกรูป ลากรูปมาวาง หรือวางภาพที่แคปหน้าจอไว้")).color(MUTED));
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("📂 เลือกรูป")).clicked() {
                    if let Some(p) = pick_image() {
                        self.read_qr_file(p);
                    }
                }
                if ui.button(t("📋 วางรูปจากคลิปบอร์ด")).clicked() {
                    match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
                        Ok(im) => {
                            if let Some(img) = RgbaImage::from_raw(im.width as u32, im.height as u32, im.bytes.into_owned()) {
                                self.read_qr_img(&img);
                            }
                        }
                        Err(_) => self.q_err = Some(t("ไม่มีรูปในคลิปบอร์ด").to_string()),
                    }
                }
            });
            if let Some(e) = &self.q_err {
                note(ui, e, AMBER);
            }
            let found = self.q_read.clone();
            for (i, s) in found.iter().enumerate() {
                ui.add_space(6.0);
                egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.push_id(i, |ui| {
                        let mut shown = s.clone();
                        ui.add(egui::TextEdit::multiline(&mut shown).desired_rows(3).desired_width(f32::INFINITY));
                        ui.horizontal(|ui| {
                            if ui.button(t("📋 คัดลอก")).clicked() {
                                ui.ctx().copy_text(s.clone());
                                self.toast(t("คัดลอกแล้ว"), true);
                            }
                            if crypto::looks_encrypted(s) && primary(ui, t("🔓 ถอดรหัส"), true) {
                                self.t_input = s.clone();
                                self.t_output.clear();
                                self.tab = Tab::Text;
                            }
                            if s.starts_with("https://") || s.starts_with("http://") {
                                if ui.button(t("เปิดลิงก์")).clicked() {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(s));
                                }
                            }
                        });
                    });
                });
            }
        });
    }
}

// ---------------------------------------------------------------- tab: hidden in a picture

impl App {
    fn load_picture(&mut self, ctx: &egui::Context, p: PathBuf) {
        match image::open(&p) {
            Ok(img) => {
                let img = img.to_rgba8();
                let preview = image::imageops::thumbnail(&img, img.width().min(480), (img.height() as f32 * img.width().min(480) as f32 / img.width() as f32) as u32);
                let mut tex = texture(ctx, "pic", &preview);
                tex.set(egui::ColorImage::from_rgba_unmultiplied([preview.width() as usize, preview.height() as usize], preview.as_raw()), egui::TextureOptions::LINEAR);
                self.p_img = Some((img, tex));
                self.p_path = Some(p);
                self.p_found = None;
                self.p_err = None;
            }
            Err(e) => self.p_err = Some(tf("เปิดรูปไม่ได้: {0}", &[e.to_string()])),
        }
    }

    fn picture_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(r) = poll(&mut self.p_job) {
            match r {
                Ok(Some(found)) => {
                    self.p_found = Some(found);
                    self.p_err = None;
                }
                Ok(None) => {
                    self.p_err = None;
                    self.toast(t("ซ่อนข้อความและบันทึกรูปแล้ว"), true);
                }
                Err(e) => self.p_err = Some(e),
            }
        }
        title(ui, t("ซ่อนข้อความในรูป"), t("ซ่อนข้อความที่เข้ารหัสแล้วไว้ในเม็ดสีของรูป ตาเปล่ามองไม่เห็นความต่าง คนที่มีรหัสผ่านเท่านั้นที่อ่านได้"));
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if ui.button(t("📂 เลือกรูป")).clicked() {
                if let Some(p) = pick_image() {
                    self.load_picture(&ctx, p);
                }
            }
            if let Some(p) = &self.p_path {
                ui.label(RichText::new(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).color(MUTED));
            } else {
                ui.label(RichText::new(t("หรือลากรูปมาวางในหน้าต่างนี้")).color(MUTED));
            }
        });
        let Some((img, tex)) = &self.p_img else {
            ui.add_space(8.0);
            note(ui, t("ห้ามส่งรูปผ่าน LINE, Facebook หรือแอปแชตแบบรูปภาพ เพราะแอปจะบีบอัดรูปและข้อความที่ซ่อนจะหายไป ให้ส่งแบบ \"ไฟล์\" หรืออัปโหลดไปที่ Google Drive แทน"), AMBER);
            return;
        };
        let cap = media::capacity(img);
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let w = 220.0f32;
            let size = tex.resolution_vec2();
            ui.image((tex.id(), size * (w / size.x).min(1.0)));
            ui.vertical(|ui| {
                ui.label(tf("ขนาดรูป {0} × {1} พิกเซล", &[img.width().to_string(), img.height().to_string()]));
                ui.label(RichText::new(tf("ซ่อนข้อความได้ประมาณ {0} ตัวอักษร", &[((cap.saturating_sub(60)) * 3 / 4 / 3).to_string()])).color(MUTED));
            });
        });
        ui.add_space(8.0);
        password_field(ui, &mut self.p_pw, &mut self.p_show, true);
        ui.add_space(6.0);
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.label(RichText::new(t("ซ่อนข้อความ")).strong());
            ui.add(egui::TextEdit::multiline(&mut self.p_msg).desired_rows(4).desired_width(f32::INFINITY).hint_text(t("ข้อความลับ")));
            let busy = self.p_job.is_some();
            if primary(ui, t("🖼 ซ่อนแล้วบันทึกรูปใหม่"), !busy && !self.p_msg.is_empty() && !self.p_pw.is_empty()) {
                let stem = self.p_path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "picture".into());
                if let Some(dest) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{stem}-secret.png")).save_file() {
                    let dest = dest.with_extension("png");
                    let (mut img, msg, pw) = (self.p_img.as_ref().unwrap().0.clone(), self.p_msg.clone(), self.p_pw.clone());
                    self.p_job = Some(spawn(ui.ctx(), move || {
                        let token = crypto::encrypt_text(&msg, &pw).map_err(|e| e.to_string())?;
                        if !media::hide(&mut img, token.as_bytes()) {
                            return Err(t("ข้อความยาวเกินกว่าที่รูปนี้จะซ่อนได้ ใช้รูปที่ใหญ่ขึ้นหรือย่อข้อความ").to_string());
                        }
                        img.save_with_format(&dest, image::ImageFormat::Png).map_err(|e| e.to_string())?;
                        Ok(None)
                    }));
                }
            }
            let ui = &mut cols[1];
            ui.label(RichText::new(t("อ่านข้อความที่ซ่อนไว้")).strong());
            ui.label(RichText::new(t("ใช้รูปที่ได้รับมาและรหัสผ่านเดียวกัน")).color(MUTED));
            if primary(ui, t("🔍 อ่านข้อความ"), !busy && !self.p_pw.is_empty()) {
                let (img, pw) = (self.p_img.as_ref().unwrap().0.clone(), self.p_pw.clone());
                self.p_job = Some(spawn(ui.ctx(), move || {
                    let data = media::reveal(&img).ok_or_else(|| t("ไม่พบข้อความที่ซ่อนในรูปนี้ (หรือรูปถูกบีบอัดไปแล้ว)").to_string())?;
                    let token = String::from_utf8_lossy(&data).to_string();
                    crypto::decrypt_text(&token, &pw).map(Some).map_err(|e| e.to_string())
                }));
            }
            if busy {
                ui.spinner();
            }
            if let Some(found) = self.p_found.clone() {
                let mut shown = found.clone();
                ui.add(egui::TextEdit::multiline(&mut shown).desired_rows(4).desired_width(f32::INFINITY));
                if ui.button(t("📋 คัดลอก")).clicked() {
                    ui.ctx().copy_text(found);
                    self.toast(t("คัดลอกแล้ว"), true);
                }
            }
        });
        if let Some(e) = &self.p_err {
            ui.add_space(6.0);
            note(ui, e, RED);
        }
        ui.add_space(8.0);
        note(ui, t("ห้ามส่งรูปผ่าน LINE, Facebook หรือแอปแชตแบบรูปภาพ เพราะแอปจะบีบอัดรูปและข้อความที่ซ่อนจะหายไป ให้ส่งแบบ \"ไฟล์\" หรืออัปโหลดไปที่ Google Drive แทน"), AMBER);
    }
}

// ---------------------------------------------------------------- tab: files and folders

fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e9 {
        format!("{:.2} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else if f >= 1e3 {
        format!("{:.0} KB", f / 1e3)
    } else {
        format!("{n} B")
    }
}

impl App {
    fn files_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(job) = &self.fl_job {
            if let Ok(log) = job.rx.try_recv() {
                let ok = log.iter().all(|(g, _)| *g);
                self.fl_log = log;
                self.fl_job = None;
                if ok {
                    self.items.clear();
                }
                self.toast(if ok { t("เสร็จเรียบร้อย") } else { t("บางรายการทำไม่สำเร็จ ดูรายละเอียดด้านล่าง") }, ok);
            }
        }
        title(ui, t("ไฟล์และโฟลเดอร์"), t("ล็อกไฟล์หรือทั้งโฟลเดอร์ให้เป็นไฟล์ .adcipher ไฟล์เดียว ใหญ่ระดับหลาย GB ก็ได้ เปิดได้ด้วยรหัสผ่านเท่านั้น"));
        let busy = self.fl_job.is_some();
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(t("📄 เพิ่มไฟล์"))).clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    for f in files {
                        if !self.items.contains(&f) {
                            self.items.push(f);
                        }
                    }
                }
            }
            if ui.add_enabled(!busy, egui::Button::new(t("📁 เพิ่มโฟลเดอร์"))).clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    if !self.items.contains(&d) {
                        self.items.push(d);
                    }
                }
            }
            if !self.items.is_empty() && ui.add_enabled(!busy, egui::Button::new(t("ล้างรายการ"))).clicked() {
                self.items.clear();
            }
        });
        ui.add_space(6.0);
        if self.items.is_empty() {
            egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(24)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("⬇").size(28.0).color(MUTED));
                    ui.label(RichText::new(t("ลากไฟล์หรือโฟลเดอร์มาวางที่นี่")).color(MUTED));
                    ui.label(RichText::new(t("ไฟล์ .adcipher จะถูกปลดล็อก ไฟล์อื่นจะถูกล็อก")).size(12.0).color(MUTED));
                });
            });
        }
        let mut remove = None;
        let (mut n_lock, mut n_unlock) = (0, 0);
        for (i, p) in self.items.iter().enumerate() {
            let is_c = p.is_file() && crypto::is_cipher_file(p);
            if is_c {
                n_unlock += 1;
            } else {
                n_lock += 1;
            }
            ui.horizontal(|ui| {
                let icon = if is_c { "🔓" } else if p.is_dir() { "📁" } else { "📄" };
                ui.label(icon);
                ui.label(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string()))
                    .on_hover_text(p.display().to_string());
                let size = if p.is_file() { std::fs::metadata(p).map(|m| human(m.len())).unwrap_or_default() } else { String::new() };
                ui.label(RichText::new(size).color(MUTED).size(12.0));
                ui.label(RichText::new(if is_c { t("จะปลดล็อก") } else { t("จะล็อก") }).size(12.0).color(if is_c { ACCENT } else { AMBER }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !busy && ui.small_button("✕").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.items.remove(i);
        }
        if !self.items.is_empty() {
            ui.add_space(8.0);
            password_field(ui, &mut self.fl_pw, &mut self.fl_show, n_lock > 0);
            if n_lock > 0 {
                ui.horizontal(|ui| {
                    ui.label(t("ยืนยันรหัส"));
                    let w = (ui.available_width() - 190.0).max(160.0);
                    ui.add(egui::TextEdit::singleline(&mut self.fl_pw2).password(!self.fl_show).desired_width(w));
                    if !self.fl_pw2.is_empty() && self.fl_pw2 != self.fl_pw {
                        ui.label(RichText::new(t("รหัสไม่ตรงกัน")).color(RED));
                    }
                });
                ui.checkbox(&mut self.fl_delete, t("ย้ายต้นฉบับไปถังขยะหลังล็อกสำเร็จ"));
            }
            ui.add_space(6.0);
            let pw_ok = !self.fl_pw.is_empty() && (n_lock == 0 || self.fl_pw == self.fl_pw2);
            ui.horizontal(|ui| {
                let label = match (n_lock, n_unlock) {
                    (l, 0) => tf("🔒 ล็อก {0} รายการ", &[l.to_string()]),
                    (0, u) => tf("🔓 ปลดล็อก {0} รายการ", &[u.to_string()]),
                    (l, u) => tf("เริ่ม (ล็อก {0} · ปลดล็อก {1})", &[l.to_string(), u.to_string()]),
                };
                if primary(ui, &label, !busy && pw_ok) {
                    if self.fl_delete && n_lock > 0 {
                        self.fl_confirm = true;
                    } else {
                        self.start_files(ui.ctx());
                    }
                }
            });
        }
        if let Some(job) = &self.fl_job {
            let p = job.progress.lock().unwrap();
            ui.add_space(8.0);
            ui.label(tf("{0}/{1} · {2}", &[(p.index + 1).to_string(), p.total.to_string(), p.name.clone()]));
            ui.add(egui::ProgressBar::new(p.frac).show_percentage());
            drop(p);
            if ui.button(t("ยกเลิก")).clicked() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if !self.fl_log.is_empty() {
            ui.add_space(8.0);
            for (good, line) in &self.fl_log {
                ui.label(RichText::new(format!("{} {line}", if *good { "✓" } else { "✕" })).color(if *good { GREEN } else { RED }));
            }
        }
        ui.add_space(10.0);
        note(ui, t("ถ้าลืมรหัสผ่าน จะเปิดไฟล์ไม่ได้อีกเลย ไม่มีทางกู้คืน ควรจดรหัสไว้ในที่ปลอดภัย และทดลองปลดล็อกก่อนลบต้นฉบับ"), AMBER);
    }

    fn delete_modal(&mut self, ctx: &egui::Context) {
        if !self.fl_confirm {
            return;
        }
        let r = egui::Modal::new(egui::Id::unique("confirm-delete")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(t("ย้ายต้นฉบับไปถังขยะ?")).size(17.0).strong());
            ui.add_space(6.0);
            ui.label(t("หลังล็อกสำเร็จ ไฟล์และโฟลเดอร์ต้นฉบับจะถูกย้ายไปถังขยะ (Recycle Bin) เหลือแต่ไฟล์ .adcipher ที่ต้องใช้รหัสผ่านเปิด"));
            ui.add_space(4.0);
            ui.label(RichText::new(t("แน่ใจว่าจำรหัสผ่านได้แล้ว?")).color(AMBER));
            ui.add_space(10.0);
            let mut go = None;
            ui.horizontal(|ui| {
                if primary(ui, t("ล็อกและย้ายไปถังขยะ"), true) {
                    go = Some(true);
                }
                if ui.button(t("ล็อกแต่เก็บต้นฉบับไว้")).clicked() {
                    go = Some(false);
                }
                if ui.button(t("ยกเลิก")).clicked() {
                    self.fl_confirm = false;
                }
            });
            go
        });
        if r.should_close() {
            self.fl_confirm = false;
        }
        if let Some(del) = r.inner {
            self.fl_delete = del;
            self.fl_confirm = false;
            self.start_files(ctx);
        }
    }

    fn start_files(&mut self, ctx: &egui::Context) {
        let items = self.items.clone();
        let pw = self.fl_pw.clone();
        let delete = self.fl_delete;
        let progress = Arc::new(Mutex::new(FileProgress { index: 0, total: items.len(), frac: 0.0, name: String::new() }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (pr, cn) = (progress.clone(), cancel.clone());
        let rx = spawn(ctx, move || {
            let mut log = vec![];
            for (i, p) in items.iter().enumerate() {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                {
                    let mut g = pr.lock().unwrap();
                    g.index = i;
                    g.frac = 0.0;
                    g.name = name.clone();
                }
                let pr2 = pr.clone();
                let report = move |f: f32| pr2.lock().unwrap().frac = f;
                let prog = crypto::Progress { cancel: &cn, report: &report };
                let unlock = p.is_file() && crypto::is_cipher_file(p);
                let r = if unlock { crypto::decrypt_path(p, &pw, None, &prog) } else { crypto::encrypt_path(p, &pw, None, &prog) };
                match r {
                    Ok(out) => {
                        let out_name = out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let mut msg = tf("{0} → {1}", &[name.clone(), out_name]);
                        if !unlock && delete {
                            if hotkey::recycle(p) {
                                msg.push_str(&format!(" · {}", t("ย้ายต้นฉบับไปถังขยะแล้ว")));
                            } else {
                                msg.push_str(&format!(" · {}", t("ย้ายต้นฉบับไปถังขยะไม่ได้")));
                            }
                        }
                        log.push((true, msg));
                    }
                    Err(crypto::Error::Cancelled) => {
                        log.push((false, tf("{0}: {1}", &[name, t("ยกเลิกแล้ว").to_string()])));
                        break;
                    }
                    Err(e) => log.push((false, tf("{0}: {1}", &[name, e.to_string()]))),
                }
            }
            log
        });
        self.fl_log.clear();
        self.fl_job = Some(FileJob { progress, cancel, rx });
    }
}

// ---------------------------------------------------------------- tab: hotkeys

impl App {
    fn hotkey_tab(&mut self, ui: &mut egui::Ui) {
        title(ui, t("คีย์ลัดในทุกโปรแกรม"), t("ลากคลุมข้อความในโปรแกรมไหนก็ได้ เช่น LINE, Facebook, Word หรือ Notepad แล้วกดคีย์ลัด ข้อความจะถูกแทนที่ทันที"));
        egui::Grid::new("keys").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            ui.label(RichText::new("Ctrl + Alt + E").monospace().strong().color(ACCENT));
            ui.label(t("เข้ารหัสข้อความที่เลือกไว้"));
            ui.end_row();
            ui.label(RichText::new("Ctrl + Alt + D").monospace().strong().color(ACCENT));
            ui.label(t("ถอดรหัสข้อความที่เลือกไว้"));
            ui.end_row();
        });
        ui.add_space(10.0);
        let before = self.h_pw.clone();
        password_field(ui, &mut self.h_pw, &mut self.h_show, true);
        if before != self.h_pw {
            *self.shared.password.lock().unwrap() = zeroize::Zeroizing::new(self.h_pw.clone());
        }
        ui.label(RichText::new(t("รหัสผ่านนี้อยู่ในหน่วยความจำเท่านั้น ไม่ถูกบันทึกลงเครื่อง ปิดโปรแกรมแล้วต้องใส่ใหม่")).size(12.0).color(MUTED));
        ui.add_space(8.0);
        let st = *self.shared.status.lock().unwrap();
        ui.horizontal(|ui| {
            let mut on = self.h_on;
            if ui.checkbox(&mut on, RichText::new(t("เปิดใช้คีย์ลัด")).strong()).changed() {
                self.h_on = on;
                hotkey::request_hotkeys(&self.shared, on);
            }
            let (txt, col) = match st {
                HotkeyStatus::On => (t("ทำงานอยู่"), GREEN),
                HotkeyStatus::Off => (t("ปิดอยู่"), MUTED),
                HotkeyStatus::Taken => (if cfg!(windows) { t("มีโปรแกรมอื่นใช้คีย์นี้อยู่") } else { t("ใช้ได้เฉพาะบน Windows") }, RED),
            };
            ui.label(RichText::new(format!("● {txt}")).color(col));
        });
        ui.checkbox(&mut self.h_tray, t("กดปิดหน้าต่างแล้วให้ทำงานต่อที่ถาดไอคอน (มุมขวาล่าง)"));
        if st == HotkeyStatus::On && self.h_pw.is_empty() {
            ui.add_space(6.0);
            note(ui, t("ใส่รหัสผ่านด้านบนก่อน คีย์ลัดถึงจะทำงานได้"), AMBER);
        }
        if let Some(last) = &self.h_last {
            ui.add_space(6.0);
            ui.label(RichText::new(tf("ล่าสุด: {0}", &[last.clone()])).color(MUTED));
        }
        ui.add_space(10.0);
        note(ui, t("วิธีใช้: ตกลงรหัสผ่านกับเพื่อนไว้ก่อน → พิมพ์ข้อความในแชต → ลากคลุม → กด Ctrl+Alt+E แล้วส่ง เพื่อนลากคลุมข้อความที่ได้รับแล้วกด Ctrl+Alt+D ก็อ่านได้"), ACCENT);
        if !self.told_hidden && st == HotkeyStatus::On && self.h_tray {
            self.told_hidden = true;
            self.toast(t("ปิดหน้าต่างได้เลย โปรแกรมจะรออยู่ที่ถาดไอคอน"), true);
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
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.5));
    });
}

const RENDERER_ENV: &str = "ADITECH_CIPHER_RENDERER";

fn log_path() -> PathBuf {
    std::env::temp_dir().join("aditech-cipher-error.txt")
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
    aditech_update::only_when_asked();
    aditech_update::start("cipher", "Aditech Cipher", env!("ADITECH_VERSION"));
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
            .with_inner_size([940.0, 700.0])
            .with_min_inner_size([760.0, 540.0])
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

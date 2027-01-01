// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod lock;

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2};
use lock::{Cat, Reg, State, ALL};

const APP_NAME: &str = "Aditech USB Lock";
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

fn registry() -> Box<dyn Reg> {
    #[cfg(windows)]
    {
        Box::new(lock::win::WinReg)
    }
    #[cfg(not(windows))]
    {
        let mut r = lock::MemReg::fresh_windows();
        if cfg!(feature = "demo") && std::env::var("DEMO_OPEN").is_err() {
            let _ = lock::lock(&mut r, Cat::Disk);
            let _ = lock::lock(&mut r, Cat::CdDvd);
            let _ = lock::lock(&mut r, Cat::Phone);
        }
        Box::new(r)
    }
}

struct App {
    reg: Box<dyn Reg>,
    states: [State; 3],
    drives: Vec<(char, String, bool)>,
    last_refresh: Instant,
    logo: Option<egui::TextureHandle>,
    toast: Option<(String, Instant, bool)>,
    error: Option<String>,
    admin: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let reg = registry();
        let mut app = App { states: [State::Open; 3], reg, drives: vec![], last_refresh: Instant::now() - Duration::from_secs(10), logo: None, toast: None, error: None, admin: is_admin() };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        for (i, c) in ALL.iter().enumerate() {
            self.states[i] = lock::state(self.reg.as_ref(), *c);
        }
        self.drives = lock::connected_drives();
        self.last_refresh = Instant::now();
    }

    fn set(&mut self, cats: &[Cat], on: bool) {
        let mut err = None;
        for c in cats {
            let r = if on { lock::lock(self.reg.as_mut(), *c) } else { lock::unlock(self.reg.as_mut(), *c) };
            if let Err(e) = r {
                err = Some(e);
            }
        }
        self.refresh();
        match err {
            Some(e) => self.error = Some(crate::i18n::tf("{0}\nต้องเปิดโปรแกรมแบบ Admin", &[(e).to_string()])),
            None => {
                self.error = None;
                let msg = if on { crate::i18n::t("ล็อกแล้ว · อุปกรณ์ที่เสียบอยู่ ให้ถอดแล้วเสียบใหม่") } else { crate::i18n::t("ปลดล็อกแล้ว · ถอดแล้วเสียบอุปกรณ์ใหม่เพื่อใช้งาน") };
                self.toast = Some((msg.into(), Instant::now(), on));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        if self.last_refresh.elapsed() > Duration::from_secs(2) {
            self.refresh();
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.header(ui, &ctx);
                ui.add_space(12.0);
                self.status_card(ui);
                ui.add_space(12.0);
                let w = ui.available_width();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let left = (w - 12.0) * 0.5;
                    ui.allocate_ui_with_layout(Vec2::new(left, 0.0), Layout::top_down(Align::Min), |ui| self.drives_card(ui));
                    ui.allocate_ui_with_layout(Vec2::new(w - 12.0 - left, 0.0), Layout::top_down(Align::Min), |ui| self.tips_card(ui));
                });
                ui.add_space(10.0);
                ui.label(RichText::new(crate::i18n::t("สำหรับฝ่ายไอที: สั่งผ่านบรรทัดคำสั่งได้  AditechUSBLock.exe --lock  |  --unlock  |  --status  (เติม --quiet เพื่อไม่ให้ขึ้นหน้าต่าง)")).monospace().size(11.5).color(MUTED));
            });
        });
        if let Some((msg, t, on)) = &self.toast {
            if t.elapsed() < Duration::from_millis(3500) {
                egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -28.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(if *on { GREEN } else { AMBER }).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).color(DARK_ON_ACCENT).strong());
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.toast = None;
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }
}

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18))
}

/// iOS-style switch; returns true when clicked
fn switch(ui: &mut egui::Ui, on: bool, partial: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(52.0, 28.0), Sense::click());
    let t = ui.ctx().animate_bool_responsive(resp.id, on);
    let fill = if partial { AMBER } else { Color32::from_rgb(55, 62, 78).lerp_to_gamma(GREEN, t) };
    ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
    let x = egui::lerp(rect.left() + 14.0..=rect.right() - 14.0, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 11.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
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
                    ui.label(RichText::new("USB Lock").size(22.0).strong());
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                ui.label(RichText::new(crate::i18n::t("ล็อกแฟลชไดรฟ์และอุปกรณ์เก็บข้อมูล กันข้อมูลรั่วออกจากคอมองค์กร")).size(13.0).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker(ui);
                if self.admin {
                    ui.label(RichText::new("🛡 Admin").color(ACCENT).size(13.0));
                } else {
                    ui.label(RichText::new(crate::i18n::t("⚠ ไม่ได้เปิดแบบ Admin")).color(AMBER).size(13.0));
                }
            });
        });
    }

    fn status_card(&mut self, ui: &mut egui::Ui) {
        let all_locked = self.states.iter().all(|s| *s == State::Locked);
        let none = self.states.iter().all(|s| *s == State::Open);
        let (title, sub, color) = if all_locked {
            (crate::i18n::t("ล็อกอยู่"), crate::i18n::t("เสียบแฟลชไดรฟ์ SD Card แผ่น CD/DVD หรือมือถือ จะคัดลอกข้อมูลออกไม่ได้"), GREEN)
        } else if none {
            (crate::i18n::t("ยังไม่ล็อก"), crate::i18n::t("ตอนนี้ใครก็เสียบแฟลชไดรฟ์แล้วคัดลอกข้อมูลออกไปได้"), AMBER)
        } else {
            (crate::i18n::t("ล็อกบางส่วน"), crate::i18n::t("บางช่องทางยังเปิดอยู่ ดูรายการด้านล่าง"), AMBER)
        };
        card().stroke(Stroke::new(1.5, color.linear_multiply(0.7))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                // padlock
                let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                let p = ui.painter();
                p.circle_filled(r.center(), 32.0, color.linear_multiply(0.16));
                let body = egui::Rect::from_center_size(r.center() + Vec2::new(0.0, 6.0), Vec2::new(28.0, 22.0));
                let shackle_open = !all_locked;
                let sc = r.center() + Vec2::new(if shackle_open { 7.0 } else { 0.0 }, -6.0);
                let pts: Vec<egui::Pos2> = (0..=16).map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                    sc + Vec2::new(a.cos() * 9.0, a.sin() * 9.0 - if shackle_open { 4.0 } else { 0.0 })
                }).collect();
                let mut shackle = vec![egui::pos2(pts[0].x, body.top())];
                shackle.extend(pts.iter().cloned());
                shackle.push(egui::pos2(pts[16].x, if shackle_open { body.top() - 6.0 } else { body.top() }));
                p.add(egui::Shape::line(shackle, Stroke::new(4.0, color)));
                p.rect_filled(body, CornerRadius::same(5), color);
                p.circle_filled(body.center(), 3.0, PANEL);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 230.0).max(160.0));
                    ui.label(RichText::new(title).size(26.0).strong().color(color));
                    ui.add(egui::Label::new(RichText::new(sub).size(13.5).color(TEXT)).wrap());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !all_locked {
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::t("🔒  ล็อกทั้งหมด")).size(16.0).strong().color(DARK_ON_ACCENT)).fill(GREEN).min_size(Vec2::new(170.0, 46.0)).corner_radius(CornerRadius::same(10))).clicked() {
                            self.set(&ALL, true);
                        }
                    }
                    if !none {
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::t("🔓  ปลดล็อกทั้งหมด")).size(14.0)).min_size(Vec2::new(0.0, 46.0)).corner_radius(CornerRadius::same(10))).clicked() {
                            self.set(&ALL, false);
                        }
                    }
                });
            });
            ui.add_space(10.0);
            ui.separator();
            for (i, c) in ALL.iter().enumerate() {
                let st = self.states[i];
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let clicked = switch(ui, st == State::Locked, st == State::Partial);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(c.title()).size(15.0).strong());
                        ui.label(RichText::new(c.desc()).size(12.5).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (t, col) = match st {
                            State::Locked => (crate::i18n::t("ล็อกแล้ว"), GREEN),
                            State::Partial => (crate::i18n::t("ล็อกไม่ครบ"), AMBER),
                            State::Open => (crate::i18n::t("เปิดใช้ได้"), MUTED),
                        };
                        egui::Frame::new().fill(col.linear_multiply(0.14)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                            ui.label(RichText::new(t).color(col).strong().size(12.5));
                        });
                    });
                    if clicked {
                        self.set(&[*c], st != State::Locked);
                    }
                });
            }
            if let Some(e) = &self.error {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("⚠ {e}")).color(RED));
            }
        });
    }

    fn drives_card(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ที่เสียบอยู่ตอนนี้")).size(16.0).strong());
            ui.add_space(4.0);
            if self.drives.is_empty() {
                ui.label(RichText::new(crate::i18n::t("ไม่มีแฟลชไดรฟ์หรือแผ่น CD/DVD ที่ใช้ได้อยู่")).color(MUTED));
                if self.states[0] == State::Locked {
                    ui.add_space(4.0);
                    ui.label(RichText::new(crate::i18n::t("ลองเสียบแฟลชไดรฟ์ดู ถ้าล็อกได้ผล จะไม่มีไดรฟ์ใหม่ขึ้นมา")).size(12.5).color(MUTED));
                }
            } else {
                for (letter, label, cd) in &self.drives {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(if *cd { "💿" } else { "🖴" }).size(16.0));
                        ui.label(RichText::new(format!("{letter}:")).strong().monospace());
                        ui.label(if label.is_empty() { RichText::new(if *cd { crate::i18n::t("ไดรฟ์ CD/DVD") } else { crate::i18n::t("ไดรฟ์ถอดได้") }).color(MUTED) } else { RichText::new(label) });
                    });
                }
                let locked_any = self.states[0] != State::Open || self.states[1] != State::Open;
                if locked_any {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(crate::i18n::t("อุปกรณ์ที่เสียบไว้ก่อนล็อกอาจยังใช้ได้จนกว่าจะถอดออก ให้ถอดแล้วเสียบใหม่ ถ้ายังใช้ได้ให้รีสตาร์ทเครื่องครั้งเดียว")).size(12.5).color(AMBER)).wrap());
                }
            }
        });
    }

    fn tips_card(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ให้ล็อกได้ผลจริง ควรทำเพิ่ม")).size(16.0).strong());
            ui.add_space(4.0);
            for (t, d) in [
                (crate::i18n::t("ให้พนักงานใช้บัญชี Windows แบบธรรมดา"), crate::i18n::t("คนที่เป็น Admin ของเครื่องปลดล็อกเองได้")),
                (crate::i18n::t("ตั้งรหัสผ่าน BIOS และปิดบูตจาก USB"), crate::i18n::t("กันคนบูตระบบอื่นจากแฟลชไดรฟ์มาก๊อปไฟล์")),
                (crate::i18n::t("เปิด BitLocker"), crate::i18n::t("ถอดฮาร์ดดิสก์ไปต่อเครื่องอื่นก็อ่านไม่ได้")),
                (crate::i18n::t("ปิด Bluetooth และ Wi-Fi ที่ไม่ใช้"), crate::i18n::t("เป็นอีกช่องทางที่ส่งไฟล์ออกได้")),
            ] {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("✓").color(ACCENT).strong());
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new(t).size(13.5).strong());
                        ui.label(RichText::new(d).size(12.0).color(MUTED));
                    });
                });
                ui.add_space(3.0);
            }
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

// ---------------------------------------------------------------------------
// Command line: --lock / --unlock / --status [--quiet]
// ---------------------------------------------------------------------------

fn message(text: &str, error: bool) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (wide(text), wide(APP_NAME));
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION });
    }
    #[cfg(not(windows))]
    {
        let _ = error;
        println!("{text}");
    }
}

/// Returns Some(exit code) when run from the command line.
fn run_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_lowercase()).collect();
    let quiet = args.iter().any(|a| a == "--quiet" || a == "/quiet");
    let action = args.iter().find_map(|a| match a.as_str() {
        "--lock" | "/lock" => Some(1),
        "--unlock" | "/unlock" => Some(0),
        "--status" | "/status" => Some(2),
        _ => None,
    })?;
    let mut reg = registry();
    let mut err = None;
    if action != 2 {
        for c in ALL {
            let r = if action == 1 { lock::lock(reg.as_mut(), c) } else { lock::unlock(reg.as_mut(), c) };
            if let Err(e) = r {
                err = Some(e);
            }
        }
    }
    let lines: Vec<String> = ALL
        .iter()
        .map(|c| {
            let s = match lock::state(reg.as_ref(), *c) {
                State::Locked => crate::i18n::t("ล็อกแล้ว"),
                State::Partial => crate::i18n::t("ล็อกไม่ครบ"),
                State::Open => crate::i18n::t("เปิดใช้ได้"),
            };
            format!("{}: {s}", c.title())
        })
        .collect();
    let all_locked = ALL.iter().all(|c| lock::state(reg.as_ref(), *c) == State::Locked);
    let code = match (&err, action) {
        (Some(_), _) => 1,
        (None, 2) => if all_locked { 0 } else { 2 },
        _ => 0,
    };
    if !quiet {
        let head = match (&err, action) {
            (Some(e), _) => crate::i18n::tf("ทำไม่สำเร็จ: {0}", &[(e).to_string()]),
            (None, 1) => crate::i18n::t("ล็อกแล้ว").to_string(),
            (None, 0) => crate::i18n::t("ปลดล็อกแล้ว").to_string(),
            _ => crate::i18n::t("สถานะตอนนี้").to_string(),
        };
        message(&format!("{head}\n\n{}", lines.join("\n")), err.is_some());
    }
    Some(code)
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

const RENDERER_ENV: &str = "ADITECH_USBLOCK_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-usb-lock-error.txt")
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
    aditech_update::start("usb", "Aditech USB Lock", env!("ADITECH_VERSION"));
    i18n::init();
    if let Some(code) = run_cli() {
        std::process::exit(code);
    }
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
            .with_inner_size([920.0, 640.0])
            .with_min_inner_size([760.0, 520.0]),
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

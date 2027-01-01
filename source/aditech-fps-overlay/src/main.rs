// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod model;
mod sensors;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use model::{Corner, FpsState, Metrics, Settings, Show};

const APP_NAME: &str = "Aditech FPS Overlay";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

const BG: Color32 = Color32::from_rgb(13, 16, 22);
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
const MUTED: Color32 = Color32::from_rgb(140, 150, 170);
const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
const GREEN: Color32 = Color32::from_rgb(74, 222, 128);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);
const LABEL: Color32 = Color32::from_rgb(170, 180, 200);

/// State shared with the overlay window (it runs its own repaint loop, so it keeps
/// updating even while the settings window is minimised).
struct OverlayState {
    settings: Settings,
    visible: bool,
}

struct App {
    s: Settings,
    saved_json: String,
    last_save: Instant,
    metrics: sensors::Shared,
    overlay: Arc<Mutex<OverlayState>>,
    hot_rx: std::sync::mpsc::Receiver<()>,
    hot_tx: std::sync::mpsc::Sender<()>,
    hotkey: Option<hotkey::Hotkey>,
    hotkey_vk: u16,
    hotkey_failed: bool,
    logo: Option<egui::TextureHandle>,
    admin: bool,
    show_help: bool,
    copied_at: Option<Instant>,
}

fn overlay_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("aditech-overlay")
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let wake: sensors::Wake = Arc::new(move || {
            ctx.request_repaint_of(overlay_id());
            ctx.request_repaint();
        });
        #[cfg(feature = "demo")]
        let s = {
            let mut s = Settings::default();
            if std::env::var("DEMO_ALL").is_ok() {
                s.show = Show::preset(2);
            }
            s
        };
        #[cfg(not(feature = "demo"))]
        let s = model::load();
        let (hot_tx, hot_rx) = std::sync::mpsc::channel();
        let mut app = App {
            saved_json: serde_json::to_string_pretty(&s).unwrap_or_default(),
            overlay: Arc::new(Mutex::new(OverlayState { settings: s.clone(), visible: s.overlay_on })),
            s,
            last_save: Instant::now(),
            metrics: sensors::start(wake),
            hot_rx,
            hot_tx,
            hotkey: None,
            hotkey_vk: 0,
            hotkey_failed: false,
            logo: None,
            admin: hotkey::is_admin(),
            show_help: false,
            copied_at: None,
        };
        app.ensure_hotkey(&cc.egui_ctx);
        app
    }

    fn ensure_hotkey(&mut self, ctx: &egui::Context) {
        if self.hotkey.is_some() && self.hotkey_vk == self.s.hotkey {
            return;
        }
        self.hotkey = None;
        let c = ctx.clone();
        let (h, ok) = hotkey::start(self.s.hotkey, self.hot_tx.clone(), Arc::new(move || c.request_repaint()));
        self.hotkey = Some(h);
        self.hotkey_failed = !ok;
        self.hotkey_vk = self.s.hotkey;
    }
}

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // lets the overlay window be see-through
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        while self.hot_rx.try_recv().is_ok() {
            self.s.overlay_on = !self.s.overlay_on;
        }
        self.ensure_hotkey(&ctx);
        let m = self.metrics.lock().map(|m| m.clone()).unwrap_or_default();

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, &ctx, &m);
            ui.add_space(12.0);
            let w = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let left = (w - 14.0) * 0.42;
                ui.allocate_ui_with_layout(Vec2::new(left, 0.0), Layout::top_down(Align::Min), |ui| self.items_card(ui, &m));
                ui.allocate_ui_with_layout(Vec2::new(w - 14.0 - left, 0.0), Layout::top_down(Align::Min), |ui| {
                    self.preview_card(ui, &m);
                    ui.add_space(12.0);
                    self.look_card(ui);
                });
            });
            ui.add_space(12.0);
            self.bottom_bar(ui, &m);
        });

        if self.show_help {
            self.help_window(&ctx);
        }

        // overlay window
        {
            let mut o = self.overlay.lock().unwrap();
            o.settings = self.s.clone();
            o.visible = self.s.overlay_on && self.s.show.count() > 0;
        }
        if self.s.overlay_on && self.s.show.count() > 0 {
            let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1920.0, 1080.0));
            let size = overlay_size(&self.s, &m);
            let mg = self.s.margin;
            let pos = match self.s.corner {
                Corner::TopLeft => Pos2::new(mg, mg),
                Corner::TopRight => Pos2::new(monitor.x - size.x - mg, mg),
                Corner::BottomLeft => Pos2::new(mg, monitor.y - size.y - mg - 48.0),
                Corner::BottomRight => Pos2::new(monitor.x - size.x - mg, monitor.y - size.y - mg - 48.0),
            };
            let builder = egui::ViewportBuilder::default()
                .with_title("Aditech FPS Overlay (overlay)")
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_mouse_passthrough(true)
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(false)
                .with_inner_size(size)
                .with_position(pos);
            let state = self.overlay.clone();
            let metrics = self.metrics.clone();
            ctx.show_viewport_deferred(overlay_id(), builder, move |ui, _class| {
                let (s, visible) = {
                    let o = state.lock().unwrap();
                    (o.settings.clone(), o.visible)
                };
                let m = metrics.lock().map(|m| m.clone()).unwrap_or_default();
                let ctx = ui.ctx().clone();
                // keep size/position in step with the settings
                let want = overlay_size(&s, &m);
                let have = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
                if have.map_or(true, |h| (h - want).length() > 1.0) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                }
                let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1920.0, 1080.0));
                let mg = s.margin;
                let pos = match s.corner {
                    Corner::TopLeft => Pos2::new(mg, mg),
                    Corner::TopRight => Pos2::new(monitor.x - want.x - mg, mg),
                    Corner::BottomLeft => Pos2::new(mg, monitor.y - want.y - mg - 48.0),
                    Corner::BottomRight => Pos2::new(monitor.x - want.x - mg, monitor.y - want.y - mg - 48.0),
                };
                let have_pos = ctx.input(|i| i.viewport().outer_rect.map(|r| r.min));
                if have_pos.map_or(true, |p| (p - pos).length() > 1.0) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                }
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    if visible {
                        let r = ui.max_rect();
                        draw_overlay(ui.painter(), Rect::from_min_size(r.min, want), &s, &m);
                    }
                });
                ctx.request_repaint_after(Duration::from_millis(500));
            });
        }

        if self.last_save.elapsed() > Duration::from_secs(2) {
            #[cfg(not(feature = "demo"))]
            model::save(&self.s, &mut self.saved_json);
            self.last_save = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

// ---------------------------------------------------------------------------
// The overlay itself (also used for the preview)
// ---------------------------------------------------------------------------

fn fmt_gb(b: u64) -> String {
    format!("{:.1}", b as f64 / 1_073_741_824.0)
}

/// (label, value, unit, colour) rows for what's switched on
fn rows(s: &Settings, m: &Metrics) -> Vec<(&'static str, String, &'static str, Color32)> {
    let c = |v: Option<f32>, good: f32, ok: f32, higher_better: bool| -> Color32 {
        if !s.color_values {
            return TEXT;
        }
        match v {
            None => MUTED,
            Some(v) if higher_better => {
                if v >= good {
                    GREEN
                } else if v >= ok {
                    AMBER
                } else {
                    RED
                }
            }
            Some(v) => {
                if v < good {
                    GREEN
                } else if v < ok {
                    AMBER
                } else {
                    RED
                }
            }
        }
    };
    let dash = || "-".to_string();
    let mut out = Vec::new();
    let sh = &s.show;
    if sh.fps {
        out.push(("FPS", m.fps.map(|v| format!("{v:.0}")).unwrap_or_else(dash), "", c(m.fps, 60.0, 30.0, true)));
    }
    if sh.frametime {
        out.push(("FRAME", m.frametime_ms.map(|v| format!("{v:.1}")).unwrap_or_else(dash), "ms", c(m.frametime_ms, 17.0, 34.0, false)));
    }
    if sh.low1 {
        out.push(("1% LOW", m.low1.map(|v| format!("{v:.0}")).unwrap_or_else(dash), "", c(m.low1, 50.0, 25.0, true)));
    }
    if sh.cpu {
        out.push(("CPU", m.cpu.map(|v| format!("{v:.0}")).unwrap_or_else(dash), "%", c(m.cpu, 70.0, 90.0, false)));
    }
    if sh.ram {
        let pct = match (m.ram_used, m.ram_total) {
            (Some(u), Some(t)) if t > 0 => Some(u as f32 * 100.0 / t as f32),
            _ => None,
        };
        out.push(("RAM", m.ram_used.map(fmt_gb).unwrap_or_else(dash), "GB", c(pct, 75.0, 90.0, false)));
    }
    if sh.gpu {
        out.push(("GPU", m.gpu.map(|v| format!("{v:.0}")).unwrap_or_else(dash), "%", if m.gpu.is_some() { TEXT } else { MUTED }));
    }
    if sh.vram {
        let pct = match (m.vram_used, m.vram_total) {
            (Some(u), Some(t)) if t > 0 => Some(u as f32 * 100.0 / t as f32),
            _ => None,
        };
        out.push(("VRAM", m.vram_used.map(fmt_gb).unwrap_or_else(dash), "GB", c(pct, 85.0, 95.0, false)));
    }
    if sh.gpu_temp {
        out.push(("GPU °C", m.gpu_temp.map(|v| format!("{v:.0}")).unwrap_or_else(dash), "", c(m.gpu_temp, 75.0, 85.0, false)));
    }
    if sh.gpu_power {
        out.push(("GPU W", m.gpu_power_w.map(|v| format!("{v:.0}")).unwrap_or_else(dash), "", TEXT));
    }
    if sh.clock {
        out.push(("TIME", chrono::Local::now().format("%H:%M").to_string(), "", TEXT));
    }
    out
}

const PAD: f32 = 8.0;
const ROW_H: f32 = 22.0;

fn overlay_size(s: &Settings, m: &Metrics) -> Vec2 {
    let n = rows(s, m).len() as f32;
    let game = s.show.game;
    let k = s.scale.clamp(0.6, 2.5);
    match s.layout {
        model::Layout::Vertical => Vec2::new(176.0, PAD * 2.0 + ROW_H * n + if game { 18.0 } else { 0.0 }) * k,
        model::Layout::Horizontal => Vec2::new(PAD * 2.0 + 104.0 * n.max(1.0), PAD * 2.0 + ROW_H + if game { 18.0 } else { 0.0 }) * k,
    }
}

/// text with a dark outline so it stays readable on any game background
fn outlined(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32, bg: f32) {
    if bg < 0.6 {
        let sh = Color32::from_black_alpha(200);
        for d in [Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, -1.0)] {
            p.text(pos + d, align, text, font.clone(), sh);
        }
    }
    p.text(pos, align, text, font, color);
}

fn draw_overlay(p: &egui::Painter, rect: Rect, s: &Settings, m: &Metrics) {
    let k = s.scale.clamp(0.6, 2.5);
    let rows = rows(s, m);
    if s.bg > 0.01 {
        p.rect_filled(rect, CornerRadius::same((8.0 * k) as u8), Color32::from_black_alpha((s.bg.clamp(0.0, 1.0) * 255.0) as u8));
    }
    let label_font = FontId::monospace(12.0 * k);
    let value_font = FontId::monospace(16.0 * k);
    let unit_font = FontId::monospace(11.0 * k);
    let mut y = rect.top() + PAD * k;
    if s.show.game {
        let name = m.game.clone().unwrap_or_else(|| crate::i18n::t("ยังไม่พบเกม").into());
        outlined(p, Pos2::new(rect.left() + PAD * k, y + 7.0 * k), Align2::LEFT_CENTER, &name, FontId::proportional(12.0 * k), ACCENT, s.bg);
        y += 18.0 * k;
    }
    match s.layout {
        model::Layout::Vertical => {
            for (label, value, unit, color) in rows {
                let cy = y + ROW_H * k / 2.0;
                outlined(p, Pos2::new(rect.left() + PAD * k, cy), Align2::LEFT_CENTER, label, label_font.clone(), LABEL, s.bg);
                let right = rect.right() - PAD * k;
                let unit_w = if unit.is_empty() { 0.0 } else { 22.0 * k };
                if !unit.is_empty() {
                    outlined(p, Pos2::new(right, cy + 1.0 * k), Align2::RIGHT_CENTER, unit, unit_font.clone(), LABEL, s.bg);
                }
                outlined(p, Pos2::new(right - unit_w, cy), Align2::RIGHT_CENTER, &value, value_font.clone(), color, s.bg);
                y += ROW_H * k;
            }
        }
        model::Layout::Horizontal => {
            let cy = y + ROW_H * k / 2.0;
            let mut x = rect.left() + PAD * k;
            for (label, value, unit, color) in rows {
                let l = p.layout_no_wrap(label.to_string(), label_font.clone(), LABEL);
                outlined(p, Pos2::new(x, cy), Align2::LEFT_CENTER, label, label_font.clone(), LABEL, s.bg);
                let vx = x + l.size().x + 5.0 * k;
                let v = p.layout_no_wrap(value.clone(), value_font.clone(), color);
                outlined(p, Pos2::new(vx, cy), Align2::LEFT_CENTER, &value, value_font.clone(), color, s.bg);
                if !unit.is_empty() {
                    outlined(p, Pos2::new(vx + v.size().x + 2.0 * k, cy + 1.0 * k), Align2::LEFT_CENTER, unit, unit_font.clone(), LABEL, s.bg);
                }
                x += 104.0 * k;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Settings window
// ---------------------------------------------------------------------------

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(16))
}

fn seg<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, label) in options {
            let sel = *value == *v;
            let b = egui::Button::new(RichText::new(*label).color(if sel { DARK_ON_ACCENT } else { TEXT }).strong())
                .fill(if sel { ACCENT } else { PANEL_2 })
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(0.0, 30.0));
            if ui.add(b).clicked() {
                *value = *v;
            }
        }
    });
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, m: &Metrics) {
        ui.horizontal(|ui| {
            let tex = self.logo.get_or_insert_with(|| {
                let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("icon");
                ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba), egui::TextureOptions::LINEAR)
            });
            ui.add(egui::Image::new(&*tex).fit_to_exact_size(Vec2::splat(42.0)));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("Aditech").size(21.0).strong().color(ACCENT));
                    ui.label(RichText::new("FPS Overlay").size(21.0).strong());
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                let gpu = m.gpu_name.clone().unwrap_or_default();
                let sub = if gpu.is_empty() { crate::i18n::t("แสดง FPS, CPU, RAM, GPU ทับบนเกม").to_string() } else { crate::i18n::tf("การ์ดจอ: {0}", &[(gpu).to_string()]) };
                ui.label(RichText::new(sub).size(12.5).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker(ui);
                if !self.admin {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::t("🛡 เปิดแบบ Admin")).strong().color(DARK_ON_ACCENT)).fill(AMBER).min_size(Vec2::new(0.0, 34.0))).on_hover_text(crate::i18n::t("Windows อนุญาตให้อ่าน FPS ของเกมเฉพาะโปรแกรมที่เปิดแบบ Admin")).clicked() && hotkey::relaunch_as_admin() {
                        model::save(&self.s, &mut self.saved_json);
                        sensors::shutdown();
                        std::process::exit(0);
                    }
                } else {
                    ui.label(RichText::new("🛡 Admin").color(ACCENT).size(13.0));
                }
            });
        });
    }

    fn items_card(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("แสดงอะไรบ้าง")).size(16.0).strong());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (i, label) in [crate::i18n::t("แค่ FPS"), "FPS CPU RAM GPU", crate::i18n::t("ละเอียดทั้งหมด")].iter().enumerate() {
                    let sel = self.s.show == Show::preset(i);
                    let b = egui::Button::new(RichText::new(*label).size(12.5).color(if sel { DARK_ON_ACCENT } else { TEXT })).fill(if sel { ACCENT } else { PANEL_2 }).corner_radius(CornerRadius::same(12));
                    if ui.add(b).clicked() {
                        self.s.show = Show::preset(i);
                    }
                }
            });
            ui.add_space(6.0);
            let nv = m.gpu_temp.is_some();
            let sh = &mut self.s.show;
            let items: [(&mut bool, &str, &str); 11] = [
                (&mut sh.fps, "FPS", crate::i18n::t("เฟรมต่อวินาทีของเกมที่เล่นอยู่")),
                (&mut sh.frametime, "Frame time", crate::i18n::t("เวลาที่ใช้ต่อ 1 เฟรม (ms)")),
                (&mut sh.low1, "1% Low", crate::i18n::t("FPS ช่วงที่แย่ที่สุด บอกอาการกระตุก")),
                (&mut sh.cpu, "CPU", crate::i18n::t("การใช้ซีพียูรวม (%)")),
                (&mut sh.ram, "RAM", crate::i18n::t("แรมที่ใช้อยู่ (GB)")),
                (&mut sh.gpu, "GPU", crate::i18n::t("การใช้การ์ดจอ (%)")),
                (&mut sh.vram, "VRAM", crate::i18n::t("แรมการ์ดจอที่ใช้อยู่ (GB)")),
                (&mut sh.gpu_temp, crate::i18n::t("อุณหภูมิการ์ดจอ"), if nv { "°C" } else { crate::i18n::t("เฉพาะการ์ด NVIDIA") }),
                (&mut sh.gpu_power, crate::i18n::t("กำลังไฟการ์ดจอ"), if nv { crate::i18n::t("วัตต์") } else { crate::i18n::t("เฉพาะการ์ด NVIDIA") }),
                (&mut sh.game, crate::i18n::t("ชื่อเกม"), crate::i18n::t("ชื่อโปรแกรมที่กำลังวัด FPS")),
                (&mut sh.clock, crate::i18n::t("นาฬิกา"), crate::i18n::t("เวลาตอนนี้")),
            ];
            for (v, name, desc) in items {
                ui.horizontal(|ui| {
                    ui.checkbox(v, RichText::new(name).strong());
                    ui.label(RichText::new(desc).color(MUTED).size(12.0));
                });
            }
        });
    }

    fn preview_card(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ตัวอย่าง (ค่าจริงจากเครื่องคุณ)")).size(16.0).strong());
            ui.add_space(6.0);
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, w * 9.0 / 16.0 * 0.82), Sense::hover());
            let p = ui.painter_at(rect);
            // fake game scene: sky, sun, hills
            let sky_top = Color32::from_rgb(40, 70, 120);
            let sky_bot = Color32::from_rgb(230, 150, 110);
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(rect.left_top(), sky_top);
            mesh.colored_vertex(rect.right_top(), sky_top);
            mesh.colored_vertex(rect.right_bottom(), sky_bot);
            mesh.colored_vertex(rect.left_bottom(), sky_bot);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(mesh);
            p.circle_filled(Pos2::new(rect.left() + rect.width() * 0.68, rect.top() + rect.height() * 0.58), rect.height() * 0.12, Color32::from_rgb(255, 214, 150));
            for (i, col) in [Color32::from_rgb(50, 70, 80), Color32::from_rgb(28, 40, 48)].iter().enumerate() {
                let base = rect.bottom() - rect.height() * (0.32 - i as f32 * 0.12);
                let pts: Vec<Pos2> = (0..=24).map(|k| {
                    let x = rect.left() + rect.width() * k as f32 / 24.0;
                    Pos2::new(x, base - (k as f32 * 0.7 + i as f32 * 2.0).sin() * rect.height() * 0.06)
                }).chain([rect.right_bottom(), rect.left_bottom()]).collect();
                p.add(egui::Shape::Path(egui::epaint::PathShape { points: pts, closed: true, fill: *col, stroke: egui::epaint::PathStroke::NONE }));
            }
            p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
            if self.s.show.count() == 0 {
                p.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::t("เลือกอย่างน้อย 1 อย่างทางซ้าย"), FontId::proportional(14.0), TEXT);
                return;
            }
            // draw the overlay at preview scale
            let k = (rect.width() / 1280.0).max(0.45);
            let mut ps = self.s.clone();
            ps.scale = self.s.scale * k * 1.7;
            let size = overlay_size(&ps, m);
            let mg = 8.0;
            let min = match ps.corner {
                Corner::TopLeft => rect.left_top() + Vec2::splat(mg),
                Corner::TopRight => Pos2::new(rect.right() - size.x - mg, rect.top() + mg),
                Corner::BottomLeft => Pos2::new(rect.left() + mg, rect.bottom() - size.y - mg),
                Corner::BottomRight => rect.right_bottom() - size - Vec2::splat(mg),
            };
            draw_overlay(&p, Rect::from_min_size(min, size), &ps, m);
        });
    }

    fn look_card(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ตำแหน่งและหน้าตา")).size(16.0).strong());
            ui.add_space(4.0);
            egui::Grid::new("look").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label(RichText::new(crate::i18n::t("มุมจอ")).color(MUTED));
                seg(ui, &mut self.s.corner, &[(Corner::TopLeft, crate::i18n::t("↖ ซ้ายบน")), (Corner::TopRight, crate::i18n::t("↗ ขวาบน")), (Corner::BottomLeft, crate::i18n::t("↙ ซ้ายล่าง")), (Corner::BottomRight, crate::i18n::t("↘ ขวาล่าง"))]);
                ui.end_row();
                ui.label(RichText::new(crate::i18n::t("เรียง")).color(MUTED));
                seg(ui, &mut self.s.layout, &[(model::Layout::Vertical, crate::i18n::t("แนวตั้ง")), (model::Layout::Horizontal, crate::i18n::t("แนวนอน"))]);
                ui.end_row();
                ui.label(RichText::new(crate::i18n::t("ขนาด")).color(MUTED));
                ui.add(egui::Slider::new(&mut self.s.scale, 0.6..=2.5).fixed_decimals(1).suffix("x"));
                ui.end_row();
                ui.label(RichText::new(crate::i18n::t("พื้นหลัง")).color(MUTED));
                let mut pct = self.s.bg * 100.0;
                if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).fixed_decimals(0).suffix(crate::i18n::t("% ทึบ"))).changed() {
                    self.s.bg = pct / 100.0;
                }
                ui.end_row();
                ui.label(RichText::new(crate::i18n::t("สี")).color(MUTED));
                ui.checkbox(&mut self.s.color_values, crate::i18n::t("เปลี่ยนสีตามค่า (เขียว ดี · เหลือง พอใช้ · แดง หนัก)"));
                ui.end_row();
            });
        });
    }

    fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new(RichText::new(crate::i18n::t("เกมบังตัวเลข แก้ยังไง")).strong().size(16.0))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, ACCENT.linear_multiply(0.6))).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_max_width(560.0);
                ui.label(RichText::new(crate::i18n::t("ตัวเลขลอยทับเกมได้เมื่อเกมไม่ได้ยึดจอไว้คนเดียว ลองทีละข้อจนกว่าจะขึ้น")).color(MUTED));
                ui.add_space(8.0);
                let steps: [(&str, &str); 4] = [
                    (crate::i18n::t("ตั้งโหมดจอในเกมเป็น Borderless"), crate::i18n::t("ในเมนูตั้งค่าภาพของเกม เลือก Borderless / Windowed Fullscreen / Fullscreen Windowed (แต่ละเกมเรียกต่างกัน) เห็นภาพเต็มจอเหมือนเดิม แต่ overlay ลอยทับได้แน่นอน")),
                    (crate::i18n::t("เอาติ๊ก Disable fullscreen optimizations ออก"), crate::i18n::t("คลิกขวาที่ไฟล์ .exe ของเกม › Properties › แท็บ Compatibility › ถ้าติ๊ก “Disable fullscreen optimizations” ไว้ ให้เอาออกแล้วกด OK ทำให้เกม Fullscreen ส่วนใหญ่ยอมให้ลอยทับได้")),
                    (crate::i18n::t("Windows 11: เปิด Optimizations for windowed games"), crate::i18n::t("Settings › System › Display › Graphics › เปิด “Optimizations for windowed games” ช่วยเกม DirectX 10/11 รุ่นเก่า และมักทำให้ภาพลื่นขึ้นด้วย ถ้าเกมเก่ามาก ๆ มีปัญหาก็ปิดกลับได้")),
                    (crate::i18n::t("เกม DirectX 9 เก่าที่ยึดจอเต็มตัว"), crate::i18n::t("เกมกลุ่มนี้ไม่ยอมให้หน้าต่างไหนลอยทับเลย ทางเดียวคือเล่นแบบ Windowed")),
                ];
                for (i, (title, body)) in steps.iter().enumerate() {
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 12.0, ACCENT);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(13.0), DARK_ON_ACCENT);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(*title).strong().size(14.5));
                            ui.add(egui::Label::new(RichText::new(*body).size(13.0).color(Color32::from_rgb(200, 206, 218))).wrap());
                        });
                    });
                    ui.add_space(8.0);
                }
                ui.separator();
                ui.add(egui::Label::new(RichText::new(crate::i18n::t("หมายเหตุ: ตอนมีอะไรลอยทับเกม (รวมถึง Xbox Game Bar) Windows อาจทำให้ภาพหน่วงขึ้นราว 1 เฟรม ถ้าเล่นเกมแข่งขันจริงจัง กดปุ่มลัดซ่อน overlay ได้")).size(12.5).color(MUTED)).wrap());
                ui.add_space(6.0);
                if ui.add(egui::Button::new(RichText::new(crate::i18n::t("เข้าใจแล้ว")).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(120.0, 34.0))).clicked() {
                    self.show_help = false;
                }
            });
        if !open {
            self.show_help = false;
        }
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let on = self.s.overlay_on;
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, if on { ACCENT } else { BORDER })).corner_radius(CornerRadius::same(14)).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (label, fill, fg) = if on { (crate::i18n::t("● แสดงอยู่"), ACCENT, DARK_ON_ACCENT) } else { (crate::i18n::t("○ ซ่อนอยู่"), PANEL_2, TEXT) };
                if ui.add(egui::Button::new(RichText::new(label).size(16.0).strong().color(fg)).fill(fill).min_size(Vec2::new(140.0, 44.0)).corner_radius(CornerRadius::same(10))).clicked() {
                    self.s.overlay_on = !on;
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::t("ปุ่มลัดเปิด/ปิด:")).color(MUTED));
                        egui::ComboBox::from_id_salt("hk").selected_text(model::fkey_name(self.s.hotkey)).width(70.0).show_ui(ui, |ui| {
                            for k in 0x70u16..=0x7B {
                                ui.selectable_value(&mut self.s.hotkey, k, model::fkey_name(k));
                            }
                        });
                        if self.hotkey_failed {
                            ui.label(RichText::new(crate::i18n::t("ปุ่มนี้มีโปรแกรมอื่นใช้อยู่ ลองเปลี่ยน")).color(AMBER).size(12.5));
                        }
                    });
                    let (txt, col) = match &m.fps_state {
                        FpsState::NeedAdmin => (crate::i18n::t("FPS: ต้องกด “เปิดแบบ Admin” ก่อน ค่าอื่นแสดงได้ปกติ").to_string(), AMBER),
                        FpsState::Starting => (crate::i18n::t("FPS: กำลังเริ่ม…").to_string(), MUTED),
                        FpsState::Failed(e) => (format!("FPS: {e}"), RED),
                        FpsState::Running => match (&m.game, m.fps) {
                            (Some(g), Some(f)) => (crate::i18n::tf("กำลังวัด {0} · {1} FPS", &[(g).to_string(), format!("{:.0}", f)]), GREEN),
                            _ => (crate::i18n::t("FPS: ยังไม่เห็นเกมที่กำลังวาดภาพ").to_string(), ACCENT),
                        },
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(txt).color(col).size(13.0));
                        if matches!(m.fps_state, FpsState::Running) && !m.diag.is_empty() {
                            let copied = self.copied_at.map_or(false, |t| t.elapsed() < Duration::from_secs(2));
                            let label = if copied { crate::i18n::t("คัดลอกแล้ว ✓") } else { crate::i18n::t("คัดลอกข้อมูลแก้ปัญหา") };
                            if ui.add(egui::Button::new(RichText::new(label).size(11.5)).small()).on_hover_text(m.diag.as_str()).clicked() {
                                ui.ctx().copy_text(format!("Aditech FPS Overlay {} · admin {} · {}", env!("ADITECH_VERSION"), self.admin, m.diag));
                                self.copied_at = Some(Instant::now());
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::t("ใช้ได้ดีที่สุดกับเกมที่ตั้งจอเป็น Borderless หรือ Windowed")).color(MUTED).size(12.0));
                        if ui.add(egui::Label::new(RichText::new(crate::i18n::t("เกมบังตัวเลข? ดูวิธีแก้")).color(ACCENT).size(12.0).underline()).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.show_help = true;
                        }
                    });
                });
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Global hotkey + admin helpers
// ---------------------------------------------------------------------------

mod hotkey {
    use std::sync::mpsc::Sender;
    use std::sync::Arc;

    pub type Wake = Arc<dyn Fn() + Send + Sync>;

    #[cfg(windows)]
    pub struct Hotkey {
        tid: u32,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    #[cfg(windows)]
    pub fn start(vk: u16, tx: Sender<()>, wake: Wake) -> (Hotkey, bool) {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<(u32, bool)>();
        let handle = std::thread::spawn(move || unsafe {
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            let ok = RegisterHotKey(std::ptr::null_mut(), 1, MOD_NOREPEAT, vk as u32) != 0;
            let _ = ready_tx.send((GetCurrentThreadId(), ok));
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    let _ = tx.send(());
                    wake();
                }
            }
            UnregisterHotKey(std::ptr::null_mut(), 1);
        });
        let (tid, ok) = ready_rx.recv().unwrap_or((0, false));
        (Hotkey { tid, handle: Some(handle) }, ok)
    }

    #[cfg(windows)]
    impl Drop for Hotkey {
        fn drop(&mut self) {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(self.tid, windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT, 0, 0);
            }
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    #[cfg(windows)]
    pub fn is_admin() -> bool {
        unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
    }

    #[cfg(windows)]
    pub fn relaunch_as_admin() -> bool {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let Ok(exe) = std::env::current_exe() else { return false };
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
        let h = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
        h as isize > 32
    }

    #[cfg(not(windows))]
    pub struct Hotkey;
    #[cfg(not(windows))]
    pub fn start(_vk: u16, _tx: Sender<()>, _wake: Wake) -> (Hotkey, bool) {
        (Hotkey, true)
    }
    #[cfg(not(windows))]
    pub fn is_admin() -> bool {
        cfg!(feature = "demo")
    }
    #[cfg(not(windows))]
    pub fn relaunch_as_admin() -> bool {
        false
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

const RENDERER_ENV: &str = "ADITECH_FPSOVERLAY_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-fps-overlay-error.txt")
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
    aditech_update::start("fps", "Aditech FPS Overlay", env!("ADITECH_VERSION"));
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
            .with_inner_size([1040.0, 760.0])
            .with_min_inner_size([760.0, 560.0]),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    let result = eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    sensors::shutdown();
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

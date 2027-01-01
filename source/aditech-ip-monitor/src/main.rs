// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod monitor;

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Local;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2,
};
use monitor::{HostCfg, HostStatus, Shared};

const APP_NAME: &str = "Aditech IP Monitor";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

// ---------------------------------------------------------------------------
// Theme (same family as Aditech IP Scanner)
// ---------------------------------------------------------------------------

const BG: Color32 = Color32::from_rgb(13, 16, 22);
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
const MUTED: Color32 = Color32::from_rgb(140, 150, 170);
const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const RED_BG: Color32 = Color32::from_rgb(44, 20, 26);
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);

fn setup_style(ctx: &egui::Context) {
    crate::i18n::apply_fonts(ctx);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(14);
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
    // Always dark, even when Windows is in light mode
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(22.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.5));
    });
}

fn accent_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_owned()).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(0.0, 36.0))
}

fn plain_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_owned())).min_size(Vec2::new(0.0, 36.0))
}

fn human_duration(secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        crate::i18n::tf("{0} วินาที", &[(s).to_string()])
    } else if s < 3600 {
        crate::i18n::tf("{0} นาที", &[(s / 60).to_string()])
    } else if s < 86400 {
        crate::i18n::tf("{0} ชม. {1} นาที", &[(s / 3600).to_string(), ((s % 3600) / 60).to_string()])
    } else {
        crate::i18n::tf("{0} วัน {1} ชม.", &[(s / 86400).to_string(), ((s % 86400) / 3600).to_string()])
    }
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

struct Editor {
    id: Option<u64>,
    name: String,
    ip: String,
    error: Option<String>,
    confirm_delete: bool,
}

struct App {
    state: Shared,
    logo: Option<egui::TextureHandle>,
    editor: Option<Editor>,
    title: String,
    started: Instant,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let cfg = monitor::load_config();
        monitor::save_config(&cfg); // write defaults on first run
        let state = monitor::new_state(cfg);
        let ctx = cc.egui_ctx.clone();
        monitor::spawn(state.clone(), move || ctx.request_repaint());
        App { state, logo: None, editor: None, title: String::new(), started: Instant::now() }
    }

    fn update_cfg(&self, f: impl FnOnce(&mut monitor::Config)) {
        let mut s = self.state.lock().unwrap();
        f(&mut s.cfg);
        monitor::save_config(&s.cfg);
        s.check_now = true;
    }
}

struct Snapshot {
    hosts: Vec<(HostCfg, HostStatus)>,
    events: Vec<monitor::Event>,
    interval: u64,
    sound: bool,
    next_in: Option<Duration>,
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let snap = {
            let s = self.state.lock().unwrap();
            Snapshot {
                hosts: s.cfg.hosts.iter().map(|h| (h.clone(), s.status.get(&h.id).cloned().unwrap_or_default())).collect(),
                events: s.events.iter().take(100).cloned().collect(),
                interval: s.cfg.interval_secs,
                sound: s.cfg.sound,
                next_in: s.next_check.map(|t| t.saturating_duration_since(Instant::now())),
            }
        };
        let offline: Vec<&(HostCfg, HostStatus)> = snap.hosts.iter().filter(|(_, st)| st.online == Some(false)).collect();
        let online = snap.hosts.iter().filter(|(_, st)| st.online == Some(true)).count();

        // window title shows outages, visible in the taskbar when minimized
        let title = if offline.is_empty() { APP_NAME.to_string() } else { crate::i18n::tf("⚠ ออฟไลน์ {0} เครื่อง · {1}", &[(offline.len()).to_string(), (APP_NAME).to_string()]) };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(20)))
            .show(root, |ui| {
                self.header(ui, ctx, &snap, online, offline.len());
                ui.add_space(4.0);
                if !offline.is_empty() {
                    let pulse = ((self.started.elapsed().as_secs_f32() * 3.0).sin() * 0.5 + 0.5) * 0.5 + 0.5;
                    egui::Frame::new()
                        .fill(RED_BG)
                        .stroke(Stroke::new(1.5, RED.gamma_multiply(pulse)))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(16, 10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            let names = offline.iter().map(|(h, _)| format!("{} ({})", h.name, h.ip)).collect::<Vec<_>>().join(",  ");
                            ui.label(RichText::new(crate::i18n::tf("⚠  ออฟไลน์ {0} เครื่อง:  {1}", &[(offline.len()).to_string(), (names).to_string()])).color(RED).strong());
                        });
                    ui.add_space(4.0);
                }

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.cards(ui, &snap);
                    ui.add_space(14.0);
                    self.event_log(ui, &snap);
                });
            });

        self.editor_window(ctx, &snap);

        let fast = !offline.is_empty() || snap.hosts.iter().any(|(_, st)| st.checking);
        ctx.request_repaint_after(if fast { Duration::from_millis(60) } else { Duration::from_millis(500) });
    }
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, snap: &Snapshot, online: usize, offline: usize) {
        ui.horizontal(|ui| {
            let tex = self.logo.get_or_insert_with(|| {
                let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("icon png");
                let img = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
                ctx.load_texture("logo", img, egui::TextureOptions::LINEAR)
            });
            ui.add(egui::Image::new(&*tex).fit_to_exact_size(Vec2::splat(44.0)));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("Aditech").size(22.0).strong().color(ACCENT));
                    ui.label(RichText::new("IP Monitor").size(22.0).strong().color(TEXT));
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                let next = match snap.next_in {
                    Some(d) if d.as_secs_f32() > 0.5 => crate::i18n::tf("เช็ครอบถัดไปใน {0} วินาที", &[(d.as_secs_f32().ceil() as u64).to_string()]),
                    _ => crate::i18n::t("กำลังเช็ค…").to_string(),
                };
                ui.scope(|ui| { ui.set_max_width((ui.available_width() - 660.0).max(160.0)); ui.add(egui::Label::new(RichText::new(crate::i18n::tf("เฝ้าดู {0} เครื่อง  ·  เช็คทุก {1} วินาที  ·  {2}", &[(snap.hosts.len()).to_string(), (snap.interval).to_string(), (next).to_string()])).color(MUTED).size(13.0)).truncate()); });
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker_with(ui, 470.0);
                if ui.add(accent_button(crate::i18n::t("＋  เพิ่มเครื่อง"))).clicked() {
                    self.editor = Some(Editor { id: None, name: String::new(), ip: String::new(), error: None, confirm_delete: false });
                }
                if ui.add(plain_button(crate::i18n::t("⟳  เช็คเดี๋ยวนี้"))).clicked() {
                    self.state.lock().unwrap().check_now = true;
                }
                let mut sound = snap.sound;
                if ui.checkbox(&mut sound, crate::i18n::t("เสียงเตือน")).changed() {
                    self.update_cfg(|c| c.sound = sound);
                }
                let mut interval = snap.interval;
                egui::ComboBox::from_id_salt("interval")
                    .selected_text(crate::i18n::tf("ทุก {0} วินาที", &[(interval).to_string()]))
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for s in [2u64, 5, 10, 30, 60] {
                            ui.selectable_value(&mut interval, s, crate::i18n::tf("ทุก {0} วินาที", &[(s).to_string()]));
                        }
                    });
                if interval != snap.interval {
                    self.update_cfg(|c| c.interval_secs = interval);
                }
            });
        });

        // summary pills
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let pill = |ui: &mut egui::Ui, color: Color32, text: String| {
                egui::Frame::new()
                    .fill(color.linear_multiply(0.12))
                    .stroke(Stroke::new(1.0, color.linear_multiply(0.5)))
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 5.0, color);
                            ui.label(RichText::new(text).color(color).strong());
                        });
                    });
            };
            pill(ui, GREEN, crate::i18n::tf("ออนไลน์ {0}", &[(online).to_string()]));
            pill(ui, RED, crate::i18n::tf("ออฟไลน์ {0}", &[(offline).to_string()]));
            let pending = snap.hosts.len() - online - offline;
            if pending > 0 {
                pill(ui, MUTED, crate::i18n::tf("กำลังตรวจ {0}", &[(pending).to_string()]));
            }
        });
    }

    fn cards(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        if snap.hosts.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(crate::i18n::t("ยังไม่มีเครื่องที่เฝ้าดู")).size(18.0).color(MUTED));
                ui.label(RichText::new(crate::i18n::t("กดปุ่ม \"เพิ่มเครื่อง\" มุมขวาบนเพื่อเริ่ม")).color(MUTED));
            });
            return;
        }
        let gap = 14.0;
        let min_w = 300.0;
        let avail = ui.available_width() - 4.0;
        let cols = (((avail + gap) / (min_w + gap)).floor() as usize).clamp(1, 4);
        let card_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
        let card_h = 182.0;
        let now = Local::now();
        let pulse = (self.started.elapsed().as_secs_f32() * 3.0).sin() * 0.5 + 0.5;

        for row in snap.hosts.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (h, st) in row {
                    let (fill, border, status_color) = match st.online {
                        Some(true) => (PANEL, BORDER, GREEN),
                        Some(false) => (RED_BG, RED.gamma_multiply(0.45 + 0.55 * pulse), RED),
                        None => (PANEL, BORDER, MUTED),
                    };
                    ui.allocate_ui_with_layout(Vec2::new(card_w, card_h), Layout::top_down(Align::Min), |ui| {
                        egui::Frame::new()
                            .fill(fill)
                            .stroke(Stroke::new(if st.online == Some(false) { 2.0 } else { 1.0 }, border))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.set_width(card_w - 34.0);
                                ui.set_height(card_h - 34.0);
                                // name row
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    if st.online == Some(true) {
                                        ui.painter().circle_filled(r.center(), 7.5, status_color.linear_multiply(0.25));
                                    }
                                    ui.painter().circle_filled(r.center(), 5.5, status_color);
                                    ui.scope(|ui| { ui.set_max_width((ui.available_width() - 110.0).max(60.0)); ui.add(egui::Label::new(RichText::new(&h.name).size(18.0).strong()).truncate()); });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let edit = egui::Button::new(RichText::new(crate::i18n::t("แก้ไข")).size(12.5).color(MUTED))
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::new(1.0, BORDER))
                                            .min_size(Vec2::new(0.0, 26.0));
                                        if ui.add(edit).on_hover_text(crate::i18n::t("แก้ชื่อ / IP หรือลบเครื่องนี้")).clicked() {
                                            self.editor = Some(Editor { id: Some(h.id), name: h.name.clone(), ip: h.ip.clone(), error: None, confirm_delete: false });
                                        }
                                    });
                                });
                                ui.label(RichText::new(&h.ip).monospace().size(15.0).color(MUTED));

                                // status
                                let (status, detail) = match st.online {
                                    Some(true) => (
                                        match (st.rtt_ms, st.via) {
                                            (Some(ms), _) => crate::i18n::tf("ออนไลน์  ·  {0} ms", &[(ms).to_string()]),
                                            (None, port) if !port.is_empty() => crate::i18n::tf("ออนไลน์  ·  ไม่ตอบ ping แต่พอร์ต {0} ตอบ", &[(port).to_string()]),
                                            _ => crate::i18n::t("ออนไลน์").to_string(),
                                        },
                                        st.since.map(|t| crate::i18n::tf("ออนไลน์ต่อเนื่อง {0}  (ตั้งแต่ {1})", &[(human_duration((now - t).num_seconds())).to_string(), (t.format("%H:%M")).to_string()])),
                                    ),
                                    Some(false) => (
                                        crate::i18n::t("ออฟไลน์").to_string(),
                                        st.since.map(|t| crate::i18n::tf("หลุดมาแล้ว {0}  (ตั้งแต่ {1})", &[(human_duration((now - t).num_seconds())).to_string(), (t.format("%d/%m %H:%M")).to_string()])),
                                    ),
                                    None if st.fails > 0 => (crate::i18n::t("ไม่ตอบ… กำลังตรวจซ้ำ").to_string(), None),
                                    None => (crate::i18n::t("กำลังตรวจสอบ…").to_string(), None),
                                };
                                ui.add_space(2.0);
                                ui.label(RichText::new(status).size(16.0).strong().color(status_color));
                                ui.label(RichText::new(detail.unwrap_or_else(|| " ".into())).size(12.5).color(MUTED));

                                // history strip
                                ui.add_space(4.0);
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
                                let n = monitor::HISTORY_LEN;
                                let slot = rect.width() / n as f32;
                                let p = ui.painter();
                                let offset = n - st.history.len();
                                for i in 0..n {
                                    let x = rect.left() + i as f32 * slot;
                                    let bar = egui::Rect::from_min_size(egui::pos2(x + 1.0, rect.top()), Vec2::new((slot - 2.0).max(1.0), rect.height()));
                                    let c = if i < offset {
                                        PANEL_2
                                    } else if st.history[i - offset] {
                                        GREEN.linear_multiply(0.85)
                                    } else {
                                        RED
                                    };
                                    p.rect_filled(bar, CornerRadius::same(2), c);
                                }
                                let ok = st.history.iter().filter(|b| **b).count();
                                resp.on_hover_text(crate::i18n::tf("ผล {0} ครั้งล่าสุด (ซ้ายเก่า → ขวาใหม่)\nตอบกลับ {1} / {2} ครั้ง{3}", &[(st.history.len()).to_string(), (ok).to_string(), (st.history.len()).to_string(), (st.last_check.map(|t| crate::i18n::tf("\nเช็คล่าสุด {0}", &[(t.format("%H:%M:%S")).to_string()])).unwrap_or_default()).to_string()]));
                            });
                    });
                }
            });
            ui.add_space(gap - 8.0);
        }
    }

    fn event_log(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::t("ประวัติเหตุการณ์")).size(16.0).strong());
                    ui.label(RichText::new(crate::i18n::t("(ล่าสุดอยู่บน)")).color(MUTED).size(12.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !snap.events.is_empty() && ui.add(egui::Button::new(RichText::new(crate::i18n::t("ล้างประวัติ")).size(12.5)).min_size(Vec2::new(0.0, 26.0))).clicked() {
                            self.state.lock().unwrap().events.clear();
                        }
                    });
                });
                ui.add_space(4.0);
                if snap.events.is_empty() {
                    ui.label(RichText::new(crate::i18n::t("ยังไม่มีเครื่องหลุดหรือกลับมา")).color(MUTED));
                    return;
                }
                for e in &snap.events {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(e.time.format("%d/%m %H:%M:%S").to_string()).monospace().color(MUTED));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.5, if e.online { GREEN } else { RED });
                        ui.label(RichText::new(if e.online { crate::i18n::t("กลับมาออนไลน์") } else { crate::i18n::t("ออฟไลน์") }).strong().color(if e.online { GREEN } else { RED }));
                        ui.label(RichText::new(&e.name).strong());
                        ui.label(RichText::new(&e.ip).monospace().color(MUTED));
                    });
                }
            });
    }

    fn editor_window(&mut self, ctx: &egui::Context, snap: &Snapshot) {
        let Some(ed) = self.editor.as_mut() else { return };
        let mut close = false;
        let mut save = false;
        let mut delete = false;
        let title = if ed.id.is_some() { crate::i18n::t("แก้ไขเครื่อง") } else { crate::i18n::t("เพิ่มเครื่องที่จะเฝ้าดู") };

        // dim the background
        egui::Area::new(egui::Id::unique("dim"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let screen = ctx.content_rect();
                let resp = ui.allocate_rect(screen, Sense::click());
                ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(150));
                if resp.clicked() {
                    close = true;
                }
            });

        egui::Window::new(RichText::new(title).strong().size(17.0))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 0.0))
            .frame(egui::Frame::window(&ctx.global_style()).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                ui.label(RichText::new(crate::i18n::t("ชื่อเครื่อง")).color(MUTED));
                let name_resp = ui.add(egui::TextEdit::singleline(&mut ed.name).hint_text(crate::i18n::t("เช่น จอตารางเรือ ท่า 1")).desired_width(f32::INFINITY).min_size(Vec2::new(0.0, 34.0)));
                if ed.id.is_none() && ed.name.is_empty() && ed.ip.is_empty() {
                    name_resp.request_focus();
                }
                ui.add_space(4.0);
                ui.label(RichText::new("IP address").color(MUTED));
                let ip_resp = ui.add(egui::TextEdit::singleline(&mut ed.ip).hint_text(crate::i18n::t("เช่น 192.168.1.50")).font(FontId::monospace(15.0)).desired_width(f32::INFINITY).min_size(Vec2::new(0.0, 34.0)));
                if name_resp.changed() || ip_resp.changed() {
                    ed.error = None;
                }
                if ip_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                if let Some(err) = &ed.error {
                    ui.label(RichText::new(format!("⚠ {err}")).color(RED));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(accent_button(crate::i18n::t("บันทึก"))).clicked() {
                        save = true;
                    }
                    if ui.add(plain_button(crate::i18n::t("ยกเลิก"))).clicked() {
                        close = true;
                    }
                    if ed.id.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = if ed.confirm_delete { crate::i18n::t("กดอีกครั้งเพื่อยืนยันลบ") } else { crate::i18n::t("ลบเครื่องนี้") };
                            let b = egui::Button::new(RichText::new(label).color(RED)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, RED.linear_multiply(0.6))).min_size(Vec2::new(0.0, 36.0));
                            if ui.add(b).clicked() {
                                if ed.confirm_delete { delete = true; } else { ed.confirm_delete = true; }
                            }
                        });
                    }
                });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }

        if save {
            let name = ed.name.trim().to_string();
            let ip = ed.ip.trim().to_string();
            let dup = snap.hosts.iter().any(|(h, _)| h.ip == ip && Some(h.id) != ed.id);
            ed.error = if ip.parse::<Ipv4Addr>().is_err() {
                Some(crate::i18n::t("IP ไม่ถูกต้อง (ตัวอย่าง: 192.168.1.50)").into())
            } else if dup {
                Some(crate::i18n::t("IP นี้อยู่ในรายการแล้ว").into())
            } else {
                None
            };
            if ed.error.is_none() {
                let name = if name.is_empty() { ip.clone() } else { name };
                let id = ed.id;
                let mut s = self.state.lock().unwrap();
                match id {
                    Some(id) => {
                        if let Some(h) = s.cfg.hosts.iter_mut().find(|h| h.id == id) {
                            let ip_changed = h.ip != ip;
                            h.name = name;
                            h.ip = ip;
                            if ip_changed {
                                s.status.remove(&id);
                            }
                        }
                    }
                    None => {
                        let next = s.cfg.hosts.iter().map(|h| h.id).max().unwrap_or(0) + 1;
                        s.cfg.hosts.push(HostCfg { id: next, name, ip });
                    }
                }
                monitor::save_config(&s.cfg);
                s.check_now = true;
                close = true;
            }
        }
        if delete {
            if let Some(id) = ed.id {
                let mut s = self.state.lock().unwrap();
                s.cfg.hosts.retain(|h| h.id != id);
                s.status.remove(&id);
                monitor::save_config(&s.cfg);
            }
            close = true;
        }
        if close {
            self.editor = None;
        }
    }
}

// ---------------------------------------------------------------------------
// Startup: OpenGL first, then wgpu (DirectX 12 / Vulkan, with Windows' software fallback),
// then a message box — never vanish silently.
// ---------------------------------------------------------------------------

const RENDERER_ENV: &str = "ADITECH_IPMON_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-ip-monitor-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{}] {msg}", Local::now().format("%Y-%m-%d %H:%M:%S"));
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
    aditech_update::start("monitor", "Aditech IP Monitor", env!("ADITECH_VERSION"));
    i18n::init();
    let use_glow = !(std::env::var(RENDERER_ENV).map(|v| v == "wgpu").unwrap_or(false) || std::env::args().any(|a| a == "--dx"));

    std::panic::set_hook(Box::new(move |info| {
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
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([700.0, 500.0]),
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
    // make sure background checks and ping processes never keep the app alive after closing
    std::process::exit(0);
}

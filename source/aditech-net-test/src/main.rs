// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod net;
#[cfg(feature = "demo")]
mod demo;

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Pos2, RichText, Sense, Stroke, Vec2};
use net::{Grade, Phase, Shared};

const APP_NAME: &str = "Aditech Net Test";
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
const UPLOAD: Color32 = Color32::from_rgb(167, 139, 250);
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);
const SERIES: [Color32; 6] = [
    Color32::from_rgb(45, 212, 191),
    Color32::from_rgb(96, 165, 250),
    Color32::from_rgb(251, 191, 36),
    Color32::from_rgb(244, 114, 182),
    Color32::from_rgb(167, 139, 250),
    Color32::from_rgb(163, 230, 53),
];

fn grade_color(g: Grade) -> Color32 {
    match g {
        Grade::Great => GREEN,
        Grade::Ok => AMBER,
        Grade::Poor => RED,
        Grade::Unknown => MUTED,
    }
}

fn ms_color(ms: f32) -> Color32 {
    if ms < 40.0 { GREEN } else if ms < 100.0 { AMBER } else { RED }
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

fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18))
}

struct App {
    state: Shared,
    logo: Option<egui::TextureHandle>,
    wake: Arc<dyn Fn() + Send + Sync>,
    new_name: String,
    new_host: String,
    window_secs: usize,
    toast: Option<(String, Instant)>,
    started: Option<Instant>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
        #[cfg(feature = "demo")]
        let state = demo::state();
        #[cfg(not(feature = "demo"))]
        let state = {
            let s = net::new_state();
            let ids: Vec<u64> = s.lock().unwrap().targets.iter().map(|t| t.id).collect();
            for id in ids {
                net::spawn_pinger(s.clone(), id, wake.clone());
            }
            net::fetch_server_info_async(s.clone(), wake.clone());
            s
        };
        App { state, logo: None, wake, new_name: String::new(), new_host: String::new(), window_secs: 60, toast: None, started: None }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(20))).show(root, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.header(ui, ctx);
                ui.add_space(8.0);
                let w = ui.available_width();
                if w > 980.0 {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let left = (w - 14.0) * 0.58;
                        ui.allocate_ui_with_layout(Vec2::new(left, 0.0), Layout::top_down(Align::Min), |ui| self.speed_card(ui));
                        ui.allocate_ui_with_layout(Vec2::new(w - 14.0 - left, 0.0), Layout::top_down(Align::Min), |ui| self.verdict_card(ui));
                    });
                } else {
                    self.speed_card(ui);
                    ui.add_space(10.0);
                    self.verdict_card(ui);
                }
                ui.add_space(14.0);
                self.ping_card(ui, ctx);
            });
        });
        if let Some((msg, t)) = &self.toast {
            if t.elapsed() < Duration::from_secs(2) {
                egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                    egui::Frame::new().fill(ACCENT).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 9)).show(ui, |ui| {
                        ui.label(RichText::new(format!("✔ {msg}")).color(DARK_ON_ACCENT).strong());
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.toast = None;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let server = self.state.lock().unwrap().server.clone();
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
                    ui.label(RichText::new("Net Test").size(22.0).strong().color(TEXT));
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                let sub = match &server {
                    Some(s) => {
                        let srv = [s.city.as_str(), &if s.colo.is_empty() { String::new() } else { format!("({})", s.colo) }].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" ");
                        let mut parts = Vec::new();
                        if !s.isp.is_empty() { parts.push(crate::i18n::tf("ผู้ให้บริการ: {0}", &[(s.isp).to_string()])); }
                        parts.push(crate::i18n::tf("เซิร์ฟเวอร์ทดสอบ: Cloudflare {0}", &[(srv).to_string()]));
                        parts.join("  ·  ")
                    }
                    None => crate::i18n::t("วัดความเร็วเน็ตและ ping แบบสด").to_string(),
                };
                ui.label(RichText::new(sub).color(MUTED).size(13.0));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker(ui);
                if ui.add(egui::Button::new(crate::i18n::t("คัดลอกผล")).min_size(Vec2::new(0.0, 34.0))).on_hover_text(crate::i18n::t("คัดลอกผลทดสอบไปแปะในแชท")).clicked() {
                    let text = summary_text(&self.state);
                    ctx.copy_text(text);
                    self.toast = Some((crate::i18n::t("คัดลอกผลแล้ว").into(), Instant::now()));
                }
            });
        });
    }

    fn speed_card(&mut self, ui: &mut egui::Ui) {
        let sp = self.state.lock().unwrap().speed.clone();
        let running = matches!(sp.phase, Phase::Latency | Phase::Download | Phase::Upload);
        if running {
            if self.started.is_none() {
                self.started = Some(Instant::now());
            }
            ui.ctx().request_repaint(); // keep spinners moving
        } else {
            self.started = None;
        }
        let t = ui.input(|i| i.time) as f32;
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("ความเร็วอินเทอร์เน็ต")).size(17.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        let label = match sp.phase {
                            Phase::Latency => crate::i18n::t("กำลังวัด ping…"),
                            Phase::Download => crate::i18n::t("กำลังวัด Download…"),
                            _ => crate::i18n::t("กำลังวัด Upload…"),
                        };
                        egui::Frame::new().fill(PANEL_2).stroke(Stroke::new(1.0, ACCENT.linear_multiply(0.5 + 0.3 * (t * 3.0).sin()))).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                            ui.set_min_width(142.0);
                            ui.horizontal(|ui| {
                                // parent is right-to-left, so add in reverse to show spinner first
                                ui.label(RichText::new(label).strong().color(ACCENT));
                                ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
                            });
                        });
                    } else {
                        let label = if matches!(sp.phase, Phase::Idle) { crate::i18n::t("▶  เริ่มวัดความเร็ว") } else { crate::i18n::t("⟳  วัดอีกครั้ง") };
                        let b = egui::Button::new(RichText::new(label).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(170.0, 40.0));
                        if ui.add(b).clicked() {
                            net::start_speed_test(self.state.clone(), self.wake.clone());
                            self.started = Some(Instant::now());
                        }
                    }
                });
            });
            ui.add_space(8.0);
            // live value of the metric being measured right now
            let live_now = |upload: bool| sp.live.iter().rev().find(|x| x.1 == upload).map(|x| fmt_mbps(x.0));
            ui.columns(4, |c| {
                let dl_active = sp.phase == Phase::Download;
                let ul_active = sp.phase == Phase::Upload;
                let items = [
                    ("Download", sp.download_mbps.map(fmt_mbps).or_else(|| if dl_active { live_now(false) } else { None }), "Mbps", ACCENT, dl_active),
                    ("Upload", sp.upload_mbps.map(fmt_mbps).or_else(|| if ul_active { live_now(true) } else { None }), "Mbps", UPLOAD, ul_active),
                    (crate::i18n::t("Ping ปกติ"), sp.idle_ms.map(|v| format!("{v:.0}")), "ms", sp.idle_ms.map(ms_color).unwrap_or(ACCENT), sp.phase == Phase::Latency),
                    (crate::i18n::t("Ping ตอนใช้งานหนัก"), sp.loaded_ms.map(|v| format!("{v:.0}")), "ms", sp.loaded_ms.map(|l| if l - sp.idle_ms.unwrap_or(l) > 100.0 { RED } else if l - sp.idle_ms.unwrap_or(l) > 30.0 { AMBER } else { GREEN }).unwrap_or(MUTED), dl_active),
                ];
                for (ui, (label, val, unit, color, active)) in c.iter_mut().zip(items) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new(label).color(if active { color } else { MUTED }).size(12.5));
                        if active {
                            ui.add(egui::Spinner::new().size(11.0).color(color));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        match val {
                            Some(v) => {
                                let c = if active { color.linear_multiply(0.75 + 0.25 * (t * 4.0).sin()) } else { color };
                                ui.label(RichText::new(v).size(34.0).strong().color(c));
                            }
                            None if active => {
                                // three bouncing dots while waiting for the first number
                                let (r, _) = ui.allocate_exact_size(Vec2::new(60.0, 44.0), Sense::hover());
                                for k in 0..3 {
                                    let ph = t * 5.0 - k as f32 * 0.7;
                                    let y = r.center().y - 5.0 * ph.sin().max(0.0);
                                    ui.painter().circle_filled(egui::pos2(r.left() + 10.0 + k as f32 * 18.0, y), 5.0, color.linear_multiply(0.5 + 0.5 * ph.sin().max(0.0)));
                                }
                            }
                            None => {
                                ui.label(RichText::new("-").size(34.0).strong().color(MUTED));
                            }
                        }
                        ui.label(RichText::new(unit).color(MUTED).size(13.0));
                    });
                }
            });
            // live throughput graph
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 70.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(17, 20, 27));
            if !sp.live.is_empty() {
                let max = sp.live.iter().map(|x| x.0).fold(1.0f32, f32::max) * 1.15;
                let n = sp.live.len().max(2) as f32;
                let total_slots = 92.0f32.max(n); // ~18 s of 200 ms samples
                let step = rect.width() / total_slots;
                for (series_upload, color) in [(false, ACCENT), (true, UPLOAD)] {
                    let pts: Vec<Pos2> = sp.live.iter().enumerate().filter(|(_, s)| s.1 == series_upload)
                        .map(|(i, s)| egui::pos2(rect.left() + i as f32 * step, rect.bottom() - 6.0 - (s.0 / max) * (rect.height() - 12.0)))
                        .collect();
                    if pts.len() >= 2 {
                        for w in pts.windows(2) {
                            p.add(egui::Shape::convex_polygon(vec![w[0], w[1], egui::pos2(w[1].x, rect.bottom()), egui::pos2(w[0].x, rect.bottom())], color.linear_multiply(0.12), Stroke::NONE));
                        }
                        let last = *pts.last().unwrap();
                        p.add(egui::Shape::line(pts, Stroke::new(2.0, color)));
                        if running && (series_upload == (sp.phase == Phase::Upload)) {
                            // pulsing head on the line being drawn
                            let pulse = (t * 4.0).sin() * 0.5 + 0.5;
                            p.circle_filled(last, 4.0 + 5.0 * pulse, color.linear_multiply(0.25 * (1.0 - pulse) + 0.05));
                            p.circle_filled(last, 3.5, color);
                        }
                    }
                }
            } else if running {
                // radar-style rings while measuring ping
                let c = rect.center() - Vec2::new(110.0, 0.0);
                for k in 0..3 {
                    let ph = (t * 0.8 + k as f32 / 3.0).fract();
                    p.circle_stroke(c, 6.0 + ph * 26.0, Stroke::new(2.0, ACCENT.linear_multiply(1.0 - ph)));
                }
                p.circle_filled(c, 5.0, ACCENT);
                p.text(c + Vec2::new(40.0, 0.0), Align2::LEFT_CENTER, crate::i18n::t("กำลังส่งสัญญาณไปเซิร์ฟเวอร์ทดสอบ…"), FontId::proportional(13.0), TEXT);
            } else {
                p.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::t("กด \"เริ่มวัดความเร็ว\" ใช้เวลาประมาณ 20 วินาที"), FontId::proportional(13.0), MUTED);
            }
            // progress bar with a moving shine while running
            let track = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 4.0), rect.max);
            if running {
                p.rect_filled(track, CornerRadius::same(2), Color32::from_rgb(32, 37, 48));
            }
            let mut bar = track;
            bar.set_width(track.width() * sp.progress.clamp(0.0, 1.0));
            p.rect_filled(bar, CornerRadius::same(2), ACCENT);
            if running && bar.width() > 20.0 {
                let x = bar.left() + (t * 0.6).fract() * bar.width();
                let shine = egui::Rect::from_center_size(egui::pos2(x, bar.center().y), Vec2::new(28.0, bar.height()));
                p.with_clip_rect(bar).rect_filled(shine, CornerRadius::same(2), Color32::from_white_alpha(110));
            }
            match sp.phase {
                Phase::Failed => {
                    ui.label(RichText::new(format!("⚠ {}", sp.error.unwrap_or_default())).color(RED));
                }
                Phase::Done => {
                    ui.label(RichText::new(crate::i18n::tf("วัดเสร็จเมื่อ {0}  ·  ใช้ 4 การเชื่อมต่อพร้อมกัน ผลอาจต่างจากแอปอื่นเล็กน้อยตามเซิร์ฟเวอร์ที่ใช้", &[(sp.finished_at.unwrap_or_default()).to_string()])).color(MUTED).size(12.0));
                }
                Phase::Idle => {
                    ui.label(RichText::new(crate::i18n::t("ระหว่างวัด ควรปิดการโหลดไฟล์หรือดูวิดีโอในเครื่องอื่นก่อน ผลจะตรงกว่า")).color(MUTED).size(12.0));
                }
                _ => {
                    let step = match sp.phase { Phase::Latency => crate::i18n::t("ขั้นที่ 1/3 วัด ping"), Phase::Download => crate::i18n::t("ขั้นที่ 2/3 วัด Download"), _ => crate::i18n::t("ขั้นที่ 3/3 วัด Upload") };
                    let secs = self.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(step).color(ACCENT).size(12.5).strong());
                        ui.label(RichText::new(crate::i18n::tf("·  {0}%  ·  ผ่านไป {1} วินาที  ·  กรุณารอสักครู่ อย่าเพิ่งปิดโปรแกรม", &[format!("{:.0}", sp.progress * 100.0), (secs).to_string()])).color(MUTED).size(12.5));
                    });
                }
            }
        });
    }

    fn verdict_card(&mut self, ui: &mut egui::Ui) {
        let v = net::verdict(&self.state.lock().unwrap());
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("เน็ตตอนนี้เหมาะกับอะไร")).size(17.0).strong());
            ui.add_space(6.0);
            for (name, g, detail) in &v.items {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    let c = grade_color(*g);
                    ui.painter().circle_filled(r.center(), 10.0, c.linear_multiply(0.18));
                    let mark = match g { Grade::Great => "✔", Grade::Ok => "~", Grade::Poor => "✘", Grade::Unknown => "…" };
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, mark, FontId::proportional(13.0), c);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new(*name).strong());
                        ui.label(RichText::new(detail).color(MUTED).size(12.5));
                    });
                });
                ui.add_space(2.0);
            }
            if !v.diagnosis.is_empty() {
                ui.separator();
                for (g, text) in &v.diagnosis {
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 18.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, grade_color(*g));
                        ui.add(egui::Label::new(RichText::new(text).size(13.0)).wrap());
                    });
                }
            }
        });
    }

    fn ping_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let targets = self.state.lock().unwrap().targets.clone();
        let win = self.window_secs;
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Ping แบบสด")).size(17.0).strong());
                ui.label(RichText::new(crate::i18n::t("ส่งทุก 1 วินาที")).color(MUTED).size(12.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (secs, label) in [(300usize, crate::i18n::t("5 นาที")), (120, crate::i18n::t("2 นาที")), (60, crate::i18n::t("1 นาที"))] {
                        let sel = self.window_secs == secs;
                        let b = egui::Button::new(RichText::new(label).size(12.5).color(if sel { DARK_ON_ACCENT } else { TEXT })).fill(if sel { ACCENT } else { PANEL_2 }).corner_radius(CornerRadius::same(14));
                        if ui.add(b).clicked() {
                            self.window_secs = secs;
                        }
                    }
                    ui.label(RichText::new(crate::i18n::t("ช่วงเวลา")).color(MUTED).size(12.5));
                });
            });
            ui.add_space(6.0);

            // graph
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 220.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(17, 20, 27));
            let plot = egui::Rect::from_min_max(rect.min + Vec2::new(44.0, 10.0), rect.max - Vec2::new(10.0, 22.0));
            let visible: Vec<(usize, &net::Target)> = targets.iter().enumerate().filter(|(_, t)| t.visible).collect();
            let max_seen = visible.iter().flat_map(|(_, t)| t.samples.iter().rev().take(win).flatten().cloned()).fold(0.0f32, f32::max);
            let top = nice_ceiling((max_seen * 1.2).max(20.0));
            for i in 0..=4 {
                let v = top * i as f32 / 4.0;
                let y = plot.bottom() - plot.height() * i as f32 / 4.0;
                p.line_segment([egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], Stroke::new(1.0, Color32::from_rgb(32, 37, 48)));
                p.text(egui::pos2(plot.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{v:.0}"), FontId::monospace(11.0), MUTED);
            }
            p.text(egui::pos2(plot.left() + 6.0, plot.top() + 2.0), Align2::LEFT_TOP, "ms", FontId::proportional(11.0), MUTED);
            p.text(egui::pos2(plot.left(), rect.bottom() - 10.0), Align2::LEFT_CENTER, crate::i18n::tf("{0} วินาทีที่แล้ว", &[(win).to_string()]), FontId::proportional(11.0), MUTED);
            p.text(egui::pos2(plot.right(), rect.bottom() - 10.0), Align2::RIGHT_CENTER, crate::i18n::t("ตอนนี้"), FontId::proportional(11.0), MUTED);
            let step = plot.width() / (win as f32 - 1.0);
            let mut busy_label: Option<Pos2> = None;
            // shade the seconds when our own speed test was loading the line
            if let Some((_, t)) = targets.iter().enumerate().filter(|(_, t)| !t.busy.is_empty()).max_by_key(|(_, t)| t.busy.len()) {
                let n = t.busy.len().min(win);
                let start = t.busy.len() - n;
                let mut k = 0;
                let flags: Vec<bool> = t.busy.iter().skip(start).cloned().collect();
                let mut labeled = false;
                let _ = &mut busy_label;
                while k < flags.len() {
                    if flags[k] {
                        let s0 = k;
                        while k < flags.len() && flags[k] { k += 1; }
                        let x0 = (plot.right() - (n - 1 - s0) as f32 * step - step / 2.0).max(plot.left());
                        let x1 = (plot.right() - (n - k) as f32 * step + step / 2.0).min(plot.right());
                        let r = egui::Rect::from_min_max(egui::pos2(x0, plot.top()), egui::pos2(x1, plot.bottom()));
                        p.rect_filled(r, CornerRadius::ZERO, UPLOAD.linear_multiply(0.16));
                        p.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, UPLOAD.linear_multiply(0.5)));
                        p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, UPLOAD.linear_multiply(0.5)));
                        if !labeled && r.width() > 70.0 {
                            busy_label = Some(egui::pos2(r.center().x, plot.top() + 6.0));
                            labeled = true;
                        }
                    } else {
                        k += 1;
                    }
                }
            }
            for (idx, t) in &visible {
                let color = SERIES[*idx % SERIES.len()];
                let n = t.samples.len().min(win);
                let start = t.samples.len() - n;
                let mut seg: Vec<Pos2> = Vec::new();
                for (k, s) in t.samples.iter().skip(start).enumerate() {
                    let x = plot.right() - (n - 1 - k) as f32 * step;
                    match s {
                        Some(ms) => seg.push(egui::pos2(x, plot.bottom() - (ms / top).min(1.0) * plot.height())),
                        None => {
                            if seg.len() >= 2 { p.add(egui::Shape::line(std::mem::take(&mut seg), Stroke::new(2.0, color))); } else { seg.clear(); }
                            // lost packet marker
                            p.line_segment([egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())], Stroke::new(1.5, RED.linear_multiply(0.55)));
                        }
                    }
                }
                if seg.len() >= 2 {
                    p.add(egui::Shape::line(seg, Stroke::new(2.0, color)));
                } else if let Some(pt) = seg.first() {
                    p.circle_filled(*pt, 2.5, color);
                }
            }
            if let Some(pos) = busy_label {
                let r = egui::Rect::from_center_size(pos + Vec2::new(0.0, 15.0), Vec2::new(112.0, 34.0));
                p.rect_filled(r, CornerRadius::same(6), Color32::from_rgb(28, 24, 44));
                p.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, UPLOAD.linear_multiply(0.6)), egui::StrokeKind::Inside);
                p.text(egui::pos2(r.center().x, r.top() + 4.0), Align2::CENTER_TOP, crate::i18n::t("ช่วงวัดความเร็ว"), FontId::proportional(11.5), UPLOAD);
                p.text(egui::pos2(r.center().x, r.top() + 18.0), Align2::CENTER_TOP, crate::i18n::t("ไม่นับในสถิติ"), FontId::proportional(10.5), MUTED);
            }
            if visible.iter().all(|(_, t)| t.samples.is_empty()) {
                let t = ui.input(|i| i.time) as f32;
                let c = plot.center() - Vec2::new(70.0, 0.0);
                for k in 0..3 {
                    let ph = (t * 0.8 + k as f32 / 3.0).fract();
                    p.circle_stroke(c, 5.0 + ph * 22.0, Stroke::new(2.0, ACCENT.linear_multiply(1.0 - ph)));
                }
                p.circle_filled(c, 4.0, ACCENT);
                p.text(c + Vec2::new(34.0, 0.0), Align2::LEFT_CENTER, crate::i18n::t("กำลังเริ่มวัด ping…"), FontId::proportional(13.0), TEXT);
                ctx.request_repaint();
            }

            // table
            ui.add_space(8.0);
            let cols = [0.30f32, 0.12, 0.12, 0.11, 0.11, 0.11, 0.13];
            let total_w = ui.available_width();
            let header = [crate::i18n::t("ปลายทาง"), crate::i18n::t("ตอนนี้"), crate::i18n::t("เฉลี่ย"), crate::i18n::t("ต่ำสุด"), crate::i18n::t("สูงสุด"), "Jitter", crate::i18n::t("หลุด")];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, h) in header.iter().enumerate() {
                    ui.allocate_ui_with_layout(Vec2::new(total_w * cols[i], 18.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(total_w * cols[i]);
                        ui.label(RichText::new(*h).color(MUTED).size(12.5));
                    });
                }
            });
            let mut remove: Option<u64> = None;
            let mut toggle: Option<u64> = None;
            for (idx, t) in targets.iter().enumerate() {
                let s = t.stats(win);
                let color = SERIES[idx % SERIES.len()];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(Vec2::new(total_w * cols[0], 30.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(total_w * cols[0]);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                        if t.visible { ui.painter().circle_filled(r.center(), 6.0, color); } else { ui.painter().circle_stroke(r.center(), 5.5, Stroke::new(1.5, color)); }
                        if resp.on_hover_text(crate::i18n::t("ซ่อน / แสดงเส้นในกราฟ")).clicked() { toggle = Some(t.id); }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(t.label()).strong());
                            let sub = match (&t.error, t.addr) {
                                (Some(e), _) => e.clone(),
                                (None, Some(a)) if a.to_string() != t.host => format!("{} ({a})", t.host),
                                _ => t.host.clone(),
                            };
                            ui.label(RichText::new(sub).color(if t.error.is_some() { RED } else { MUTED }).size(11.5));
                        });
                        if !t.builtin && ui.add(egui::Button::new(RichText::new(crate::i18n::t("ลบ")).size(11.5).color(MUTED)).fill(Color32::TRANSPARENT).min_size(Vec2::new(0.0, 22.0))).clicked() {
                            remove = Some(t.id);
                        }
                    });
                    let cell = |ui: &mut egui::Ui, w: f32, text: String, color: Color32| {
                        ui.allocate_ui_with_layout(Vec2::new(w, 30.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(w);
                            ui.label(RichText::new(text).monospace().size(13.5).color(color));
                        });
                    };
                    let fmt = |v: Option<f32>| v.map(|x| if x < 10.0 { format!("{x:.1}") } else { format!("{x:.0}") }).unwrap_or_else(|| "—".into());
                    let now_txt = match (s.count, s.now) { (0, _) => "—".to_string(), (_, None) => crate::i18n::t("หลุด").to_string(), (_, Some(v)) => fmt(Some(v)) };
                    cell(ui, total_w * cols[1], now_txt, s.now.map(ms_color).unwrap_or(if s.count > 0 { RED } else { MUTED }));
                    cell(ui, total_w * cols[2], fmt(s.avg), s.avg.map(ms_color).unwrap_or(MUTED));
                    cell(ui, total_w * cols[3], fmt(s.min), TEXT);
                    cell(ui, total_w * cols[4], fmt(s.max), TEXT);
                    cell(ui, total_w * cols[5], fmt(s.jitter), s.jitter.map(|j| if j < 10.0 { GREEN } else if j < 25.0 { AMBER } else { RED }).unwrap_or(MUTED));
                    cell(ui, total_w * cols[6], if s.count == 0 { "—".into() } else { format!("{:.0}%", s.loss) }, if s.loss >= 2.0 { RED } else if s.loss > 0.0 { AMBER } else { GREEN });
                });
            }
            if let Some(id) = toggle {
                let mut st = self.state.lock().unwrap();
                if let Some(t) = st.targets.iter_mut().find(|t| t.id == id) { t.visible = !t.visible; }
            }
            if let Some(id) = remove {
                let mut st = self.state.lock().unwrap();
                st.targets.retain(|t| t.id != id);
                net::save_custom(&st.targets);
            }

            // add target
            ui.add_space(6.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("เพิ่มปลายทาง")).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text(crate::i18n::t("ชื่อ เช่น เซิร์ฟเกม")).desired_width(170.0));
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_host).hint_text(crate::i18n::t("IP หรือโดเมน เช่น 203.0.113.10")).desired_width(230.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let can = !self.new_host.trim().is_empty() && targets.len() < 6;
                if (ui.add_enabled(can, egui::Button::new(RichText::new(crate::i18n::t("＋ เพิ่ม")).strong().color(DARK_ON_ACCENT)).fill(ACCENT)).clicked() || enter) && can {
                    let host = self.new_host.trim().to_string();
                    let name = if self.new_name.trim().is_empty() { host.clone() } else { self.new_name.trim().to_string() };
                    let id = {
                        let mut st = self.state.lock().unwrap();
                        let id = st.next_id;
                        st.next_id += 1;
                        st.targets.push(net::Target::new(id, &name, &host, false));
                        net::save_custom(&st.targets);
                        id
                    };
                    #[cfg(not(feature = "demo"))]
                    net::spawn_pinger(self.state.clone(), id, self.wake.clone());
                    let _ = id;
                    self.new_name.clear();
                    self.new_host.clear();
                    self.toast = Some((crate::i18n::tf("เพิ่ม {0} แล้ว", &[(name).to_string()]), Instant::now()));
                }
                if targets.len() >= 6 {
                    ui.label(RichText::new(crate::i18n::t("ได้สูงสุด 6 ปลายทาง")).color(MUTED).size(12.0));
                }
            });
            let _ = ctx;
        });
    }
}

fn fmt_mbps(v: f32) -> String {
    if v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}

fn nice_ceiling(v: f32) -> f32 {
    for step in [20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0] {
        if v <= step { return step; }
    }
    (v / 1000.0).ceil() * 1000.0
}

fn summary_text(state: &Shared) -> String {
    let st = state.lock().unwrap();
    let sp = &st.speed;
    let mut o = String::from(crate::i18n::t("ผลทดสอบเน็ต (Aditech Net Test)\n"));
    if let Some(s) = &st.server {
        if !s.isp.is_empty() { o.push_str(&crate::i18n::tf("• ผู้ให้บริการ: {0}\n", &[(s.isp).to_string()])); }
    }
    if let Some(d) = sp.download_mbps { o.push_str(&format!("• Download: {} Mbps\n", fmt_mbps(d))); }
    if let Some(u) = sp.upload_mbps { o.push_str(&format!("• Upload: {} Mbps\n", fmt_mbps(u))); }
    if let Some(p) = sp.idle_ms { o.push_str(&format!("• Ping: {p:.0} ms")); if let Some(l) = sp.loaded_ms { o.push_str(&crate::i18n::tf(" (ตอนใช้งานหนัก {0} ms)", &[format!("{:.0}", l)])); } o.push('\n'); }
    for t in &st.targets {
        let s = t.stats(60);
        if let Some(a) = s.avg {
            o.push_str(&crate::i18n::tf("• {0}: เฉลี่ย {1} ms, jitter {2} ms, หลุด {3}%\n", &[t.label(), format!("{:.0}", a), format!("{:.0}", s.jitter.unwrap_or(0.0)), format!("{:.0}", s.loss)]));
        }
    }
    o
}

// ---------------------------------------------------------------------------
// Startup: OpenGL first, then wgpu, then a message box.
// ---------------------------------------------------------------------------

const RENDERER_ENV: &str = "ADITECH_NETTEST_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-net-test-error.txt")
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
    aditech_update::start("net", "Aditech Net Test", env!("ADITECH_VERSION"));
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
            .with_inner_size([1180.0, 820.0])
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

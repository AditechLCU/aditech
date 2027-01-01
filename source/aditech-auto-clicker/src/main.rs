// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod model;
mod platform;
mod runner;

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2};
use model::{ActKind, Btn, Ev, Point, Settings};
use platform::HotEv;
use runner::{Job, Status};

const APP_NAME: &str = "Aditech Auto Clicker";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

const BG: Color32 = Color32::from_rgb(13, 16, 22);
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
const MUTED: Color32 = Color32::from_rgb(140, 150, 170);
const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const REC: Color32 = Color32::from_rgb(244, 63, 94);
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);

const TABS: [&str; 4] = ["คลิกซ้ำ", "หลายจุด", "มาโคร (อัด/เล่นซ้ำ)", "ตั้งค่า"];

struct App {
    s: Settings,
    saved_json: String,
    last_save: Instant,
    status: Arc<Status>,
    wake: platform::Wake,
    hot_rx: Receiver<HotEv>,
    hot_tx: Sender<HotEv>,
    hotkeys: Option<platform::Hotkeys>,
    hot_failed: Vec<u16>,
    hot_keys_now: (u16, u16, u16),
    recorder: Option<platform::Recorder>,
    rec_error: Option<String>,
    /// which job the running thread is doing (tab index)
    running_tab: usize,
    capturing_key: bool,
    picking_fixed: bool,
    logo: Option<egui::TextureHandle>,
    admin: bool,
    toast: Option<(String, Instant)>,
    applied_on_top: Option<bool>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let wake: platform::Wake = Arc::new(move || ctx.request_repaint());
        #[cfg(feature = "demo")]
        let s = demo_settings();
        #[cfg(not(feature = "demo"))]
        let s = model::load();
        let (hot_tx, hot_rx) = std::sync::mpsc::channel();
        let mut app = App {
            saved_json: serde_json::to_string_pretty(&s).unwrap_or_default(),
            s,
            last_save: Instant::now(),
            status: Arc::new(Status::default()),
            wake,
            hot_rx,
            hot_tx,
            hotkeys: None,
            hot_failed: vec![],
            hot_keys_now: (0, 0, 0),
            recorder: None,
            rec_error: None,
            running_tab: 0,
            capturing_key: false,
            picking_fixed: false,
            logo: None,
            admin: platform::is_admin(),
            toast: None,
            applied_on_top: None,
        };
        app.ensure_hotkeys();
        app
    }

    fn ensure_hotkeys(&mut self) {
        let want = (self.s.hk_run, self.s.hk_record, self.s.hk_pick);
        if self.hotkeys.is_some() && self.hot_keys_now == want {
            return;
        }
        self.hotkeys = None; // unregister the old ones first
        let (h, failed) = platform::start_hotkeys([(HotEv::Run, want.0), (HotEv::Record, want.1), (HotEv::Pick, want.2)], self.hot_tx.clone(), self.wake.clone());
        self.hotkeys = Some(h);
        self.hot_failed = failed;
        self.hot_keys_now = want;
    }

    fn running(&self) -> bool {
        self.status.running.load(Ordering::SeqCst)
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    /// Start or stop the job of the current tab.
    fn toggle_run(&mut self, from_hotkey: bool) {
        if self.running() {
            self.status.stop.store(true, Ordering::SeqCst);
            return;
        }
        if self.recorder.is_some() {
            return;
        }
        let tab = if self.s.tab == 3 { 0 } else { self.s.tab };
        let job = match tab {
            0 => {
                if self.s.simple.kind == ActKind::Key && self.s.simple.key.is_none() {
                    self.s.tab = 0;
                    self.toast(crate::i18n::t("เลือกปุ่มคีย์บอร์ดก่อน"));
                    return;
                }
                Job::Simple(self.s.simple.clone())
            }
            1 => {
                if self.s.sequence.points.is_empty() {
                    self.toast(crate::i18n::tf("ยังไม่มีจุด กด {0} ตรงจุดที่ต้องการเพื่อเพิ่ม", &[(model::fkey_name(self.s.hk_pick)).to_string()]));
                    return;
                }
                Job::Sequence(self.s.sequence.clone())
            }
            _ => {
                if self.s.mac.events.is_empty() {
                    self.toast(crate::i18n::tf("ยังไม่มีมาโคร กด {0} เพื่อเริ่มอัด", &[(model::fkey_name(self.s.hk_record)).to_string()]));
                    return;
                }
                Job::Macro { mac: self.s.mac.clone(), speed: self.s.mac_speed, forever: self.s.mac_forever, loops: self.s.mac_loops }
            }
        };
        self.running_tab = tab;
        // Started with the mouse on our own button: give 3 s to move it where it should click.
        let delay = if from_hotkey { Duration::ZERO } else { Duration::from_secs(3) };
        runner::start(job, delay, self.status.clone(), self.wake.clone());
        model::save(&self.s, &mut self.saved_json);
    }

    fn toggle_record(&mut self, from_hotkey: bool) {
        if let Some(r) = self.recorder.take() {
            let mut m = r.stop();
            if !from_hotkey {
                m.trim_stop_click();
            }
            let n = m.events.len();
            self.s.mac = m;
            self.s.tab = 2;
            self.toast(if n == 0 { crate::i18n::t("ไม่ได้อัดอะไรไว้").to_string() } else { crate::i18n::tf("อัดเสร็จ {0} การกระทำ", &[(n).to_string()]) });
            model::save(&self.s, &mut self.saved_json);
            return;
        }
        if self.running() {
            return;
        }
        self.s.tab = 2;
        match platform::start_recording(self.s.record_moves, vec![self.s.hk_run, self.s.hk_record, self.s.hk_pick]) {
            Ok(r) => {
                self.recorder = Some(r);
                self.rec_error = None;
            }
            Err(e) => self.rec_error = Some(e),
        }
    }

    fn pick(&mut self) {
        let (x, y) = platform::cursor_pos();
        if self.s.tab == 0 || self.picking_fixed {
            self.s.simple.fixed = true;
            self.s.simple.x = x;
            self.s.simple.y = y;
            self.picking_fixed = false;
            self.toast(crate::i18n::tf("ตั้งจุดคลิกที่ ({0}, {1})", &[(x).to_string(), (y).to_string()]));
        } else {
            let (btn, delay) = self.s.sequence.points.last().map(|p| (p.btn, p.delay_ms)).unwrap_or((Btn::Left, 500));
            self.s.sequence.points.push(Point { x, y, btn, double: false, delay_ms: delay });
            self.s.tab = 1;
            self.toast(crate::i18n::tf("เพิ่มจุดที่ {0} ({1}, {2})", &[(self.s.sequence.points.len()).to_string(), (x).to_string(), (y).to_string()]));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        // hotkeys from anywhere in Windows
        while let Ok(ev) = self.hot_rx.try_recv() {
            match ev {
                HotEv::Run => self.toggle_run(true),
                HotEv::Record => self.toggle_record(true),
                HotEv::Pick => {
                    if !self.running() && self.recorder.is_none() {
                        self.pick()
                    }
                }
            }
        }
        if self.applied_on_top != Some(self.s.on_top) {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.s.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            self.applied_on_top = Some(self.s.on_top);
        }
        self.ensure_hotkeys();
        // key capture for the keyboard action
        if self.capturing_key {
            let pressed = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, .. } => Some(*key),
                    _ => None,
                })
            });
            if let Some(k) = pressed {
                if let Some(spec) = model::egui_key_to_vk(k) {
                    self.s.simple.key = Some(spec);
                    self.capturing_key = false;
                }
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, &ctx);
            ui.add_space(10.0);
            self.tabs(ui);
            ui.add_space(10.0);
            let bottom_h = 92.0;
            let h = (ui.available_height() - bottom_h).max(120.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.s.tab {
                    0 => self.tab_simple(ui),
                    1 => self.tab_sequence(ui),
                    2 => self.tab_macro(ui),
                    _ => self.tab_settings(ui),
                });
            });
            ui.add_space(8.0);
            self.bottom_bar(ui);
        });

        if let Some((msg, t)) = &self.toast {
            if t.elapsed() < Duration::from_millis(2200) {
                egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -110.0)).order(egui::Order::Foreground).show(&ctx, |ui| {
                    egui::Frame::new().fill(PANEL_2).stroke(Stroke::new(1.0, ACCENT)).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 9)).show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).color(TEXT).strong());
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.toast = None;
            }
        }
        if self.running() || self.recorder.is_some() || self.capturing_key {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            ctx.request_repaint_after(Duration::from_millis(200)); // live cursor position
        }
        if self.last_save.elapsed() > Duration::from_secs(2) {
            #[cfg(not(feature = "demo"))]
            model::save(&self.s, &mut self.saved_json);
            self.last_save = Instant::now();
        }
    }
}

// ---------------------------------------------------------------------------
// UI pieces
// ---------------------------------------------------------------------------

fn seg<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, label) in options {
            let sel = *value == *v;
            let b = egui::Button::new(RichText::new(*label).color(if sel { DARK_ON_ACCENT } else { TEXT }).strong())
                .fill(if sel { ACCENT } else { PANEL_2 })
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(0.0, 32.0));
            if ui.add(b).clicked() && !sel {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.add_sized(Vec2::new(120.0, 30.0), egui::Label::new(RichText::new(text).color(MUTED)));
}

fn num(ui: &mut egui::Ui, v: &mut u64, max: u64, suffix: &str, width: f32) -> egui::Response {
    ui.add_sized(Vec2::new(width, 30.0), egui::DragValue::new(v).range(0..=max).speed(1.0).suffix(suffix))
}

fn rate_text(ms: u64) -> String {
    if ms == 0 {
        return crate::i18n::t("เร็วที่สุด").into();
    }
    let per_s = 1000.0 / ms as f64;
    if per_s >= 1.0 {
        crate::i18n::tf("≈ {0} ครั้ง/วินาที", &[(if per_s >= 10.0 { format!("{per_s:.0}") } else { format!("{per_s:.1}") }).to_string()])
    } else if ms < 60_000 {
        crate::i18n::tf("ทุก {0} วินาที", &[format!("{:.1}", ms as f64 / 1000.0)])
    } else {
        crate::i18n::tf("ทุก {0} นาที", &[format!("{:.1}", ms as f64 / 60_000.0)])
    }
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
                    ui.label(RichText::new("Auto Clicker").size(21.0).strong());
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                let (x, y) = platform::cursor_pos();
                ui.label(RichText::new(crate::i18n::tf("ตำแหน่งเมาส์ตอนนี้: {0}, {1}", &[(x).to_string(), (y).to_string()])).size(12.5).color(MUTED).monospace());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker(ui);
                if !self.admin {
                    let b = ui.add(egui::Button::new(RichText::new(crate::i18n::t("🛡 เปิดแบบ Admin")).size(13.0))).on_hover_text(crate::i18n::t("ใช้เมื่อจะคลิกในโปรแกรมหรือเกมที่เปิดแบบ Admin\n(Windows ไม่ยอมให้โปรแกรมธรรมดาคลิกใส่โปรแกรมที่สิทธิ์สูงกว่า)"));
                    if b.clicked() {
                        if platform::relaunch_as_admin() {
                            model::save(&self.s, &mut self.saved_json);
                            std::process::exit(0);
                        }
                    }
                } else {
                    ui.label(RichText::new("🛡 Admin").color(ACCENT).size(13.0));
                }
            });
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let locked = self.running() || self.recorder.is_some();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, t) in TABS.iter().enumerate() {
                let sel = self.s.tab == i;
                let b = egui::Button::new(RichText::new(crate::i18n::t(t)).size(14.5).strong().color(if sel { TEXT } else { MUTED }))
                    .fill(if sel { PANEL_2 } else { Color32::TRANSPARENT })
                    .stroke(if sel { Stroke::new(1.0, ACCENT.linear_multiply(0.7)) } else { Stroke::NONE })
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(0.0, 36.0));
                if ui.add_enabled(!locked || sel, b).clicked() {
                    self.s.tab = i;
                    self.capturing_key = false;
                }
            }
        });
    }

    fn tab_simple(&mut self, ui: &mut egui::Ui) {
        let pick_key = model::fkey_name(self.s.hk_pick);
        let locked = self.running();
        ui.add_enabled_ui(!locked, |ui| {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("ให้ทำอะไร"));
                    if seg(ui, &mut self.s.simple.kind, &[(ActKind::Mouse, crate::i18n::t("🖱  คลิกเมาส์")), (ActKind::Key, crate::i18n::t("⌨  กดปุ่มคีย์บอร์ด"))]) {
                        self.capturing_key = false;
                    }
                });
                ui.add_space(4.0);
                match self.s.simple.kind {
                    ActKind::Mouse => {
                        ui.horizontal(|ui| {
                            field_label(ui, crate::i18n::t("ปุ่มเมาส์"));
                            seg(ui, &mut self.s.simple.btn, &[(Btn::Left, crate::i18n::t("ซ้าย")), (Btn::Right, crate::i18n::t("ขวา")), (Btn::Middle, crate::i18n::t("กลาง"))]);
                            ui.add_space(14.0);
                            seg(ui, &mut self.s.simple.double, &[(false, crate::i18n::t("คลิกเดียว")), (true, crate::i18n::t("ดับเบิลคลิก"))]);
                        });
                    }
                    ActKind::Key => {
                        ui.horizontal(|ui| {
                            field_label(ui, crate::i18n::t("ปุ่มที่จะกด"));
                            let label = if self.capturing_key {
                                crate::i18n::t("กดปุ่มที่ต้องการบนคีย์บอร์ด…").to_string()
                            } else {
                                self.s.simple.key.as_ref().map(|k| k.name.clone()).unwrap_or_else(|| crate::i18n::t("คลิกเพื่อเลือกปุ่ม").into())
                            };
                            let b = egui::Button::new(RichText::new(label).strong().size(15.0).color(if self.capturing_key { AMBER } else { TEXT }))
                                .min_size(Vec2::new(200.0, 34.0))
                                .stroke(Stroke::new(1.0, if self.capturing_key { AMBER } else { BORDER }));
                            if ui.add(b).clicked() {
                                self.capturing_key = !self.capturing_key;
                            }
                            ui.add_space(8.0);
                            ui.checkbox(&mut self.s.simple.ctrl, "Ctrl");
                            ui.checkbox(&mut self.s.simple.shift, "Shift");
                            ui.checkbox(&mut self.s.simple.alt, "Alt");
                        });
                        ui.horizontal(|ui| {
                            field_label(ui, crate::i18n::t("กดค้างไว้"));
                            num(ui, &mut self.s.simple.hold_ms, 60_000, " ms", 90.0);
                            ui.label(RichText::new(crate::i18n::t("เกมบางเกมต้องกดค้างสัก 30–50 ms ถึงจะรับ")).color(MUTED).size(12.5));
                        });
                    }
                }
            });
            ui.add_space(10.0);
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("ทำทุก ๆ"));
                    let s = &mut self.s.simple;
                    num(ui, &mut s.h, 99, crate::i18n::t(" ชม."), 72.0);
                    num(ui, &mut s.m, 59, crate::i18n::t(" นาที"), 76.0);
                    num(ui, &mut s.s, 59, crate::i18n::t(" วิ"), 64.0);
                    num(ui, &mut s.ms, 999, " ms", 78.0);
                    ui.label(RichText::new(rate_text(s.interval_ms())).color(ACCENT));
                });
                ui.horizontal(|ui| {
                    field_label(ui, "");
                    for (label, ms) in [(crate::i18n::t("20/วิ"), 50u64), (crate::i18n::t("10/วิ"), 100), (crate::i18n::t("5/วิ"), 200), (crate::i18n::t("1 วิ"), 1000), (crate::i18n::t("1 นาที"), 60_000)] {
                        let cur = self.s.simple.interval_ms() == ms;
                        let b = egui::Button::new(RichText::new(label).size(12.5).color(if cur { ACCENT } else { MUTED })).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, if cur { ACCENT } else { BORDER })).corner_radius(CornerRadius::same(12));
                        if ui.add(b).clicked() {
                            let s = &mut self.s.simple;
                            s.h = 0;
                            s.m = ms / 60_000;
                            s.s = (ms % 60_000) / 1000;
                            s.ms = ms % 1000;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("สุ่มเวลา ±"));
                    num(ui, &mut self.s.simple.jitter_ms, 60_000, " ms", 90.0);
                    ui.label(RichText::new(crate::i18n::t("ให้จังหวะไม่เท่ากันเป๊ะ ดูเหมือนคนกดมากขึ้น (0 = ไม่สุ่ม)")).color(MUTED).size(12.5));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("ทำซ้ำ"));
                    seg(ui, &mut self.s.simple.forever, &[(true, crate::i18n::t("จนกว่าจะกดหยุด")), (false, crate::i18n::t("กำหนดจำนวนครั้ง"))]);
                    if !self.s.simple.forever {
                        num(ui, &mut self.s.simple.times, 10_000_000, crate::i18n::t(" ครั้ง"), 110.0);
                    }
                });
            });
            if self.s.simple.kind == ActKind::Mouse {
                ui.add_space(10.0);
                card().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        field_label(ui, crate::i18n::t("คลิกที่ไหน"));
                        seg(ui, &mut self.s.simple.fixed, &[(false, crate::i18n::t("ตรงที่เมาส์อยู่")), (true, crate::i18n::t("จุดที่กำหนด"))]);
                    });
                    if self.s.simple.fixed {
                        ui.horizontal(|ui| {
                            field_label(ui, "");
                            ui.label("X");
                            ui.add_sized(Vec2::new(80.0, 30.0), egui::DragValue::new(&mut self.s.simple.x).range(-20000..=20000));
                            ui.label("Y");
                            ui.add_sized(Vec2::new(80.0, 30.0), egui::DragValue::new(&mut self.s.simple.y).range(-20000..=20000));
                            ui.label(RichText::new(crate::i18n::tf("เอาเมาส์ไปชี้จุดที่ต้องการแล้วกด {0}", &[(pick_key).to_string()])).color(AMBER).size(13.0));
                        });
                    }
                });
            }
        });
    }

    fn tab_sequence(&mut self, ui: &mut egui::Ui) {
        let pick_key = model::fkey_name(self.s.hk_pick);
        let locked = self.running();
        let current = if locked && self.running_tab == 1 { Some(self.status.step.load(Ordering::Relaxed)) } else { None };
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("จุดที่จะคลิกตามลำดับ")).size(16.0).strong());
                ui.label(RichText::new(crate::i18n::tf("{0} จุด", &[(self.s.sequence.points.len()).to_string()])).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!locked && !self.s.sequence.points.is_empty(), |ui| {
                        if ui.button(crate::i18n::t("ล้างทั้งหมด")).clicked() {
                            self.s.sequence.points.clear();
                        }
                    });
                });
            });
            ui.add_space(4.0);
            egui::Frame::new().fill(PANEL_2).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(pick_key.as_str()).strong().color(DARK_ON_ACCENT).background_color(ACCENT).size(14.0));
                    ui.label(RichText::new(crate::i18n::t("เอาเมาส์ไปชี้จุดที่ต้องการ แล้วกดปุ่มนี้เพื่อเพิ่มจุด (กดได้จากโปรแกรมไหนก็ได้)")).size(13.5));
                });
            });
            ui.add_space(6.0);
            if self.s.sequence.points.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(crate::i18n::t("ยังไม่มีจุด")).color(MUTED).size(15.0));
                });
                ui.add_space(20.0);
                return;
            }
            let w = ui.available_width();
            let cols = [0.06f32, 0.12, 0.12, 0.2, 0.2, 0.16, 0.11];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, h) in ["#", "X", "Y", crate::i18n::t("ปุ่ม"), crate::i18n::t("คลิก"), crate::i18n::t("รอหลังคลิก"), ""].iter().enumerate() {
                    ui.allocate_ui_with_layout(Vec2::new(w * cols[i], 18.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(w * cols[i]);
                        ui.label(RichText::new(*h).color(MUTED).size(12.5));
                    });
                }
            });
            let mut remove = None;
            let mut swap = None;
            let n = self.s.sequence.points.len();
            for (i, p) in self.s.sequence.points.iter_mut().enumerate() {
                let active = current == Some(i);
                egui::Frame::new().fill(if active { ACCENT.linear_multiply(0.15) } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(6)).show(ui, |ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let cell = |ui: &mut egui::Ui, k: usize, f: &mut dyn FnMut(&mut egui::Ui)| {
                                ui.allocate_ui_with_layout(Vec2::new(w * cols[k], 34.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.set_min_width(w * cols[k]);
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    f(ui);
                                });
                            };
                            cell(ui, 0, &mut |ui| {
                                ui.label(RichText::new(format!("{}", i + 1)).strong().color(if active { ACCENT } else { TEXT }));
                            });
                            cell(ui, 1, &mut |ui| {
                                ui.add_sized(Vec2::new(70.0, 28.0), egui::DragValue::new(&mut p.x));
                            });
                            cell(ui, 2, &mut |ui| {
                                ui.add_sized(Vec2::new(70.0, 28.0), egui::DragValue::new(&mut p.y));
                            });
                            cell(ui, 3, &mut |ui| {
                                egui::ComboBox::from_id_salt(("btn", i)).selected_text(p.btn.th()).width(90.0).show_ui(ui, |ui| {
                                    for b in [Btn::Left, Btn::Right, Btn::Middle] {
                                        ui.selectable_value(&mut p.btn, b, b.th());
                                    }
                                });
                            });
                            cell(ui, 4, &mut |ui| {
                                egui::ComboBox::from_id_salt(("dbl", i)).selected_text(if p.double { crate::i18n::t("ดับเบิลคลิก") } else { crate::i18n::t("คลิกเดียว") }).width(100.0).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut p.double, false, crate::i18n::t("คลิกเดียว"));
                                    ui.selectable_value(&mut p.double, true, crate::i18n::t("ดับเบิลคลิก"));
                                });
                            });
                            cell(ui, 5, &mut |ui| {
                                ui.add_sized(Vec2::new(96.0, 28.0), egui::DragValue::new(&mut p.delay_ms).range(0..=3_600_000).suffix(" ms"));
                            });
                            cell(ui, 6, &mut |ui| {
                                if ui.add_enabled(i > 0, egui::Button::new("↑").small()).on_hover_text(crate::i18n::t("เลื่อนขึ้น")).clicked() {
                                    swap = Some((i, i - 1));
                                }
                                if ui.add_enabled(i + 1 < n, egui::Button::new("↓").small()).on_hover_text(crate::i18n::t("เลื่อนลง")).clicked() {
                                    swap = Some((i, i + 1));
                                }
                                if ui.add(egui::Button::new(RichText::new("✕").color(RED)).small()).on_hover_text(crate::i18n::t("ลบจุดนี้")).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    });
                });
            }
            if let Some(i) = remove {
                self.s.sequence.points.remove(i);
            }
            if let Some((a, b)) = swap {
                self.s.sequence.points.swap(a, b);
            }
        });
        ui.add_space(10.0);
        ui.add_enabled_ui(!locked, |ui| {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("วนกี่รอบ"));
                    seg(ui, &mut self.s.sequence.forever, &[(false, crate::i18n::t("กำหนดจำนวนรอบ")), (true, crate::i18n::t("วนจนกว่าจะกดหยุด"))]);
                    if !self.s.sequence.forever {
                        num(ui, &mut self.s.sequence.loops, 1_000_000, crate::i18n::t(" รอบ"), 100.0);
                        if self.s.sequence.loops == 0 {
                            self.s.sequence.loops = 1;
                        }
                    }
                });
                if !self.s.sequence.points.is_empty() {
                    let one: u64 = self.s.sequence.points.iter().map(|p| p.delay_ms + 30).sum();
                    ui.horizontal(|ui| {
                        field_label(ui, "");
                        ui.label(RichText::new(crate::i18n::tf("1 รอบใช้เวลาประมาณ {0} วินาที", &[format!("{:.1}", one as f64 / 1000.0)])).color(MUTED).size(12.5));
                    });
                }
            });
        });
    }

    fn tab_macro(&mut self, ui: &mut egui::Ui) {
        let rec_key = model::fkey_name(self.s.hk_record);
        let recording = self.recorder.is_some();
        let locked = self.running();
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let t = ui.input(|i| i.time) as f32;
                let (label, fill, fg) = if recording { (crate::i18n::t("■  หยุดอัด"), REC, Color32::WHITE) } else { (crate::i18n::t("●  เริ่มอัด"), PANEL_2, REC) };
                let b = egui::Button::new(RichText::new(label).strong().size(15.0).color(fg)).fill(fill).stroke(Stroke::new(1.0, REC)).min_size(Vec2::new(140.0, 40.0));
                if ui.add_enabled(!locked, b).clicked() {
                    self.toggle_record(false);
                }
                ui.add_space(6.0);
                if recording {
                    let (n, secs) = platform::recording_progress();
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, REC.linear_multiply(0.55 + 0.45 * (t * 4.0).sin().abs()));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(crate::i18n::tf("กำลังอัด… {0} วินาที · {1} การกระทำ", &[format!("{:.1}", secs), (n).to_string()])).color(REC).strong());
                        ui.label(RichText::new(crate::i18n::tf("ทำสิ่งที่ต้องการได้เลย แล้วกด {0} เพื่อหยุด (กดปุ่มนี้แทนก็ได้ จะตัดคลิกสุดท้ายออกให้)", &[(rec_key).to_string()])).color(MUTED).size(12.5));
                    });
                } else {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(crate::i18n::tf("กด {0} เพื่อเริ่ม/หยุดอัด จากโปรแกรมไหนก็ได้", &[(rec_key).to_string()])).strong());
                        ui.add_enabled_ui(!locked, |ui| {
                            ui.checkbox(&mut self.s.record_moves, crate::i18n::t("อัดการขยับเมาส์ด้วย (ปิดไว้ = อัดแค่คลิกกับตำแหน่ง ไฟล์เล็กกว่า)"));
                        });
                    });
                }
            });
            if let Some(e) = &self.rec_error {
                ui.label(RichText::new(format!("⚠ {e}")).color(RED));
            }
        });
        ui.add_space(10.0);
        let mac_len = self.s.mac.events.len();
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("มาโครที่อัดไว้")).size(16.0).strong());
                if mac_len > 0 {
                    ui.label(RichText::new(crate::i18n::tf("{0} วินาที · คลิก {1} · กดคีย์ {2} · ทั้งหมด {3} การกระทำ", &[format!("{:.1}", self.s.mac.duration_ms() as f64 / 1000.0), (self.s.mac.clicks()).to_string(), (self.s.mac.keys()).to_string(), (mac_len).to_string()])).color(MUTED).size(13.0));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!locked && !recording, |ui| {
                        if ui.add_enabled(mac_len > 0, egui::Button::new(crate::i18n::t("ล้าง"))).clicked() {
                            self.s.mac.events.clear();
                        }
                        if ui.add_enabled(mac_len > 0, egui::Button::new(crate::i18n::t("💾 บันทึกไฟล์…"))).clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("Aditech macro", &["json"]).set_file_name("macro.json").save_file() {
                                match serde_json::to_string_pretty(&self.s.mac).map(|j| std::fs::write(&path, j)) {
                                    Ok(Ok(())) => self.toast(crate::i18n::t("บันทึกมาโครแล้ว")),
                                    _ => self.toast(crate::i18n::t("บันทึกไม่สำเร็จ")),
                                }
                            }
                        }
                        if ui.button(crate::i18n::t("📂 เปิดไฟล์…")).clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("Aditech macro", &["json"]).pick_file() {
                                match std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<model::Macro>(&s).ok()) {
                                    Some(m) => {
                                        self.s.mac = m;
                                        self.toast(crate::i18n::t("เปิดมาโครแล้ว"));
                                    }
                                    None => self.toast(crate::i18n::t("ไฟล์นี้ไม่ใช่มาโครของโปรแกรมนี้")),
                                }
                            }
                        }
                    });
                });
            });
            ui.add_space(4.0);
            if mac_len == 0 {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(crate::i18n::tf("ยังไม่มีมาโคร กด {0} แล้วลองคลิกหรือพิมพ์อะไรสักอย่าง", &[(rec_key).to_string()])).color(MUTED)));
                ui.add_space(16.0);
            } else {
                let current = if locked && self.running_tab == 2 { Some(self.status.step.load(Ordering::Relaxed)) } else { None };
                // list without mouse-move noise
                let rows: Vec<(usize, u64, String)> = self.s.mac.events.iter().enumerate().filter(|(_, e)| !matches!(e.1, Ev::Move { .. })).map(|(i, (t, e))| (i, *t, describe(e))).collect();
                let moves = mac_len - rows.len();
                egui::Frame::new().fill(Color32::from_rgb(17, 20, 27)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(130.0).auto_shrink([false, true]).show_rows(ui, 20.0, rows.len(), |ui, range| {
                        for (i, t, text) in &rows[range] {
                            let active = current.map(|c| c >= *i && c < i + 1).unwrap_or(false);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{:>7.2}s", *t as f64 / 1000.0)).monospace().color(MUTED).size(12.5));
                                ui.label(RichText::new(text).size(13.0).color(if active { ACCENT } else { TEXT }));
                            });
                        }
                    });
                });
                if moves > 0 {
                    ui.label(RichText::new(crate::i18n::tf("+ การขยับเมาส์ {0} ครั้ง (ไม่ได้แสดงในรายการ)", &[(moves).to_string()])).color(MUTED).size(12.0));
                }
            }
        });
        ui.add_space(10.0);
        ui.add_enabled_ui(!locked && !recording, |ui| {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("ความเร็ว"));
                    for (v, l) in [(0.5f32, "0.5x"), (1.0, "1x"), (2.0, "2x"), (4.0, "4x")] {
                        let sel = (self.s.mac_speed - v).abs() < 0.01;
                        let b = egui::Button::new(RichText::new(l).strong().color(if sel { DARK_ON_ACCENT } else { TEXT })).fill(if sel { ACCENT } else { PANEL_2 }).min_size(Vec2::new(54.0, 32.0));
                        if ui.add(b).clicked() {
                            self.s.mac_speed = v;
                        }
                    }
                    ui.add_space(8.0);
                    ui.add(egui::Slider::new(&mut self.s.mac_speed, 0.1..=10.0).logarithmic(true).suffix("x").fixed_decimals(1));
                });
                ui.horizontal(|ui| {
                    field_label(ui, crate::i18n::t("เล่นซ้ำ"));
                    seg(ui, &mut self.s.mac_forever, &[(false, crate::i18n::t("กำหนดจำนวนรอบ")), (true, crate::i18n::t("วนจนกว่าจะกดหยุด"))]);
                    if !self.s.mac_forever {
                        num(ui, &mut self.s.mac_loops, 1_000_000, crate::i18n::t(" รอบ"), 100.0);
                        if self.s.mac_loops == 0 {
                            self.s.mac_loops = 1;
                        }
                    }
                });
            });
        });
    }

    fn tab_settings(&mut self, ui: &mut egui::Ui) {
        let locked = self.running() || self.recorder.is_some();
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ปุ่มลัด (ใช้ได้แม้โปรแกรมไม่ได้อยู่ด้านหน้า)")).size(16.0).strong());
            ui.add_space(6.0);
            ui.add_enabled_ui(!locked, |ui| {
                let row = |ui: &mut egui::Ui, label: &str, vk: &mut u16, id: &str| {
                    ui.horizontal(|ui| {
                        ui.add_sized(Vec2::new(200.0, 30.0), egui::Label::new(RichText::new(label).color(MUTED)));
                        egui::ComboBox::from_id_salt(id).selected_text(model::fkey_name(*vk)).width(80.0).show_ui(ui, |ui| {
                            for k in 0x70u16..=0x7B {
                                ui.selectable_value(vk, k, model::fkey_name(k));
                            }
                        });
                    });
                };
                row(ui, crate::i18n::t("เริ่ม / หยุดทำงาน"), &mut self.s.hk_run, "hk1");
                row(ui, crate::i18n::t("เริ่ม / หยุดอัดมาโคร"), &mut self.s.hk_record, "hk2");
                row(ui, crate::i18n::t("เลือกตำแหน่งเมาส์"), &mut self.s.hk_pick, "hk3");
            });
            let keys = [self.s.hk_run, self.s.hk_record, self.s.hk_pick];
            if keys[0] == keys[1] || keys[1] == keys[2] || keys[0] == keys[2] {
                ui.label(RichText::new(crate::i18n::t("⚠ ตั้งปุ่มลัดซ้ำกัน แต่ละอย่างควรใช้คนละปุ่ม")).color(AMBER));
            }
            if !self.hot_failed.is_empty() {
                let names: Vec<String> = self.hot_failed.iter().map(|k| model::fkey_name(*k)).collect();
                ui.label(RichText::new(crate::i18n::tf("⚠ ใช้ปุ่ม {0} ไม่ได้ เพราะโปรแกรมอื่นจองไว้ ลองเปลี่ยนเป็นปุ่มอื่น", &[(names.join(", ")).to_string()])).color(AMBER));
            }
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("หน้าต่าง")).size(16.0).strong());
            ui.checkbox(&mut self.s.on_top, crate::i18n::t("อยู่บนสุดเสมอ (ไม่โดนหน้าต่างอื่นบัง)"));
        });
        ui.add_space(10.0);
        card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("ควรรู้")).size(16.0).strong());
            for line in [
                crate::i18n::t("เริ่มด้วยปุ่มในโปรแกรม จะนับถอยหลัง 3 วินาทีก่อน ให้มีเวลาเอาเมาส์ไปวางตรงที่จะคลิก ถ้าเริ่มด้วยปุ่มลัดจะเริ่มทันที"),
                crate::i18n::t("ถ้าคลิกใส่โปรแกรมหรือเกมที่เปิดแบบ Admin ไม่ติด ให้กด “เปิดแบบ Admin” ด้านบน"),
                crate::i18n::t("เกมออนไลน์หลายเกมห้ามใช้โปรแกรมช่วยคลิก และอาจแบนบัญชีได้ ควรอ่านกฎของเกมก่อนใช้"),
                crate::i18n::t("ตั้งค่าและมาโครล่าสุดจะจำไว้ให้อัตโนมัติ เปิดโปรแกรมครั้งหน้าใช้ต่อได้เลย"),
            ] {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("•").color(ACCENT));
                    ui.add(egui::Label::new(RichText::new(line).size(13.5)).wrap());
                });
            }
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        let running = self.running();
        let recording = self.recorder.is_some();
        let run_key = model::fkey_name(self.s.hk_run);
        let tab = if self.s.tab == 3 { 0 } else { self.s.tab };
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, if running { ACCENT } else { BORDER })).corner_radius(CornerRadius::same(14)).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let t = ui.input(|i| i.time) as f32;
                let countdown = self.status.countdown_ms.load(Ordering::Relaxed);
                let (label, fill, fg) = if running { (crate::i18n::t("■  หยุด"), RED, Color32::WHITE) } else { (crate::i18n::t("▶  เริ่ม"), ACCENT, DARK_ON_ACCENT) };
                let b = egui::Button::new(RichText::new(label).size(17.0).strong().color(fg)).fill(fill).min_size(Vec2::new(150.0, 46.0)).corner_radius(CornerRadius::same(10));
                if ui.add_enabled(!recording, b).clicked() {
                    self.toggle_run(false);
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    if running {
                        let what = match self.running_tab {
                            0 => crate::i18n::t("คลิกซ้ำ"),
                            1 => crate::i18n::t("คลิกหลายจุด"),
                            _ => crate::i18n::t("เล่นมาโคร"),
                        };
                        let n = self.status.count.load(Ordering::Relaxed);
                        let unit = if self.running_tab == 2 { crate::i18n::t("รอบ") } else { crate::i18n::t("ครั้ง") };
                        if countdown > 0 {
                            ui.label(RichText::new(crate::i18n::tf("จะเริ่ม{0}ใน {1} วินาที… เอาเมาส์ไปวางตรงที่ต้องการ", &[(what).to_string(), format!("{:.1}", countdown as f64 / 1000.0)])).color(AMBER).strong().size(15.0));
                        } else {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(16.0).color(ACCENT));
                                ui.label(RichText::new(crate::i18n::tf("กำลัง{0} · ทำไปแล้ว {1} {2}", &[(what).to_string(), (n).to_string(), (unit).to_string()])).color(ACCENT).strong().size(15.0));
                            });
                        }
                        ui.label(RichText::new(crate::i18n::tf("กด {0} เพื่อหยุดได้ทุกเมื่อ", &[(run_key).to_string()])).color(MUTED).size(12.5));
                    } else if recording {
                        ui.label(RichText::new(crate::i18n::t("กำลังอัดมาโคร")).color(REC.linear_multiply(0.6 + 0.4 * (t * 4.0).sin().abs())).strong().size(15.0));
                        ui.label(RichText::new(crate::i18n::tf("กด {0} เพื่อหยุดอัด", &[(model::fkey_name(self.s.hk_record)).to_string()])).color(MUTED).size(12.5));
                    } else {
                        let what = match tab {
                            0 => match self.s.simple.kind {
                                ActKind::Mouse => crate::i18n::tf("คลิก{0}{1} {2}", &[(self.s.simple.btn.th()).to_string(), (if self.s.simple.double { crate::i18n::t(" (ดับเบิล)") } else { "" }).to_string(), (rate_text(self.s.simple.interval_ms())).to_string()]),
                                ActKind::Key => crate::i18n::tf("กดปุ่ม {0} {1}", &[(self.s.simple.key.as_ref().map(|k| k.name.as_str()).unwrap_or("?")).to_string(), (rate_text(self.s.simple.interval_ms())).to_string()]),
                            },
                            1 => crate::i18n::tf("คลิก {0} จุดตามลำดับ", &[(self.s.sequence.points.len()).to_string()]),
                            _ => crate::i18n::tf("เล่นมาโคร {0} วินาที ที่ความเร็ว {1}x", &[format!("{:.1}", self.s.mac.duration_ms() as f64 / 1000.0), format!("{:.1}", self.s.mac_speed)]),
                        };
                        ui.label(RichText::new(crate::i18n::tf("พร้อม: {0}", &[(what).to_string()])).strong().size(15.0));
                        ui.label(RichText::new(crate::i18n::tf("กด {0} เพื่อเริ่ม/หยุดจากที่ไหนก็ได้ · กดปุ่มนี้จะนับถอยหลัง 3 วินาที", &[(run_key).to_string()])).color(MUTED).size(12.5));
                    }
                });
            });
        });
    }
}

fn describe(e: &Ev) -> String {
    match e {
        Ev::Move { x, y } => crate::i18n::tf("ขยับเมาส์ไป ({0}, {1})", &[(x).to_string(), (y).to_string()]),
        Ev::Button { btn, down, x, y } => crate::i18n::tf("{0}ปุ่ม{1} ที่ ({2}, {3})", &[(if *down { crate::i18n::t("กด") } else { crate::i18n::t("ปล่อย") }).to_string(), (btn.th()).to_string(), (x).to_string(), (y).to_string()]),
        Ev::Wheel { delta, horiz, .. } => {
            let dir = match (horiz, *delta > 0) {
                (false, true) => crate::i18n::t("ขึ้น"),
                (false, false) => crate::i18n::t("ลง"),
                (true, true) => crate::i18n::t("ขวา"),
                (true, false) => crate::i18n::t("ซ้าย"),
            };
            crate::i18n::tf("หมุนลูกกลิ้ง{0}", &[(dir).to_string()])
        }
        Ev::Key { vk, down, .. } => format!("{} {}", if *down { crate::i18n::t("⌨ กด") } else { crate::i18n::t("⌨ ปล่อย") }, model::vk_name(*vk)),
    }
}

#[cfg(feature = "demo")]
fn demo_settings() -> Settings {
    use model::{Macro, Sequence};
    let mut s = Settings::default();
    s.sequence = Sequence {
        points: vec![
            Point { x: 640, y: 412, btn: Btn::Left, double: false, delay_ms: 500 },
            Point { x: 1180, y: 236, btn: Btn::Left, double: true, delay_ms: 1200 },
            Point { x: 902, y: 688, btn: Btn::Right, double: false, delay_ms: 300 },
            Point { x: 455, y: 870, btn: Btn::Left, double: false, delay_ms: 2000 },
        ],
        forever: false,
        loops: 10,
    };
    let mut ev = Vec::new();
    let mut t = 0u64;
    for i in 0..30 {
        t += 16;
        ev.push((t, Ev::Move { x: 400 + i * 8, y: 300 + i * 3 }));
    }
    ev.push((t + 120, Ev::Button { btn: Btn::Left, down: true, x: 640, y: 390 }));
    ev.push((t + 210, Ev::Button { btn: Btn::Left, down: false, x: 640, y: 390 }));
    t += 600;
    for (i, vk) in [0x48u16, 0x45, 0x4C, 0x4C, 0x4F].iter().enumerate() {
        let tt = t + i as u64 * 140;
        ev.push((tt, Ev::Key { vk: *vk, scan: 0, ext: false, down: true }));
        ev.push((tt + 70, Ev::Key { vk: *vk, scan: 0, ext: false, down: false }));
    }
    t += 900;
    ev.push((t, Ev::Key { vk: 0x0D, scan: 0, ext: false, down: true }));
    ev.push((t + 80, Ev::Key { vk: 0x0D, scan: 0, ext: false, down: false }));
    ev.push((t + 700, Ev::Wheel { delta: -120, horiz: false, x: 700, y: 500 }));
    ev.push((t + 900, Ev::Wheel { delta: -120, horiz: false, x: 700, y: 500 }));
    ev.push((t + 1500, Ev::Button { btn: Btn::Right, down: true, x: 980, y: 520 }));
    ev.push((t + 1580, Ev::Button { btn: Btn::Right, down: false, x: 980, y: 520 }));
    s.mac = Macro { events: ev };
    s.mac_loops = 5;
    s.simple.ms = 100;
    if let Ok(tab) = std::env::var("DEMO_TAB") {
        s.tab = tab.parse().unwrap_or(0);
    }
    s
}

// ---------------------------------------------------------------------------
// Shared Aditech look
// ---------------------------------------------------------------------------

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

// Startup: OpenGL first, then wgpu, then a message box.
// ---------------------------------------------------------------------------

const RENDERER_ENV: &str = "ADITECH_AUTOCLICK_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-auto-clicker-error.txt")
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
    aditech_update::start("clicker", "Aditech Auto Clicker", env!("ADITECH_VERSION"));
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
            .with_inner_size([900.0, 720.0])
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

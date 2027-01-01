// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod collect;
#[cfg(all(windows, not(feature = "demo")))]
mod collect_windows;
mod cpuid;
#[cfg(feature = "demo")]
mod demo;
mod export;
mod model;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2};
use model::{Group, Level, Report};
use sysinfo::System;

const APP_NAME: &str = "Aditech PC Spec";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

// ---------------------------------------------------------------------------
// Theme (same family as the other Aditech apps)
// ---------------------------------------------------------------------------

const BG: Color32 = Color32::from_rgb(13, 16, 22);
const SIDEBAR: Color32 = Color32::from_rgb(17, 20, 27);
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
const MUTED: Color32 = Color32::from_rgb(140, 150, 170);
const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const BLUE: Color32 = Color32::from_rgb(147, 197, 253);
const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);

fn lv_color(l: Level) -> Color32 {
    match l {
        Level::Good => GREEN,
        Level::Warn => AMBER,
        Level::Bad => RED,
        Level::Info => BLUE,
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
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

fn card_frame() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16))
}

fn meter(ui: &mut egui::Ui, frac: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let r = CornerRadius::same((height / 2.0) as u8);
    ui.painter().rect_filled(rect, r, PANEL_2);
    let mut f = rect;
    f.set_width(rect.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(f, r, color);
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Shared {
    report: Option<Report>,
    loading: bool,
}

struct App {
    shared: Arc<Mutex<Shared>>,
    selected: String,
    search: String,
    logo: Option<egui::TextureHandle>,
    toast: Option<(String, Instant)>,
    /// None if the system does not allow reading it; the live figures then stay empty
    sys: Option<System>,
    last_live: Instant,
    cpu_usage: Vec<f32>,
    cpu_total: f32,
    mem: (u64, u64),
    lang_gen: usize,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let mut app = App {
            shared: Arc::new(Mutex::new(Shared::default())),
            selected: "overview".into(),
            search: String::new(),
            logo: None,
            toast: None,
            sys: System::new().ok(),
            last_live: Instant::now() - Duration::from_secs(5),
            cpu_usage: vec![],
            cpu_total: 0.0,
            mem: (0, 0),
            lang_gen: crate::i18n::generation(),
        };
        app.refresh(&cc.egui_ctx);
        app
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.loading {
                return;
            }
            s.loading = true;
        }
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        // own thread: WMI needs its own COM apartment, and the UI stays responsive
        std::thread::spawn(move || {
            // a crash in one collector must not take the window down
            let r = std::panic::catch_unwind(collect::collect_all).unwrap_or_else(|e| {
                let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "unknown".into());
                let mut r = Report::default();
                let mut g = Group::new(crate::i18n::t("อ่านข้อมูลไม่สำเร็จ")).badge(crate::i18n::t("ผิดพลาด"), Level::Bad);
                g.row_lv(crate::i18n::t("รายละเอียด"), msg, Level::Bad);
                g.row(crate::i18n::t("คำแนะนำ"), crate::i18n::t("ลองกด ตรวจใหม่ หรือเปิดแบบ Admin แล้วส่งไฟล์ aditech-pc-spec-error.txt ใน %TEMP% ให้ผู้พัฒนา"));
                let mut sec = model::Section::new("diag", crate::i18n::t("ข้อมูลการตรวจ"), "diag");
                sec.groups.push(g);
                r.sections.push(sec);
                r.generated = chrono::Local::now().format("%d/%m/%Y %H:%M:%S").to_string();
                r
            });
            let mut s = shared.lock().unwrap();
            s.report = Some(r);
            s.loading = false;
            ctx.request_repaint();
        });
    }

    fn update_live(&mut self) {
        if self.last_live.elapsed() < Duration::from_millis(1000) {
            return;
        }
        self.last_live = Instant::now();
        let Some(sys) = &mut self.sys else { return };
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        self.cpu_usage = sys.cpus().iter().map(|c| c.usage()).collect();
        self.cpu_total = sys.global_cpu_usage();
        self.mem = (sys.used_memory(), sys.total_memory());
    }

    fn copy(&mut self, ctx: &egui::Context, text: String, label: impl Into<String>) {
        ctx.copy_text(text);
        self.toast = Some((label.into(), Instant::now()));
    }

    fn save_report(&mut self, report: &Report, html: bool) {
        let name = format!(
            "PC-Spec-{}-{}.{}",
            if report.summary.computer.is_empty() { "PC" } else { &report.summary.computer },
            chrono::Local::now().format("%Y%m%d"),
            if html { "html" } else { "txt" }
        );
        let dialog = rfd::FileDialog::new().set_file_name(&name).add_filter(if html { crate::i18n::t("หน้าเว็บ (HTML)") } else { crate::i18n::t("ข้อความ (TXT)") }, &[if html { "html" } else { "txt" }]);
        if let Some(path) = dialog.save_file() {
            let content = if html { export::to_html(report) } else { export::to_text(report) };
            // UTF-8 BOM so Notepad on older Windows shows Thai correctly
            let mut bytes = Vec::new();
            if !html {
                bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            bytes.extend_from_slice(content.as_bytes());
            match std::fs::write(&path, bytes) {
                Ok(_) => self.toast = Some((crate::i18n::tf("บันทึกแล้ว: {0}", &[(path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).to_string()]), Instant::now())),
                Err(e) => self.toast = Some((crate::i18n::tf("บันทึกไม่ได้: {0}", &[(e).to_string()]), Instant::now())),
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        self.update_live();
        // Language changed: read again so every value is in the new language
        if self.lang_gen != crate::i18n::generation() && !self.shared.lock().unwrap().loading {
            self.lang_gen = crate::i18n::generation();
            self.refresh(ctx);
        }
        let (report, loading) = {
            let s = self.shared.lock().unwrap();
            (s.report.clone(), s.loading)
        };

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(root, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let h = ui.available_height();
                // ---- sidebar ----
                ui.allocate_ui_with_layout(Vec2::new(220.0, h), Layout::top_down(Align::Min), |ui| {
                    egui::Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(12, 16)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                        ui.set_min_size(Vec2::new(196.0, h - 32.0));
                        self.sidebar(ui, ctx, report.as_ref());
                    });
                });
                // separator line
                let (r, _) = ui.allocate_exact_size(Vec2::new(1.0, h), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::ZERO, BORDER);
                // ---- content ----
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
                    egui::Frame::new().inner_margin(Margin::symmetric(24, 18)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(12.0, 6.0);
                        ui.set_min_width(ui.available_width());
                        self.top_bar(ui, ctx, report.as_ref(), loading);
                        ui.add_space(10.0);
                        match &report {
                            None => {
                                ui.add_space(120.0);
                                ui.vertical_centered(|ui| {
                                    ui.add(egui::Spinner::new().size(36.0).color(ACCENT));
                                    ui.add_space(10.0);
                                    ui.label(RichText::new(crate::i18n::t("กำลังอ่านข้อมูลเครื่อง…")).size(17.0));
                                    ui.label(RichText::new(crate::i18n::t("ครั้งแรกอาจใช้เวลาประมาณ 5–15 วินาที")).color(MUTED));
                                });
                            }
                            Some(r) => {
                                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                    if !self.search.trim().is_empty() {
                                        self.search_view(ui, ctx, r);
                                    } else if self.selected == "overview" {
                                        self.overview(ui, ctx, r);
                                    } else if let Some(sec) = r.sections.iter().find(|s| s.id == self.selected) {
                                        let groups = sec.groups.clone();
                                        self.groups_view(ui, ctx, &groups);
                                    }
                                    ui.add_space(20.0);
                                });
                            }
                        }
                    });
                });
            });
        });

        if let Some((msg, t)) = &self.toast {
            let age = t.elapsed().as_secs_f32();
            if age < 2.0 {
                egui::Area::new(egui::Id::unique("toast"))
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(110.0, -24.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::new().fill(ACCENT).corner_radius(CornerRadius::same(20)).inner_margin(Margin::symmetric(18, 9)).show(ui, |ui| {
                            ui.label(RichText::new(format!("✔ {msg}")).color(DARK_ON_ACCENT).strong());
                        });
                    });
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.toast = None;
            }
        }
        ctx.request_repaint_after(if loading { Duration::from_millis(50) } else { Duration::from_millis(1000) });
    }
}

impl App {
    fn sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, report: Option<&Report>) {
        ui.horizontal(|ui| {
            let tex = self.logo.get_or_insert_with(|| {
                let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("icon png");
                let img = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
                ctx.load_texture("logo", img, egui::TextureOptions::LINEAR)
            });
            ui.add(egui::Image::new(&*tex).fit_to_exact_size(Vec2::splat(38.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Aditech").size(16.0).strong().color(ACCENT));
                ui.label(RichText::new("PC Spec").size(16.0).strong());
            });
        });
        ui.add_space(14.0);
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(crate::i18n::t("🔍 ค้นหา เช่น serial, ram")).desired_width(f32::INFINITY).min_size(Vec2::new(0.0, 32.0)));
        ui.add_space(10.0);

        let mut items: Vec<(String, String, Option<Level>)> = vec![("overview".into(), crate::i18n::t("ภาพรวม").into(), None)];
        if let Some(r) = report {
            for s in &r.sections {
                let worst = s.groups.iter().flat_map(|g| g.rows.iter().filter_map(|r| r.level).chain(g.badge.as_ref().map(|b| b.1))).filter(|l| matches!(l, Level::Bad | Level::Warn)).max_by_key(|l| if *l == Level::Bad { 2 } else { 1 });
                items.push((s.id.to_string(), s.title.to_string(), worst));
            }
        }
        for (id, title, warn) in items {
            let sel = self.selected == id && self.search.trim().is_empty();
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
            let p = ui.painter();
            if sel {
                p.rect_filled(rect, CornerRadius::same(8), ACCENT.linear_multiply(0.14));
                p.rect_filled(egui::Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 8.0), Vec2::new(3.0, 20.0)), CornerRadius::same(2), ACCENT);
            } else if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(8), PANEL);
            }
            let clip = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 24.0, rect.bottom()));
            p.with_clip_rect(clip).text(rect.left_center() + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, &title, FontId::proportional(14.5), if sel { TEXT } else { Color32::from_rgb(195, 202, 216) });
            if let Some(l) = warn {
                p.circle_filled(rect.right_center() - Vec2::new(14.0, 0.0), 4.0, lv_color(l));
            }
            if resp.clicked() {
                self.selected = id;
                self.search.clear();
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(RichText::new(format!("v{}{}", env!("ADITECH_VERSION"), crate::i18n::t(" · ฟรี · MIT"))).size(11.5).color(MUTED));
            if let Some(r) = report {
                ui.label(RichText::new(crate::i18n::tf("อ่านข้อมูล {0} วินาที", &[format!("{:.1}", r.took_ms as f32 / 1000.0)])).size(11.5).color(MUTED));
            }
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, report: Option<&Report>, loading: bool) {
        ui.horizontal(|ui| {
            let title = if !self.search.trim().is_empty() {
                crate::i18n::tf("ผลการค้นหา \"{0}\"", &[(self.search.trim()).to_string()])
            } else if self.selected == "overview" {
                crate::i18n::t("ภาพรวมเครื่อง").to_string()
            } else {
                report.and_then(|r| r.sections.iter().find(|s| s.id == self.selected)).map(|s| s.title.to_string()).unwrap_or_default()
            };
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(22.0).strong());
                if let Some(r) = report {
                    ui.scope(|ui| { ui.set_max_width((ui.available_width() - 560.0).max(160.0)); ui.add(egui::Label::new(RichText::new(crate::i18n::tf("{0}  ·  อ่านเมื่อ {1}", &[(r.summary.computer).to_string(), (r.generated).to_string()])).color(MUTED).size(12.5)).truncate()); });
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker(ui);
                if let Some(r) = report {
                    let save = egui::Button::new(RichText::new(crate::i18n::t("บันทึกรายงาน")).strong().color(DARK_ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(0.0, 34.0));
                    let resp = ui.add(save);
                    egui::Popup::menu(&resp).show(|ui| {
                        if ui.button(crate::i18n::t("หน้าเว็บ (.html) สวย พิมพ์ได้")).clicked() {
                            let r2 = r.clone();
                            self.save_report(&r2, true);
                        }
                        if ui.button(crate::i18n::t("ข้อความ (.txt) ไว้แปะในแชท")).clicked() {
                            let r2 = r.clone();
                            self.save_report(&r2, false);
                        }
                    });
                    if ui.add(egui::Button::new(crate::i18n::t("คัดลอกสรุป")).min_size(Vec2::new(0.0, 34.0))).on_hover_text(crate::i18n::t("คัดลอกสเปกย่อไปวางในแชท / โพสต์ขายของ")).clicked() {
                        let text = summary_text(r);
                        self.copy(ctx, text, crate::i18n::t("คัดลอกสรุปสเปกแล้ว"));
                    }
                }
                if ui.add_enabled(!loading, egui::Button::new(if loading { crate::i18n::t("กำลังอ่าน…") } else { crate::i18n::t("⟳ ตรวจใหม่") }).min_size(Vec2::new(0.0, 34.0))).clicked() {
                    self.refresh(ctx);
                }
                #[cfg(windows)]
                if let Some(r) = report {
                    if !r.summary.is_admin {
                        let b = egui::Button::new(RichText::new(crate::i18n::t("เปิดแบบ Admin")).color(AMBER)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, AMBER.linear_multiply(0.6))).min_size(Vec2::new(0.0, 34.0));
                        if ui.add(b).on_hover_text(crate::i18n::t("อ่านค่าเพิ่ม: TPM, อุณหภูมิและอายุ SSD, ชั่วโมงใช้งานดิสก์")).clicked() {
                            relaunch_as_admin();
                        }
                    }
                }
            });
        });
    }

    fn overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, r: &Report) {
        let s = &r.summary;
        let items = [
            (crate::i18n::t("ซีพียู"), "cpu", &s.cpu, &s.cpu_detail),
            (crate::i18n::t("การ์ดจอ"), "gpu", &s.gpu, &s.gpu_detail),
            (crate::i18n::t("แรม"), "ram", &s.ram, &s.ram_detail),
            (crate::i18n::t("เมนบอร์ด"), "board", &s.board, &s.board_detail),
            (crate::i18n::t("ดิสก์"), "storage", &s.storage, &s.storage_detail),
            (crate::i18n::t("จอภาพ"), "display", &s.display, &s.display_detail),
            (crate::i18n::t("ระบบปฏิบัติการ"), "os", &s.os, &s.os_detail),
        ];
        let items: Vec<_> = items.into_iter().filter(|i| !i.2.is_empty()).collect();
        let avail = ui.available_width();
        let cols = if avail > 900.0 { 2 } else { 1 };
        let gap = 12.0;
        let w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in items.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (label, id, value, detail) in row {
                    ui.allocate_ui_with_layout(Vec2::new(w, 92.0), Layout::top_down(Align::Min), |ui| {
                        let resp = card_frame().show(ui, |ui| {
                            ui.set_width(w - 34.0);
                            ui.set_height(92.0 - 34.0);
                            ui.label(RichText::new(*label).color(ACCENT).size(12.5).strong());
                            ui.add(egui::Label::new(RichText::new(value.as_str()).size(17.0).strong()).truncate());
                            ui.add(egui::Label::new(RichText::new(detail.as_str()).color(MUTED).size(12.5)).truncate());
                        });
                        let resp = ui.interact(resp.response.rect, egui::Id::unique(("ov", *id)), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_stroke(resp.rect, CornerRadius::same(12), Stroke::new(1.0, ACCENT.linear_multiply(0.6)), egui::StrokeKind::Inside);
                        }
                        if resp.on_hover_text(crate::i18n::t("คลิกเพื่อดูรายละเอียด")).clicked() {
                            self.selected = id.to_string();
                        }
                    });
                }
            });
            ui.add_space(gap - 6.0);
        }

        // live usage
        ui.add_space(6.0);
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("การใช้งานตอนนี้")).size(16.0).strong());
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::t("อัปเดตทุก 1 วินาที")).color(MUTED).size(12.0));
            });
            ui.add_space(4.0);
            let cpu_c = if self.cpu_total > 85.0 { RED } else if self.cpu_total > 60.0 { AMBER } else { GREEN };
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tf("ซีพียู {0}%", &[format!("{:.0}", self.cpu_total)])).strong().color(cpu_c));
            });
            meter(ui, self.cpu_total / 100.0, cpu_c, 10.0);
            if !self.cpu_usage.is_empty() {
                ui.add_space(4.0);
                let n = self.cpu_usage.len();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
                let bw = rect.width() / n as f32;
                for (i, u) in self.cpu_usage.iter().enumerate() {
                    let x = rect.left() + i as f32 * bw;
                    let full = egui::Rect::from_min_size(egui::pos2(x + 1.5, rect.top()), Vec2::new((bw - 3.0).max(2.0), rect.height()));
                    ui.painter().rect_filled(full, CornerRadius::same(2), PANEL_2);
                    let hgt = rect.height() * (u / 100.0).clamp(0.02, 1.0);
                    let bar = egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - hgt), full.right_bottom());
                    ui.painter().rect_filled(bar, CornerRadius::same(2), ACCENT.linear_multiply(0.85));
                }
                ui.label(RichText::new(crate::i18n::tf("แต่ละแท่ง = 1 เธรด ({0} เธรด)", &[(n).to_string()])).color(MUTED).size(11.5));
            }
            ui.add_space(6.0);
            let (used, total) = self.mem;
            let frac = if total > 0 { used as f32 / total as f32 } else { 0.0 };
            let mc = if frac > 0.9 { RED } else if frac > 0.75 { AMBER } else { GREEN };
            ui.label(RichText::new(crate::i18n::tf("แรม {0} / {1}  ({2}%)", &[(model::bytes(used)).to_string(), (model::bytes(total)).to_string(), format!("{:.0}", frac * 100.0)])).strong().color(mc));
            meter(ui, frac, mc, 10.0);
            ui.label(RichText::new(crate::i18n::tf("เปิดเครื่องมาแล้ว {0}", &[(model::duration(System::uptime().unwrap_or(0))).to_string()])).color(MUTED).size(12.5));
        });

        // things worth knowing
        let mut notes: Vec<(Level, String, String, &'static str)> = Vec::new();
        for sec in &r.sections {
            if sec.id == "diag" {
                continue;
            }
            for g in &sec.groups {
                let rows_explain = g.rows.iter().any(|r| matches!(r.level, Some(Level::Bad | Level::Warn)));
                if let Some((t, l)) = &g.badge {
                    if matches!(l, Level::Bad | Level::Warn) && !rows_explain {
                        notes.push((*l, g.title.clone(), t.clone(), sec.id));
                    }
                }
                for row in &g.rows {
                    if let Some(l) = row.level {
                        if matches!(l, Level::Bad | Level::Warn) {
                            notes.push((l, format!("{} · {}", g.title, row.key), row.value.clone(), sec.id));
                        }
                    }
                }
            }
        }
        ui.add_space(12.0);
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("สิ่งที่ควรรู้เกี่ยวกับเครื่องนี้")).size(16.0).strong());
            ui.add_space(4.0);
            if notes.is_empty() {
                ui.label(RichText::new(crate::i18n::t("✔ ไม่พบปัญหาที่ต้องแก้")).color(GREEN));
            }
            notes.sort_by_key(|n| if n.0 == Level::Bad { 0 } else { 1 });
            for (l, what, detail, sec) in notes {
                let resp = ui.horizontal(|ui| {
                    let (rr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    ui.painter().circle_filled(rr.center(), 5.0, lv_color(l));
                    ui.label(RichText::new(what).strong());
                    ui.label(RichText::new(detail).color(lv_color(l)));
                }).response;
                if ui.interact(resp.rect, egui::Id::unique(("note", resp.rect.top() as i32)), Sense::click()).on_hover_text(crate::i18n::t("คลิกเพื่อไปที่หัวข้อนี้")).clicked() {
                    self.selected = sec.to_string();
                }
            }
        });
        let _ = ctx;
    }

    fn groups_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, groups: &[Group]) {
        // masonry: put each card in the currently shorter column
        let avail = ui.available_width();
        let two = avail > 860.0;
        if !two {
            for g in groups {
                self.group_card(ui, ctx, g);
                ui.add_space(10.0);
            }
            return;
        }
        let mut cols: [Vec<&Group>; 2] = [vec![], vec![]];
        let mut hgt = [0usize; 2];
        for g in groups {
            let est = 3 + g.rows.len() + g.rows.iter().map(|r| r.value.chars().count() / 48).sum::<usize>() + if g.meter.is_some() { 2 } else { 0 };
            let i = if hgt[0] <= hgt[1] { 0 } else { 1 };
            cols[i].push(g);
            hgt[i] += est;
        }
        ui.columns(2, |c| {
            for (i, col) in cols.iter().enumerate() {
                for g in col {
                    self.group_card(&mut c[i], ctx, g);
                    c[i].add_space(10.0);
                }
            }
        });
    }

    fn group_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, g: &Group) {
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(&g.title).size(16.0).strong()).truncate());
                if let Some((t, l)) = &g.badge {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::Frame::new().fill(lv_color(*l).linear_multiply(0.12)).stroke(Stroke::new(1.0, lv_color(*l).linear_multiply(0.5))).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 2)).show(ui, |ui| {
                            ui.label(RichText::new(t).color(lv_color(*l)).size(12.5).strong());
                        });
                    });
                }
            });
            if !g.subtitle.is_empty() && g.subtitle != g.title {
                ui.label(RichText::new(&g.subtitle).color(MUTED).size(12.5));
            }
            if let Some((f, l, label)) = &g.meter {
                ui.add_space(2.0);
                meter(ui, *f, lv_color(*l), 8.0);
                ui.label(RichText::new(label).color(MUTED).size(12.0));
            }
            ui.add_space(4.0);
            let key_w = (ui.available_width() * 0.38).clamp(110.0, 210.0);
            let mut copy: Option<(String, String)> = None;
            for row in &g.rows {
                let top = ui.cursor().top();
                let resp = ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(key_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(key_w);
                        ui.add(egui::Label::new(RichText::new(&row.key).color(MUTED).size(13.5)).wrap());
                    });
                    let color = row.level.map(lv_color).unwrap_or(TEXT);
                    ui.add(egui::Label::new(RichText::new(&row.value).color(color).size(13.5)).wrap());
                });
                let rect = egui::Rect::from_min_max(egui::pos2(resp.response.rect.left() - 6.0, top - 2.0), egui::pos2(ui.max_rect().right() + 6.0, resp.response.rect.bottom() + 2.0));
                let hit = ui.interact(rect, egui::Id::unique(("row", &g.title, &row.key, top as i32)), Sense::click());
                if hit.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(6), Color32::from_white_alpha(8));
                }
                if hit.on_hover_text(crate::i18n::t("คลิกเพื่อคัดลอก")).clicked() {
                    copy = Some((row.value.clone(), crate::i18n::tf("คัดลอก \"{0}\" แล้ว", &[(row.key).to_string()])));
                }
            }
            if let Some((t, l)) = copy {
                self.copy(ctx, t, l);
            }
        });
    }

    fn search_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, r: &Report) {
        let q = self.search.trim().to_lowercase();
        let mut groups = Vec::new();
        for sec in &r.sections {
            for g in &sec.groups {
                let title_hit = g.title.to_lowercase().contains(&q) || sec.title.to_lowercase().contains(&q);
                let rows: Vec<_> = g.rows.iter().filter(|row| title_hit || row.key.to_lowercase().contains(&q) || row.value.to_lowercase().contains(&q)).cloned().collect();
                if !rows.is_empty() {
                    let mut ng = g.clone();
                    ng.title = format!("{} › {}", sec.title, g.title);
                    ng.rows = rows;
                    ng.meter = None;
                    groups.push(ng);
                }
            }
        }
        if groups.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(crate::i18n::t("ไม่พบข้อมูลที่ตรงกับคำค้น")).color(MUTED).size(16.0)));
            return;
        }
        self.groups_view(ui, ctx, &groups);
    }
}

fn summary_text(r: &Report) -> String {
    let s = &r.summary;
    let mut o = String::from(crate::i18n::t("สเปกเครื่อง (Aditech PC Spec)\n"));
    for (k, v, d) in [("CPU", &s.cpu, &s.cpu_detail), ("GPU", &s.gpu, &s.gpu_detail), ("RAM", &s.ram, &s.ram_detail), ("Mainboard", &s.board, &s.board_detail), ("Storage", &s.storage, &s.storage_detail), ("Display", &s.display, &s.display_detail), ("OS", &s.os, &s.os_detail)] {
        if !v.is_empty() {
            o.push_str(&format!("• {k}: {v}{}\n", if d.is_empty() { String::new() } else { format!(" ({d})") }));
        }
    }
    o
}

#[cfg(windows)]
fn relaunch_as_admin() {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let Ok(exe) = std::env::current_exe() else { return };
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let h = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    // > 32 means it started; otherwise the user said no to the UAC prompt
    if h as isize > 32 {
        std::process::exit(0);
    }
}

// ---------------------------------------------------------------------------
// Startup: OpenGL first, then wgpu, then a message box — never vanish silently.
// ---------------------------------------------------------------------------

const RENDERER_ENV: &str = "ADITECH_PCSPEC_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-pc-spec-error.txt")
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
    aditech_update::start("spec", "Aditech PC Spec", env!("ADITECH_VERSION"));
    i18n::init();
    let use_glow = !(std::env::var(RENDERER_ENV).map(|v| v == "wgpu").unwrap_or(false) || std::env::args().any(|a| a == "--dx"));

    std::panic::set_hook(Box::new(move |info| {
        // panics on worker threads (data collection) are caught there; just log them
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
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([820.0, 560.0]),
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

#[cfg(all(test, feature = "demo"))]
mod tests {
    #[test]
    fn export_demo_report() {
        let r = crate::collect::collect_all();
        std::fs::write("/tmp/spec-report.html", crate::export::to_html(&r)).unwrap();
        std::fs::write("/tmp/spec-report.txt", crate::export::to_text(&r)).unwrap();
    }
}

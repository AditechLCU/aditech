//! Colours and small widgets shared by every page.

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

use crate::i18n::t;
use crate::pages::Action;

pub const BG: Color32 = Color32::from_rgb(13, 16, 22);
pub const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
pub const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
pub const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
pub const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
pub const MUTED: Color32 = Color32::from_rgb(150, 160, 180);
pub const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
pub const ORANGE: Color32 = Color32::from_rgb(251, 146, 60);
pub const BLUE: Color32 = Color32::from_rgb(96, 165, 250);
pub const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
pub const RED: Color32 = Color32::from_rgb(248, 113, 113);
pub const DARK_ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 28);

pub fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14))
}

pub fn note(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(color.linear_multiply(0.12)).stroke(Stroke::new(1.0, color.linear_multiply(0.45))).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(color));
    });
}

/// A short explanation shown in beginner mode only.
pub fn help(ui: &mut egui::Ui, pro: bool, text: &str) {
    if !pro {
        note(ui, &format!("💡 {text}"), BLUE);
        ui.add_space(4.0);
    }
}

pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(15.5).strong());
}

/// A small coloured tag. Drawn as one widget, so it wraps correctly in wrapped rows.
pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.add(egui::Button::new(RichText::new(text).size(12.0).color(color)).fill(color.linear_multiply(0.18)).stroke(Stroke::NONE).corner_radius(CornerRadius::same(9)).wrap_mode(egui::TextWrapMode::Extend).min_size(Vec2::new(0.0, 22.0)).sense(egui::Sense::hover()));
}

/// Lays out `n` fixed-width items in rows that fit the width (frames do not wrap by themselves).
pub fn grid_rows(ui: &mut egui::Ui, n: usize, item_w: f32, gap: f32, mut add: impl FnMut(&mut egui::Ui, usize)) {
    let per = (((ui.available_width() + gap) / (item_w + gap)).floor() as usize).max(1);
    let mut i = 0;
    while i < n {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for k in i..(i + per).min(n) {
                add(ui, k);
            }
        });
        ui.add_space(gap);
        i += per;
    }
}

pub fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(DARK_ON_ACCENT).strong()).fill(ACCENT).min_size(Vec2::new(0.0, 32.0))).clicked()
}

pub fn danger(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(RED.linear_multiply(0.8)).min_size(Vec2::new(0.0, 32.0))).clicked()
}

pub fn kv(ui: &mut egui::Ui, k: &str, v: &str) {
    ui.label(RichText::new(k).color(MUTED));
    ui.label(v);
    ui.end_row();
}

/// A copyable monospace value.
pub fn mono(ui: &mut egui::Ui, v: &str) {
    if ui.add(egui::Label::new(RichText::new(v).monospace().size(12.0)).wrap().sense(egui::Sense::click())).on_hover_text(t("คลิกเพื่อคัดลอก")).clicked() {
        ui.ctx().copy_text(v.to_string());
    }
}

pub fn human(n: u64) -> String {
    const U: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < 3 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// Short number for tables: no needless zeros.
pub fn fmt_num(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// Colour from blue (low) through green/yellow to red (high), for map cells.
pub fn heat(f: f64) -> Color32 {
    let f = if f.is_finite() { f.clamp(0.0, 1.0) as f32 } else { 0.0 };
    let stops = [(0.0, [37, 99, 235]), (0.35, [20, 184, 166]), (0.6, [132, 204, 22]), (0.8, [234, 179, 8]), (1.0, [220, 38, 38])];
    for w in stops.windows(2) {
        let (a, ca) = w[0];
        let (b, cb) = w[1];
        if f <= b {
            let k = (f - a) / (b - a);
            let m = |x: i32, y: i32| (x as f32 + (y - x) as f32 * k) as u8;
            return Color32::from_rgb(m(ca[0], cb[0]), m(ca[1], cb[1]), m(ca[2], cb[2]));
        }
    }
    Color32::from_rgb(220, 38, 38)
}

pub struct Confirm {
    pub title: String,
    pub body: String,
    pub yes: String,
    pub danger: bool,
    pub action: Action,
}

/// Shows the confirm dialog. Returns the action when the user agrees; keeps it open otherwise.
pub fn confirm_modal(ctx: &egui::Context, c: Confirm, slot: &mut Option<Confirm>) -> Option<Action> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(RichText::new(&c.title).size(17.0).strong());
        ui.add_space(6.0);
        ui.label(&c.body);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let yes = if c.danger { danger(ui, &c.yes, true) } else { primary(ui, &c.yes, true) };
            if yes {
                answer = Some(true);
            }
            if ui.button(t("ยกเลิก")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    match answer {
        Some(true) => Some(c.action),
        Some(false) => None,
        None => {
            *slot = Some(c);
            None
        }
    }
}

/// File dialog for ECU files.
pub fn pick_ecu_file() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter(t("ไฟล์ ECU"), &["bin", "ori", "mod", "hex", "ihex", "s19", "s28", "s37", "srec", "mot", "dat", "rom", "img", "full", "msq"])
        .add_filter(t("ทุกไฟล์"), &["*"])
        .pick_file()
}

//! Colours and small widgets.

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};

pub const BG: Color32 = Color32::from_rgb(12, 15, 26);
pub const PANEL: Color32 = Color32::from_rgb(21, 26, 42);
pub const PANEL_2: Color32 = Color32::from_rgb(31, 38, 60);
pub const BORDER: Color32 = Color32::from_rgb(46, 56, 86);
pub const TEXT: Color32 = Color32::from_rgb(234, 238, 248);
pub const MUTED: Color32 = Color32::from_rgb(154, 164, 190);
pub const ACCENT: Color32 = Color32::from_rgb(255, 172, 64);
pub const ON_ACCENT: Color32 = Color32::from_rgb(46, 22, 2);
pub const GREEN: Color32 = Color32::from_rgb(74, 222, 160);
pub const AMBER: Color32 = Color32::from_rgb(255, 205, 96);
pub const RED: Color32 = Color32::from_rgb(255, 118, 118);
pub const BLUE: Color32 = Color32::from_rgb(120, 178, 255);

pub fn setup(ctx: &egui::Context) {
    crate::i18n::apply_fonts(ctx);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.extreme_bg_color = Color32::from_rgb(9, 11, 20);
    v.faint_bg_color = Color32::from_rgb(25, 31, 50);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(120, 78, 22);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.noninteractive, &mut v.widgets.open] { w.corner_radius = CornerRadius::same(8); }
    v.widgets.inactive.bg_fill = PANEL_2;
    v.widgets.inactive.weak_bg_fill = PANEL_2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 53, 82);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.linear_multiply(0.6));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.window_margin = Margin::same(18);
        s.spacing.button_padding = Vec2::new(13.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(13.0));
    });
}

pub fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui)
    });
}

pub fn primary(ui: &mut egui::Ui, s: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(s).strong().color(ON_ACCENT)).fill(ACCENT).stroke(Stroke::NONE)).clicked()
}

pub fn tab(ui: &mut egui::Ui, on: bool, s: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(s).strong().color(if on { ON_ACCENT } else { TEXT })).fill(if on { ACCENT } else { PANEL }).corner_radius(18)).clicked()
}

/// A choice out of a few, side by side.
pub fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, v: &mut T, all: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| for (x, s) in all { if ui.add(egui::Button::selectable(*v == *x, *s)).clicked() { *v = *x; } });
}

/// The two big buttons of the first page.
pub fn big(ui: &mut egui::Ui, w: f32, icon: &str, title: &str, sub: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 168.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    p.rect(r, 14.0, if hot { PANEL_2 } else { PANEL }, Stroke::new(if hot { 1.5 } else { 1.0 }, if hot { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
    p.text(r.center_top() + Vec2::new(0.0, 40.0), egui::Align2::CENTER_CENTER, icon, FontId::proportional(34.0), ACCENT);
    p.text(r.center_top() + Vec2::new(0.0, 82.0), egui::Align2::CENTER_CENTER, title, FontId::proportional(21.0), TEXT);
    let mut job = egui::text::LayoutJob::simple(sub.into(), FontId::proportional(13.5), MUTED, w - 44.0);
    job.halign = egui::Align::Center;
    let g = p.layout_job(job);
    p.galley(r.center_top() + Vec2::new(0.0, 102.0), g, MUTED);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    resp.clicked()
}

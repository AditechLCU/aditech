// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod scan;

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};
use scan::{Phase, ScanState, Shared};

const APP_NAME: &str = "Aditech IP Scanner";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

const BG: Color32 = Color32::from_rgb(13, 16, 22);
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
const PANEL_2: Color32 = Color32::from_rgb(30, 35, 46);
const BORDER: Color32 = Color32::from_rgb(42, 48, 62);
const TEXT: Color32 = Color32::from_rgb(230, 234, 242);
const MUTED: Color32 = Color32::from_rgb(140, 150, 170);
const ACCENT: Color32 = Color32::from_rgb(45, 212, 191); // teal
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const BLUE: Color32 = Color32::from_rgb(96, 165, 250);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const MAYBE_CELL: Color32 = Color32::from_rgb(122, 84, 18);
const FREE_CELL: Color32 = Color32::from_rgb(34, 40, 52);

fn setup_style(ctx: &egui::Context) {
    // Thai-capable fallback font from the OS (egui's built-in fonts have no Thai glyphs)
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

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, add);
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Online,
    Free,
    Map,
}

struct App {
    state: Shared,
    range: String,
    /// the networks of this PC (LAN and Wi-Fi can be two different ones)
    nets: Vec<scan::Net>,
    tab: Tab,
    filter: String,
    toast: Option<(String, Instant)>,
    error: Option<String>,
    logo: Option<egui::TextureHandle>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let range = scan::detect_network().map(|n| n.cidr()).unwrap_or_else(|| "192.168.1.0/24".into());
        let mut app = App {
            state: Arc::new(Mutex::new(ScanState::default())),
            range,
            nets: scan::list_networks(),
            tab: Tab::Online,
            filter: String::new(),
            toast: None,
            error: None,
            logo: None,
        };
        app.start_scan(&cc.egui_ctx);
        app
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        if matches!(self.state.lock().unwrap().phase, Phase::Probing | Phase::Arp | Phase::Names) {
            return;
        }
        match scan::make_net(&self.range) {
            Ok(net) => {
                self.error = None;
                self.range = net.cidr();
                let ctx = ctx.clone();
                scan::spawn_scan(net, self.state.clone(), move || ctx.request_repaint());
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn copy(&mut self, ctx: &egui::Context, text: String, label: String) {
        ctx.copy_text(text);
        self.toast = Some((label, Instant::now()));
    }
}

/// Snapshot of state for drawing (so the mutex is not held while painting).
struct View {
    phase: Phase,
    done: usize,
    total: usize,
    hosts: Vec<scan::Host>,
    net: Option<scan::Net>,
    elapsed: Option<Duration>,
    running_for: Option<Duration>,
    doubtful: std::collections::BTreeMap<u32, scan::Doubt>,
    rounds: u32,
    watching: bool,
    checked: Option<Duration>,
}

impl View {
    fn from(s: &ScanState) -> Self {
        View {
            phase: s.phase,
            done: s.done,
            total: s.total,
            hosts: s.hosts.values().cloned().collect(),
            net: s.net.clone(),
            elapsed: s.elapsed,
            running_for: s.started.map(|t| t.elapsed()),
            doubtful: s.doubtful.clone(),
            rounds: s.rounds,
            watching: s.watching,
            checked: s.checked.map(|t| t.elapsed()),
        }
    }
    fn running(&self) -> bool {
        matches!(self.phase, Phase::Probing | Phase::Arp | Phase::Names)
    }
    fn online_set(&self) -> std::collections::HashSet<u32> {
        self.hosts.iter().map(|h| u32::from(h.ip)).collect()
    }
    fn free_ips(&self) -> Vec<Ipv4Addr> {
        let Some(net) = &self.net else { return vec![] };
        let on = self.online_set();
        net.hosts().into_iter().filter(|ip| !on.contains(&u32::from(*ip)) && !self.doubtful.contains_key(&u32::from(*ip))).collect()
    }
}

/// Who used the address, and how long ago.
fn seen_tip(t: u64, mac: &str, name: &str) -> String {
    let min = scan::now().saturating_sub(t) / 60;
    let ago = match min {
        0..=59 => crate::i18n::tf("เห็นล่าสุดเมื่อ {0} นาทีก่อน", &[min.max(1).to_string()]),
        60..=2879 => crate::i18n::tf("เห็นล่าสุดเมื่อ {0} ชั่วโมงก่อน", &[(min / 60).to_string()]),
        _ => crate::i18n::tf("เห็นล่าสุดเมื่อ {0} วันก่อน", &[(min / 1440).to_string()]),
    };
    format!("{}\nMAC: {}\n{ago}", if name.is_empty() { crate::i18n::t("ไม่ทราบชื่อ") } else { name }, if mac.is_empty() { "—" } else { mac })
}

fn free_ranges(free: &[Ipv4Addr]) -> Vec<(Ipv4Addr, Ipv4Addr, u32)> {
    let mut out: Vec<(Ipv4Addr, Ipv4Addr, u32)> = Vec::new();
    for ip in free {
        let v = u32::from(*ip);
        if let Some(last) = out.last_mut() {
            if u32::from(last.1) + 1 == v {
                last.1 = *ip;
                last.2 += 1;
                continue;
            }
        }
        out.push((*ip, *ip, 1));
    }
    out
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let view = View::from(&self.state.lock().unwrap());
        #[cfg(feature = "demo")]
        if let Some(n) = &view.net { self.range = n.cidr(); }
        let free = if view.phase == Phase::Idle { vec![] } else { view.free_ips() };

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(20)))
            .show(root, |ui| {
                self.header(ui, ctx, &view);
                ui.add_space(6.0);
                self.stats(ui, &view, free.len());
                ui.add_space(6.0);
                self.tabs(ui, &view, free.len());
                ui.add_space(4.0);
                match self.tab {
                    Tab::Online => self.online_tab(ui, ctx, &view),
                    Tab::Free => self.free_tab(ui, ctx, &view, &free),
                    Tab::Map => self.map_tab(ui, ctx, &view),
                }
            });

        // toast
        if let Some((msg, t)) = &self.toast {
            let age = t.elapsed().as_secs_f32();
            if age < 1.8 {
                let alpha = ((1.8 - age) / 0.4).min(1.0);
                egui::Area::new(egui::Id::unique("toast"))
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(ACCENT.gamma_multiply(alpha))
                            .corner_radius(CornerRadius::same(20))
                            .inner_margin(Margin::symmetric(18, 9))
                            .show(ui, |ui| {
                                ui.label(RichText::new(format!("✔ {msg}")).color(Color32::from_rgb(8, 30, 28).gamma_multiply(alpha)).strong());
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(30));
            } else {
                self.toast = None;
            }
        }
        if view.running() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, view: &View) {
        ui.horizontal(|ui| {
            // logo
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
                    ui.label(RichText::new("IP Scanner").size(22.0).strong());
                    ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
                });
                let sub = match &view.net {
                    Some(n) => crate::i18n::tf("วง {0}  ·  การ์ดเครือข่าย {1}  ·  เครื่องนี้ {2}", &[(n.cidr()).to_string(), (n.iface).to_string(), (n.local_ip.map(|i| i.to_string()).unwrap_or("-".into())).to_string()]),
                    None => crate::i18n::t("สแกนหาอุปกรณ์ทุกตัวในวงแลน").into(),
                };
                ui.label(RichText::new(sub).color(MUTED).size(13.0));
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::i18n::picker_with(ui, 380.0);
                let running = view.running();
                let btn = egui::Button::new(
                    RichText::new(if running { crate::i18n::t("กำลังสแกน…") } else { crate::i18n::t("⟳  สแกน") }).strong().color(if running { MUTED } else { Color32::from_rgb(8, 30, 28) }),
                )
                .fill(if running { PANEL_2 } else { ACCENT })
                .min_size(Vec2::new(110.0, 36.0));
                if ui.add_enabled(!running, btn).clicked() {
                    self.start_scan(ctx);
                }
                let edit = egui::TextEdit::singleline(&mut self.range)
                    .hint_text("192.168.1.0/24")
                    .desired_width(170.0)
                    .min_size(Vec2::new(0.0, 36.0))
                    .align(Align2::LEFT_CENTER)
                    .font(FontId::monospace(14.0));
                let r = ui.add_enabled(!running, edit);
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.start_scan(ctx);
                }
                ui.label(RichText::new(crate::i18n::t("ช่วง IP")).color(MUTED));
            });
        });

        if let Some(e) = &self.error {
            ui.label(RichText::new(format!("⚠ {e}")).color(AMBER));
        }
        if self.nets.len() > 1 {
            let mut go = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("เครื่องนี้ต่ออยู่หลายวง:")).color(MUTED).size(12.5));
                for n in &self.nets {
                    let on = view.net.as_ref().is_some_and(|v| v.local_ip == n.local_ip);
                    if ui.add_enabled(!view.running(), egui::Button::selectable(on, format!("{}  {}", n.iface, n.cidr()))).clicked() { go = Some(n.cidr()); }
                }
            });
            if let Some(c) = go { self.range = c; self.start_scan(ctx); }
        }

        // progress bar
        let (frac, label) = match view.phase {
            Phase::Idle => (0.0, crate::i18n::t("พร้อม").to_string()),
            Phase::Probing => (
                0.85 * view.done as f32 / view.total.max(1) as f32,
                crate::i18n::tf("กำลังตรวจ {0}/{1} IP …", &[(view.done).to_string(), (view.total).to_string()]),
            ),
            Phase::Arp => (0.88, crate::i18n::tf("ถามซ้ำรอบที่ {0} หามือถือและเครื่องบน Wi-Fi ที่กำลังหลับ …", &[(view.rounds + 1).to_string()])),
            Phase::Names => (0.94, crate::i18n::t("กำลังค้นหาชื่ออุปกรณ์ …").into()),
            Phase::Done if view.watching => (1.0, crate::i18n::tf("สแกนเสร็จใน {0} วินาที  ·  ยังเฝ้าดูต่อ ถ้าเครื่องไหนตื่นจะเพิ่มให้เอง", &[format!("{:.1}", view.elapsed.map(|d| d.as_secs_f32()).unwrap_or(0.0))])),
            Phase::Done => (1.0, crate::i18n::tf("สแกนเสร็จใน {0} วินาที", &[format!("{:.1}", view.elapsed.map(|d| d.as_secs_f32()).unwrap_or(0.0))])),
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(3), PANEL_2);
        let mut fill = rect;
        fill.set_width(rect.width() * frac);
        p.rect_filled(fill, CornerRadius::same(3), if view.phase == Phase::Done { GREEN } else { ACCENT });
        if view.running() {
            // shimmer
            let t = view.running_for.map(|d| d.as_secs_f32()).unwrap_or(0.0);
            let x = fill.left() + (t * 0.8).fract() * fill.width().max(1.0);
            let shimmer = egui::Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(40.0, 6.0)).intersect(fill);
            p.rect_filled(shimmer, CornerRadius::same(3), Color32::from_white_alpha(60));
        }
        ui.label(RichText::new(label).color(MUTED).size(12.5));
    }

    fn stats(&self, ui: &mut egui::Ui, view: &View, free: usize) {
        let total = view.net.as_ref().map(|n| n.hosts().len()).unwrap_or(0);
        let named = view.hosts.iter().filter(|h| h.name.is_some()).count();
        let items = [
            (crate::i18n::t("ออนไลน์"), view.hosts.len().to_string(), GREEN, crate::i18n::t("อุปกรณ์ที่ตอบกลับ")),
            (crate::i18n::t("IP ว่าง"), free.to_string(), BLUE, crate::i18n::t("ถามซ้ำหลายรอบแล้วไม่มีใครตอบ")),
            (crate::i18n::t("รู้ชื่อ"), named.to_string(), AMBER, crate::i18n::t("อุปกรณ์ที่หาชื่อเจอ")),
            (crate::i18n::t("ทั้งหมด"), total.to_string(), MUTED, crate::i18n::t("IP ที่ใช้งานได้ในวง")),
        ];
        ui.columns(items.len(), |cols| {
            for (ui, (title, value, color, hint)) in cols.iter_mut().zip(items) {
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.5, color);
                        ui.label(RichText::new(title).color(MUTED));
                    });
                    ui.label(RichText::new(value).size(30.0).strong().color(TEXT));
                    ui.label(RichText::new(hint).color(MUTED).size(11.5));
                });
            }
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui, view: &View, free: usize) {
        ui.horizontal(|ui| {
            for (tab, label) in [
                (Tab::Online, crate::i18n::tf("อุปกรณ์ออนไลน์  {0}", &[(view.hosts.len()).to_string()])),
                (Tab::Free, crate::i18n::tf("IP ว่าง  {0}", &[(free).to_string()])),
                (Tab::Map, crate::i18n::t("แผนผัง IP").to_string()),
            ] {
                let selected = self.tab == tab;
                let btn = egui::Button::new(RichText::new(label).color(if selected { Color32::from_rgb(8, 30, 28) } else { TEXT }).strong())
                    .fill(if selected { ACCENT } else { PANEL })
                    .stroke(Stroke::new(1.0, if selected { ACCENT } else { BORDER }))
                    .corner_radius(CornerRadius::same(18));
                if ui.add(btn).clicked() {
                    self.tab = tab;
                }
            }
            if self.tab == Tab::Online {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(crate::i18n::t("🔍 ค้นหา IP / ชื่อ / MAC")).desired_width(220.0));
                });
            }
        });
    }

    fn online_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, view: &View) {
        let f = self.filter.to_lowercase();
        let rows: Vec<&scan::Host> = view
            .hosts
            .iter()
            .filter(|h| {
                f.is_empty()
                    || h.ip.to_string().contains(&f)
                    || h.name.as_deref().unwrap_or("").to_lowercase().contains(&f)
                    || h.mac.as_deref().unwrap_or("").to_lowercase().contains(&f)
            })
            .collect();

        card(ui, |ui| {
            ui.set_min_size(ui.available_size());
            if rows.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(if view.running() { crate::i18n::t("กำลังค้นหาอุปกรณ์…") } else { crate::i18n::t("ไม่พบอุปกรณ์") }).color(MUTED));
                });
                return;
            }
            let widths = [150.0, 0.0, 170.0, 90.0, 70.0];
            let name_w = (ui.available_width() - widths.iter().sum::<f32>() - 70.0).clamp(160.0, 420.0);
            let col = |i: usize| if i == 1 { name_w } else { widths[i] };

            // header row (painted at the same x positions as the cells)
            let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
            let mut hx = hrect.left() + 18.0;
            for (i, h) in ["IP", crate::i18n::t("ชื่ออุปกรณ์"), "MAC", crate::i18n::t("ที่มาชื่อ"), "Ping"].iter().enumerate() {
                ui.painter().text(egui::pos2(hx, hrect.center().y), Align2::LEFT_CENTER, *h, FontId::proportional(12.5), MUTED);
                hx += col(i) + 8.0;
            }
            ui.separator();

            let mut copy: Option<(String, String)> = None;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (idx, h) in rows.iter().enumerate() {
                    let row_h = 34.0;
                    let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
                    let hovered = row_resp.hovered();
                    let p = ui.painter();
                    if hovered {
                        p.rect_filled(row_rect, CornerRadius::same(8), PANEL_2);
                    } else if idx % 2 == 1 {
                        p.rect_filled(row_rect, CornerRadius::same(8), Color32::from_rgb(25, 29, 39));
                    }
                    let dot_color = if h.is_self { BLUE } else { GREEN };
                    p.circle_filled(egui::pos2(row_rect.left() + 10.0, row_rect.center().y), 4.5, dot_color);

                    let mut x = row_rect.left() + 18.0;
                    let y = row_rect.center().y;
                    let mut cell = |text: String, w: f32, font: FontId, color: Color32| {
                        let galley = ui.painter().layout(text, font, color, w - 8.0);
                        let pos = egui::pos2(x, y - galley.size().y / 2.0);
                        ui.painter().with_clip_rect(egui::Rect::from_min_size(egui::pos2(x, row_rect.top()), Vec2::new(w - 6.0, row_h))).galley(pos, galley, color);
                        x += w + 8.0;
                    };
                    cell(h.ip.to_string(), col(0), FontId::monospace(14.0), TEXT);
                    let (name, ncol) = match &h.name {
                        Some(n) if h.is_self => (crate::i18n::tf("{0}  (เครื่องนี้)", &[(n).to_string()]), BLUE),
                        Some(n) => (n.clone(), TEXT),
                        None => (crate::i18n::t("ไม่ทราบชื่อ").to_string(), MUTED),
                    };
                    cell(name, col(1), FontId::proportional(14.5), ncol);
                    cell(h.mac.clone().unwrap_or("—".into()), col(2), FontId::monospace(13.0), MUTED);
                    cell(if h.name_src.is_empty() { "—".into() } else { h.name_src.to_string() }, col(3), FontId::proportional(13.0), MUTED);
                    let (ping, pcol) = match h.rtt_ms {
                        Some(ms) if ms < 20 => (format!("{ms} ms"), GREEN),
                        Some(ms) if ms < 100 => (format!("{ms} ms"), AMBER),
                        Some(ms) => (format!("{ms} ms"), Color32::from_rgb(248, 113, 113)),
                        None => ("—".into(), MUTED),
                    };
                    cell(ping, col(4), FontId::proportional(13.0), pcol);

                    let found = h.found_by.join(" + ");
                    let resp = row_resp.on_hover_text(crate::i18n::tf("คลิกเพื่อคัดลอก IP\nตรวจพบด้วย: {0}", &[(found).to_string()]));
                    if resp.clicked() {
                        copy = Some((h.ip.to_string(), crate::i18n::tf("คัดลอก {0} แล้ว", &[(h.ip).to_string()])));
                    }
                    resp.context_menu(|ui| {
                        if ui.button(crate::i18n::t("คัดลอก IP")).clicked() {
                            copy = Some((h.ip.to_string(), crate::i18n::t("คัดลอก IP แล้ว").into()));
                            ui.close();
                        }
                        if let Some(m) = &h.mac {
                            if ui.button(crate::i18n::t("คัดลอก MAC")).clicked() {
                                copy = Some((m.clone(), crate::i18n::t("คัดลอก MAC แล้ว").into()));
                                ui.close();
                            }
                        }
                        if let Some(n) = &h.name {
                            if ui.button(crate::i18n::t("คัดลอกชื่อ")).clicked() {
                                copy = Some((n.clone(), crate::i18n::t("คัดลอกชื่อแล้ว").into()));
                                ui.close();
                            }
                        }
                    });
                    ui.add_space(2.0);
                }
            });
            if let Some((t, l)) = copy {
                self.copy(ctx, t, l);
            }
        });
    }

    fn free_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, view: &View, free: &[Ipv4Addr]) {
        let ranges = free_ranges(free);
        let mut copy: Option<(String, String)> = None;

        card(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tf("IP ว่าง {0} ตัว  ·  {1} ช่วง", &[(free.len()).to_string(), (ranges.len()).to_string()])).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!free.is_empty(), egui::Button::new(crate::i18n::t("คัดลอกทั้งหมด"))).clicked() {
                        let all = free.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
                        copy = Some((all, crate::i18n::tf("คัดลอก {0} IP แล้ว", &[(free.len()).to_string()])));
                    }
                });
            });
            ui.label(
                RichText::new(crate::i18n::tf("“ว่าง” = ถามซ้ำ {0} รอบแล้วไม่มีใครตอบ เครื่องที่ปิดอยู่อาจยังจอง IP ไว้ ถ้าจะตั้ง IP ถาวรให้เลือกนอกช่วง DHCP ของเราเตอร์", &[view.rounds.to_string()]))
                    .color(MUTED)
                    .size(12.0),
            );
            let old = view.checked.map(|d| d.as_secs() / 60).unwrap_or(0);
            if view.net.as_ref().is_some_and(|n| !n.direct()) {
                ui.label(RichText::new(crate::i18n::t("⚠ วงนี้ไม่ใช่วงที่เครื่องนี้ต่ออยู่ ตรวจได้แค่ ping กับพอร์ต รายการ IP ว่างจึงเชื่อถือไม่ได้")).color(AMBER).size(12.5));
            } else if view.doubtful.values().any(|d| matches!(d, scan::Doubt::Proxy(_))) {
                ui.label(RichText::new(crate::i18n::t("⚠ เราเตอร์วงนี้ตอบแทนทุก IP (Proxy ARP) จึงบอกไม่ได้ว่า IP ไหนว่าง ให้ดูรายชื่อเครื่องในหน้าเราเตอร์")).color(AMBER).size(12.5));
            } else if !view.running() && !view.watching && old >= 5 {
                ui.label(RichText::new(crate::i18n::tf("⚠ ผลนี้ตรวจไว้เมื่อ {0} นาทีก่อน กดสแกนใหม่ก่อนนำ IP ไปใช้", &[old.to_string()])).color(AMBER).size(12.5));
            } else if !view.running() {
                ui.label(RichText::new(crate::i18n::t("ถ้าเครื่องที่ใช้ Wi-Fi อยู่ไม่ขึ้นเลยสักเครื่อง เราเตอร์อาจแยกเครื่อง Wi-Fi ออกจากกัน (Guest / AP Isolation) ให้ดูรายชื่อเครื่องในหน้าเราเตอร์แทน")).color(MUTED).size(12.0));
            }
            if view.running() {
                ui.label(RichText::new(crate::i18n::t("⏳ ยังสแกนไม่เสร็จ ตัวเลขยังเปลี่ยนได้")).color(AMBER).size(12.5));
            }
            ui.add_space(6.0);

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let seen: Vec<_> = view.doubtful.iter().filter_map(|(k, d)| match d { scan::Doubt::Seen(t, mac, name) => Some((Ipv4Addr::from(*k), *t, mac, name)), _ => None }).collect();
                if !seen.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::tf("อาจไม่ว่าง {0} ตัว: เคยมีเครื่องใช้ แต่ตอนนี้ไม่ตอบ", &[seen.len().to_string()])).color(AMBER).strong());
                        if ui.small_button(crate::i18n::t("ลืมประวัติ")).on_hover_text(crate::i18n::t("ลบรายการ IP ที่เคยเจอจากการสแกนครั้งก่อน ๆ (เก็บไว้ในเครื่องนี้ 14 วัน)")).clicked() {
                            scan::forget(&self.state);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (ip, t, mac, name) in &seen {
                            let btn = egui::Button::new(RichText::new(ip.to_string()).monospace().size(13.0).color(AMBER))
                                .fill(AMBER.linear_multiply(0.08))
                                .stroke(Stroke::new(1.0, AMBER.linear_multiply(0.35)))
                                .min_size(Vec2::new(122.0, 26.0));
                            ui.add(btn.sense(Sense::hover())).on_hover_text(seen_tip(*t, mac, name));
                        }
                    });
                    ui.add_space(12.0);
                }
                ui.label(RichText::new(crate::i18n::t("ช่วงที่ว่าง")).color(MUTED).strong());
                ui.horizontal_wrapped(|ui| {
                    for (a, b, n) in &ranges {
                        let text = if n == &1 { a.to_string() } else { format!("{a} – {}   ({n})", b.octets()[3]) };
                        let btn = egui::Button::new(RichText::new(text).monospace().color(BLUE))
                            .fill(BLUE.linear_multiply(0.08))
                            .stroke(Stroke::new(1.0, BLUE.linear_multiply(0.35)))
                            .corner_radius(CornerRadius::same(8));
                        if ui.add(btn).on_hover_text(crate::i18n::t("คลิกเพื่อคัดลอก IP แรกของช่วง")).clicked() {
                            copy = Some((a.to_string(), crate::i18n::tf("คัดลอก {0} แล้ว", &[(a).to_string()])));
                        }
                    }
                });
                ui.add_space(12.0);
                ui.label(RichText::new(crate::i18n::t("ทุก IP ที่ว่าง (คลิกเพื่อคัดลอก)")).color(MUTED).strong());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for ip in free {
                        let btn = egui::Button::new(RichText::new(ip.to_string()).monospace().size(13.0))
                            .fill(PANEL_2)
                            .stroke(Stroke::new(1.0, BORDER))
                            .min_size(Vec2::new(122.0, 26.0));
                        if ui.add(btn).clicked() {
                            copy = Some((ip.to_string(), crate::i18n::tf("คัดลอก {0} แล้ว", &[(ip).to_string()])));
                        }
                    }
                });
            });
        });
        if let Some((t, l)) = copy {
            self.copy(ctx, t, l);
        }
    }

    fn map_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, view: &View) {
        let Some(net) = view.net.clone() else { return };
        let by_ip: std::collections::HashMap<u32, &scan::Host> = view.hosts.iter().map(|h| (u32::from(h.ip), h)).collect();
        let mut copy: Option<(String, String)> = None;

        card(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                for (c, l) in [(GREEN, crate::i18n::t("ออนไลน์")), (BLUE, crate::i18n::t("เครื่องนี้")), (MAYBE_CELL, crate::i18n::t("อาจไม่ว่าง")), (FREE_CELL, crate::i18n::t("ว่าง")), (Color32::from_rgb(20, 23, 30), "network / broadcast")] {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(4), c);
                    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                    ui.label(RichText::new(l).color(MUTED).size(12.5));
                    ui.add_space(8.0);
                }
            });
            ui.add_space(6.0);

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let per_row = 16usize;
                let gap = 5.0;
                let cell = ((ui.available_width() - 16.0 - gap * (per_row as f32 - 1.0)) / per_row as f32).clamp(28.0, 64.0);
                let cell_h = (cell * 0.62).max(26.0);
                let size = net.size();
                let blocks = (size / 256).max(1);
                for blk in 0..blocks {
                    let blk_base = net.base + blk * 256.min(size);
                    if blocks > 1 {
                        ui.label(RichText::new(format!("{}.x", Ipv4Addr::from(blk_base).octets()[..3].iter().map(|o| o.to_string()).collect::<Vec<_>>().join("."))).color(MUTED).strong());
                    }
                    let n_in_blk = size.min(256);
                    let rows = (n_in_blk as usize).div_ceil(per_row);
                    for r in 0..rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                            for c in 0..per_row {
                                let i = (r * per_row + c) as u32;
                                if i >= n_in_blk { break; }
                                let v = blk_base + i;
                                let ip = Ipv4Addr::from(v);
                                let is_edge = net.prefix < 31 && (v == net.base || v == net.base + size - 1);
                                let host = by_ip.get(&v);
                                let (fill, txt) = match host {
                                    Some(h) if h.is_self => (BLUE, Color32::from_rgb(8, 20, 40)),
                                    Some(_) => (GREEN, Color32::from_rgb(6, 32, 22)),
                                    None if is_edge => (Color32::from_rgb(20, 23, 30), Color32::from_rgb(70, 76, 90)),
                                    None if view.doubtful.contains_key(&v) => (MAYBE_CELL, Color32::from_rgb(255, 226, 160)),
                                    None => (FREE_CELL, MUTED),
                                };
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell, cell_h), Sense::click());
                                let hovered = resp.hovered();
                                let p = ui.painter();
                                p.rect_filled(rect, CornerRadius::same(6), if hovered { fill.gamma_multiply(1.25) } else { fill });
                                if hovered {
                                    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.5, TEXT), StrokeKind::Inside);
                                }
                                p.text(rect.center(), Align2::CENTER_CENTER, ip.octets()[3].to_string(), FontId::monospace(12.5), txt);

                                let tip = match host {
                                    Some(h) => format!(
                                        "{}\n{}\nMAC: {}\nPing: {}",
                                        h.ip,
                                        h.name.clone().unwrap_or(crate::i18n::t("ไม่ทราบชื่อ").into()),
                                        h.mac.clone().unwrap_or("—".into()),
                                        h.rtt_ms.map(|m| format!("{m} ms")).unwrap_or("—".into())
                                    ),
                                    None if is_edge => crate::i18n::tf("{0}\nใช้ไม่ได้ (network/broadcast)", &[(ip).to_string()]),
                                    None if view.doubtful.contains_key(&v) => match &view.doubtful[&v] {
                                        scan::Doubt::Seen(t, mac, name) => format!("{ip}\n{}\n{}", crate::i18n::t("อาจไม่ว่าง"), seen_tip(*t, mac, name)),
                                        scan::Doubt::Proxy(_) => format!("{ip}\n{}", crate::i18n::t("อาจไม่ว่าง")),
                                    },
                                    None => crate::i18n::tf("{0}\nว่าง — คลิกเพื่อคัดลอก", &[(ip).to_string()]),
                                };
                                if resp.on_hover_text(tip).clicked() && !is_edge {
                                    copy = Some((ip.to_string(), crate::i18n::tf("คัดลอก {0} แล้ว", &[(ip).to_string()])));
                                }
                            }
                        });
                    }
                    ui.add_space(10.0);
                }
            });
        });
        if let Some((t, l)) = copy {
            self.copy(ctx, t, l);
        }
    }
}

// ---------------------------------------------------------------------------
// Startup: try OpenGL first (most reliable on real-world Windows PCs), then fall back to
// wgpu (DirectX 12 / Vulkan, incl. Windows' WARP software renderer) in a fresh process,
// and if everything fails show a message box instead of vanishing silently.
// ---------------------------------------------------------------------------

const RENDERER_ENV: &str = "ADITECH_IPSCAN_RENDERER";

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("aditech-ip-scanner-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{:?}] {msg}", std::time::SystemTime::now());
    }
}

fn show_error(msg: &str) {
    let text = crate::i18n::tf("Aditech IP Scanner เปิดหน้าต่างไม่ได้\n\n{0}\n\nบันทึกรายละเอียดไว้ที่:\n{1}", &[(msg).to_string(), (log_path().display()).to_string()]);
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

/// Relaunch this exe using wgpu (DirectX 12 / Vulkan). Returns true if the child was started.
fn relaunch_with_fallback() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    std::process::Command::new(exe)
        .args(std::env::args().skip(1))
        .env(RENDERER_ENV, "wgpu")
        .spawn()
        .is_ok()
}

fn main() {
    aditech_update::start("scanner", "Aditech IP Scanner", env!("ADITECH_VERSION"));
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
            .with_inner_size([1060.0, 760.0])
            .with_min_inner_size([820.0, 560.0]),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };

    if let Err(e) = eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc))))) {
        let msg = format!("{} renderer failed: {e}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if use_glow && relaunch_with_fallback() {
            return;
        }
        show_error(&msg);
    }
}

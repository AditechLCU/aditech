// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod add;
mod bridge;
mod core;
mod i18n;
mod shell;
mod style;
mod text;

use crate::core::*;
use eframe::egui::{self, Align, Color32, Layout, Margin, RichText, Vec2};
use i18n::{t, tf};
use mdm_engine::download::{ConnStatus, State as Phase};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use style::*;

pub const APP_NAME: &str = "Aditech Download";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

#[derive(PartialEq, Clone, Copy)]
enum Page { List, Settings }
#[derive(PartialEq, Clone, Copy)]
enum Show { All, Active, Done, Trouble }

pub struct App {
    core: Arc<Mutex<Core>>,
    /// from the browser, waiting for a yes
    inbox: Arc<Mutex<Vec<New>>>,
    linked: Arc<AtomicBool>,
    port: bool,
    page: Page,
    show: Show,
    find: String,
    pick: Option<Id>,
    add: Option<add::Adding>,
    relink: Option<(Id, String)>,
    drop: Option<Id>,
    bell: Option<Instant>,
    ext: Option<Result<PathBuf, String>>,
    logo: Option<egui::TextureHandle>,
    edit: Settings,
    hash: String,
    /// started with Windows: begin minimized
    small: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, core: Core, args: Vec<String>, small: bool, door: Option<std::net::TcpListener>) -> Self {
        style::setup(&cc.egui_ctx);
        let edit = core.set.clone();
        let core = Arc::new(Mutex::new(core));
        let (inbox, linked) = (Arc::new(Mutex::new(vec![])), Arc::new(AtomicBool::new(false)));
        let (tx, rx) = std::sync::mpsc::channel();
        let home = home();
        let ctx = cc.egui_ctx.clone();
        let port = door.is_some();
        if let Some(l) = door { bridge::serve(l, edit.token.clone(), tx, { let c = ctx.clone(); move || c.request_repaint() }); }
        // the newest extension goes to where the browser already reads it
        if home.join("browser-extension").is_dir() { let _ = shell::extension(&home); }
        std::thread::spawn({
            let (core, inbox, linked) = (core.clone(), inbox.clone(), linked.clone());
            let mut copied = String::new();
            let mut board = None;
            let mut first = true;
            move || loop {
                let call = rx.recv_timeout(Duration::from_millis(250)).ok();
                let mut c = core.lock().unwrap();
                let mut ask: Vec<New> = vec![];
                match call {
                    Some(bridge::Call::Add(v)) => { linked.store(true, Relaxed); ask = v; }
                    Some(bridge::Call::Show(v)) => { ask = v.iter().filter_map(|s| address(s)).map(|u| New { url: u.into(), ..New::default() }).collect(); shell::front(); }
                    Some(bridge::Call::Seen) => linked.store(true, Relaxed),
                    None => {}
                }
                // the same file again under a fresh address: go on with what is there
                ask.retain(|n| match (c.waits_for(n), address(&n.url)) { (Some(id), Some(u)) => { c.new_link(id, u, Some(n)); false } _ => true });
                if !c.set.ask {
                    ask.retain(|n| match address(&n.url) { Some(u) if !n.name.is_empty() => { let d = c.folder_for(&n.name); c.add(u, n.name.clone(), d, n); false } _ => true });
                }
                if c.set.clipboard {
                    let b = board.get_or_insert_with(|| arboard::Clipboard::new().ok());
                    let now = b.as_mut().and_then(|b| b.get_text().ok()).unwrap_or_default();
                    if now != copied {
                        copied = now;
                        // not what was there before the program started
                        if !first { if let Some(u) = address(&copied) { if !kind(&mdm_engine::naming::address_name(&u)).is_empty() && c.same(&u).is_none() { ask.push(New { url: u.into(), ..New::default() }); } } }
                    }
                    first = false;
                } else { first = true; }
                c.tick();
                let busy = !c.live.is_empty() || !c.news.is_empty() || c.ended;
                drop(c);
                if !ask.is_empty() { inbox.lock().unwrap().extend(ask); shell::front(); ctx.request_repaint(); } else if busy { ctx.request_repaint(); }
            }
        });
        let a = App { core, inbox: inbox.clone(), linked, port, page: Page::List, show: Show::All, find: String::new(), pick: None, add: None, relink: None, drop: None, bell: None, ext: None, logo: None, edit, hash: String::new(), small };
        inbox.lock().unwrap().extend(args.iter().filter_map(|s| address(s)).map(|u| New { url: u.into(), ..New::default() }));
        a
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        if std::mem::take(&mut self.small) { ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)); }
        let got = std::mem::take(&mut *self.inbox.lock().unwrap());
        if !got.is_empty() {
            self.offered(ctx, got);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        {
            let mut c = self.core.lock().unwrap();
            if !c.news.is_empty() {
                c.news.clear();
                if !ctx.input(|i| i.focused) { ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational)); }
            }
            if c.ended { c.ended = false; self.bell = Some(Instant::now() + Duration::from_secs(60)); }
        }
        // a link dropped on the window or pasted anywhere
        let idle = self.add.is_none() && self.relink.is_none() && self.drop.is_none() && !ctx.egui_wants_keyboard_input();
        let pasted = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(s) = e { Some(s.clone()) } else { None }));
        if let Some(s) = pasted.filter(|s| idle && !addresses(s).is_empty()) { self.offered(ctx, addresses(&s).into_iter().map(|u| New { url: u.into(), ..New::default() }).collect()); if let Some(a) = &mut self.add { a.text = s; a.from_browser = false; } }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, ctx);
            ui.add_space(8.0);
            match self.page { Page::List => self.list(ui, ctx), Page::Settings => self.settings(ui) }
        });
        self.add_window(ctx);
        self.relink_window(ctx);
        self.drop_window(ctx);
        self.bell_window(ctx);
        ctx.request_repaint_after(Duration::from_millis(1000));
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.core.lock().unwrap().close(); }
}

fn window(ctx: &egui::Context, id: &str, w: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Modal::new(egui::Id::unique(id)).frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(14).inner_margin(18)).show(ctx, |ui| { ui.set_width(w); add(ui) });
}

fn number(ui: &mut egui::Ui, v: &mut u16) {
    let (mut h, mut m) = (*v / 60, *v % 60);
    ui.add(egui::DragValue::new(&mut h).range(0..=23).custom_formatter(|n, _| format!("{n:02}")));
    ui.label(":");
    ui.add(egui::DragValue::new(&mut m).range(0..=59).custom_formatter(|n, _| format!("{n:02}")));
    *v = h * 60 + m;
}

impl App {
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let tex = self.logo.get_or_insert_with(|| {
                let i = eframe::icon_data::from_png_bytes(ICON_PNG).expect("icon png");
                ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), egui::TextureOptions::LINEAR)
            });
            ui.add(egui::Image::new(&*tex).fit_to_exact_size(Vec2::splat(40.0)));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("Aditech").size(20.0).strong().color(ACCENT));
                    ui.label(RichText::new("Download").size(20.0).strong());
                });
                ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
            });
            ui.add_space(16.0);
            if tab(ui, self.page == Page::List, t("ดาวน์โหลด")) { self.page = Page::List; }
            if tab(ui, self.page == Page::Settings, t("ตั้งค่า")) { self.page = Page::Settings; self.edit = self.core.lock().unwrap().set.clone(); }
            ui.with_layout(Layout::right_to_left(Align::Center), i18n::picker);
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let core = self.core.clone();
        let mut c = core.lock().unwrap();
        ui.horizontal_wrapped(|ui| {
            if primary(ui, t("➕ เพิ่มลิงก์")) { self.add = Some(Default::default()); }
            let any = !c.live.is_empty() || c.tasks.iter().any(|t| t.status == Status::Waiting);
            if ui.add_enabled(any, egui::Button::new(t("หยุดทั้งหมด"))).clicked() { let v: Vec<Id> = c.tasks.iter().filter(|t| matches!(t.status, Status::Running | Status::Waiting)).map(|t| t.id).collect(); for i in v { c.pause(i); } }
            let some = c.tasks.iter().any(|t| matches!(t.status, Status::Paused | Status::Failed(_)));
            if ui.add_enabled(some, egui::Button::new(t("โหลดต่อทั้งหมด"))).clicked() { let v: Vec<Id> = c.tasks.iter().filter(|t| matches!(t.status, Status::Paused | Status::Failed(_))).map(|t| t.id).collect(); for i in v { c.resume(i); } }
            let mut on = c.set.limit_on;
            if ui.checkbox(&mut on, tf("จำกัดความเร็ว {0}/วินาที", &[text::size(c.set.limit as u64 * 1024)])).changed() { c.set.limit_on = on; c.apply(); }
            egui::ComboBox::from_id_salt("then").width(190.0).selected_text(then_text(c.then)).show_ui(ui, |ui| for x in [Then::Nothing, Then::Close, Then::Sleep, Then::Off] { ui.selectable_value(&mut c.then, x, then_text(x)); });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { let s = c.speed(); if s > 0 { ui.label(RichText::new(tf("{0}/วินาที", &[text::size(s)])).strong().size(17.0).color(GREEN)); } });
        });
        if !c.in_hours() && c.tasks.iter().any(|t| t.status == Status::Waiting) {
            ui.label(RichText::new(tf("ตั้งเวลาไว้ จะเริ่มโหลดตอน {0}", &[format!("{:02}:{:02}", c.set.from / 60, c.set.from % 60)])).color(AMBER));
        }
        let trouble = c.tasks.iter().filter(|t| matches!(t.status, Status::Failed(_))).count();
        ui.horizontal(|ui| {
            let mut s = self.show;
            let bad = format!("{} ({trouble})", t("มีปัญหา"));
            choice(ui, &mut s, &[(Show::All, t("ทุกรายการ")), (Show::Active, t("ยังไม่เสร็จ")), (Show::Done, t("เสร็จแล้ว")), (Show::Trouble, if trouble > 0 { &bad } else { t("มีปัญหา") })]);
            self.show = s;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.find).hint_text(t("ค้นหา")).desired_width(180.0));
                if self.show == Show::Done && c.tasks.iter().any(|t| t.status == Status::Done) && ui.button(t("ล้างรายการที่เสร็จ")).on_hover_text(t("เอาออกจากรายการเท่านั้น ไฟล์ยังอยู่")).clicked() {
                    let v: Vec<Id> = c.tasks.iter().filter(|t| t.status == Status::Done).map(|t| t.id).collect();
                    for i in v { c.remove(i, false); }
                }
            });
        });
        let f = self.find.to_lowercase();
        let ids: Vec<Id> = c.tasks.iter().filter(|x| match self.show { Show::All => true, Show::Active => !matches!(x.status, Status::Done), Show::Done => x.status == Status::Done, Show::Trouble => matches!(x.status, Status::Failed(_)) } && (f.is_empty() || x.name.to_lowercase().contains(&f) || x.url.as_str().to_lowercase().contains(&f))).map(|t| t.id).collect();
        if ids.is_empty() {
            ui.add_space(70.0);
            ui.vertical_centered(|ui| {
                if c.tasks.is_empty() {
                    ui.label(RichText::new(t("ยังไม่มีดาวน์โหลด")).size(22.0).strong());
                    ui.label(RichText::new(t("คัดลอกลิงก์แล้วกด Ctrl+V ในหน้านี้ได้เลย หรือต่อกับเบราว์เซอร์เพื่อรับไฟล์ที่กดดาวน์โหลด")).color(MUTED));
                    ui.add_space(10.0);
                    if ui.button(t("ต่อกับเบราว์เซอร์")).clicked() { self.page = Page::Settings; self.edit = c.set.clone(); }
                } else { ui.label(RichText::new(t("ไม่มีรายการในหน้านี้")).color(MUTED)); }
            });
            return;
        }
        if self.pick.is_some_and(|p| c.get(p).is_none()) { self.pick = None; }
        let detail = if self.pick.is_some() { 226.0 } else { 0.0 };
        let h = (ui.available_height() - detail).max(120.0);
        egui::ScrollArea::vertical().id_salt("list").max_height(h).auto_shrink([false, detail > 0.0]).show_rows(ui, 74.0, ids.len(), |ui, r| for id in &ids[r] { self.row(ui, &mut c, *id); });
        if let Some(id) = self.pick { ui.add_space(6.0); self.detail(ui, ctx, &mut c, id); }
    }

    fn row(&mut self, ui: &mut egui::Ui, c: &mut Core, id: Id) {
        let Some(x) = c.get(id).cloned() else { return };
        let live = c.live.get(&id).map(|l| (l.shot.clone(), l.speed()));
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 74.0), egui::Sense::click());
        if resp.clicked() { self.pick = if self.pick == Some(id) { None } else { Some(id) }; }
        if resp.double_clicked() && x.status == Status::Done && x.warn.is_none() { open(&x); }
        let on = self.pick == Some(id);
        ui.painter().rect(r, 10.0, if on || resp.hovered() { PANEL_2 } else { PANEL }, egui::Stroke::new(1.0, if on { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r.shrink2(Vec2::new(13.0, 8.0))).layout(Layout::right_to_left(Align::Center)));
        let ui = &mut u;
        match &x.status {
            Status::Done => {
                if ui.button("🗑").on_hover_text(t("ลบ")).clicked() { self.drop = Some(id); }
                if let Some(f) = &x.file { if ui.button(t("โฟลเดอร์")).clicked() { shell::show(f); } }
                if x.warn.is_none() && ui.button(t("เปิด")).clicked() { open(&x); }
            }
            s => {
                if ui.button("🗑").on_hover_text(t("ลบ")).clicked() { self.drop = Some(id); }
                match s {
                    Status::Running | Status::Waiting => if ui.button("⏸").on_hover_text(t("หยุดชั่วคราว")).clicked() { c.pause(id); },
                    Status::Failed(Why::NewLink) => if ui.button(t("ใส่ลิงก์ใหม่")).clicked() { self.relink = Some((id, String::new())); },
                    Status::Failed(Why::Changed | Why::Checksum) => if ui.button(t("โหลดใหม่ตั้งแต่ต้น")).clicked() { c.again(id); },
                    _ => if ui.button("▶").on_hover_text(t("โหลดต่อ")).clicked() { c.resume(id); },
                }
            }
        }
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            let icon = match core::kind(&x.name) { "Compressed" => "📦", "Programs" => "💻", "Documents" => "📄", "Music" => "🎵", "Video" => "🎬", "Pictures" => "🖼", _ => "📄" };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).color(ACCENT).size(17.0));
                ui.add(egui::Label::new(RichText::new(&x.name).strong().size(15.5)).truncate().selectable(false));
            });
            let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
            pieces(ui, bar, &x, live.as_ref().map(|l| &l.0));
            let (s, col) = status_line(&x, live.as_ref());
            ui.add(egui::Label::new(RichText::new(s).color(col).size(13.0)).truncate().selectable(false));
        });
    }

    fn detail(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, c: &mut Core, id: Id) {
        let Some(x) = c.get(id).cloned() else { return };
        let live = c.live.get(&id).map(|l| l.shot.clone());
        card(ui, |ui| {
            ui.set_height(186.0);
            egui::ScrollArea::vertical().id_salt("detail").auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("ลิงก์")).color(MUTED));
                    if ui.button(t("คัดลอก")).clicked() { ctx.copy_text(x.url.to_string()); }
                    ui.add(egui::Label::new(text::link(&x.url)).truncate());
                });
                ui.horizontal(|ui| { ui.label(RichText::new(t("เก็บที่")).color(MUTED)); ui.add(egui::Label::new(x.file.clone().unwrap_or_else(|| x.dir.join(&x.name)).display().to_string()).truncate()); });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tf("เพิ่มเมื่อ {0}", &[text::time(x.added)])).color(MUTED));
                    if let Some(f) = x.finished { ui.label(RichText::new(tf("เสร็จเมื่อ {0}", &[text::time(f)])).color(MUTED)); }
                });
                ui.horizontal_wrapped(|ui| {
                    if x.status == Status::Waiting {
                        if ui.button(t("เลื่อนขึ้น")).clicked() { c.swap(id, true); }
                        if ui.button(t("เลื่อนลง")).clicked() { c.swap(id, false); }
                    }
                    if !matches!(x.status, Status::Running | Status::Done) && ui.button(t("ใส่ลิงก์ใหม่")).clicked() { self.relink = Some((id, String::new())); }
                    if x.status != Status::Running && ui.button(t("โหลดใหม่ตั้งแต่ต้น")).clicked() { c.again(id); }
                });
                if x.pick.is_empty() && x.status != Status::Done && live.is_none() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("แฮชที่เว็บให้มา (ไม่ใส่ก็ได้)")).color(MUTED));
                        if let Some(h) = &x.hash { ui.add(egui::Label::new(h).truncate()); if ui.button("✖").clicked() { if let Some(y) = c.get_mut(id) { y.hash = None; } } }
                        else {
                            ui.add(egui::TextEdit::singleline(&mut self.hash).hint_text("SHA-256 / SHA-1 / MD5").desired_width(320.0));
                            if ui.add_enabled(mdm_engine::verify::Hash::parse(&self.hash).is_some(), egui::Button::new(t("ใช้"))).clicked() { let h = std::mem::take(&mut self.hash); if let Some(y) = c.get_mut(id) { y.hash = Some(h.trim().into()); } }
                        }
                    });
                }
                if let Some(s) = live {
                    let n = s.connections.iter().filter(|k| matches!(k.status, ConnStatus::Receiving)).count();
                    ui.label(RichText::new(tf("กำลังรับข้อมูล {0} การเชื่อมต่อ", &[n.to_string()])).strong());
                    if s.resumable == Some(false) { ui.label(RichText::new(t("เซิร์ฟเวอร์นี้โหลดต่อไม่ได้ ถ้าหยุดจะต้องเริ่มใหม่")).color(AMBER)); }
                    egui::Grid::new("conns").num_columns(4).spacing([22.0, 3.0]).show(ui, |ui| for (i, k) in s.connections.iter().filter(|k| matches!(k.status, ConnStatus::Receiving)).enumerate() {
                        ui.label(RichText::new(format!("#{}", k.id)).color(MUTED));
                        ui.label(tf("{0}/วินาที", &[text::size(k.speed)]));
                        if i % 2 == 1 { ui.end_row(); }
                    });
                }
            });
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let before = serde_json::to_string(&self.edit).unwrap_or_default();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("ต่อกับเบราว์เซอร์")).strong().size(17.0));
                    if self.linked.load(Relaxed) { ui.label(RichText::new(t("ต่ออยู่")).color(GREEN)); }
                });
                ui.label(RichText::new(t("ไฟล์ที่กดดาวน์โหลดใน Chrome, Edge, Brave, Opera หรือ Vivaldi จะส่งมาที่โปรแกรมนี้  ข้อมูลอยู่ในเครื่องคุณ ไม่ส่งไปที่อื่น")).color(MUTED));
                if !self.port { ui.label(RichText::new(t("เปิดช่องรับไฟล์จากเบราว์เซอร์ไม่ได้ มีโปรแกรมอื่นใช้พอร์ต 47811–47813 อยู่")).color(RED)); }
                if ui.button(t("เตรียมส่วนเสริม")).clicked() {
                    let r = shell::extension(&home()).map_err(|e| e.to_string());
                    if let Ok(p) = &r { shell::show(&p.join("manifest.json")); }
                    self.ext = Some(r);
                }
                match &self.ext {
                    Some(Ok(p)) => {
                        ui.horizontal(|ui| { ui.label(t("1. เปิดหน้านี้ในเบราว์เซอร์")); ui.label(RichText::new("chrome://extensions").strong().color(ACCENT)); if ui.button(t("คัดลอก")).clicked() { ui.ctx().copy_text("chrome://extensions".into()); } });
                        ui.label(t("2. เปิด “โหมดนักพัฒนาซอฟต์แวร์” (Developer mode) มุมขวาบน"));
                        ui.label(t("3. กด “โหลดส่วนขยายที่คลายการแพคแล้ว” (Load unpacked) แล้วเลือกโฟลเดอร์นี้"));
                        ui.horizontal(|ui| { if ui.button(t("คัดลอก")).clicked() { ui.ctx().copy_text(p.display().to_string()); } ui.add(egui::Label::new(RichText::new(p.display().to_string()).color(ACCENT)).truncate()); });
                    }
                    Some(Err(e)) => { ui.label(RichText::new(tf("ทำไม่สำเร็จ: {0}", &[e.as_str()])).color(RED)); }
                    None => {}
                }
                let e = &mut self.edit;
                ui.checkbox(&mut e.ask, t("ถามก่อนทุกครั้งเมื่อเบราว์เซอร์ส่งไฟล์มา"));
                ui.checkbox(&mut e.clipboard, t("เสนอดาวน์โหลดเมื่อคัดลอกลิงก์ของไฟล์"));
                let mut a = shell::auto();
                if cfg!(windows) && ui.checkbox(&mut a, t("เปิดโปรแกรมย่อไว้เมื่อเข้า Windows")).changed() { shell::set_auto(a); }
            });
            let e = &mut self.edit;
            card(ui, |ui| {
                ui.label(RichText::new(t("ที่เก็บไฟล์")).strong().size(17.0));
                ui.horizontal(|ui| {
                    if ui.button(t("เลือกโฟลเดอร์…")).clicked() { if let Some(d) = rfd::FileDialog::new().set_directory(&e.folder).pick_folder() { e.folder = d; } }
                    ui.add(egui::Label::new(e.folder.display().to_string()).truncate());
                });
                ui.checkbox(&mut e.sort, t("แยกโฟลเดอร์ตามชนิดไฟล์ (Video, Music, Documents, Pictures, Programs, Compressed)"));
            });
            card(ui, |ui| {
                ui.label(RichText::new(t("ความเร็ว")).strong().size(17.0));
                egui::Grid::new("speed").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                    ui.label(t("โหลดพร้อมกันกี่ไฟล์"));
                    ui.add(egui::Slider::new(&mut e.at_once, 1..=10));
                    ui.end_row();
                    ui.label(t("การเชื่อมต่อต่อไฟล์"));
                    ui.add(egui::Slider::new(&mut e.connections, 1..=32));
                    ui.end_row();
                    ui.checkbox(&mut e.limit_on, t("จำกัดความเร็วรวม"));
                    ui.add(egui::DragValue::new(&mut e.limit).range(16..=1_000_000).speed(16).suffix(" KB/s"));
                    ui.end_row();
                    ui.checkbox(&mut e.plan, t("โหลดเฉพาะเวลา"));
                    ui.horizontal(|ui| { number(ui, &mut e.from); ui.label("–"); number(ui, &mut e.to); });
                    ui.end_row();
                });
                ui.checkbox(&mut e.system_proxy, t("ใช้พร็อกซีตามที่ตั้งไว้ใน Windows"));
            });
            card(ui, |ui| {
                ui.label(RichText::new(t("เกี่ยวกับ")).strong().size(17.0));
                ui.label(t("ส่วนดาวน์โหลดใช้เครื่องยนต์ของ Mister Download Manager โดย Ahmed Nefzaoui โปรแกรมนี้เป็นซอฟต์แวร์เสรีตามสัญญา GPL-3.0"));
                ui.horizontal(|ui| {
                    if ui.link("aditech-free.pages.dev/download-manager").clicked() { shell::launch("https://aditech-free.pages.dev/download-manager"); }
                    if ui.link("github.com/anefzaoui/misterdownloadmanager").clicked() { shell::launch("https://github.com/anefzaoui/misterdownloadmanager"); }
                });
            });
        });
        if serde_json::to_string(&self.edit).unwrap_or_default() != before { let mut c = self.core.lock().unwrap(); c.set = self.edit.clone(); c.apply(); }
    }

    fn relink_window(&mut self, ctx: &egui::Context) {
        let Some((id, s)) = &mut self.relink else { return };
        let (id, mut close, mut go) = (*id, false, None);
        window(ctx, "relink", 560.0, |ui| {
            ui.label(RichText::new(t("ใส่ลิงก์ใหม่")).strong().size(18.0));
            ui.label(RichText::new(t("กลับไปที่หน้าเว็บเดิม คัดลอกลิงก์ดาวน์โหลดของไฟล์เดียวกันมาวาง ส่วนที่โหลดไว้แล้วจะไม่หาย  ถ้าต่อกับเบราว์เซอร์ไว้ แค่กดดาวน์โหลดอีกครั้งบนเว็บก็พอ")).color(MUTED));
            ui.add(egui::TextEdit::singleline(s).hint_text("https://…").desired_width(f32::INFINITY));
            let u = address(s);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(u.is_some(), |ui| if primary(ui, t("โหลดต่อ")) { go = u; });
                if ui.button(t("ยกเลิก")).clicked() { close = true; }
            });
        });
        if let Some(u) = go { self.core.lock().unwrap().new_link(id, u, None); close = true; }
        if close { self.relink = None; }
    }

    fn drop_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.drop else { return };
        let Some(x) = self.core.lock().unwrap().get(id).cloned() else { self.drop = None; return };
        let mut act = None;
        window(ctx, "drop", 480.0, |ui| {
            ui.label(RichText::new(t("ลบรายการนี้")).strong().size(18.0));
            ui.add(egui::Label::new(&x.name).truncate());
            if x.status != Status::Done { ui.label(RichText::new(tf("ส่วนที่โหลดไว้แล้ว {0} จะถูกลบ", &[text::size(x.got)])).color(MUTED)); }
            ui.horizontal(|ui| {
                if x.status == Status::Done {
                    if primary(ui, t("เอาออกจากรายการ")) { act = Some(Some(false)); }
                    if ui.button(RichText::new(t("ลบไฟล์ด้วย")).color(RED)).clicked() { act = Some(Some(true)); }
                } else if primary(ui, t("ลบ")) { act = Some(Some(true)); }
                if ui.button(t("ยกเลิก")).clicked() { act = Some(None); }
            });
        });
        if let Some(a) = act { self.drop = None; if let Some(files) = a { self.core.lock().unwrap().remove(id, files); } }
    }

    fn bell_window(&mut self, ctx: &egui::Context) {
        let Some(at) = self.bell else { return };
        let then = self.core.lock().unwrap().then;
        let left = at.saturating_duration_since(Instant::now()).as_secs();
        let mut stop = then == Then::Nothing;
        window(ctx, "bell", 420.0, |ui| {
            ui.label(RichText::new(t("โหลดเสร็จหมดแล้ว")).strong().size(18.0));
            ui.label(format!("{}  ({left})", then_text(then)));
            if ui.button(t("ยกเลิก")).clicked() { stop = true; }
        });
        if stop { self.bell = None; self.core.lock().unwrap().then = Then::Nothing; return; }
        ctx.request_repaint_after(Duration::from_millis(300));
        if left == 0 {
            self.bell = None;
            self.core.lock().unwrap().then = Then::Nothing;
            match then { Then::Close => {} Then::Sleep => { shell::sleep(); return; } Then::Off => shell::off(), Then::Nothing => return }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn open(x: &Task) { if let Some(f) = &x.file { shell::launch(&f.to_string_lossy()); } }

fn then_text(x: Then) -> &'static str {
    match x { Then::Nothing => t("เสร็จแล้วไม่ต้องทำอะไร"), Then::Close => t("เสร็จแล้วปิดโปรแกรม"), Then::Sleep => t("เสร็จแล้วพักเครื่อง"), Then::Off => t("เสร็จแล้วปิดเครื่อง") }
}

/// The bar: which parts of the file are here already.
fn pieces(ui: &egui::Ui, r: egui::Rect, x: &Task, s: Option<&mdm_engine::Snapshot>) {
    let p = ui.painter();
    p.rect_filled(r, 3.0, Color32::from_rgb(9, 11, 20));
    let col = match x.status { Status::Done => GREEN, Status::Failed(_) => RED, Status::Running => ACCENT, _ => MUTED };
    let size = x.size.unwrap_or(0).max(1) as f32;
    let part = |a: f32, b: f32| egui::Rect::from_min_max(egui::pos2(r.left() + r.width() * a.clamp(0.0, 1.0), r.top()), egui::pos2(r.left() + r.width() * b.clamp(0.0, 1.0), r.bottom()));
    if x.status == Status::Done { p.rect_filled(r, 3.0, if x.warn.is_some() { RED } else { col }); return; }
    match s {
        Some(s) if x.size.is_some() && !s.segments.is_empty() => {
            let mut have = 0;
            for g in &s.segments { if g.cursor > g.start { have += g.cursor - g.start; p.rect_filled(part(g.start as f32 / size, g.cursor as f32 / size), 1.0, col); } }
            // what is finished is not among the pieces that are still being fetched
            if have + 1024 < x.got && s.segments.len() < 2 { p.rect_filled(part(0.0, x.got as f32 / size), 1.0, col); }
        }
        _ => if x.size.is_some() { p.rect_filled(part(0.0, x.got as f32 / size), 3.0, col); },
    }
}

fn status_line(x: &Task, live: Option<&(mdm_engine::Snapshot, u64)>) -> (String, Color32) {
    let of = match x.size { Some(s) => format!("{} / {}  ({}%)", text::size(x.got.min(s)), text::size(s), if s > 0 { x.got.min(s) * 100 / s } else { 100 }), None => text::size(x.got) };
    match &x.status {
        Status::Done => match x.warn { Some(w) => (text::warn(w).into(), RED), None => (format!("{}  ·  {}", text::size(x.size.unwrap_or(x.got)), t("เสร็จแล้ว")), GREEN) },
        Status::Failed(w) => (if x.got > 0 { format!("{of}  ·  {}", text::why(w)) } else { text::why(w) }, RED),
        Status::Paused => (format!("{of}  ·  {}", t("หยุดไว้")), MUTED),
        Status::Waiting if x.retried > 0 => (format!("{of}  ·  {}", t("เน็ตหลุดหรือเซิร์ฟเวอร์ไม่ตอบ จะลองต่อเองอีกครั้ง")), AMBER),
        Status::Waiting => (if x.got > 0 { format!("{of}  ·  {}", t("รอคิว")) } else { t("รอคิว").into() }, MUTED),
        Status::Running => {
            let Some((s, v)) = live else { return (of, TEXT) };
            let say = match s.state {
                Phase::Probing => t("กำลังติดต่อเซิร์ฟเวอร์").to_string(),
                Phase::Verifying => t("กำลังตรวจแฮช").into(),
                Phase::Completing | Phase::Merging => t("กำลังเก็บไฟล์").into(),
                Phase::Stopping => t("กำลังหยุด").into(),
                _ => {
                    let l = x.size.filter(|_| *v > 0).map(|n| text::left(n.saturating_sub(x.got) / v)).unwrap_or_default();
                    format!("{}  ·  {l}", tf("{0}/วินาที", &[text::size(*v)])).trim_end_matches([' ', '·']).to_string()
                }
            };
            (format!("{of}  ·  {say}"), TEXT)
        }
    }
}

const RENDERER_ENV: &str = "ADITECH_DOWNLOAD_RENDERER";

fn log_path() -> PathBuf {
    std::env::temp_dir().join("aditech-download-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{:?}] {msg}", std::time::SystemTime::now());
    }
}

fn show_error(msg: &str) {
    let text = tf("Aditech Download เปิดหน้าต่างไม่ได้\n\n{0}\n\nบันทึกรายละเอียดไว้ที่:\n{1}", &[msg.to_string(), log_path().display().to_string()]);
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
    std::process::Command::new(exe).args(std::env::args_os().skip(1)).env(RENDERER_ENV, "wgpu").spawn().is_ok()
}

fn main() {
    aditech_update::start("dlm", "Aditech Download", env!("ADITECH_VERSION"));
    i18n::init();
    let second = std::env::var(RENDERER_ENV).is_ok_and(|v| v == "wgpu");
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--dx").collect();
    let small = args.iter().any(|a| a == "--min");
    let links: Vec<String> = args.into_iter().filter(|a| !a.starts_with("--")).collect();
    let home = home();
    if !second && bridge::hand_over(&home, &links) { return; }
    let core = Core::open(home.clone());
    let door = bridge::listen(&home, &core.set.token, second);
    let use_glow = !(second || std::env::args().any(|a| a == "--dx"));
    let ui_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("{} renderer crashed: {info}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if std::thread::current().id() != ui_thread { return; }
        if use_glow && relaunch_with_fallback() { std::process::exit(0); }
        show_error(&msg);
        std::process::exit(1);
    }));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(Arc::new(eframe::icon_data::from_png_bytes(ICON_PNG).unwrap_or_default()))
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([760.0, 480.0]),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc, core, links, small, door))))) {
        let msg = format!("{} renderer failed: {e}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if use_glow && relaunch_with_fallback() { return; }
        show_error(&msg);
    }
}

#[cfg(test)]
mod tests;

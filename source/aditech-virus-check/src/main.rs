// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod check;
mod engine;
mod i18n;
mod keep;
mod manifest;
mod places;
mod style;
mod text;

use check::{Find, Hit, Known, Report};
use eframe::egui::{self, Align, Color32, Layout, Margin, RichText, Vec2};
use engine::{Daemon, Fail, Res, Way};
use i18n::{t, tf};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use style::*;

pub const APP_NAME: &str = "Aditech Virus Check";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

#[derive(PartialEq, Clone, Copy)]
enum Page { Home, Result, Kept, About }

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Settings { fine: HashSet<String>, asked: i64 }

enum Done { Ready(Res<()>), Scan(Res<Report>, Option<Fail>), Put(Vec<PathBuf>, Vec<(PathBuf, String)>) }

struct Job { way: Arc<Way>, stage: Arc<Mutex<String>>, rx: Receiver<Done>, since: Instant, count: Arc<std::sync::atomic::AtomicBool> }

enum Sure { Delete(keep::Kept), Back(keep::Kept) }

struct App {
    home: PathBuf,
    daemon: Arc<Mutex<Option<Daemon>>>,
    used: Instant,
    job: Option<Job>,
    ready: bool,
    list: Option<(chrono::DateTime<chrono::Utc>, u32)>,
    set: Settings,
    page: Page,
    report: Option<Report>,
    picked: HashSet<PathBuf>,
    kept: Vec<keep::Kept>,
    sure: Option<Sure>,
    stick: Option<(PathBuf, places::Stick)>,
    /// good, words
    note: Option<(bool, String)>,
    drives: (Instant, Vec<places::Drive>),
    wait: Vec<PathBuf>,
    looked: Instant,
    logo: Option<egui::TextureHandle>,
    _lock: std::fs::File,
}

fn read<T: for<'a> Deserialize<'a> + Default>(p: PathBuf) -> T { std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
fn write<T: Serialize>(p: PathBuf, v: &T) {
    let n = p.with_extension("new");
    if serde_json::to_vec(v).ok().and_then(|b| std::fs::write(&n, b).ok()).is_some() { let _ = std::fs::rename(n, p); }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, home: PathBuf, lock: std::fs::File, ask: Vec<PathBuf>) -> Self {
        style::setup(&cc.egui_ctx);
        places::menu::follow();
        let ready = home.join("engine").is_dir() || !cfg!(windows);
        App {
            list: engine::list_info(&home), kept: keep::list(&home), set: read(home.join("settings.json")), home, ready, daemon: Default::default(), used: Instant::now(), job: None, page: Page::Home, report: None, picked: HashSet::new(), sure: None, stick: None, note: None,
            drives: (Instant::now(), places::drives()), wait: ask, looked: Instant::now(), logo: None, _lock: lock,
        }
    }

    fn installed(&self) -> bool { self.ready && self.list.is_some() }

    fn begin(&mut self, ctx: &egui::Context, work: impl FnOnce(&Way, &dyn Fn(&str, bool)) -> Done + Send + 'static) {
        let (way, stage, count) = (Arc::new(Way::default()), Arc::new(Mutex::new(String::new())), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let (tx, rx) = channel();
        self.job = Some(Job { way: way.clone(), stage: stage.clone(), rx, since: Instant::now(), count: count.clone() });
        self.note = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let d = work(&way, &|s, files| { *stage.lock().unwrap() = s.to_string(); way.done.store(0, Relaxed); way.total.store(0, Relaxed); way.say(""); count.store(files, Relaxed); });
            let _ = tx.send(d);
            ctx.request_repaint();
        });
    }

    /// The engine and the newest list; the running engine is stopped, for it holds both.
    fn renew(&mut self, ctx: &egui::Context) {
        let (h, d) = (self.home.clone(), self.daemon.clone());
        self.begin(ctx, move |w, say| {
            d.lock().unwrap().take();
            Done::Ready((|| {
                if cfg!(windows) && !engine::genuine(&h) { say(t("กำลังดาวน์โหลดเครื่องสแกน ClamAV"), false); engine::install(&h, w)?; }
                say(t("กำลังดาวน์โหลดรายชื่อไวรัส"), false);
                engine::update(&h, w)
            })())
        });
    }

    fn scan(&mut self, ctx: &egui::Context, what: Vec<PathBuf>) {
        if self.job.is_some() { return; }
        if !self.installed() { self.wait = what; self.page = Page::Home; return; }
        let (h, d, fine) = (self.home.clone(), self.daemon.clone(), self.set.fine.clone());
        let now = chrono::Utc::now().timestamp();
        // once in 12 hours at most: the servers of ClamAV are shared by everyone
        let update = now - self.set.asked > 12 * 3600;
        if update { self.set.asked = now; self.save(); }
        self.begin(ctx, move |w, say| {
            let mut old = None;
            let r = (|| {
                if update {
                    say(t("กำลังดูว่ามีรายชื่อไวรัสใหม่ไหม"), false);
                    let before = engine::list_info(&h).map(|x| x.1);
                    match engine::update(&h, w) { Err(Fail::Cancelled) => return Err(Fail::Cancelled), Err(e) => old = Some(e), Ok(()) => if engine::list_info(&h).map(|x| x.1) != before { d.lock().unwrap().take(); } }
                }
                let mut g = d.lock().unwrap();
                if !g.as_mut().is_some_and(Daemon::alive) {
                    say(t("กำลังเปิดเครื่องสแกน ใช้เวลาราวครึ่งนาที"), false);
                    *g = None;
                    *g = Some(Daemon::start(&h, w)?);
                }
                let port = g.as_ref().unwrap().port;
                drop(g);
                say(t("กำลังหาไฟล์ที่จะตรวจ"), false);
                let what = if what.is_empty() { places::usual() } else { what };
                let usb = what.iter().any(|p| places::on_usb(p));
                let files = check::gather(&what, &h, w);
                w.check()?;
                say(t("กำลังตรวจ"), true);
                let list = engine::list_info(&h).map(|x| x.1).unwrap_or(0);
                let mut known: Known = read(h.join("clean.json"));
                if known.list != list || known.engine != manifest::VERSION { known = Known { list, engine: manifest::VERSION.into(), ..Default::default() }; }
                let r = check::run(port, files, usb, &mut known, &fine, w, &mut || {
                    say(t("กำลังเปิดเครื่องสแกน ใช้เวลาราวครึ่งนาที"), true);
                    let mut g = d.lock().unwrap();
                    *g = None;
                    *g = Some(Daemon::start(&h, w)?);
                    say(t("กำลังตรวจ"), true);
                    Ok(g.as_ref().unwrap().port)
                });
                if known.files.len() > 400_000 { known.files.clear(); }
                write(h.join("clean.json"), &known);
                Ok(r)
            })();
            Done::Scan(r, old)
        });
    }

    fn save(&self) { write(self.home.join("settings.json"), &self.set); }

    fn finished(&mut self, ctx: &egui::Context, d: Done) {
        self.used = Instant::now();
        self.list = engine::list_info(&self.home);
        if cfg!(windows) { self.ready = self.home.join("engine").join("clamd.exe").is_file(); }
        match d {
            Done::Ready(Ok(())) => {
                self.set.asked = chrono::Utc::now().timestamp();
                self.save();
                self.note = Some((true, t("พร้อมใช้งาน รายชื่อไวรัสเป็นรุ่นล่าสุดแล้ว").into()));
                if !self.wait.is_empty() { let w = std::mem::take(&mut self.wait); self.scan(ctx, w); }
            }
            Done::Ready(Err(Fail::Cancelled)) | Done::Scan(Err(Fail::Cancelled), _) => {}
            Done::Ready(Err(e)) | Done::Scan(Err(e), _) => {
                if matches!(e, Fail::NotGenuine(_)) { self.ready = false; }
                self.note = Some((false, if e == Fail::TooOften && self.list.is_none() { t("เซิร์ฟเวอร์ ClamAV ขอให้เว้นช่วง ลองใหม่ในวันพรุ่งนี้").into() } else { text::fail(&e) }));
                self.page = Page::Home;
            }
            Done::Scan(Ok(r), old) => {
                self.picked = r.hits.iter().filter(|h| h.what.sure()).map(|h| h.path.clone()).collect();
                if let Some(e) = old { self.note = Some((false, tf("ตรวจด้วยรายชื่อเดิม เพราะอัปเดตไม่ได้: {0}", &[text::fail(&e)]))); }
                self.report = Some(r);
                self.page = Page::Result;
                if !ctx.input(|i| i.focused) { ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational)); }
            }
            Done::Put(ok, bad) => {
                if let Some(r) = &mut self.report { r.hits.retain(|h| !ok.contains(&h.path)); r.put += ok.len(); }
                self.picked.retain(|p| !ok.contains(p));
                self.kept = keep::list(&self.home);
                self.note = Some(if bad.is_empty() { (true, tf("กักไว้แล้ว {0} ไฟล์ กู้คืนได้ในหน้า “กักไว้”", &[ok.len().to_string()])) } else {
                    (false, tf("กักไม่ได้ {0} ไฟล์ อาจมีโปรแกรมเปิดไฟล์อยู่ หรือต้องใช้สิทธิ์ Admin: {1}", &[bad.len().to_string(), bad.iter().take(3).map(|b| name(&b.0)).collect::<Vec<_>>().join(", ")]))
                });
            }
        }
    }

    fn quarantine(&mut self, ctx: &egui::Context, v: Vec<(PathBuf, String)>) {
        let h = self.home.clone();
        self.begin(ctx, move |w, say| {
            say(t("กำลังกักไฟล์"), true);
            w.total.store(v.len() as u64, Relaxed);
            let (mut ok, mut bad) = (vec![], vec![]);
            for (p, n) in v {
                w.say(&p.to_string_lossy());
                match keep::put(&h, &p, &n) { Ok(_) => ok.push(p), Err(e) => bad.push((p, e.to_string())) }
                w.done.fetch_add(1, Relaxed);
            }
            Done::Put(ok, bad)
        });
    }
}

fn name(p: &std::path::Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string()) }
fn label(f: &Find) -> String { if let Find::Virus(n) = f { n.clone() } else { text::find(f) } }

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.looked.elapsed() > Duration::from_millis(700) {
            self.looked = Instant::now();
            if let Some(v) = places::inbox(&self.home) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                places::front();
                self.wait.extend(v);
            }
        }
        if let Some(j) = &self.job {
            match j.rx.try_recv() {
                Ok(d) => { self.job = None; self.finished(ctx, d); }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => { self.job = None; self.note = Some((false, t("งานหยุดกลางทาง ลองใหม่อีกครั้ง").into())); }
                _ => {}
            }
        } else if !self.wait.is_empty() && self.installed() {
            let w = std::mem::take(&mut self.wait);
            self.scan(ctx, w);
        } else if self.used.elapsed() > Duration::from_secs(180) {
            // gives back about 1 GB of memory
            if let Ok(mut d) = self.daemon.try_lock() { d.take(); }
        }
        ctx.request_repaint_after(Duration::from_millis(if self.job.is_some() { 100 } else { 800 }));
    }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let free = self.job.is_none();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() && free { self.scan(ctx, dropped); }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, ctx);
            ui.add_space(8.0);
            if self.job.is_some() { self.progress(ui); }
            if let Some((good, s)) = self.note.clone() {
                egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.5, if good { GREEN } else { AMBER })).corner_radius(10).inner_margin(12).show(ui, |ui| ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("✖").clicked() { self.note = None; }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(s).color(if good { GREEN } else { AMBER })).wrap()));
                    });
                }));
            }
            ui.add_enabled_ui(self.job.is_none(), |ui| match self.page { Page::Home => self.home_page(ui, ctx), Page::Result => self.result_page(ui, ctx), Page::Kept => self.kept_page(ui), Page::About => self.about_page(ui, ctx) });
        });
        self.sure_window(ctx);
        self.stick_window(ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.job.is_none() {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            let r = ctx.content_rect();
            p.rect_filled(r, 0.0, Color32::from_black_alpha(190));
            p.text(r.center(), egui::Align2::CENTER_CENTER, t("วางเพื่อตรวจไวรัส"), egui::FontId::proportional(34.0), ACCENT);
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(j) = &self.job { j.way.stop.store(true, Relaxed); }
        if let Ok(mut d) = self.daemon.try_lock() { d.take(); }
    }
}

fn window(ctx: &egui::Context, id: &str, w: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Modal::new(egui::Id::unique(id)).frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(14).inner_margin(18)).show(ctx, |ui| { ui.set_width(w); add(ui) });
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
                    ui.label(RichText::new("Virus Check").size(20.0).strong());
                });
                ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
            });
            ui.add_space(12.0);
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                let was = self.page;
                if tab(ui, was == Page::Home, t("หน้าแรก")) { self.page = Page::Home; }
                if self.report.is_some() && tab(ui, was == Page::Result, t("ผลตรวจ")) { self.page = Page::Result; }
                let k = if self.kept.is_empty() { t("กักไว้").to_string() } else { format!("{} ({})", t("กักไว้"), self.kept.len()) };
                if tab(ui, was == Page::Kept, &k) { self.page = Page::Kept; }
                if tab(ui, was == Page::About, t("ตั้งค่า")) { self.page = Page::About; }
                if self.page != was { self.note = None; }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), i18n::picker);
        });
    }

    fn progress(&mut self, ui: &mut egui::Ui) {
        let Some(j) = &self.job else { return };
        let (d, n, stop, files) = (j.way.done.load(Relaxed), j.way.total.load(Relaxed), j.way.stop.load(Relaxed), j.count.load(Relaxed));
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if stop { t("กำลังหยุด").to_string() } else { j.stage.lock().unwrap().clone() }).strong().size(17.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!stop, egui::Button::new(t("หยุด"))).clicked() { j.way.stop.store(true, Relaxed); }
                    if n > 0 { ui.label(RichText::new(if files { tf("{0} จาก {1} ไฟล์", &[d.to_string(), n.to_string()]) } else { format!("{} / {}", text::size(d.min(n)), text::size(n)) }).color(MUTED)); }
                    ui.label(RichText::new(format!("{}:{:02}", j.since.elapsed().as_secs() / 60, j.since.elapsed().as_secs() % 60)).color(MUTED));
                });
            });
            let b = egui::ProgressBar::new(if n > 0 { (d as f32 / n as f32).min(1.0) } else { 0.0 }).fill(ACCENT).desired_height(8.0);
            ui.add(if n > 0 { b } else { b.animate(true) });
            let now = j.way.now.lock().map(|n| n.clone()).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(if now.is_empty() { " " } else { &now }).color(MUTED).size(12.5)).truncate());
        });
        ui.add_space(6.0);
    }

    fn home_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if !self.installed() {
                card(ui, |ui| {
                    ui.label(RichText::new(t("เตรียมเครื่องสแกนครั้งแรก")).strong().size(19.0));
                    ui.label(t("โปรแกรมจะดาวน์โหลดเครื่องสแกน ClamAV ตัวทางการและรายชื่อไวรัส รวมราว 135 MB แล้วตรวจแฮชให้ก่อนใช้ ทำครั้งเดียว"));
                    ui.label(RichText::new(t("ต้องมีที่ว่างราว 1 GB และแรมว่างราว 1 GB ตอนตรวจ")).color(MUTED));
                    if !self.wait.is_empty() { ui.label(RichText::new(tf("เสร็จแล้วจะตรวจที่คุณเลือกไว้ต่อเลย: {0}", &[name(&self.wait[0])])).color(ACCENT)); }
                    ui.add_space(4.0);
                    if primary(ui, t("ดาวน์โหลดและเริ่มใช้")) { self.renew(ctx); }
                });
                return;
            }
            let (at, no) = self.list.unwrap();
            let days = (chrono::Utc::now() - at).num_days();
            card(ui, |ui| ui.horizontal(|ui| {
                ui.label(RichText::new(if days <= 7 { "✔" } else { "⚠" }).size(26.0).color(if days <= 7 { GREEN } else { AMBER }));
                ui.vertical(|ui| {
                    ui.label(RichText::new(if days <= 7 { t("พร้อมตรวจ") } else { t("รายชื่อไวรัสเก่าแล้ว ควรอัปเดต") }).strong().size(17.0));
                    ui.label(RichText::new(tf("รายชื่อไวรัสรุ่น {0} วันที่ {1}", &[no.to_string(), at.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()])).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(t("อัปเดตตอนนี้")).clicked() { self.renew(ctx); });
            }));
            ui.add_space(4.0);
            ui.columns(3, |c| {
                if big(&mut c[0], "⚡", t("ตรวจจุดเสี่ยง"), t("Downloads, Desktop, ไฟล์ชั่วคราว โปรแกรมที่เปิดอยู่ และที่เปิดพร้อมเครื่อง")) { self.scan(ctx, vec![]); }
                if big(&mut c[1], "🗁", t("เลือกโฟลเดอร์"), t("ตรวจทุกไฟล์ในโฟลเดอร์หรือไดรฟ์ที่เลือก")) { if let Some(d) = rfd::FileDialog::new().pick_folder() { self.scan(ctx, vec![d]); } }
                if big(&mut c[2], "🗋", t("เลือกไฟล์"), t("หรือลากไฟล์มาวางในหน้าต่างนี้ได้เลย")) { if let Some(v) = rfd::FileDialog::new().pick_files() { self.scan(ctx, v); } }
            });
            ui.add_space(4.0);
            if self.drives.0.elapsed() > Duration::from_secs(3) { self.drives = (Instant::now(), places::drives()); }
            let (mut go, mut fix) = (None, None);
            card(ui, |ui| {
                ui.label(RichText::new(t("แฟลชไดรฟ์")).strong().size(17.0));
                let usb: Vec<&places::Drive> = self.drives.1.iter().filter(|d| d.usb).collect();
                if usb.is_empty() { ui.label(RichText::new(t("ยังไม่ได้เสียบแฟลชไดรฟ์ เสียบแล้วจะขึ้นตรงนี้")).color(MUTED)); }
                for d in usb { ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}  {}", d.root.display(), d.label)).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t("กู้ไฟล์ที่ถูกซ่อน")).on_hover_text(t("ไวรัสบางตัวซ่อนโฟลเดอร์จริง แล้ววางช็อตคัตปลอมไว้แทน")).clicked() { fix = Some(d.root.clone()); }
                        if primary(ui, t("ตรวจไวรัส")) { go = Some(d.root.clone()); }
                    });
                }); }
            });
            if let Some(d) = go { self.scan(ctx, vec![d]); }
            if let Some(d) = fix { let s = places::look_at_stick(&d); self.stick = Some((d, s)); }
            ui.add_space(2.0);
            ui.label(RichText::new(t("โปรแกรมนี้ตรวจเมื่อคุณสั่งเท่านั้น ไม่ได้เฝ้าเครื่องตลอดเวลา ให้เปิด Windows Security ไว้เหมือนเดิม")).color(MUTED).size(13.5));
        });
    }

    fn result_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(r) = self.report.clone() else { return };
        let sure = r.hits.iter().filter(|h| h.what.sure()).count();
        let (col, head) = if sure > 0 { (RED, tf("พบ {0} ไฟล์ที่ตรงกับรายชื่อไวรัส", &[sure.to_string()])) } else if r.put > 0 && !r.hits.is_empty() { (AMBER, tf("กักไฟล์อันตรายแล้ว เหลือ {0} ไฟล์ที่ควรดู", &[r.hits.len().to_string()])) } else if r.put > 0 && !r.stopped && r.cut.is_none() { (GREEN, t("กักไฟล์อันตรายแล้ว ไม่เหลือไฟล์ที่ต้องดู").into()) } else if !r.hits.is_empty() { (AMBER, tf("ไม่พบไวรัส แต่มี {0} ไฟล์ที่ควรดู", &[r.hits.len().to_string()])) } else if r.stopped || r.cut.is_some() { (AMBER, t("หยุดก่อนตรวจครบ ยังไม่พบไวรัส").into()) } else if r.files == 0 { (AMBER, t("ไม่มีไฟล์ให้ตรวจ").into()) } else { (GREEN, t("ไม่พบไวรัส").into()) };
        egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.5, col)).corner_radius(12).inner_margin(14).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(head).strong().size(20.0).color(col));
            let mut s = tf("ตรวจ {0} ไฟล์ ({1}) ใน {2} วินาที", &[r.files.to_string(), text::size(r.bytes), r.secs.max(1).to_string()]);
            if r.again > 0 { s += &format!("  ·  {}", tf("{0} ไฟล์ไม่เปลี่ยนจากครั้งก่อน จึงไม่ตรวจซ้ำ", &[r.again.to_string()])); }
            ui.label(RichText::new(s).color(MUTED));
            if let Some((n, e)) = &r.cut { ui.label(RichText::new(tf("ยังไม่ได้ตรวจอีก {0} ไฟล์ เพราะเครื่องสแกนหยุดกลางทาง: {1}", &[n.to_string(), text::fail(e)])).color(AMBER)); }
            if !r.big.is_empty() { ui.label(RichText::new(tf("{0} ไฟล์ใหญ่กว่า 2 GB เครื่องสแกนตรวจไม่ได้", &[r.big.len().to_string()])).color(AMBER)).on_hover_text(r.big.iter().take(20).map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")); }
            if !r.unread.is_empty() { ui.label(RichText::new(tf("{0} ไฟล์เปิดอ่านไม่ได้ จึงยังไม่ได้ตรวจ", &[r.unread.len().to_string()])).color(AMBER)).on_hover_text(r.unread.iter().take(20).map(|p| format!("{}  ({})", p.0.display(), p.1)).collect::<Vec<_>>().join("\n")); }
            if r.hits.is_empty() && !r.stopped && r.files > 0 { ui.label(RichText::new(t("ไม่มีแอนตี้ไวรัสตัวไหนเจอทุกอย่าง ถ้ายังสงสัยไฟล์ไหน อย่าเพิ่งเปิด")).color(MUTED)); }
        });
        if r.hits.is_empty() { return; }
        let mut act: Option<(usize, u8)> = None;
        ui.horizontal(|ui| {
            let n = self.picked.len();
            ui.add_enabled_ui(n > 0, |ui| if primary(ui, &tf("กักไฟล์ที่เลือก ({0})", &[n.to_string()])) {
                let v = r.hits.iter().filter(|h| self.picked.contains(&h.path)).map(|h| (h.path.clone(), label(&h.what))).collect();
                self.quarantine(ctx, v);
            });
            ui.label(RichText::new(t("กักแล้วเปิดไม่ได้ แต่กู้คืนได้ถ้าตรวจผิด")).color(MUTED));
        });
        let h = ui.available_height();
        egui::ScrollArea::vertical().max_height(h).auto_shrink([false, false]).show_rows(ui, 84.0, r.hits.len(), |ui, rows| for i in rows { self.hit(ui, i, &r.hits[i], &mut act); });
        if let Some((i, a)) = act {
            let p = r.hits[i].path.clone();
            match a {
                0 => places::show(&p),
                1 => match engine::sha_of(&p) { Ok(s) => places::web(&format!("https://www.virustotal.com/gui/file/{s}")), Err(e) => self.note = Some((false, text::fail(&e.into()))) },
                _ => if let Ok(s) = engine::sha_of(&p) { self.set.fine.insert(s); self.save(); self.picked.remove(&p); if let Some(r) = &mut self.report { r.hits.retain(|h| h.path != p); } }
            }
        }
    }

    fn hit(&mut self, ui: &mut egui::Ui, i: usize, h: &Hit, act: &mut Option<(usize, u8)>) {
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), egui::Sense::hover());
        let col = if h.what.sure() { RED } else { AMBER };
        ui.painter().rect(r, 10.0, PANEL, egui::Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt(&h.path).max_rect(r.shrink2(Vec2::new(13.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut u;
        let mut on = self.picked.contains(&h.path);
        if ui.checkbox(&mut on, "").changed() { if on { self.picked.insert(h.path.clone()); } else { self.picked.remove(&h.path); } }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(t("ไฟล์นี้ปลอดภัย")).on_hover_text(t("ไม่เตือนไฟล์นี้อีก จนกว่าไฟล์จะเปลี่ยน")).clicked() { *act = Some((i, 2)); }
            if ui.button("VirusTotal").on_hover_text(t("ดูว่าแอนตี้ไวรัสอื่นว่าอย่างไร ส่งแค่ลายนิ้วมือของไฟล์ (SHA-256) ไม่ได้ส่งไฟล์")).clicked() { *act = Some((i, 1)); }
            if ui.button(t("โฟลเดอร์")).clicked() { *act = Some((i, 0)); }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add(egui::Label::new(RichText::new(name(&h.path)).strong().size(15.5)).truncate());
                let s = if let Find::Virus(n) = &h.what { format!("{}  ·  {n}", text::find(&h.what)) } else { text::find(&h.what) };
                ui.add(egui::Label::new(RichText::new(s).color(col).size(13.5)).truncate());
                ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", text::size(h.size), h.path.parent().unwrap_or(&h.path).display())).color(MUTED).size(12.5)).truncate());
            });
        });
    }

    fn kept_page(&mut self, ui: &mut egui::Ui) {
        if self.kept.is_empty() {
            ui.add_space(70.0);
            ui.vertical_centered(|ui| { ui.label(RichText::new(t("ไม่มีไฟล์ที่กักไว้")).size(20.0).strong()); ui.label(RichText::new(t("ไฟล์ที่กักจะเปิดไม่ได้ และอยู่ที่นี่จนกว่าคุณจะกู้คืนหรือลบ")).color(MUTED)); });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| for k in self.kept.clone() {
            card(ui, |ui| ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(RichText::new(t("ลบถาวร")).color(RED)).clicked() { self.sure = Some(Sure::Delete(k.clone())); }
                    if ui.button(t("กู้คืน")).clicked() { self.sure = Some(Sure::Back(k.clone())); }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add(egui::Label::new(RichText::new(name(&k.from)).strong().size(15.5)).truncate());
                        ui.add(egui::Label::new(RichText::new(&k.what).color(AMBER).size(13.5)).truncate());
                        ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}  ·  {}", text::size(k.size), text::time(k.at), k.from.parent().unwrap_or(&k.from).display())).color(MUTED).size(12.5)).truncate());
                    });
                });
            }));
        });
    }

    fn sure_window(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.sure else { return };
        let mut act = None;
        window(ctx, "sure", 520.0, |ui| {
            let (k, del) = match s { Sure::Delete(k) => (k, true), Sure::Back(k) => (k, false) };
            ui.label(RichText::new(if del { t("ลบไฟล์นี้ถาวรใช่ไหม") } else { t("กู้ไฟล์นี้คืนใช่ไหม") }).strong().size(18.0));
            ui.add(egui::Label::new(k.from.display().to_string()).wrap());
            ui.label(RichText::new(if del { t("ลบแล้วกู้คืนไม่ได้อีก") } else { t("ไฟล์จะกลับไปที่เดิมและเปิดได้อีกครั้ง กู้เฉพาะเมื่อแน่ใจว่าตรวจผิด") }).color(AMBER));
            ui.horizontal(|ui| {
                if del { if ui.button(RichText::new(t("ลบถาวร")).color(RED)).clicked() { act = Some(true); } } else if primary(ui, t("กู้คืน")) { act = Some(true); }
                if ui.button(t("ยกเลิก")).clicked() { act = Some(false); }
            });
        });
        let Some(yes) = act else { return };
        let s = self.sure.take().unwrap();
        if !yes { return; }
        self.note = Some(match s {
            Sure::Delete(k) => match keep::forget(&self.home, &k) { Ok(()) => (true, t("ลบแล้ว").into()), Err(e) => (false, text::fail(&e.into())) },
            Sure::Back(k) => match keep::back(&self.home, &k) { Ok(p) => (true, tf("กู้คืนแล้วที่ {0}", &[p.display().to_string()])), Err(e) => (false, text::fail(&e.into())) },
        });
        self.kept = keep::list(&self.home);
    }

    fn stick_window(&mut self, ctx: &egui::Context) {
        let Some((root, s)) = self.stick.clone() else { return };
        let (mut close, mut go) = (false, false);
        window(ctx, "stick", 620.0, |ui| {
            ui.label(RichText::new(tf("กู้ไฟล์ที่ถูกซ่อนใน {0}", &[root.display().to_string()])).strong().size(18.0));
            if s.hidden.is_empty() && s.fakes.is_empty() { ui.label(t("ไม่พบไฟล์ที่ถูกซ่อนหรือช็อตคัตปลอมในแฟลชไดรฟ์นี้")); if primary(ui, t("ตกลง")) { close = true; } return; }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if !s.hidden.is_empty() { ui.label(RichText::new(tf("จะแสดงให้เห็นอีกครั้ง {0} รายการ", &[s.hidden.len().to_string()])).strong().color(GREEN)); }
                for p in s.hidden.iter().take(200) { ui.label(format!("    {}", name(p))); }
                if !s.fakes.is_empty() { ui.label(RichText::new(tf("จะกักไว้ {0} รายการ กู้คืนได้", &[s.fakes.len().to_string()])).strong().color(AMBER)); }
                for (p, f) in s.fakes.iter().take(200) { ui.horizontal_wrapped(|ui| { ui.label(format!("    {}", name(p))); ui.label(RichText::new(text::find(f)).color(MUTED)); }); }
            });
            ui.horizontal(|ui| { if primary(ui, t("ทำเลย")) { go = true; } if ui.button(t("ยกเลิก")).clicked() { close = true; } });
        });
        if go {
            let left = places::unhide(&s.hidden);
            self.note = Some(if left.is_empty() { (true, tf("แสดงไฟล์ที่ถูกซ่อนแล้ว {0} รายการ", &[s.hidden.len().to_string()])) } else { (false, tf("มี {0} รายการที่ยังแสดงไม่ได้ ดูว่าแฟลชไดรฟ์ล็อกการเขียนไว้หรือไม่", &[left.len().to_string()])) });
            let n = self.note.take();
            if !s.fakes.is_empty() { self.quarantine(ctx, s.fakes.iter().map(|(p, f)| (p.clone(), text::find(f))).collect()); }
            self.note = n;
        }
        if go || close { self.stick = None; }
    }

    fn about_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let on = places::menu::installed().is_some();
                    let hit = if on { ui.button(t("เอาเมนูออก")).clicked() } else { primary(ui, t("เพิ่มเมนูคลิกขวา")) };
                    if hit { if let Err(e) = if on { places::menu::remove() } else { places::menu::add() } { self.note = Some((false, text::fail(&e.into()))); } }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.label(RichText::new(t("เมนูคลิกขวาใน Windows")).strong().size(17.0));
                        ui.label(RichText::new(t("คลิกขวาที่ไฟล์ โฟลเดอร์ หรือไดรฟ์ แล้วเลือก “ตรวจไวรัสด้วย Aditech”")).color(MUTED));
                    });
                });
            }));
            card(ui, |ui| {
                ui.label(RichText::new(t("ไฟล์ที่คุณบอกว่าปลอดภัย")).strong().size(17.0));
                ui.horizontal(|ui| { ui.label(tf("{0} ไฟล์", &[self.set.fine.len().to_string()])); if !self.set.fine.is_empty() && ui.button(t("ล้างรายการ")).clicked() { self.set.fine.clear(); self.save(); } });
            });
            card(ui, |ui| {
                ui.label(RichText::new(t("เครื่องสแกน")).strong().size(17.0));
                ui.label(format!("ClamAV {}", manifest::VERSION));
                ui.label(RichText::new(t("ClamAV เป็นซอฟต์แวร์เสรีของ Cisco Talos (GPLv2) โปรแกรมนี้ดาวน์โหลดตัวทางการมาใช้โดยไม่ดัดแปลง และ Cisco ไม่ได้ร่วมทำหรือรับรองโปรแกรมนี้")).color(MUTED));
                ui.label(RichText::new(t("ไฟล์ของคุณไม่ถูกส่งออกจากเครื่อง")).color(MUTED));
                ui.horizontal(|ui| {
                    if ui.link("clamav.net").clicked() { places::web("https://www.clamav.net/"); }
                    if ui.link("aditech-free.pages.dev/virus-check").clicked() { places::web("https://aditech-free.pages.dev/virus-check"); }
                });
                if ui.button(t("ติดตั้งเครื่องสแกนใหม่")).clicked() { self.page = Page::Home; self.renew(ctx); }
            });
        });
    }
}

fn big(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str) -> bool {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 158.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    p.rect(r, 14.0, if hot { PANEL_2 } else { PANEL }, egui::Stroke::new(if hot { 1.5 } else { 1.0 }, if hot { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
    p.text(r.center_top() + Vec2::new(0.0, 34.0), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(30.0), ACCENT);
    p.text(r.center_top() + Vec2::new(0.0, 70.0), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(19.0), TEXT);
    let mut job = egui::text::LayoutJob::simple(sub.into(), egui::FontId::proportional(13.0), MUTED, w - 30.0);
    job.halign = Align::Center;
    let g = p.layout_job(job);
    p.galley(r.center_top() + Vec2::new(0.0, 90.0), g, MUTED);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    resp.clicked()
}

const RENDERER_ENV: &str = "ADITECH_VIRUS_CHECK_RENDERER";

fn log_path() -> PathBuf {
    std::env::temp_dir().join("aditech-virus-check-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{:?}] {msg}", std::time::SystemTime::now());
    }
}

fn show_error(msg: &str) {
    let text = tf("Aditech Virus Check เปิดหน้าต่างไม่ได้\n\n{0}\n\nบันทึกรายละเอียดไว้ที่:\n{1}", &[msg.to_string(), log_path().display().to_string()]);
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
    aditech_update::start("vck", "Aditech Virus Check", env!("ADITECH_VERSION"));
    i18n::init();
    let second = std::env::var(RENDERER_ENV).is_ok_and(|v| v == "wgpu");
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).filter(|a| a != "--dx" && a != "--scan").collect();
    let ask: Vec<PathBuf> = args.iter().map(PathBuf::from).filter(|p| p.exists()).map(|p| std::path::absolute(&p).unwrap_or(p)).collect();
    let home = engine::home();
    let _ = std::fs::create_dir_all(&home);
    // the one that started this one with another renderer may still be ending
    if second { std::thread::sleep(Duration::from_millis(600)); }
    let Some(lock) = places::alone(&home, &ask) else { return };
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
            .with_min_inner_size([800.0, 520.0]),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc, home, lock, ask))))) {
        let msg = format!("{} renderer failed: {e}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if use_glow && relaunch_with_fallback() { return; }
        show_error(&msg);
    }
}

#[cfg(test)]
mod tests;

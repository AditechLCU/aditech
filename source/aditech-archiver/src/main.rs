// Hide the console window on Windows release builds.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod engine;
mod i18n;
mod shell;
mod style;
mod text;
mod ui_open;
mod ui_pack;

use eframe::egui::{self, Align, Align2, Color32, Layout, Margin, RichText, Vec2};
use engine::{extract::*, *};
use i18n::{t, tf};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;
use style::*;

pub const APP_NAME: &str = "Aditech Archiver";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

#[derive(PartialEq, Clone, Copy)]
pub enum Page { Home, Open, Pack }

/// What a background thread brings back.
pub enum Done {
    Opened(PathBuf, Res<(Archive, String)>),
    Extracted(Res<Report>),
    Tested(Res<Report>),
    Packed(Box<(write::Plan, Res<write::Made>, Option<Res<Report>>)>),
    Fixed(Res<repair::Saved>),
    View(Res<PathBuf>),
    Batch(Vec<Row>),
}

pub struct Running {
    pub ctx: Arc<Ctx>,
    pub title: String,
    pub since: Instant,
    pub rx: Receiver<Done>,
}

/// One archive of several that are unpacked together.
#[derive(Clone)]
pub struct Row {
    pub path: PathBuf,
    pub out: Option<Res<(PathBuf, usize, usize)>>,
}

pub struct Card {
    pub good: bool,
    pub title: String,
    pub lines: Vec<String>,
    /// files that had a problem
    pub list: Vec<(String, String)>,
    pub show: Option<PathBuf>,
    pub fix: Option<PathBuf>,
}

/// A question about a password; `retry` says what to do with the answer.
pub struct AskPw {
    pub text: String,
    pub wrong: bool,
    pub see: bool,
    pub retry: Retry,
}
#[derive(Clone)]
pub enum Retry { Open(PathBuf), Extract(bool), Test, View(usize), Batch(Vec<Row>) }

pub enum Sure { Bomb(bool), Run(PathBuf) }

pub struct App {
    pub page: Page,
    logo: Option<egui::TextureHandle>,
    pub job: Option<Running>,
    pub card: Option<Card>,
    pub ask: Option<AskPw>,
    pub sure: Option<Sure>,
    pub open: Option<ui_open::OpenView>,
    pub pack: ui_pack::PackView,
    pub batch: Vec<Row>,
    /// passwords that were typed in, tried on the next archive before asking
    pub known: Vec<String>,
    recent: Vec<PathBuf>,
    /// started from the right-click menu: close when all went well
    quick: bool,
    leave_at: Option<Instant>,
    temp: PathBuf,
}

fn recent_file() -> Option<PathBuf> {
    let d = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(d.join("Aditech").join("Archiver").join("recent.txt"))
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, start: Start) -> Self {
        style::setup(&cc.egui_ctx);
        shell::follow();
        let recent = recent_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| s.lines().map(PathBuf::from).filter(|p| p.is_file()).collect()).unwrap_or_default();
        let temp = std::env::temp_dir().join("Aditech Archiver").join(format!("view-{}", std::process::id()));
        let mut a = App { page: Page::Home, logo: None, job: None, card: None, ask: None, sure: None, open: None, pack: Default::default(), batch: vec![], known: vec![], recent, quick: false, leave_at: None, temp };
        let ctx = &cc.egui_ctx;
        match start {
            Start::Plain(f) => a.take(ctx, f),
            Start::Here(f) => { a.quick = true; a.run_batch(ctx, f.into_iter().map(|path| Row { path, out: None }).collect()); }
            Start::Pack(f) => { a.pack.add(f); a.page = Page::Pack; }
        }
        a
    }

    /// Files dropped on the window or given at the start: archives are opened, anything else is packed.
    fn take(&mut self, ctx: &egui::Context, f: Vec<PathBuf>) {
        if f.is_empty() || self.job.is_some() { return; }
        if self.page == Page::Pack { self.pack.add(f); return; }
        if f.iter().all(|p| p.is_file() && looks_like_archive(p)) {
            if f.len() == 1 { self.start_open(ctx, f[0].clone()); } else { self.run_batch(ctx, f.into_iter().map(|path| Row { path, out: None }).collect()); }
        } else if f.len() == 1 && f[0].is_file() && parts_of(&f[0]).and_then(|p| detect(&p)).is_ok() {
            self.start_open(ctx, f[0].clone());
        } else {
            self.pack.add(f);
            self.page = Page::Pack;
        }
    }

    pub fn spawn(&mut self, ctx: &egui::Context, title: String, work: impl FnOnce(&Ctx) -> Done + Send + 'static) {
        let c = Arc::new(Ctx::default());
        let (tx, rx) = channel();
        let (c2, win) = (c.clone(), ctx.clone());
        self.card = None;
        self.job = Some(Running { ctx: c, title, since: Instant::now(), rx });
        std::thread::spawn(move || {
            let _ = tx.send(work(&c2));
            win.request_repaint();
        });
    }

    pub fn start_open(&mut self, ctx: &egui::Context, p: PathBuf) {
        let (pw, lang) = (self.known.clone(), i18n::code());
        self.spawn(ctx, t("กำลังเปิดไฟล์").into(), move |c| {
            let r = find_password(&p, &pw, lang, c);
            // the list can be shown even when the content is locked
            let r = match r { Err(Fail::Password) => extract::open(&p, "", lang, c).map(|a| (a, String::new())), r => r };
            Done::Opened(p, r)
        });
    }

    pub fn run_batch(&mut self, ctx: &egui::Context, rows: Vec<Row>) {
        self.page = Page::Home;
        self.batch = rows.clone();
        let (pw, lang) = (self.known.clone(), i18n::code());
        self.spawn(ctx, tf("กำลังแตก {0} ไฟล์", &[rows.len().to_string()]), move |c| {
            let mut rows = rows;
            for r in &mut rows {
                if matches!(r.out, Some(Ok(_))) { continue; }
                c.done.store(0, std::sync::atomic::Ordering::Relaxed);
                r.out = Some((|| {
                    let (a, p) = find_password(&r.path, &pw, lang, c)?;
                    if safety::suspicious_size(a.bytes, a.unpacked().unwrap_or(0)) { return Err(Fail::Bomb); }
                    let f = folder_for(&a, r.path.parent().unwrap_or(&r.path), Into_::Smart);
                    let x = extract(&a, &Job { folder: &f, password: &p, pick: None, existing: Existing::KeepBoth }, c)?;
                    Ok((x.show.unwrap_or(x.folder), x.files, x.bad.len() + x.skipped.len()))
                })());
                if c.check().is_err() { break; }
            }
            Done::Batch(rows)
        });
    }

    fn remember(&mut self, p: &PathBuf) {
        self.recent.retain(|q| q != p);
        self.recent.insert(0, p.clone());
        self.recent.truncate(8);
        if let Some(f) = recent_file() {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f, self.recent.iter().map(|p| format!("{}\n", p.display())).collect::<String>());
        }
    }

    fn ask_password(&mut self, retry: Retry, wrong: bool) {
        self.ask = Some(AskPw { text: String::new(), wrong, see: false, retry });
    }

    fn finished(&mut self, ctx: &egui::Context, d: Done) {
        match d {
            Done::Opened(p, Ok((a, pw))) => {
                self.remember(&p);
                self.open = Some(ui_open::OpenView::new(a, pw));
                self.page = Page::Open;
            }
            Done::Opened(p, Err(Fail::Password)) => self.ask_password(Retry::Open(p), !self.known.is_empty()),
            Done::Opened(_, Err(Fail::Cancelled)) => {}
            Done::Opened(p, Err(e)) => {
                let zip = p.extension().is_some_and(|x| { let x = x.to_string_lossy().to_ascii_lowercase(); x == "zip" || x.starts_with('z') });
                self.page = Page::Home;
                self.card = Some(Card { good: false, title: tf("เปิด {0} ไม่ได้", &[name(&p)]), lines: vec![text::fail(&e)], list: vec![], show: None, fix: (zip && matches!(e, Fail::Damaged(_) | Fail::Unsupported(_))).then_some(p) });
            }
            Done::Extracted(Err(Fail::Password)) => {
                let all = self.open.as_ref().is_none_or(|o| !o.only_picked);
                self.ask_password(Retry::Extract(all), self.open.as_ref().is_some_and(|o| !o.password.is_empty()));
            }
            Done::Tested(Err(Fail::Password)) => self.ask_password(Retry::Test, self.open.as_ref().is_some_and(|o| !o.password.is_empty())),
            Done::Extracted(Ok(r)) => self.card = Some(report_card(tf("แตกไฟล์เสร็จแล้ว {0} ไฟล์ ({1})", &[r.files.to_string(), text::size(r.bytes)]), &r, self.open.as_ref().filter(|o| o.a.kind == Kind::Zip).map(|o| o.a.path.clone()))),
            Done::Tested(Ok(r)) => {
                let title = if r.bad.is_empty() { tf("ไฟล์ครบและไม่เสีย ตรวจแล้ว {0} ไฟล์", &[r.files.to_string()]) } else { tf("พบไฟล์เสีย {0} จาก {1} ไฟล์", &[r.bad.len().to_string(), (r.files + r.bad.len()).to_string()]) };
                self.card = Some(report_card(title, &r, self.open.as_ref().filter(|o| o.a.kind == Kind::Zip).map(|o| o.a.path.clone())));
            }
            Done::Packed(b) => {
                let (plan, r, check) = *b;
                self.card = match r {
                    Err(Fail::Cancelled) => None,
                    Err(e) => Some(Card { good: false, title: t("บีบไฟล์ไม่สำเร็จ").into(), lines: vec![text::fail(&e)], list: vec![], show: None, fix: None }),
                    Ok(m) => Some(ui_pack::made_card(&plan, &m, check)),
                };
                if self.card.as_ref().is_some_and(|c| c.good) { self.pack.done(); }
            }
            Done::Fixed(r) => self.card = match r {
                Err(Fail::Cancelled) => None,
                Err(Fail::Nothing) => Some(Card { good: false, title: t("กู้ไฟล์ไม่ได้").into(), lines: vec![t("ไม่เหลือไฟล์ที่สมบูรณ์อยู่ข้างในเลย ลองดาวน์โหลดใหม่").into()], list: vec![], show: None, fix: None }),
                Err(Fail::Password) => Some(Card { good: false, title: t("กู้ไฟล์ไม่ได้").into(), lines: vec![t("ไฟล์ข้างในถูกล็อกด้วยรหัสผ่าน จึงตรวจไม่ได้ว่าไฟล์ไหนยังดี").into()], list: vec![], show: None, fix: None }),
                Err(e) => Some(Card { good: false, title: t("กู้ไฟล์ไม่ได้").into(), lines: vec![text::fail(&e)], list: vec![], show: None, fix: None }),
                Ok(s) => Some(Card {
                    good: true,
                    title: tf("กู้ได้ {0} ไฟล์ ({1})", &[s.good.to_string(), text::size(s.bytes)]),
                    lines: vec![tf("บันทึกเป็น {0} ไฟล์เดิมไม่ถูกแก้", &[name(&s.file)])].into_iter().chain((s.locked > 0).then(|| tf("มี {0} ไฟล์ที่ล็อกด้วยรหัสผ่าน จึงกู้ไม่ได้", &[s.locked.to_string()]))).collect(),
                    list: s.lost.iter().map(|n| (n.clone(), t("เสียหายเกินกว่าจะกู้ได้").to_string())).collect(),
                    show: Some(s.file.clone()),
                    fix: None,
                }),
            },
            Done::View(Ok(p)) => shell::launch(&p.to_string_lossy()),
            Done::View(Err(Fail::Password)) => {
                if let Some(i) = self.open.as_ref().and_then(|o| o.viewing) { self.ask_password(Retry::View(i), self.open.as_ref().is_some_and(|o| !o.password.is_empty())); }
            }
            Done::View(Err(Fail::Cancelled)) | Done::Extracted(Err(Fail::Cancelled)) | Done::Tested(Err(Fail::Cancelled)) => {}
            Done::View(Err(e)) | Done::Extracted(Err(e)) | Done::Tested(Err(e)) => self.card = Some(Card { good: false, title: t("ทำไม่สำเร็จ").into(), lines: vec![text::fail(&e)], list: vec![], show: None, fix: self.open.as_ref().filter(|o| o.a.kind == Kind::Zip && matches!(e, Fail::Damaged(_))).map(|o| o.a.path.clone()) }),
            Done::Batch(rows) => {
                let locked = rows.iter().any(|r| matches!(r.out, Some(Err(Fail::Password))));
                let ok = rows.iter().all(|r| matches!(r.out, Some(Ok((_, _, 0)))));
                self.batch = rows.clone();
                if locked { self.ask_password(Retry::Batch(rows), !self.known.is_empty()); } else if ok && self.quick { self.leave_at = Some(Instant::now() + std::time::Duration::from_millis(1100)); }
            }
        }
        ctx.request_repaint();
    }

    fn answer(&mut self, ctx: &egui::Context, pw: String, r: Retry) {
        if !self.known.contains(&pw) { self.known.insert(0, pw.clone()); }
        match r {
            Retry::Batch(rows) => { self.run_batch(ctx, rows); return; }
            Retry::Open(p) => { self.start_open(ctx, p); return; }
            _ => {}
        }
        let Some(o) = &mut self.open else { return };
        o.password = pw;
        match r {
            Retry::Extract(all) => self.start_extract(ctx, all),
            Retry::Test => self.start_test(ctx),
            Retry::View(i) => self.start_view(ctx, i),
            _ => {}
        }
    }

    pub fn start_fix(&mut self, ctx: &egui::Context, p: PathBuf) {
        let lang = i18n::code();
        self.spawn(ctx, t("กำลังกู้ไฟล์").into(), move |c| Done::Fixed(repair::salvage(&p, lang, c)));
    }
}

fn report_card(title: String, r: &Report, zip: Option<PathBuf>) -> Card {
    let mut list: Vec<(String, String)> = r.bad.iter().map(|(n, e)| (n.clone(), text::fail(e))).collect();
    list.extend(r.skipped.iter().map(|(n, s)| (n.clone(), text::skipped(*s).to_string())));
    Card { good: r.bad.is_empty(), title, lines: vec![], list, show: (r.files > 0 && r.folder != PathBuf::new()).then(|| r.show.clone().unwrap_or_else(|| r.folder.clone())), fix: zip.filter(|_| !r.bad.is_empty()) }
}

pub fn name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        if let Some(d) = self.job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            self.job = None;
            self.finished(ctx, d);
        }
        if self.job.as_ref().is_some_and(|j| matches!(j.rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected))) {
            // the thread broke down
            self.job = None;
            self.card = Some(Card { good: false, title: t("ทำไม่สำเร็จ").into(), lines: vec![t("โปรแกรมเจอไฟล์ที่อ่านไม่ได้ ส่งไฟล์นี้มาให้เราดูได้ที่หน้าเว็บ").into()], list: vec![], show: None, fix: None });
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() && self.ask.is_none() && self.sure.is_none() { self.take(ctx, dropped); }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(root, |ui| {
            self.header(ui, ctx);
            ui.add_space(8.0);
            if self.job.is_some() { self.progress(ui); }
            if self.card.is_some() { self.show_card(ui, ctx); }
            ui.add_enabled_ui(self.job.is_none(), |ui| match self.page {
                Page::Home => self.home(ui, ctx),
                Page::Open => self.open_page(ui, ctx),
                Page::Pack => self.pack_page(ui, ctx),
            });
        });
        self.password_window(ctx);
        self.sure_window(ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.job.is_none() {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            let r = ctx.content_rect();
            p.rect_filled(r, 0.0, Color32::from_black_alpha(190));
            p.text(r.center(), Align2::CENTER_CENTER, t("วางไฟล์ได้เลย"), egui::FontId::proportional(34.0), ACCENT);
        }
        if let Some(at) = self.leave_at {
            if Instant::now() >= at { ctx.send_viewport_cmd(egui::ViewportCommand::Close); } else { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(j) = &self.job { j.ctx.cancel.store(true, std::sync::atomic::Ordering::Relaxed); }
        let _ = std::fs::remove_dir_all(&self.temp);
    }
}

impl App {
    pub fn temp_dir(&self) -> PathBuf { self.temp.clone() }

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
                    ui.label(RichText::new("Archiver").size(20.0).strong());
                });
                ui.label(RichText::new(concat!("v", env!("ADITECH_VERSION"))).size(12.0).color(MUTED));
            });
            ui.add_space(16.0);
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                let mut go = None;
                if tab(ui, self.page == Page::Home, t("หน้าแรก")) { go = Some(Page::Home); }
                if self.open.is_some() && tab(ui, self.page == Page::Open, t("ดูไฟล์ข้างใน")) { go = Some(Page::Open); }
                if tab(ui, self.page == Page::Pack, t("บีบไฟล์")) { go = Some(Page::Pack); }
                if let Some(p) = go { self.page = p; self.card = None; }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), i18n::picker);
        });
    }

    fn progress(&mut self, ui: &mut egui::Ui) {
        let Some(j) = &self.job else { return };
        use std::sync::atomic::Ordering::Relaxed;
        let (d, n) = (j.ctx.done.load(Relaxed), j.ctx.total.load(Relaxed));
        let stop = j.ctx.cancel.load(Relaxed);
        let secs = j.since.elapsed().as_secs_f32();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if stop { t("กำลังยกเลิก…") } else { &j.title }).strong().size(16.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!stop, egui::Button::new(t("ยกเลิก"))).clicked() { j.ctx.cancel.store(true, Relaxed); }
                    if n > 0 {
                        let left = if d > 0 && secs > 2.0 { let s = (secs * (n.saturating_sub(d)) as f32 / d as f32) as u64; format!("  ·  {}", if s >= 60 { tf("อีก {0} นาที", &[s.div_ceil(60).to_string()]) } else { tf("อีก {0} วินาที", &[s.max(1).to_string()]) }) } else { String::new() };
                        ui.label(RichText::new(format!("{} / {}{left}", text::size(d.min(n)), text::size(n))).color(MUTED));
                    }
                });
            });
            let f = if n > 0 { (d as f32 / n as f32).min(1.0) } else { 0.0 };
            let b = egui::ProgressBar::new(f).fill(ACCENT).desired_height(8.0);
            ui.add(if n > 0 { b } else { b.animate(true) });
            let now = j.ctx.now.lock().map(|n| n.clone()).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(if now.is_empty() { " " } else { &now }).color(MUTED).size(12.5)).truncate());
        });
        ui.add_space(8.0);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    }

    fn show_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(c) = self.card.take() else { return };
        let mut keep = true;
        let mut fix = None;
        let col = if !c.good { RED } else if c.list.is_empty() { GREEN } else { AMBER };
        egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.5, col)).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(&c.title).strong().size(17.0).color(col)).wrap());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("✖").clicked() { keep = false; });
            });
            for l in &c.lines { ui.label(l); }
            if !c.list.is_empty() {
                egui::ScrollArea::vertical().id_salt("problems").max_height(110.0).show(ui, |ui| {
                    for (n, why) in c.list.iter().take(500) {
                        ui.horizontal_wrapped(|ui| { ui.label(RichText::new(n).strong()); ui.label(RichText::new(why).color(MUTED)); });
                    }
                });
            }
            ui.horizontal(|ui| {
                if let Some(p) = &c.show { if primary(ui, t("เปิดโฟลเดอร์")) { shell::show(p); } }
                if let Some(p) = &c.fix { if ui.button(t("กู้ไฟล์ที่ยังดีออกมา")).clicked() { fix = Some(p.clone()); } }
            });
        });
        ui.add_space(8.0);
        if keep { self.card = Some(c); }
        if let Some(p) = fix { self.start_fix(ctx, p); }
    }

    fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.batch.is_empty() { self.batch_list(ui, ctx); return; }
        let w = (ui.available_width() - 14.0) / 2.0;
        let mut go = 0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if big(ui, w, "📂", t("เปิดหรือแตกไฟล์"), t("7z, ZIP, RAR, TAR, GZ, BZ2, XZ, ZST, CAB และ ISO เลือกหลายไฟล์เพื่อแตกพร้อมกันได้")) { go = 1; }
            if big(ui, w, "📦", t("บีบไฟล์"), t("รวมไฟล์และโฟลเดอร์เป็น ZIP, 7z หรือ TAR ใส่รหัสผ่าน และแบ่งขนาดให้พอดีที่ส่ง")) { go = 2; }
        });
        match go {
            1 => if let Some(f) = rfd::FileDialog::new().add_filter(t("ไฟล์บีบอัด"), &["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "cab", "iso", "001", "z01", "jar", "apk", "cbz", "cbr"]).add_filter(t("ทุกไฟล์"), &["*"]).pick_files() { self.take(ctx, f); },
            2 => { self.page = Page::Pack; self.card = None; }
            _ => {}
        }
        ui.add_space(6.0);
        ui.label(RichText::new(t("หรือลากไฟล์มาวางในหน้าต่างนี้")).color(MUTED));
        ui.add_space(10.0);
        if !self.recent.is_empty() {
            let mut pick = None;
            card(ui, |ui| {
                ui.label(RichText::new(t("เปิดล่าสุด")).strong());
                for p in &self.recent {
                    let r = ui.add(egui::Button::new(RichText::new(format!("{}   {}", name(p), p.parent().map(|p| p.display().to_string()).unwrap_or_default())).size(14.0)).frame(false).truncate());
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { pick = Some(p.clone()); }
                }
                if ui.small_button(t("ล้างรายการ")).clicked() { pick = Some(PathBuf::new()); }
            });
            match pick {
                Some(p) if p == PathBuf::new() => { self.recent.clear(); if let Some(f) = recent_file() { let _ = std::fs::remove_file(f); } }
                Some(p) => self.start_open(ctx, p),
                None => {}
            }
            ui.add_space(10.0);
        }
        card(ui, |ui| {
            let on = shell::installed().is_some();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width() - 260.0);
                    ui.label(RichText::new(t("เมนูคลิกขวาใน Windows")).strong());
                    ui.label(RichText::new(if on { t("ใช้อยู่: คลิกขวาที่ไฟล์แล้วเลือกแตกหรือบีบได้เลย ใน Windows 11 ให้กด “Show more options” ก่อน") } else { t("เพิ่มคำสั่ง “แตกไฟล์ที่นี่” และ “บีบไฟล์” ในเมนูคลิกขวา ไม่ต้องใช้สิทธิ์ Admin และเอาออกได้ทุกเมื่อ") }).color(MUTED).size(13.0));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if on {
                        if ui.button(t("เอาออก")).clicked() { let _ = shell::remove(); }
                        if ui.button(t("ตั้งเป็นโปรแกรมหลัก")).on_hover_text(t("เปิดหน้าตั้งค่าของ Windows แล้วเลือก Aditech Archiver ให้กับนามสกุลที่ต้องการ")).clicked() { shell::launch("ms-settings:defaultapps"); }
                    } else if primary(ui, t("เพิ่มเมนูคลิกขวา")) {
                        if let Err(e) = shell::add() { self.card = Some(Card { good: false, title: t("เพิ่มเมนูคลิกขวาไม่ได้").into(), lines: vec![e.to_string()], list: vec![], show: None, fix: None }); }
                    }
                });
            });
        });
    }

    fn batch_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut back = false;
        card(ui, |ui| {
            ui.set_min_height(ui.available_height());
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height(ui.available_height() - 50.0).show(ui, |ui| {
                for r in &self.batch {
                    ui.horizontal(|ui| {
                        let (m, c) = match &r.out { None => ("…", MUTED), Some(Ok((_, _, 0))) => ("✔", GREEN), Some(Ok(_)) => ("⚠", AMBER), Some(Err(_)) => ("✖", RED) };
                        ui.label(RichText::new(m).color(c).size(17.0));
                        ui.label(RichText::new(name(&r.path)).strong());
                        match &r.out {
                            Some(Ok((p, n, bad))) => {
                                ui.label(RichText::new(tf("แตกแล้ว {0} ไฟล์", &[n.to_string()])).color(MUTED));
                                if *bad > 0 { ui.label(RichText::new(tf("มีปัญหา {0} ไฟล์ เปิดไฟล์นี้เพื่อดูรายละเอียด", &[bad.to_string()])).color(AMBER)); }
                                if ui.small_button(t("เปิดโฟลเดอร์")).clicked() { shell::show(p); }
                            }
                            Some(Err(e)) => { ui.add(egui::Label::new(RichText::new(text::fail(e)).color(MUTED)).wrap()); }
                            None => {}
                        }
                    });
                }
            });
            if self.job.is_none() && self.leave_at.is_none() && ui.button(t("กลับหน้าแรก")).clicked() { back = true; }
        });
        if back { self.batch.clear(); self.quick = false; }
        let _ = ctx;
    }

    fn password_window(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.ask.take() else { return };
        let (mut ok, mut no) = (false, false);
        let m = egui::Modal::new(egui::Id::unique("password")).frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(t("ใส่รหัสผ่านของไฟล์นี้")).strong().size(18.0));
            if let Retry::Batch(r) = &a.retry {
                for r in r.iter().filter(|r| matches!(r.out, Some(Err(Fail::Password)))).take(5) { ui.label(RichText::new(name(&r.path)).color(MUTED)); }
            }
            if a.wrong { ui.label(RichText::new(t("รหัสผ่านไม่ถูกต้อง ลองใหม่อีกครั้ง")).color(AMBER)); }
            let r = ui.add(egui::TextEdit::singleline(&mut a.text).password(!a.see).desired_width(f32::INFINITY));
            if !r.has_focus() && a.text.is_empty() { r.request_focus(); }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.checkbox(&mut a.see, t("แสดงรหัสผ่าน"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok = (primary(ui, t("ตกลง")) || enter) && !a.text.is_empty();
                no = ui.button(t("ยกเลิก")).clicked();
            });
        });
        no |= m.should_close();
        if ok { self.answer(ctx, a.text, a.retry); } else if !no { self.ask = Some(a); }
    }

    fn sure_window(&mut self, ctx: &egui::Context) {
        let Some(s) = self.sure.take() else { return };
        let (mut ok, mut no) = (false, false);
        let m = egui::Modal::new(egui::Id::unique("sure")).frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(440.0);
            let (h, b) = match &s {
                Sure::Bomb(_) => (t("ไฟล์นี้แตกแล้วใหญ่ผิดปกติ"), self.open.as_ref().map(|o| tf("ขนาดไฟล์ {0} แต่แตกออกมาได้ถึง {1} ไฟล์แบบนี้มักทำไว้เพื่อให้ไดรฟ์เต็ม ถ้าไม่ได้คาดไว้ อย่าแตก", &[text::size(o.a.bytes), text::size(o.a.unpacked().unwrap_or(0))])).unwrap_or_default()),
                Sure::Run(p) => (t("ไฟล์นี้เป็นโปรแกรม"), tf("{0} จะทำงานทันทีเมื่อเปิด เปิดเฉพาะเมื่อรู้ว่าใครส่งมาและเชื่อถือได้", &[name(p)])),
            };
            ui.label(RichText::new(h).strong().size(18.0).color(AMBER));
            ui.label(b);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                no = primary(ui, t("ไม่ทำต่อ"));
                ok = ui.button(match &s { Sure::Bomb(_) => t("แตกต่อ"), Sure::Run(_) => t("เปิดเลย") }).clicked();
            });
        });
        no |= m.should_close();
        if ok {
            match s { Sure::Bomb(all) => { if let Some(o) = &mut self.open { o.bomb_ok = true; } self.start_extract(ctx, all) } Sure::Run(p) => shell::launch(&p.to_string_lossy()) }
        } else if !no { self.sure = Some(s); }
    }
}

// ---------------------------------------------------------------------------
// Startup: OpenGL first (works on most Windows PCs), then DirectX in a fresh process, then a message box.
// ---------------------------------------------------------------------------

enum Start { Plain(Vec<PathBuf>), Here(Vec<PathBuf>), Pack(Vec<PathBuf>) }

const RENDERER_ENV: &str = "ADITECH_ARCHIVER_RENDERER";

fn log_path() -> PathBuf {
    std::env::temp_dir().join("aditech-archiver-error.txt")
}

fn log_error(msg: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{:?}] {msg}", std::time::SystemTime::now());
    }
}

fn show_error(msg: &str) {
    let text = tf("Aditech Archiver เปิดหน้าต่างไม่ได้\n\n{0}\n\nบันทึกรายละเอียดไว้ที่:\n{1}", &[msg.to_string(), log_path().display().to_string()]);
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
    aditech_update::start("archiver", "Aditech Archiver", env!("ADITECH_VERSION"));
    i18n::init();
    let second = std::env::var(RENDERER_ENV).is_ok_and(|v| v == "wgpu");
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).filter(|a| a != "--dx").collect();
    let files = |a: &[std::ffi::OsString]| a.iter().map(PathBuf::from).filter(|p| p.exists()).map(|p| std::path::absolute(&p).unwrap_or(p)).collect::<Vec<_>>();
    let start = match args.first().and_then(|a| a.to_str()) {
        Some(v @ ("--here" | "--pack")) => {
            let f = files(&args[1..]);
            let f = if second { f } else { match shell::gather(&v[2..], f) { Some(f) => f, None => return } };
            if v == "--here" { Start::Here(f) } else { Start::Pack(f) }
        }
        _ => Start::Plain(files(&args)),
    };
    let use_glow = !(second || std::env::args().any(|a| a == "--dx"));
    let ui_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("{} renderer crashed: {info}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        // a worker that breaks down is reported in the window
        if std::thread::current().id() != ui_thread { return; }
        if use_glow && relaunch_with_fallback() { std::process::exit(0); }
        show_error(&msg);
        std::process::exit(1);
    }));
    let small = matches!(start, Start::Here(_));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(Arc::new(eframe::icon_data::from_png_bytes(ICON_PNG).unwrap_or_default()))
            .with_inner_size(if small { [760.0, 420.0] } else { [1000.0, 720.0] })
            .with_min_inner_size([680.0, 400.0]),
        renderer: if use_glow { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc, start))))) {
        let msg = format!("{} renderer failed: {e}", if use_glow { "OpenGL" } else { "wgpu" });
        log_error(&msg);
        if use_glow && relaunch_with_fallback() { return; }
        show_error(&msg);
    }
}

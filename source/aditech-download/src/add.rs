//! The window for new downloads: one or many addresses, checked before anything is fetched.
use crate::core::{self, New, Why};
use crate::i18n::{t, tf};
use crate::style::*;
use crate::{text, App};
use eframe::egui::{self, Align, Layout, RichText, Vec2};
use mdm_engine::remotezip::Listing;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use url::Url;

pub enum Look { Asking, Ready, Page, Bad(Why) }

pub struct Item {
    id: u64,
    url: Url,
    new: New,
    name: String,
    look: Look,
    on: bool,
    zip: Option<Result<Arc<Listing>, String>>,
    reading: bool,
    pick: Vec<String>,
}

impl Item {
    /// What will be fetched.
    fn bytes(&self) -> Option<u64> {
        match &self.zip { Some(Ok(z)) if !self.pick.is_empty() => Some(z.entries.iter().filter(|e| self.pick.contains(&e.name)).map(|e| e.compressed).sum()), _ => self.new.size }
    }
}

enum Said { File(u64, Result<(String, Option<u64>, bool), Why>), Links(u64, Result<Vec<Url>, Why>), Zip(u64, Result<Listing, String>) }

pub struct Adding {
    pub text: String,
    items: Vec<Item>,
    /// None = the usual folder, by the kind of file
    folder: Option<PathBuf>,
    tx: Sender<Said>,
    rx: Receiver<Said>,
    gate: Arc<tokio::sync::Semaphore>,
    next: u64,
    inside: Option<(u64, String)>,
    note: String,
    pub from_browser: bool,
}

impl Default for Adding {
    fn default() -> Self {
        let (tx, rx) = channel();
        Adding { text: String::new(), items: vec![], folder: None, tx, rx, gate: Arc::new(tokio::sync::Semaphore::new(6)), next: 0, inside: None, note: String::new(), from_browser: false }
    }
}

impl App {
    /// Downloads handed over by the browser: the name and size are known, so nothing is asked again.
    pub fn offered(&mut self, ctx: &egui::Context, v: Vec<New>) {
        let a = self.add.get_or_insert_with(Adding::default);
        a.from_browser = true;
        let mut ask = vec![];
        for n in v {
            let Some(url) = core::address(&n.url) else { continue };
            if a.items.iter().any(|i| i.url == url) { continue; }
            a.next += 1;
            let known = !n.name.is_empty();
            let name = if known { mdm_engine::naming::sanitize(&n.name) } else { mdm_engine::naming::address_name(&url) };
            a.items.push(Item { id: a.next, url, new: n, name, look: if known { Look::Ready } else { Look::Asking }, on: true, zip: None, reading: false, pick: vec![] });
            if !known { ask.push(a.next); }
        }
        for i in ask { self.ask(ctx, i); }
    }

    fn check(&mut self, ctx: &egui::Context, urls: Vec<Url>) {
        let Some(a) = &mut self.add else { return };
        let mut ids = vec![];
        for url in urls {
            if a.items.iter().any(|i| i.url == url) { continue; }
            a.next += 1;
            ids.push(a.next);
            a.items.push(Item { id: a.next, name: mdm_engine::naming::address_name(&url), new: New { url: url.to_string(), ..New::default() }, url, look: Look::Asking, on: true, zip: None, reading: false, pick: vec![] });
        }
        for i in ids { self.ask(ctx, i); }
    }

    fn ask(&mut self, ctx: &egui::Context, id: u64) {
        let Some(a) = &mut self.add else { return };
        let Some(i) = a.items.iter_mut().find(|i| i.id == id) else { return };
        i.look = Look::Asking;
        let (url, h) = (i.url.clone(), core::Core::headers(i.new.referer.as_deref(), i.new.cookie.as_deref()));
        let (tx, gate, ctx) = (a.tx.clone(), a.gate.clone(), ctx.clone());
        let c = self.core.lock().unwrap();
        let mut o = c.options();
        if let Some(g) = &i.new.agent { o.speak_as(g.clone()); }
        c.rt.spawn(async move {
            let _turn = gate.acquire_owned().await;
            let r = mdm_engine::probe(url, h, &o).await.map(|p| (p.file_name, p.size, p.web_page)).map_err(|e| Why::of(&e));
            let _ = tx.send(Said::File(id, r));
            ctx.request_repaint();
        });
    }

    fn links(&mut self, ctx: &egui::Context, id: u64) {
        let Some(a) = &mut self.add else { return };
        let Some(i) = a.items.iter_mut().find(|i| i.id == id) else { return };
        i.reading = true;
        let (url, h, tx, ctx) = (i.url.clone(), core::Core::headers(i.new.referer.as_deref(), i.new.cookie.as_deref()), a.tx.clone(), ctx.clone());
        let c = self.core.lock().unwrap();
        let o = c.options();
        c.rt.spawn(async move {
            let r = mdm_engine::page_links(url, h, &o).await.map(|x| x.1).map_err(|e| Why::of(&e));
            let _ = tx.send(Said::Links(id, r));
            ctx.request_repaint();
        });
    }

    fn peek(&mut self, ctx: &egui::Context, id: u64) {
        let Some(a) = &mut self.add else { return };
        let Some(i) = a.items.iter_mut().find(|i| i.id == id) else { return };
        i.reading = true;
        let (url, h, size) = (i.url.clone(), core::Core::headers(i.new.referer.as_deref(), i.new.cookie.as_deref()), i.new.size);
        let (tx, ctx) = (a.tx.clone(), ctx.clone());
        let c = self.core.lock().unwrap();
        let mut o = c.options();
        if let Some(g) = &i.new.agent { o.speak_as(g.clone()); }
        c.rt.spawn(async move {
            let r = mdm_engine::remotezip::list(&url, &h, &o, size).await.map_err(|e| e.to_string());
            let _ = tx.send(Said::Zip(id, r));
            ctx.request_repaint();
        });
    }

    fn heard(&mut self, ctx: &egui::Context) {
        let mut more = vec![];
        let Some(a) = &mut self.add else { return };
        while let Ok(s) = a.rx.try_recv() {
            match s {
                Said::File(id, r) => if let Some(i) = a.items.iter_mut().find(|i| i.id == id) {
                    match r {
                        Ok((n, s, page)) => { if !n.is_empty() { i.name = n; } i.new.size = s; i.look = if page { i.on = false; Look::Page } else { Look::Ready }; }
                        Err(w) => { i.on = false; i.look = Look::Bad(w); }
                    }
                },
                Said::Links(id, r) => {
                    let mut v: Vec<Url> = r.unwrap_or_default();
                    v.retain(|u| !core::kind(&mdm_engine::naming::address_name(u)).is_empty() && mdm_engine::supported(u));
                    v.dedup();
                    let n = v.len();
                    v.truncate(300);
                    a.note = if n == 0 { t("ไม่พบลิงก์ไฟล์ในหน้านี้").into() } else { tf("พบ {0} ไฟล์ในหน้านี้", &[n.to_string()]) };
                    if n > 0 { a.items.retain(|i| i.id != id); more.extend(v); } else if let Some(i) = a.items.iter_mut().find(|i| i.id == id) { i.reading = false; }
                }
                Said::Zip(id, r) => if let Some(i) = a.items.iter_mut().find(|i| i.id == id) {
                    i.reading = false;
                    if r.is_ok() { a.inside = Some((id, String::new())); } else { a.note = t("ดูข้างในไม่ได้ เซิร์ฟเวอร์นี้ให้โหลดได้ทั้งไฟล์เท่านั้น").into(); }
                    i.zip = Some(r.map(Arc::new));
                },
            }
        }
        if !more.is_empty() { self.check(ctx, more); }
    }

    pub fn add_window(&mut self, ctx: &egui::Context) {
        if self.add.is_none() { return; }
        self.heard(ctx);
        let mut go: Option<bool> = None;
        let (mut close, mut look, mut again, mut links, mut peek, mut choose, mut usual) = (false, false, None, None, None, false, false);
        let c = self.core.lock().unwrap();
        let (set_folder, sort) = (c.set.folder.clone(), c.set.sort);
        let had: Vec<bool> = self.add.as_ref().unwrap().items.iter().map(|i| c.same(&i.url).is_some()).collect();
        drop(c);
        let a = self.add.as_mut().unwrap();
        let full = ctx.content_rect();
        egui::Modal::new(egui::Id::unique("add")).frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(14).inner_margin(18)).show(ctx, |ui| {
            ui.set_width((full.width() - 90.0).min(860.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("ดาวน์โหลดใหม่")).strong().size(19.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("✖").clicked() { close = true; });
            });
            if !a.from_browser {
                ui.label(RichText::new(t("วางลิงก์ได้หลายลิงก์ในครั้งเดียว หรือวางลิงก์หน้าเว็บเพื่อหาไฟล์ในหน้านั้น  ไฟล์ที่เรียงเลขเขียนแบบ part[01-12].rar ได้")).color(MUTED).size(13.5));
                let r = ui.add(egui::TextEdit::multiline(&mut a.text).hint_text("https://…").desired_rows(3).desired_width(f32::INFINITY));
                if a.items.is_empty() && a.text.is_empty() { r.request_focus(); }
                // pasted: look at once
                let pasted = r.changed() && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
                let some = !core::addresses(&a.text).is_empty();
                ui.horizontal(|ui| {
                    if ui.add_enabled(some, egui::Button::new(t("ตรวจลิงก์"))).clicked() || pasted && some { look = true; }
                    if !some && !a.text.trim().is_empty() { ui.label(RichText::new(t("ไม่พบลิงก์ที่โหลดได้ในข้อความนี้")).color(AMBER)); }
                });
            }
            if !a.items.is_empty() {
                ui.separator();
                egui::ScrollArea::vertical().max_height((full.height() - 400.0).clamp(120.0, 420.0)).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, had) in a.items.iter_mut().zip(had) {
                        ui.push_id(i.id, |ui| ui.horizontal(|ui| {
                            ui.checkbox(&mut i.on, "");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                match &i.look {
                                    Look::Asking => { ui.spinner(); }
                                    Look::Ready => {
                                        ui.add_sized([86.0, 22.0], egui::Label::new(RichText::new(i.bytes().map(text::size).unwrap_or_else(|| t("ไม่บอกขนาด").into())).color(MUTED)));
                                        if i.name.to_lowercase().ends_with(".zip") {
                                            if i.reading { ui.spinner(); } else if ui.button(if i.pick.is_empty() { t("เลือกไฟล์ข้างใน").to_string() } else { tf("เลือกไว้ {0} ไฟล์", &[i.pick.len().to_string()]) }).on_hover_text(t("โหลดเฉพาะบางไฟล์ใน ZIP โดยไม่ต้องโหลดทั้งก้อน")).clicked() {
                                                if matches!(i.zip, Some(Ok(_))) { a.inside = Some((i.id, String::new())); } else { peek = Some(i.id); }
                                            }
                                        }
                                    }
                                    Look::Page => if i.reading { ui.spinner(); } else if ui.button(t("หาไฟล์ในหน้านี้")).clicked() { links = Some(i.id); },
                                    Look::Bad(_) => if ui.button(t("ลองใหม่")).clicked() { again = Some(i.id); },
                                }
                                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                    ui.add(egui::TextEdit::singleline(&mut i.name).desired_width(f32::INFINITY));
                                    let (s, c) = match &i.look {
                                        Look::Bad(Why::NewLink) => (t("เปิดลิงก์นี้ไม่ได้ ตรวจว่าคัดลอกมาครบ หรือเว็บนี้ต้องเข้าสู่ระบบก่อน").into(), RED),
                                        Look::Bad(w) => (text::why(w), RED),
                                        Look::Page => (t("ลิงก์นี้เป็นหน้าเว็บ ไม่ใช่ไฟล์").into(), AMBER),
                                        _ if core::double_name(&i.name) => (text::warn(core::Warn::DoubleName).into(), RED),
                                        _ if had => (t("มีลิงก์นี้ในรายการแล้ว").into(), AMBER),
                                        _ => (text::link(&i.url), MUTED),
                                    };
                                    ui.add(egui::Label::new(RichText::new(s).color(c).size(12.5)).truncate());
                                });
                            });
                        }));
                    }
                });
            }
            if !a.note.is_empty() { ui.label(RichText::new(&a.note).color(AMBER)); }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(t("เก็บที่"));
                if ui.button(t("เลือกโฟลเดอร์…")).clicked() { choose = true; }
                if a.folder.is_some() && ui.button("↺").on_hover_text(t("กลับไปใช้โฟลเดอร์ปกติ")).clicked() { usual = true; }
                let p = a.folder.clone().unwrap_or(set_folder);
                let s = if a.folder.is_none() && sort { tf("{0} (แยกโฟลเดอร์ตามชนิดไฟล์)", &[p.display().to_string()]) } else { p.display().to_string() };
                ui.add(egui::Label::new(RichText::new(s).color(MUTED)).truncate());
            });
            ui.add_space(4.0);
            let on: Vec<&Item> = a.items.iter().filter(|i| i.on).collect();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!on.is_empty(), |ui| {
                    if primary(ui, &if on.len() > 1 { tf("ดาวน์โหลด {0} ไฟล์", &[on.len().to_string()]) } else { t("เริ่มดาวน์โหลด").into() }) { go = Some(true); }
                    if ui.button(t("เก็บไว้โหลดทีหลัง")).clicked() { go = Some(false); }
                });
                let sum: u64 = on.iter().filter_map(|i| i.bytes()).sum();
                if on.len() > 1 && sum > 0 { ui.label(RichText::new(tf("รวม {0}", &[text::size(sum)])).color(MUTED)); }
            });
        });
        if choose { if let Some(d) = rfd::FileDialog::new().pick_folder() { a.folder = Some(d); } }
        if usual { a.folder = None; }
        let text = a.text.clone();
        if self.inside_window(ctx) { return; }
        if look { if let Some(a) = &mut self.add { a.note.clear(); } self.check(ctx, core::addresses(&text)); }
        if let Some(i) = again { self.ask(ctx, i); }
        if let Some(i) = links { self.links(ctx, i); }
        if let Some(i) = peek { self.peek(ctx, i); }
        if let Some(start) = go {
            let Some(a) = self.add.take() else { return };
            let mut c = self.core.lock().unwrap();
            // the first one in the window is fetched first
            for i in a.items.into_iter().filter(|i| i.on) {
                let dir = a.folder.clone().unwrap_or_else(|| if i.pick.is_empty() { c.folder_for(&i.name) } else { c.set.folder.clone() });
                let id = c.add(i.url, i.name, dir, &i.new);
                if let Some(x) = c.get_mut(id) {
                    if !i.pick.is_empty() { x.pick = i.pick; x.size = None; }
                    if !start { x.status = core::Status::Paused; }
                }
            }
            c.save();
        } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) { self.add = None; }
    }

    /// The files inside a ZIP on the server. True while it is open.
    fn inside_window(&mut self, ctx: &egui::Context) -> bool {
        let Some(a) = &mut self.add else { return false };
        let Some((id, find)) = &mut a.inside else { return false };
        let Some(i) = a.items.iter_mut().find(|i| i.id == *id) else { a.inside = None; return false };
        let Some(Ok(z)) = i.zip.clone() else { a.inside = None; return false };
        let mut done = false;
        egui::Modal::new(egui::Id::unique("inside")).frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, ACCENT)).corner_radius(14).inner_margin(18)).show(ctx, |ui| {
            ui.set_width(660.0);
            ui.label(RichText::new(t("เลือกไฟล์ข้างใน ZIP")).strong().size(18.0));
            ui.add(egui::TextEdit::singleline(find).hint_text(t("ค้นหาชื่อไฟล์")).desired_width(f32::INFINITY));
            let f = find.to_lowercase();
            let v: Vec<_> = z.entries.iter().filter(|e| e.is_file() && (f.is_empty() || e.name.to_lowercase().contains(&f))).collect();
            ui.horizontal(|ui| {
                if ui.button(t("เลือกทั้งหมด")).clicked() { for e in &v { if e.refused().is_none() && !i.pick.contains(&e.name) { i.pick.push(e.name.clone()); } } }
                if ui.button(t("ไม่เลือกเลย")).clicked() { i.pick.clear(); }
            });
            egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, false]).show_rows(ui, 24.0, v.len(), |ui, r| for e in &v[r] {
                ui.horizontal(|ui| {
                    let bad = e.refused();
                    let mut on = i.pick.contains(&e.name);
                    if ui.add_enabled(bad.is_none(), egui::Checkbox::without_text(&mut on)).clicked() { if on { i.pick.push(e.name.clone()); } else { i.pick.retain(|n| *n != e.name); } }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(14.0);
                        ui.label(RichText::new(if bad.is_some() { t("ต้องโหลดทั้ง ZIP").into() } else { text::size(e.size) }).color(MUTED));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(&e.name).truncate()));
                    });
                });
            });
            let sum: u64 = z.entries.iter().filter(|e| i.pick.contains(&e.name)).map(|e| e.compressed).sum();
            ui.horizontal(|ui| {
                if primary(ui, t("ตกลง")) { done = true; }
                ui.label(RichText::new(if i.pick.is_empty() { t("ไม่เลือกอะไร = โหลดทั้ง ZIP").into() } else { tf("เลือก {0} ไฟล์ โหลดแค่ {1} จาก {2}", &[i.pick.len().to_string(), text::size(sum), text::size(z.size)]) }).color(MUTED));
            });
            ui.allocate_space(Vec2::new(0.0, 0.0));
        });
        if done { a.inside = None; }
        true
    }
}

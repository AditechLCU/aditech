//! Looks into an archive like into a folder.

use crate::engine::{extract::*, names::Charset, safety::*, *};
use crate::i18n::{t, tf};
use crate::{name, shell, style::*, text, App, Done, Sure};
use eframe::egui::{self, Align, Layout, RichText, Sense, Vec2};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

#[derive(PartialEq, Clone, Copy)]
enum Sort { Name, Size, Time }

/// A line of the list: a file, or a folder with everything under it.
struct Line {
    name: String,
    file: Option<usize>,
    all: Vec<usize>,
    size: u64,
    time: Option<i64>,
}

pub struct OpenView {
    pub a: Archive,
    pub password: String,
    /// the folder shown: "" or "a/b/"
    dir: String,
    find: String,
    sort: (Sort, bool),
    lines: Vec<Line>,
    stale: bool,
    pub picked: HashSet<usize>,
    pub only_picked: bool,
    into: Into_,
    to: Option<PathBuf>,
    existing: Existing,
    pub viewing: Option<usize>,
    pub bomb_ok: bool,
    disguised: Vec<String>,
    programs: usize,
    escapes: usize,
}

impl OpenView {
    pub fn new(a: Archive, password: String) -> Self {
        let mut v = OpenView { a, password, dir: String::new(), find: String::new(), sort: (Sort::Name, false), lines: vec![], stale: true, picked: HashSet::new(), only_picked: false, into: Into_::Smart, to: None, existing: Existing::KeepBoth, viewing: None, bomb_ok: false, disguised: vec![], programs: 0, escapes: 0 };
        v.look();
        // everything is in one folder: go straight into it
        while let Some(r) = Some(&v.dir).and_then(|d| {
            let mut one: Option<&str> = None;
            for e in &v.a.entries {
                let Some(rest) = e.name.strip_prefix(d.as_str()).filter(|r| !r.is_empty()) else { continue };
                let (f, more) = rest.split_once('/').map_or((rest, false), |x| (x.0, true));
                if !(more || e.dir) || one.is_some_and(|o| o != f) { return None; }
                one = Some(f);
            }
            one.map(|o| format!("{d}{o}/"))
        }) { v.dir = r; }
        v
    }

    fn look(&mut self) {
        self.stale = true;
        self.disguised.clear();
        (self.programs, self.escapes) = (0, 0);
        for e in self.a.entries.iter().filter(|e| !e.dir) {
            match danger(&e.name) { Some(Danger::Disguised) => self.disguised.push(e.name.clone()), Some(Danger::Program) => self.programs += 1, Some(Danger::Escapes) => self.escapes += 1, None => {} }
        }
    }

    fn build(&mut self) {
        self.stale = false;
        let find = self.find.to_lowercase();
        let mut dirs: BTreeMap<String, Line> = BTreeMap::new();
        let mut out = Vec::new();
        for (i, e) in self.a.entries.iter().enumerate() {
            let line = |n: &str| Line { name: n.to_string(), file: Some(i), all: vec![i], size: e.size.unwrap_or(0), time: e.modified };
            if !find.is_empty() {
                if !e.dir && e.name.to_lowercase().contains(&find) { out.push(line(&e.name)); }
                continue;
            }
            let Some(rest) = e.name.strip_prefix(&self.dir).filter(|r| !r.is_empty()) else { continue };
            match rest.split_once('/') {
                None if !e.dir => out.push(line(rest)),
                x => {
                    let d = x.map_or(rest, |x| x.0);
                    let l = dirs.entry(d.to_string()).or_insert_with(|| Line { name: d.to_string(), file: None, all: vec![], size: 0, time: None });
                    if !e.dir { l.all.push(i); l.size += e.size.unwrap_or(0); }
                    l.time = l.time.max(e.modified);
                }
            }
        }
        let (by, down) = self.sort;
        let mut dirs: Vec<Line> = dirs.into_values().collect();
        for v in [&mut dirs, &mut out] {
            match by { Sort::Name => v.sort_by_cached_key(|l| l.name.to_lowercase()), Sort::Size => v.sort_by_key(|l| l.size), Sort::Time => v.sort_by_key(|l| l.time) }
            if down { v.reverse(); }
        }
        dirs.append(&mut out);
        self.lines = dirs;
    }
}

impl App {
    pub fn start_extract(&mut self, ctx: &egui::Context, all: bool) {
        let Some(o) = &mut self.open else { return };
        o.only_picked = !all;
        if !o.bomb_ok && suspicious_size(o.a.bytes, o.a.unpacked().unwrap_or(0)) { self.sure = Some(Sure::Bomb(all)); return; }
        let parent = o.to.clone().unwrap_or_else(|| o.a.path.parent().unwrap_or(&o.a.path).to_path_buf());
        let pick = (!all).then(|| o.picked.clone());
        // picked files go into one folder of their own, or right there
        let how = if all { o.into } else if o.into == Into_::Smart { Into_::OwnFolder } else { o.into };
        let (a, pw, existing) = (o.a.clone(), o.password.clone(), o.existing);
        self.spawn(ctx, t("กำลังแตกไฟล์").into(), move |c| {
            let f = folder_for(&a, &parent, how);
            Done::Extracted(extract(&a, &Job { folder: &f, password: &pw, pick: pick.as_ref(), existing }, c))
        });
    }

    pub fn start_test(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.open else { return };
        let (a, pw) = (o.a.clone(), o.password.clone());
        self.spawn(ctx, t("กำลังตรวจทุกไฟล์").into(), move |c| Done::Tested(test(&a, &pw, c)));
    }

    /// Unpacks one file to a temporary folder and opens it with its usual program.
    pub fn start_view(&mut self, ctx: &egui::Context, i: usize) {
        let dir = self.temp_dir().join(i.to_string());
        let Some(o) = &mut self.open else { return };
        o.viewing = Some(i);
        let (a, pw) = (o.a.clone(), o.password.clone());
        self.spawn(ctx, t("กำลังเปิดไฟล์").into(), move |c| {
            let _ = std::fs::remove_dir_all(&dir);
            let r = extract(&a, &Job { folder: &dir, password: &pw, pick: Some(&HashSet::from([i])), existing: Existing::Overwrite }, c);
            Done::View(r.and_then(|mut r| match r.bad.pop() { Some((_, e)) => Err(e), None => place(&dir, &a.entries[i].name).filter(|p| p.is_file()).ok_or(Fail::Nothing) }))
        });
    }

    pub fn open_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(mut o) = self.open.take() else { return };
        let (mut go_all, mut go_pick, mut go_test, mut view, mut close) = (false, false, false, None, false);
        if o.stale { o.build(); }

        ui.horizontal(|ui| {
            ui.label(RichText::new(name(&o.a.path)).strong().size(18.0));
            let mut s = format!("{}  ·  {}  ·  {}", o.a.kind.label(), tf("{0} ไฟล์", &[o.a.files().to_string()]), text::size(o.a.bytes));
            if let Some(u) = o.a.unpacked().filter(|u| *u > 0) { s += &format!("  →  {}", text::size(u)); }
            if o.a.encrypted() { s += &format!("  ·  🔒 {}", t("มีรหัสผ่าน")); }
            ui.label(RichText::new(s).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.button(t("ปิดไฟล์")).clicked());
        });

        if !o.disguised.is_empty() {
            note(ui, RED, &tf("⚠ มีโปรแกรมที่ปลอมเป็นไฟล์อื่น {0} ไฟล์: {1}  อย่าเปิดถ้าไม่แน่ใจว่าใครส่งมา", &[o.disguised.len().to_string(), o.disguised.iter().take(3).map(|n| n.rsplit('/').next().unwrap_or(n).to_string()).collect::<Vec<_>>().join(", ")]));
        }
        if o.escapes > 0 { note(ui, RED, &tf("⚠ มี {0} ไฟล์ที่พยายามเขียนออกนอกโฟลเดอร์ โปรแกรมจะไม่แตกไฟล์เหล่านั้น", &[o.escapes.to_string()])); }
        if !o.a.comment.trim().is_empty() { note(ui, MUTED, &o.a.comment.chars().take(300).collect::<String>()); }

        // names without a character set: say what was guessed, let the user change it
        if let Some(c) = o.a.charset {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("ภาษาของชื่อไฟล์")).color(MUTED));
                let mut now = c;
                egui::ComboBox::from_id_salt("charset").selected_text(c.label()).width(230.0).show_ui(ui, |ui| {
                    for x in Charset::ALL {
                        let sample = o.a.entries.iter().filter_map(|e| e.raw.as_ref()).find(|r| !r.is_ascii()).map(|r| x.decode(r)).unwrap_or_default();
                        let sample: String = sample.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("").chars().take(28).collect();
                        ui.selectable_value(&mut now, x, format!("{}   {sample}", x.label()));
                    }
                });
                ui.label(RichText::new(t("โปรแกรมเดาให้แล้ว ถ้าชื่อยังเพี้ยน เลือกภาษาอื่น")).color(MUTED).size(13.0));
                if now != c { o.a.set_charset(now); o.dir.clear(); o.picked.clear(); o.look(); }
            });
        }

        // the folder shown, and the search box
        ui.horizontal(|ui| {
            let mut to = None;
            if ui.add_enabled(!o.dir.is_empty(), egui::Button::new("⬆")).on_hover_text(t("ขึ้นไปหนึ่งชั้น")).clicked() {
                let d = o.dir.trim_end_matches('/');
                to = Some(d.rfind('/').map_or(String::new(), |i| d[..=i].to_string()));
            }
            if ui.add(egui::Button::new(o.a.stem()).frame(false)).clicked() { to = Some(String::new()); }
            let mut at = String::new();
            for p in o.dir.split('/').filter(|p| !p.is_empty()) {
                at += p;
                at += "/";
                ui.label(RichText::new("›").color(MUTED));
                if ui.add(egui::Button::new(p).frame(false)).clicked() { to = Some(at.clone()); }
            }
            if let Some(d) = to { o.dir = d; o.find.clear(); o.stale = true; }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::TextEdit::singleline(&mut o.find).hint_text(t("🔍 ค้นหาชื่อไฟล์")).desired_width(220.0)).changed() { o.stale = true; }
            });
        });
        if o.stale { o.build(); }

        let below = 92.0;
        let h = (ui.available_height() - below).max(120.0);
        egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(10).inner_margin(8).show(ui, |ui| {
            ui.set_height(h - 16.0);
            ui.set_width(ui.available_width());
            let w = ui.available_width();
            let cols = [30.0, w - 30.0 - 110.0 - 150.0 - 14.0, 110.0, 150.0];
            // header
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let shown: Vec<usize> = o.lines.iter().flat_map(|l| l.all.iter().copied()).collect();
                let mut all = !shown.is_empty() && shown.iter().all(|i| o.picked.contains(i));
                if ui.add_sized([cols[0], 22.0], egui::Checkbox::without_text(&mut all)).changed() { for i in shown { if all { o.picked.insert(i); } else { o.picked.remove(&i); } } }
                for (k, (s, n)) in [(Sort::Name, t("ชื่อ")), (Sort::Size, t("ขนาด")), (Sort::Time, t("แก้ไขล่าสุด"))].into_iter().enumerate() {
                    let arrow = if o.sort.0 == s { if o.sort.1 { " ⏷" } else { " ⏶" } } else { "" };
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(cols[k + 1], 22.0), Sense::click());
                    let (pos, al) = if k == 1 { (r.right_center() - Vec2::new(16.0, 0.0), egui::Align2::RIGHT_CENTER) } else { (r.left_center(), egui::Align2::LEFT_CENTER) };
                    ui.painter().text(pos, al, format!("{n}{arrow}"), egui::FontId::proportional(13.0), if resp.hovered() { TEXT } else { MUTED });
                    if resp.clicked() { o.sort = (s, if o.sort.0 == s { !o.sort.1 } else { s != Sort::Name }); o.stale = true; }
                }
            });
            ui.separator();
            if o.lines.is_empty() { ui.centered_and_justified(|ui| ui.label(RichText::new(if o.find.is_empty() { t("โฟลเดอร์ว่าง") } else { t("ไม่พบชื่อที่ค้นหา") }).color(MUTED))); return; }
            let mut enter = None;
            let row_h = 28.0;
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().id_salt(&o.dir).auto_shrink([false, false]).show_rows(ui, row_h, o.lines.len(), |ui, range| {
                for k in range {
                    let l = &o.lines[k];
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
                    let mut on = !l.all.is_empty() && l.all.iter().all(|i| o.picked.contains(i));
                    let p = ui.painter();
                    if on { p.rect_filled(r, 6.0, egui::Color32::from_rgb(58, 42, 20)); } else if resp.hovered() { p.rect_filled(r, 6.0, PANEL_2); }
                    let bad = l.file.and_then(|_| danger(&l.name));
                    let c = if matches!(bad, Some(Danger::Disguised | Danger::Escapes)) { RED } else { TEXT };
                    let icon = if l.file.is_none() { "📁" } else { icon(&l.name) };
                    let y = r.center().y;
                    p.text(egui::pos2(r.left() + cols[0] + 9.0, y), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(15.0), if l.file.is_none() { ACCENT } else { BLUE });
                    let mut job = egui::text::LayoutJob::simple_singleline(l.name.clone(), egui::FontId::proportional(14.5), c);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(cols[1] - 34.0);
                    let g = p.layout_job(job);
                    p.galley(egui::pos2(r.left() + cols[0] + 26.0, y - g.size().y / 2.0), g, c);
                    let known = l.file.is_none_or(|i| o.a.entries[i].size.is_some());
                    let small = egui::FontId::proportional(13.5);
                    p.text(egui::pos2(r.left() + cols[0] + cols[1] + cols[2] - 16.0, y), egui::Align2::RIGHT_CENTER, if known { text::size(l.size) } else { "—".into() }, small.clone(), MUTED);
                    p.text(egui::pos2(r.left() + cols[0] + cols[1] + cols[2], y), egui::Align2::LEFT_CENTER, l.time.map(text::time).unwrap_or_default(), small, MUTED);
                    let mut bx = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(r.min, Vec2::new(cols[0], row_h))).layout(Layout::left_to_right(Align::Center)));
                    let flip = bx.add(egui::Checkbox::without_text(&mut on)).changed();
                    if flip || (resp.clicked() && !resp.double_clicked() && l.file.is_some()) {
                        let set = if flip { on } else { !on };
                        for i in &l.all { if set { o.picked.insert(*i); } else { o.picked.remove(i); } }
                    }
                    match l.file {
                        None if resp.clicked() => enter = Some(format!("{}{}/", o.dir, l.name)),
                        Some(i) if resp.double_clicked() => view = Some(i),
                        _ => {}
                    }
                    if let Some(i) = l.file {
                        resp.on_hover_text(match bad { Some(Danger::Disguised) => t("เป็นโปรแกรม แต่ตั้งชื่อให้ดูเหมือนไฟล์อื่น"), Some(Danger::Escapes) => t("พยายามเขียนออกนอกโฟลเดอร์ จึงไม่แตกให้"), _ => t("ดับเบิลคลิกเพื่อเปิดดู") }).context_menu(|ui| {
                            if ui.button(t("เปิดดู")).clicked() { view = Some(i); ui.close(); }
                            if ui.button(t("แตกไฟล์นี้")).clicked() { o.picked = HashSet::from([i]); go_pick = true; ui.close(); }
                        });
                    }
                }
            });
            if let Some(d) = enter { o.dir = d; o.stale = true; }
        });

        // where to, and the buttons
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("แตกไปที่")).color(MUTED));
            let here = o.a.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
            let at = o.to.as_ref().map(|p| p.display().to_string()).unwrap_or(here);
            if ui.button(t("เลือกโฟลเดอร์…")).clicked() { if let Some(d) = rfd::FileDialog::new().set_directory(&at).pick_folder() { o.to = Some(d); } }
            egui::ComboBox::from_id_salt("into").selected_text(into_text(o.into)).width(190.0).show_ui(ui, |ui| for x in [Into_::Smart, Into_::OwnFolder, Into_::Here] { ui.selectable_value(&mut o.into, x, into_text(x)); }).response.on_hover_text(t("จัดให้อัตโนมัติ: ถ้าข้างในมีหลายไฟล์จะสร้างโฟลเดอร์ให้ ถ้ามีโฟลเดอร์เดียวอยู่แล้วจะไม่ซ้อนอีกชั้น"));
            egui::ComboBox::from_id_salt("exists").selected_text(exist_text(o.existing)).width(190.0).show_ui(ui, |ui| for x in [Existing::KeepBoth, Existing::Skip, Existing::Overwrite] { ui.selectable_value(&mut o.existing, x, exist_text(x)); });
            ui.add(egui::Label::new(RichText::new(at).color(MUTED).size(13.0)).truncate());
        });
        ui.horizontal(|ui| {
            go_all = primary(ui, &format!("📤  {}", t("แตกทั้งหมด")));
            let n = o.picked.iter().filter(|i| !o.a.entries[**i].dir).count();
            go_pick |= ui.add_enabled(n > 0, egui::Button::new(tf("แตกที่เลือก ({0})", &[n.to_string()]))).clicked();
            go_test = ui.button(t("ตรวจว่าไฟล์เสียไหม")).clicked();
            if o.programs > 0 { ui.label(RichText::new(tf("ข้างในมีโปรแกรม {0} ไฟล์", &[o.programs.to_string()])).color(MUTED).size(13.0)); }
        });
        self.open = Some(o);
        if close { self.open = None; self.page = crate::Page::Home; self.card = None; }
        else if go_pick { self.start_extract(ctx, false); }
        else if go_all { self.start_extract(ctx, true); }
        else if go_test { self.start_test(ctx); }
        else if let Some(i) = view {
            let n = self.open.as_ref().map(|o| o.a.entries[i].name.clone()).unwrap_or_default();
            // programs are not started from here without a word
            if danger(&n).is_some() { self.card = Some(crate::Card { good: false, title: t("ไม่เปิดโปรแกรมจากในไฟล์บีบอัด").into(), lines: vec![t("ไฟล์นี้จะทำงานทันทีเมื่อเปิด ถ้าเชื่อถือได้ ให้แตกออกมาก่อนแล้วเปิดเอง").into()], list: vec![(n, String::new())], show: None, fix: None }); } else { self.start_view(ctx, i); }
        }
        let _ = shell::show;
    }
}

fn into_text(i: Into_) -> &'static str {
    match i { Into_::Smart => t("จัดโฟลเดอร์ให้อัตโนมัติ"), Into_::OwnFolder => t("สร้างโฟลเดอร์ใหม่เสมอ"), Into_::Here => t("วางไว้ตรงนั้นเลย") }
}
fn exist_text(i: Existing) -> &'static str {
    match i { Existing::KeepBoth => t("ชื่อซ้ำ: เก็บทั้งสองไฟล์"), Existing::Skip => t("ชื่อซ้ำ: ข้าม"), Existing::Overwrite => t("ชื่อซ้ำ: เขียนทับ") }
}

pub fn note(ui: &mut egui::Ui, c: egui::Color32, s: &str) {
    egui::Frame::new().fill(c.linear_multiply(0.10)).stroke(egui::Stroke::new(1.0, c.linear_multiply(0.45))).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(s).color(c).size(14.0)).wrap());
    });
}

fn icon(n: &str) -> &'static str {
    match n.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "svg") => "🖼",
        Some("mp3" | "wav" | "m4a" | "flac" | "ogg") => "🎵",
        Some("mp4" | "mkv" | "avi" | "mov" | "webm") => "🎬",
        Some("exe" | "msi" | "bat" | "cmd" | "dll") => "⚙",
        _ => "📄",
    }
}

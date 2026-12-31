//! ECU Database: search the index, see where a file comes from and what its license permits,
//! download what may be downloaded, and manage the sources.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use eframe::egui::{self, Color32, RichText};
use ecu_db::db::{Detail, Hit, Query, Source, Stats, Version};
use ecu_db::discover::{self, Options, Progress};
use ecu_db::github::GitHub;
use ecu_db::license::{Basis, Gate, State as Lic};
use ecu_db::parsers::Registry;
use ecu_db::{seed, Category, Class, Db, Error, IdentKind};

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::{App, Page};

const PAGE: usize = 200;

enum Cmd {
    Sync(Vec<i64>),
    Download(i64),
    History(i64),
    Import(Vec<PathBuf>),
    Verify,
}

enum Ev {
    Progress(Progress),
    /// Something in the database changed.
    Changed,
    Done(String, bool),
}

#[derive(PartialEq, Clone, Copy, Default)]
enum Tab {
    #[default]
    Search,
    Sources,
}

struct LicenseForm {
    id: i64,
    state: Lic,
    spdx: String,
    evidence: String,
}

struct Selected {
    d: Detail,
    dups: Vec<Hit>,
    versions: Vec<Version>,
    events: Vec<(String, String, String)>,
}

#[derive(Default)]
pub struct State {
    db: Option<Result<Db, String>>,
    reg: Option<Registry>,
    tab: Tab,
    q: Query,
    ran: Option<Query>,
    hits: Vec<Hit>,
    total: usize,
    sources: Vec<Source>,
    makes: Vec<String>,
    stats: Stats,
    sel: Option<Selected>,
    checked: BTreeSet<i64>,
    accept: Option<i64>,
    form: Option<LicenseForm>,
    new_source: String,
    link: Option<(Sender<Cmd>, Receiver<Ev>)>,
    cancel: Arc<AtomicBool>,
    busy: usize,
    progress: Option<Progress>,
}

pub fn dir() -> PathBuf {
    crate::settings::data_dir().join("ecudb")
}

pub fn license_name(s: Lic) -> &'static str {
    match s {
        Lic::RedistributionAllowed => t("แจกต่อได้"),
        Lic::NonCommercialOnly => t("ห้ามใช้เชิงพาณิชย์"),
        Lic::PersonalUseOnly => t("ใช้ส่วนตัวเท่านั้น"),
        Lic::SourceLicenseRequired => t("ต้องดู license ที่ต้นทาง"),
        Lic::PermissionRequired => t("ต้องขออนุญาตเจ้าของ"),
        Lic::Unknown => t("ไม่ทราบ license"),
        Lic::Restricted => t("ห้ามเผยแพร่"),
    }
}

fn license_color(s: Lic) -> Color32 {
    match s.download() {
        Gate::Allowed => GREEN,
        Gate::AfterAcceptance => AMBER,
        Gate::Refused => RED,
    }
}

fn basis_name(b: Basis) -> &'static str {
    match b {
        Basis::OemFirmware => t("เป็นเฟิร์มแวร์ของผู้ผลิตกล่อง license ของ repo ไม่ครอบคลุม"),
        Basis::Statement => t("ต้นทางระบุไว้สำหรับไฟล์เหล่านี้"),
        Basis::InFile => t("ระบุไว้ในตัวไฟล์"),
        Basis::ContentLicense => t("license สำหรับเนื้อหาของทั้ง repo"),
        Basis::SoftwareLicense => t("repo มี license ของซอฟต์แวร์ แต่ไม่ได้บอกว่าครอบคลุมไฟล์นี้"),
        Basis::ThirdParty => t("ต้นทางบอกว่าไฟล์ใช้ license ของแหล่งเดิม"),
        Basis::None => t("ต้นทางไม่ได้ระบุ license"),
        Basis::User => t("คุณกำหนดเองพร้อมหลักฐาน"),
        Basis::Local => t("ไฟล์ที่คุณเพิ่มเอง"),
    }
}

fn class_name(c: Class) -> &'static str {
    match c {
        Class::Stock => "Stock",
        Class::Modified => "Modified",
        Class::Unknown => t("ไม่ทราบ"),
        Class::NotApplicable => "–",
    }
}

fn status_name(s: &str) -> (&'static str, Color32) {
    match s {
        "ok" => (t("ล่าสุดแล้ว"), GREEN),
        "seed" => (t("ดัชนีที่มากับโปรแกรม"), BLUE),
        "partial" => (t("ยังไม่ครบ"), AMBER),
        "offline" => (t("ต่อเน็ตไม่ได้"), AMBER),
        "rate_limited" => (t("GitHub จำกัดจำนวนครั้ง"), AMBER),
        "not_found" => (t("ไม่พบ repo นี้"), RED),
        "never" => (t("ยังไม่เคยตรวจ"), MUTED),
        _ => (t("ผิดพลาด"), RED),
    }
}

fn error_text(e: &Error) -> String {
    match e {
        Error::Offline(_) => t("ต่อเน็ตไม่ได้ ข้อมูลที่มีอยู่ในเครื่องยังค้นหาได้ตามปกติ").into(),
        Error::NotFound => t("ไม่พบที่ต้นทาง (ถูกลบ เปลี่ยนชื่อ หรือเป็นส่วนตัว)").into(),
        Error::RateLimited(s) => tf("GitHub จำกัดจำนวนครั้ง ลองใหม่ในอีกประมาณ {0} นาที", &[s.map(|s| (s / 60 + 1).to_string()).unwrap_or_else(|| "60".into())]),
        Error::LicenseRefused(s) => tf("ดาวน์โหลดไม่ได้: {0}", &[license_name(*s)]),
        Error::IntegrityMismatch => t("ไฟล์ไม่ตรงกับแฮชในดัชนี จึงไม่ได้เก็บ").into(),
        other => other.to_string(),
    }
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Ev>, ctx: egui::Context, cancel: Arc<AtomicBool>) {
    let send = |e: Ev| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let reg = Registry::with_plugins(&dir().join("plugins"));
    while let Ok(cmd) = rx.recv() {
        let db = match Db::open(&dir()) {
            Ok(d) => d,
            Err(e) => {
                send(Ev::Done(e.to_string(), false));
                continue;
            }
        };
        let for_file = |id: i64| -> ecu_db::Result<GitHub> { GitHub::new(&db.get(id)?.source.name) };
        let (msg, ok) = match cmd {
            Cmd::Sync(ids) => {
                let (mut new, mut updated, mut failed) = (0, 0, vec![]);
                for id in ids {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(s) = db.source(id) else { continue };
                    send(Ev::Progress(Progress { source: s.name.clone(), done: 0, total: 0 }));
                    let r = GitHub::new(&s.name).and_then(|g| {
                        rt.block_on(discover::sync(&db, id, &g, &reg, Options::default(), &cancel, |p| {
                            send(Ev::Progress(p));
                        }))
                    });
                    match r {
                        Ok(r) => {
                            new += r.new;
                            updated += r.updated;
                        }
                        Err(e) => {
                            let stop = matches!(e, Error::Offline(_) | Error::RateLimited(_));
                            failed.push(format!("{}: {}", s.name, error_text(&e)));
                            if stop {
                                break;
                            }
                        }
                    }
                    send(Ev::Changed);
                }
                let m = tf("ตรวจแหล่งข้อมูลแล้ว: ใหม่ {0} เปลี่ยน {1}", &[new.to_string(), updated.to_string()]);
                if failed.is_empty() { (m, true) } else { (format!("{m}\n{}", failed.join("\n")), false) }
            }
            Cmd::Download(id) => match for_file(id).and_then(|g| rt.block_on(discover::download(&db, id, &g))) {
                Ok(()) => (t("ดาวน์โหลดและตรวจ SHA-256 แล้ว").into(), true),
                Err(e) => (error_text(&e), false),
            },
            Cmd::History(id) => match for_file(id).and_then(|g| rt.block_on(discover::history(&db, id, &g))) {
                Ok(n) => (tf("พบประวัติ {0} เวอร์ชัน", &[n.to_string()]), true),
                Err(e) => (error_text(&e), false),
            },
            Cmd::Import(files) => {
                let (mut new, mut same, mut bad) = (0, 0, 0);
                for f in files {
                    match db.import(&f, &reg) {
                        Ok((_, ecu_db::db::Change::Same)) => same += 1,
                        Ok(_) => new += 1,
                        Err(_) => bad += 1,
                    }
                }
                (tf("เพิ่มแล้ว {0} ไฟล์ มีอยู่แล้ว {1} อ่านไม่ได้ {2}", &[new.to_string(), same.to_string(), bad.to_string()]), new + same > 0)
            }
            Cmd::Verify => match db.verify() {
                Ok(v) if v.damaged.is_empty() && v.missing.is_empty() => (tf("ไฟล์ที่เก็บไว้ถูกต้องครบ {0} ไฟล์", &[v.ok.to_string()]), true),
                Ok(v) => (tf("ไฟล์เสียหาย: {0} หายไป: {1}", &[v.damaged.join(", "), v.missing.join(", ")]), false),
                Err(e) => (e.to_string(), false),
            },
        };
        send(Ev::Changed);
        send(Ev::Done(msg, ok));
    }
}

impl State {
    fn open(&mut self) {
        if self.db.is_none() {
            let _ = std::fs::create_dir_all(dir().join("plugins"));
            self.db = Some(Db::open(&dir()).and_then(|d| seed::install(&d).map(|_| d)).map_err(|e| e.to_string()));
            self.reg = Some(Registry::with_plugins(&dir().join("plugins")));
            self.reload();
        }
    }

    fn reload(&mut self) {
        self.ran = None;
        let Some(Ok(db)) = &self.db else { return };
        self.sources = db.sources().unwrap_or_default();
        self.makes = db.makes().unwrap_or_default();
        self.stats = db.stats().unwrap_or_default();
        if let Some(id) = self.sel.as_ref().map(|s| s.d.hit.id) {
            self.select(id);
        }
    }

    fn select(&mut self, id: i64) {
        let Some(Ok(db)) = &self.db else { return };
        self.sel = db.get(id).ok().map(|d| Selected { d, dups: db.duplicates_of(id).unwrap_or_default(), versions: db.versions(id).unwrap_or_default(), events: db.events(id).unwrap_or_default() });
    }

    fn send(&mut self, ctx: &egui::Context, c: Cmd) {
        if self.link.is_none() {
            let (tx, rx) = channel();
            let (tx2, rx2) = channel();
            let (ctx, cancel) = (ctx.clone(), self.cancel.clone());
            let _ = std::thread::Builder::new().name("ecudb".into()).spawn(move || worker(rx, tx2, ctx, cancel));
            self.link = Some((tx, rx2));
        }
        if self.busy == 0 {
            self.cancel.store(false, Ordering::Relaxed);
        }
        if self.link.as_ref().is_some_and(|l| l.0.send(c).is_ok()) {
            self.busy += 1;
        }
    }

    /// Takes in results from the worker. Returns a message to show.
    pub fn poll(&mut self) -> Option<(String, bool)> {
        let mut msg = None;
        let evs: Vec<Ev> = self.link.as_ref().map(|l| l.1.try_iter().collect()).unwrap_or_default();
        let mut changed = false;
        for e in evs {
            match e {
                Ev::Progress(p) => self.progress = Some(p),
                Ev::Changed => changed = true,
                Ev::Done(m, ok) => {
                    self.busy = self.busy.saturating_sub(1);
                    self.progress = None;
                    msg = Some((m, ok));
                }
            }
        }
        if changed {
            self.reload();
        }
        msg
    }

    /// For screenshots.
    pub fn demo(&mut self, text: &str, sources: bool) {
        self.open();
        self.q.text = text.into();
        self.tab = if sources { Tab::Sources } else { Tab::Search };
        self.run();
        if let Some(h) = self.hits.first().map(|h| h.id) {
            self.select(h);
        }
    }

    fn run(&mut self) {
        if self.ran.as_ref() == Some(&self.q) {
            return;
        }
        // a new filter starts at the first page
        if self.ran.as_ref().is_some_and(|r| Query { offset: 0, ..r.clone() } != Query { offset: 0, ..self.q.clone() }) {
            self.q.offset = 0;
        }
        self.q.limit = PAGE;
        let Some(Ok(db)) = &self.db else { return };
        if let Ok((h, n)) = db.search(&self.q) {
            (self.hits, self.total) = (h, n);
        }
        self.ran = Some(self.q.clone());
    }
}

/// What the page wants from the rest of the app once its own borrow has ended.
enum Then {
    Toast(String, bool),
    Maps(PathBuf),
    Studio(PathBuf),
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let ctx = ui.ctx().clone();
    let opened = app.doc.as_ref().map(|d| (d.name.clone(), d.data_hashes.sha256.clone()));
    let st = &mut app.database;
    st.open();
    if let Some(Err(e)) = &st.db {
        note(ui, &tf("เปิดฐานข้อมูลไม่ได้: {0}", &[e.clone()]), RED);
        return;
    }
    let mut then: Vec<Then> = vec![];
    help(ui, pro, t("ฐานข้อมูลนี้เก็บ \"ข้อมูลเกี่ยวกับไฟล์\" จากแหล่งเปิดบนเน็ต ค้นหาได้แม้ไม่มีเน็ต ส่วนตัวไฟล์จะดาวน์โหลดได้เฉพาะที่ license อนุญาต"));

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut st.tab, Tab::Search, t("🔍 ค้นหา"));
        ui.selectable_value(&mut st.tab, Tab::Sources, tf("🌐 แหล่งข้อมูล ({0})", &[st.sources.iter().filter(|s| s.kind == "github").count().to_string()]));
        ui.separator();
        if ui.button(t("➕ เพิ่มไฟล์ของฉัน")).on_hover_text(t("อ่านข้อมูล ตรวจไฟล์ซ้ำ และเก็บสำเนาไว้ในเครื่องนี้เท่านั้น")).clicked() {
            if let Some(f) = rfd::FileDialog::new().pick_files() {
                st.send(&ctx, Cmd::Import(f));
            }
        }
        if ui.add_enabled(st.stats.stored > 0, egui::Button::new(t("✔ ตรวจไฟล์ที่เก็บไว้"))).clicked() {
            st.send(&ctx, Cmd::Verify);
        }
        if ui.add_enabled(!st.checked.is_empty(), egui::Button::new(tf("📦 แพ็กแจกต่อ ({0})", &[st.checked.len().to_string()]))).on_hover_text(t("รวมเฉพาะไฟล์ที่ license อนุญาตให้แจกต่อ พร้อมชื่อผู้ทำและที่มา ไฟล์อื่นจะถูกตัดออก แพ็กนี้ห้ามใช้เชิงพาณิชย์")).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name("ecu-resources.zip").add_filter("ZIP", &["zip"]).save_file() {
                then.push(export(st, &p));
            }
        }
        if st.busy > 0 {
            ui.spinner();
            if let Some(p) = &st.progress {
                ui.label(RichText::new(if p.total > 0 { format!("{}  {}/{}", p.source, p.done, p.total) } else { p.source.clone() }).color(MUTED));
            }
            if ui.button(t("หยุด")).clicked() {
                st.cancel.store(true, Ordering::Relaxed);
            }
        }
    });
    ui.add_space(6.0);
    match st.tab {
        Tab::Search => search(st, ui, &ctx, opened, &mut then),
        Tab::Sources => sources(st, ui, &ctx, &mut then),
    }
    accept_modal(st, &ctx, &mut then);
    license_modal(st, &ctx, &mut then);
    for a in then {
        match a {
            Then::Toast(m, ok) => app.toast(m, ok),
            Then::Maps(p) => {
                let m = app.maps.import_defs(&p);
                app.toast(m.0, m.1);
                app.page = Page::Maps;
            }
            Then::Studio(p) => {
                app.open_file(p);
                app.page = Page::Studio;
            }
        }
    }
}

fn export(st: &State, to: &std::path::Path) -> Then {
    let Some(Ok(db)) = &st.db else { return Then::Toast(String::new(), false) };
    let ids: Vec<i64> = st.checked.iter().copied().collect();
    // the pack is marked non-commercial through its attribution list
    match db.export_pack(&ids, true, to) {
        Ok(r) => Then::Toast(tf("ใส่ในแพ็ก {0} ไฟล์ ตัดออกเพราะ license {1} ยังไม่ได้ดาวน์โหลด {2}", &[r.included.to_string(), r.refused.len().to_string(), r.not_stored.len().to_string()]), r.included > 0),
        Err(e) => Then::Toast(e.to_string(), false),
    }
}

fn search(st: &mut State, ui: &mut egui::Ui, ctx: &egui::Context, opened: Option<(String, String)>, then: &mut Vec<Then>) {
    if let (Some((name, sha)), Some(Ok(db))) = (&opened, &st.db) {
        let m = db.matching(sha).unwrap_or_default();
        if let Some(h) = m.first() {
            let (text, id) = (tf("ไฟล์ที่เปิดอยู่ ({0}) ตรงกับ {1} — {2}", &[name.clone(), h.path.clone(), class_name(h.class).into()]), h.id);
            if ui.link(RichText::new(text).color(GREEN)).clicked() {
                st.select(id);
            }
        }
    }
    let formats: Vec<(String, String)> = st.reg.as_ref().map(|r| r.formats()).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.q.text).hint_text(t("ค้นทุกช่อง: ชื่อ รุ่น เลข ผู้ทำ")).desired_width(250.0));
        egui::ComboBox::from_id_salt("dbmake").width(130.0).selected_text(if st.q.make.is_empty() { t("ทุกยี่ห้อ") } else { st.q.make.as_str() }).show_ui(ui, |ui| {
            ui.selectable_value(&mut st.q.make, String::new(), t("ทุกยี่ห้อ"));
            for m in &st.makes {
                ui.selectable_value(&mut st.q.make, m.clone(), m);
            }
        });
        for (f, hint) in [(&mut st.q.model, t("รุ่นรถ")), (&mut st.q.ecu_id, "ECU ID"), (&mut st.q.hardware, t("เลขฮาร์ดแวร์")), (&mut st.q.software, t("เลขซอฟต์แวร์"))] {
            ui.add(egui::TextEdit::singleline(f).hint_text(hint).desired_width(112.0));
        }
    });
    ui.horizontal_wrapped(|ui| {
        let name = |id: &str| formats.iter().find(|f| f.0 == id).map(|f| f.1.clone()).unwrap_or_else(|| id.into());
        egui::ComboBox::from_id_salt("dbfmt").width(150.0).selected_text(if st.q.format.is_empty() { t("ทุกรูปแบบ").to_string() } else { name(&st.q.format) }).show_ui(ui, |ui| {
            ui.selectable_value(&mut st.q.format, String::new(), t("ทุกรูปแบบ"));
            for (id, n) in &formats {
                let count = st.stats.by_format.iter().find(|f| f.0 == *id).map(|f| f.1).unwrap_or(0);
                ui.selectable_value(&mut st.q.format, id.clone(), format!("{n} ({count})"));
            }
        });
        egui::ComboBox::from_id_salt("dblic").width(190.0).selected_text(st.q.license.map(license_name).unwrap_or(t("ทุก license"))).show_ui(ui, |ui| {
            ui.selectable_value(&mut st.q.license, None, t("ทุก license"));
            for l in Lic::ALL {
                let count = st.stats.by_license.iter().find(|f| f.0 == *l).map(|f| f.1).unwrap_or(0);
                ui.selectable_value(&mut st.q.license, Some(*l), format!("{} ({count})", license_name(*l)));
            }
        });
        for (v, n) in [(None, t("ทุกประเภท")), (Some(Class::Stock), "Stock"), (Some(Class::Modified), "Modified")] {
            ui.selectable_value(&mut st.q.class, v, n);
        }
        ui.separator();
        ui.checkbox(&mut st.q.duplicates, t("เฉพาะไฟล์ซ้ำ"));
        ui.checkbox(&mut st.q.stored, t("มีในเครื่อง"));
        if ui.button(t("ล้างตัวกรอง")).clicked() {
            st.q = Query::default();
        }
    });
    st.run();
    ui.add_space(6.0);
    let mut select = None;
    ui.columns(2, |cols| {
        card().show(&mut cols[0], |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(tf("พบ {0} จาก {1} รายการ", &[st.total.to_string(), st.stats.resources.to_string()])).color(MUTED));
                if st.total > PAGE {
                    let page = st.q.offset / PAGE;
                    if ui.add_enabled(page > 0, egui::Button::new("◀").small()).clicked() {
                        st.q.offset -= PAGE;
                    }
                    ui.label(format!("{}/{}", page + 1, st.total.div_ceil(PAGE)));
                    if ui.add_enabled(st.q.offset + PAGE < st.total, egui::Button::new("▶").small()).clicked() {
                        st.q.offset += PAGE;
                    }
                }
            });
            egui::ScrollArea::vertical().id_salt("dbhits").auto_shrink([false, false]).show_rows(ui, 42.0, st.hits.len(), |ui, range| {
                for h in &st.hits[range] {
                    let on = st.sel.as_ref().is_some_and(|s| s.d.hit.id == h.id);
                    ui.horizontal(|ui| {
                        ui.set_min_height(42.0);
                        let mut c = st.checked.contains(&h.id);
                        if ui.checkbox(&mut c, "").changed() {
                            if c {
                                st.checked.insert(h.id);
                            } else {
                                st.checked.remove(&h.id);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            chip(ui, license_name(h.license), license_color(h.license));
                            if matches!(h.class, Class::Stock | Class::Modified) {
                                chip(ui, class_name(h.class), if h.class == Class::Stock { GREEN } else { ORANGE });
                            }
                            chip(ui, &h.format.to_uppercase(), BLUE);
                            if h.stored {
                                ui.label(RichText::new("💾").color(GREEN)).on_hover_text(t("มีในเครื่อง"));
                            }
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let title = RichText::new(&h.name).strong().color(if on { ACCENT } else { TEXT });
                                if ui.add(egui::Label::new(title).truncate().sense(egui::Sense::click())).on_hover_text(&h.path).clicked() {
                                    select = Some(h.id);
                                }
                                let sub = [format!("{} {}", h.vehicle_make, h.vehicle_model), format!("{} {}", h.ecu_maker, h.ecu_family)].iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                                ui.add(egui::Label::new(RichText::new(if sub.is_empty() { h.source.clone() } else { sub }).size(12.0).color(MUTED)).truncate());
                            });
                        });
                    });
                }
            });
        });
        card().show(&mut cols[1], |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("dbdetail").auto_shrink([false, false]).show(ui, |ui| detail(st, ui, ctx, &mut select, then));
        });
    });
    if let Some(id) = select {
        st.select(id);
    }
}

fn kind_name(k: IdentKind) -> &'static str {
    match k {
        IdentKind::EcuId => "ECU ID",
        IdentKind::Hardware => t("เลขฮาร์ดแวร์"),
        IdentKind::Software => t("เลขซอฟต์แวร์"),
        IdentKind::Calibration => "Calibration ID",
    }
}

fn detail(st: &mut State, ui: &mut egui::Ui, ctx: &egui::Context, select: &mut Option<i64>, then: &mut Vec<Then>) {
    let Some(sel) = &st.sel else {
        ui.label(RichText::new(t("เลือกรายการทางซ้ายเพื่อดูรายละเอียด ที่มา และ license")).color(MUTED));
        return;
    };
    let (d, h) = (&sel.d, &sel.d.hit);
    let github = d.source.kind == "github";
    let id = h.id;
    let mut cmd = None;
    let mut reset = false;
    ui.add(egui::Label::new(RichText::new(&h.name).size(16.0).strong()).wrap());
    if !d.meta.title.is_empty() && d.meta.title != h.name {
        ui.label(&d.meta.title);
    }
    if h.removed {
        note(ui, t("ไฟล์นี้ไม่มีที่ต้นทางแล้ว"), AMBER);
    }

    // ---- license ----
    section(ui, "License");
    let l = &d.license;
    ui.horizontal_wrapped(|ui| {
        chip(ui, license_name(l.state), license_color(l.state));
        if !l.spdx.is_empty() {
            chip(ui, &l.spdx, BLUE);
        }
        ui.label(RichText::new(basis_name(l.basis)).color(MUTED));
    });
    if !l.evidence.is_empty() && !matches!(l.basis, Basis::OemFirmware | Basis::None | Basis::Local) {
        ui.label(RichText::new(format!("“{}”", l.evidence)).size(12.0).italics().color(MUTED));
    }
    if d.license_by_user && d.license_detected != l.state {
        ui.label(RichText::new(tf("ที่โปรแกรมตรวจพบ: {0}", &[license_name(d.license_detected)])).size(12.0).color(MUTED));
    }
    if !d.license_accepted.is_empty() {
        ui.label(RichText::new(tf("ยอมรับเงื่อนไขเมื่อ {0}", &[d.license_accepted.clone()])).size(12.0).color(MUTED));
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if h.stored {
            let work = |then: &mut Vec<Then>, make: fn(PathBuf) -> Then| {
                let Some(Ok(db)) = &st.db else { return };
                let p = dir().join("open").join(id.to_string());
                let r = db.load(id).map_err(|e| error_text(&e)).and_then(|b| {
                    std::fs::create_dir_all(&p).and_then(|_| std::fs::write(p.join(&h.name), b)).map_err(|e| e.to_string())
                });
                then.push(match r {
                    Ok(()) => make(p.join(&h.name)),
                    Err(e) => Then::Toast(e, false),
                });
            };
            if h.format == "xdf" && !d.meta.facts.contains_key("locked") && primary(ui, t("🗺 ใช้กับหน้าแมป"), true) {
                work(then, Then::Maps);
            }
            if h.category == Category::Firmware && primary(ui, t("🧾 เปิดใน File Studio"), true) {
                work(then, Then::Studio);
            }
            if ui.button(t("💾 บันทึกสำเนา")).clicked() {
                if let (Some(Ok(db)), Some(p)) = (&st.db, rfd::FileDialog::new().set_file_name(&h.name).save_file()) {
                    let r = db.load(id).map_err(|e| error_text(&e)).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string()));
                    then.push(match r {
                        Ok(()) => Then::Toast(tf("บันทึก {0} แล้ว", &[p.display().to_string()]), true),
                        Err(e) => Then::Toast(e, false),
                    });
                }
            }
            if ui.button(if github { t("🗑 ลบสำเนาในเครื่อง") } else { t("🗑 ลบ") }).clicked() {
                if let Some(Ok(db)) = &st.db {
                    if let Err(e) = db.delete_stored(id) {
                        then.push(Then::Toast(e.to_string(), false));
                    }
                }
                reset = true;
            }
        } else if github {
            match l.state.download() {
                Gate::Refused => {
                    ui.add_enabled(false, egui::Button::new(t("⬇ ดาวน์โหลด"))).on_disabled_hover_text(t("license ไม่อนุญาต ถ้าคุณได้รับอนุญาตแล้ว ให้กด \"กำหนด license\" และใส่หลักฐาน"));
                }
                g => {
                    if primary(ui, t("⬇ ดาวน์โหลด"), !h.removed) {
                        if g == Gate::AfterAcceptance && d.license_accepted.is_empty() {
                            st.accept = Some(id);
                        } else {
                            cmd = Some(Cmd::Download(id));
                        }
                    }
                }
            }
        }
        if github {
            ui.hyperlink_to(t("🌐 ดูที่ต้นทาง"), web_url(d));
        }
        if ui.button(t("📝 กำหนด license")).clicked() {
            st.form = Some(LicenseForm { id, state: l.state, spdx: l.spdx.clone(), evidence: if d.license_by_user { l.evidence.clone() } else { String::new() } });
        }
    });

    // ---- what it is ----
    section(ui, t("ข้อมูลไฟล์"));
    egui::Grid::new("dbkv").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        let m = &d.meta;
        let format = st.reg.as_ref().and_then(|r| r.formats().into_iter().find(|f| f.0 == h.format)).map(|f| f.1).unwrap_or(h.format.clone());
        for (k, v) in [
            (t("ยี่ห้อรถ"), &m.vehicle_make),
            (t("รุ่นรถ"), &m.vehicle_model),
            (t("ปี"), &m.years),
            (t("ผู้ผลิตกล่อง"), &m.ecu_maker),
            (t("รุ่นกล่อง"), &m.ecu_family),
            (t("รูปแบบไฟล์"), &format),
            (t("ผู้ทำ"), &m.author),
            (t("เวอร์ชันไฟล์"), &m.file_version),
            (t("คำอธิบาย"), &m.description),
        ] {
            if !v.is_empty() {
                ui.label(RichText::new(k).color(MUTED));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        }
        kv(ui, t("ขนาด"), &human(h.size));
        if h.class != Class::NotApplicable {
            kv(ui, "Stock / Modified", &if d.class_basis.is_empty() { class_name(h.class).to_string() } else { format!("{} ({})", class_name(h.class), d.class_basis) });
        }
        for (k, v) in &m.facts {
            if k != "xml_error" {
                ui.label(RichText::new(k.replace('_', " ")).color(MUTED));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        }
    });
    if d.meta.facts.contains_key("locked") {
        note(ui, t("ผู้ทำล็อกไฟล์ XDF นี้ไว้ เปิดได้เฉพาะใน TunerPro"), AMBER);
    }
    if !d.parse_error.is_empty() || d.meta.facts.contains_key("xml_error") {
        note(ui, t("ไฟล์มีโครงสร้างเสียหายบางส่วน ข้อมูลอาจไม่ครบ"), AMBER);
    }
    if h.class == Class::Stock && h.category == Category::Firmware {
        ui.label(RichText::new(t("Stock ในที่นี้เป็นคำอ้างของต้นทาง ไม่ใช่การรับรองจากผู้ผลิต")).size(12.0).color(MUTED));
    }

    // ---- numbers ----
    if !d.meta.idents.is_empty() {
        section(ui, &tf("เลขประจำกล่อง ({0})", &[d.ident_count.to_string()]));
        // the ones the user searched for come first in a file with many ROMs
        let want: Vec<String> = [&st.q.ecu_id, &st.q.hardware, &st.q.software, &st.q.text].iter().map(|s| ecu_db::norm(s)).filter(|s| !s.is_empty()).collect();
        let mut list: Vec<_> = d.meta.idents.iter().collect();
        list.sort_by_key(|i| !want.iter().any(|w| ecu_db::norm(&i.value).contains(w.as_str())));
        egui::Grid::new("dbid").num_columns(3).spacing([12.0, 2.0]).show(ui, |ui| {
            for i in list.iter().take(30) {
                ui.label(RichText::new(kind_name(i.kind)).color(MUTED));
                if ui.add(egui::Label::new(RichText::new(&i.value).monospace()).extend().sense(egui::Sense::click())).on_hover_text(t("คลิกเพื่อคัดลอก")).clicked() {
                    ui.ctx().copy_text(i.value.clone());
                }
                ui.label(RichText::new(&i.label).size(12.0).color(MUTED));
                ui.end_row();
            }
        });
        if list.len() > 30 {
            ui.label(RichText::new(tf("และอีก {0} รายการ", &[(list.len() - 30).to_string()])).color(MUTED));
        }
    }

    // ---- origin ----
    section(ui, t("ที่มา"));
    egui::Grid::new("dbsrc").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        kv(ui, t("แหล่ง"), &d.source.name);
        ui.label(RichText::new(t("ที่อยู่ไฟล์")).color(MUTED));
        ui.add(egui::Label::new(&h.path).wrap());
        ui.end_row();
        kv(ui, "Commit", d.commit.get(..12).unwrap_or(&d.commit));
        kv(ui, t("พบครั้งแรก"), &d.first_seen);
        for (k, v) in [("SHA-256", &d.sha256), (t("SHA-256 หน่วยความจำ"), &d.data_sha256), ("Git SHA-1", &d.git_sha)] {
            if !v.is_empty() {
                ui.label(RichText::new(k).color(MUTED));
                mono(ui, v);
                ui.end_row();
            }
        }
    });
    if !sel.dups.is_empty() {
        section(ui, &tf("ไฟล์ซ้ำ ({0})", &[sel.dups.len().to_string()]));
        for x in sel.dups.iter().take(20) {
            if ui.link(format!("{} — {}", x.path, x.source)).clicked() {
                *select = Some(x.id);
            }
        }
    }
    ui.horizontal(|ui| {
        section(ui, &tf("ประวัติเวอร์ชัน ({0})", &[sel.versions.len().to_string()]));
        if github && ui.small_button(t("โหลดจาก GitHub")).clicked() {
            cmd = Some(Cmd::History(id));
        }
    });
    for v in sel.versions.iter().take(30) {
        ui.add(egui::Label::new(RichText::new(format!("{}  {}  {}  {}", v.date.get(..10).unwrap_or(&v.date), v.commit.get(..7).unwrap_or(&v.commit), v.author, v.message)).size(12.0)).wrap());
    }
    if !sel.events.is_empty() {
        egui::CollapsingHeader::new(t("บันทึกสิทธิ์และการดาวน์โหลด")).show(ui, |ui| {
            for (time, a, x) in &sel.events {
                ui.label(RichText::new(format!("{time}  {a}  {x}")).size(12.0).color(MUTED));
            }
        });
    }
    if reset {
        st.sel = None;
        st.checked.remove(&id);
        st.reload();
        if github {
            st.select(id);
        }
    }
    if let Some(c) = cmd {
        st.send(ctx, c);
    }
}

fn web_url(d: &Detail) -> String {
    let path: String = d.hit.path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("{}/blob/{}/{path}", d.source.url, d.commit)
}

fn sources(st: &mut State, ui: &mut egui::Ui, ctx: &egui::Context, then: &mut Vec<Then>) {
    note(ui, t("แหล่งเหล่านี้ใช้เพื่อค้นหาเท่านั้น ไม่ได้แปลว่าไฟล์ข้างในแจกต่อได้ โปรแกรมอ่านไฟล์นิยามเพื่อดึงข้อมูลแล้วทิ้ง และไม่โหลดเฟิร์มแวร์มาอ่าน"), BLUE);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if primary(ui, t("🔄 ตรวจทุกแหล่ง"), st.busy == 0) {
            let ids = st.sources.iter().filter(|s| s.kind == "github" && s.enabled).map(|s| s.id).collect();
            st.send(ctx, Cmd::Sync(ids));
        }
        ui.separator();
        ui.add(egui::TextEdit::singleline(&mut st.new_source).hint_text("https://github.com/owner/repo").desired_width(280.0));
        if ui.add_enabled(!st.new_source.trim().is_empty(), egui::Button::new(t("เพิ่มแหล่ง"))).clicked() {
            let r = match &st.db {
                Some(Ok(db)) => db.add_github(&st.new_source, false),
                _ => return,
            };
            match r {
                Ok(id) => {
                    st.new_source.clear();
                    st.reload();
                    st.send(ctx, Cmd::Sync(vec![id]));
                }
                Err(_) => then.push(Then::Toast(t("ใส่ที่อยู่ GitHub เช่น https://github.com/speeduino/Tunes").into(), false)),
            }
        }
    });
    ui.add_space(6.0);
    let mut cmd = None;
    let mut reload = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for s in st.sources.iter().filter(|s| s.kind == "github") {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width() - 10.0);
                ui.horizontal_wrapped(|ui| {
                    let mut on = s.enabled;
                    if ui.checkbox(&mut on, "").on_hover_text(t("รวมตอนกดตรวจทุกแหล่ง")).changed() {
                        if let Some(Ok(db)) = &st.db {
                            let _ = db.enable_source(s.id, on);
                            reload = true;
                        }
                    }
                    ui.hyperlink_to(RichText::new(&s.name).strong(), &s.url);
                    let (n, c) = status_name(&s.status);
                    chip(ui, n, c);
                    ui.label(RichText::new(tf("{0} รายการ", &[s.count.to_string()])).color(MUTED));
                    if ui.add_enabled(st.busy == 0, egui::Button::new(t("ตรวจ")).small()).clicked() {
                        cmd = Some(Cmd::Sync(vec![s.id]));
                    }
                    if ui.small_button(t("ดูรายการ")).clicked() {
                        st.q = Query { source_id: Some(s.id), ..Default::default() };
                        st.tab = Tab::Search;
                    }
                    if !s.builtin && ui.small_button(t("ลบแหล่ง")).clicked() {
                        if let Some(Ok(db)) = &st.db {
                            let _ = db.remove_source(s.id);
                            st.sel = None;
                            reload = true;
                        }
                    }
                });
                let lic = if s.license_spdx.is_empty() { t("repo ไม่ได้ระบุ license").to_string() } else { tf("license ของ repo: {0} ({1})", &[s.license_spdx.clone(), s.license_path.clone()]) };
                ui.label(RichText::new(lic).size(12.0).color(MUTED));
                if !s.terms.is_empty() {
                    ui.add(egui::Label::new(RichText::new(format!("“{}”", s.terms)).size(12.0).italics().color(MUTED)).wrap());
                }
                // the coloured label says these already
                if !s.status_detail.is_empty() && !matches!(s.status.as_str(), "seed" | "not_found" | "offline" | "rate_limited") {
                    ui.label(RichText::new(&s.status_detail).size(12.0).color(AMBER));
                }
                let when = if s.status == "seed" { &s.status_detail } else { &s.checked };
                if !when.is_empty() {
                    ui.label(RichText::new(format!("{} · {}", when, s.head.get(..7).unwrap_or(""))).size(12.0).color(MUTED));
                }
            });
            ui.add_space(6.0);
        }
        if let Some(r) = &st.reg {
            section(ui, t("ปลั๊กอินผู้ผลิตและรูปแบบไฟล์"));
            ui.label(RichText::new(tf("วางไฟล์ .json ในโฟลเดอร์ {0} แล้วเปิดโปรแกรมใหม่", &[dir().join("plugins").display().to_string()])).color(MUTED));
            for p in &r.plugins {
                ui.label(format!("✓ {p}"));
            }
            for (f, e) in &r.problems {
                ui.label(RichText::new(format!("✖ {f}: {e}")).color(RED));
            }
        }
    });
    if reload {
        st.reload();
    }
    if let Some(c) = cmd {
        st.send(ctx, c);
    }
}

fn accept_modal(st: &mut State, ctx: &egui::Context, then: &mut Vec<Then>) {
    let Some(id) = st.accept else { return };
    let Some(d) = st.sel.as_ref().map(|s| &s.d).filter(|d| d.hit.id == id) else {
        st.accept = None;
        return;
    };
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("dbaccept")).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.label(RichText::new(t("เงื่อนไขก่อนดาวน์โหลด")).size(17.0).strong());
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            chip(ui, license_name(d.license.state), license_color(d.license.state));
            ui.label(&d.license.spdx);
        });
        ui.label(match d.license.state {
            Lic::NonCommercialOnly => t("ใช้และแจกต่อได้เฉพาะที่ไม่ใช่เชิงพาณิชย์ และต้องให้เครดิตผู้ทำ"),
            Lic::PersonalUseOnly => t("ใช้เองได้เท่านั้น ห้ามแจกต่อ"),
            _ => t("โปรแกรมยืนยันไม่ได้ว่า license ของต้นทางครอบคลุมไฟล์นี้ โปรดอ่านที่ต้นทางก่อน และห้ามแจกต่อจนกว่าจะแน่ใจ"),
        });
        ui.label(RichText::new(format!("“{}”", d.license.evidence)).size(12.0).italics().color(MUTED));
        ui.hyperlink_to(t("🌐 ดูที่ต้นทาง"), web_url(d));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if primary(ui, t("ฉันอ่านแล้วและยอมรับ"), true) {
                answer = Some(true);
            }
            if ui.button(t("ยกเลิก")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    if let Some(yes) = answer {
        st.accept = None;
        if yes {
            let r = match &st.db {
                Some(Ok(db)) => db.accept_license(id),
                _ => return,
            };
            match r {
                Ok(()) => st.send(ctx, Cmd::Download(id)),
                Err(e) => then.push(Then::Toast(error_text(&e), false)),
            }
        }
    }
}

fn license_modal(st: &mut State, ctx: &egui::Context, then: &mut Vec<Then>) {
    let Some(f) = &mut st.form else { return };
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("dblicense")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(t("กำหนด license ของไฟล์นี้")).size(17.0).strong());
        ui.label(RichText::new(t("ใช้เมื่อคุณรู้มากกว่าที่โปรแกรมตรวจพบ เช่น เจ้าของอนุญาตแล้ว โปรแกรมจะเก็บหลักฐานและเวลาไว้")).color(MUTED));
        ui.add_space(6.0);
        egui::ComboBox::from_id_salt("dbsetlic").width(260.0).selected_text(license_name(f.state)).show_ui(ui, |ui| {
            for l in Lic::ALL {
                ui.selectable_value(&mut f.state, *l, license_name(*l));
            }
        });
        ui.add(egui::TextEdit::singleline(&mut f.spdx).hint_text("SPDX: MIT, CC-BY-NC-4.0 …").desired_width(260.0));
        ui.add(egui::TextEdit::multiline(&mut f.evidence).hint_text(t("หลักฐาน: ใครอนุญาต เมื่อไร หรือลิงก์ที่ระบุ license")).desired_rows(3).desired_width(f32::INFINITY));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let ok = f.state.download() == Gate::Refused || f.evidence.trim().chars().count() >= 10;
            if primary(ui, t("บันทึก license"), ok) {
                answer = Some(true);
            }
            if ui.button(t("ยกเลิก")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    if let Some(yes) = answer {
        let f = st.form.take().unwrap();
        if yes {
            if let Some(Ok(db)) = &st.db {
                if let Err(e) = db.set_license(f.id, f.state, &f.spdx, &f.evidence) {
                    then.push(Then::Toast(e.to_string(), false));
                }
            }
            st.reload();
        }
    }
}

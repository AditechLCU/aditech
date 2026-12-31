//! Packs files.

use crate::engine::{write::*, *};
use crate::i18n::{t, tf};
use crate::{name, style::*, text, App, Card, Done};
use eframe::egui::{self, Align, Layout, RichText};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

const MB: u64 = 1 << 20;

#[derive(PartialEq, Clone, Copy)]
enum Limit { None, Mail, Mb100, Fat32, Own }

pub struct PackView {
    items: Vec<(PathBuf, Option<(u64, usize)>)>,
    sizes: Option<mpsc::Receiver<(PathBuf, u64, usize)>>,
    stop: Arc<AtomicBool>,
    name: String,
    dir: Option<PathBuf>,
    format: Format,
    level: Level,
    password: String,
    see: bool,
    hide: bool,
    limit: Limit,
    own_mb: u32,
    separate: bool,
    check: bool,
}

impl Default for PackView {
    fn default() -> Self {
        PackView { items: vec![], sizes: None, stop: Default::default(), name: String::new(), dir: None, format: Format::Zip, level: Level::Normal, password: String::new(), see: false, hide: true, limit: Limit::None, own_mb: 50, separate: true, check: true }
    }
}

impl PackView {
    pub fn add(&mut self, f: Vec<PathBuf>) {
        let first = self.items.is_empty();
        for p in f { if !self.items.iter().any(|(q, _)| *q == p) { self.items.push((p, None)); } }
        if first { self.name.clear(); }
        if self.name.is_empty() { self.name = self.suggest(); }
        // folder sizes are counted on the side
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Default::default();
        let (tx, rx) = mpsc::channel();
        self.sizes = Some(rx);
        let (todo, stop): (Vec<PathBuf>, _) = (self.items.iter().filter(|i| i.1.is_none()).map(|i| i.0.clone()).collect(), self.stop.clone());
        std::thread::spawn(move || for p in todo {
            let (mut n, mut k) = (0, 0);
            let mut st = vec![p.clone()];
            while let Some(q) = st.pop() {
                if stop.load(Ordering::Relaxed) { return; }
                let Ok(m) = std::fs::symlink_metadata(&q) else { continue };
                if m.is_dir() { st.extend(std::fs::read_dir(&q).into_iter().flatten().flatten().map(|e| e.path())); } else if m.is_file() { n += m.len(); k += 1; }
            }
            let _ = tx.send((p, n, k));
        });
    }
    /// After success the list is empty again; the choices stay.
    pub fn done(&mut self) {
        self.items.clear();
        self.name.clear();
        self.password.clear();
        self.dir = None;
    }
    fn suggest(&self) -> String {
        match &self.items[..] {
            [(p, _)] if p.is_dir() => name(p),
            [(p, _)] => p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            [(p, _), ..] => p.parent().map(name).filter(|n| !n.is_empty() && !n.contains([':', '\\', '/'])).unwrap_or_else(|| "archive".into()),
            [] => String::new(),
        }
    }
    fn folder(&self) -> PathBuf {
        self.dir.clone().or_else(|| self.items.first().and_then(|(p, _)| p.parent().map(Path::to_path_buf))).unwrap_or_default()
    }
}

impl App {
    pub fn pack_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let v = &mut self.pack;
        if let Some(rx) = &v.sizes {
            while let Ok((p, n, k)) = rx.try_recv() { if let Some(i) = v.items.iter_mut().find(|i| i.0 == p) { i.1 = Some((n, k)); } }
            if v.items.iter().any(|i| i.1.is_none()) { ctx.request_repaint_after(std::time::Duration::from_millis(150)); }
        }
        let mut go = false;
        let h = if v.items.is_empty() { 150.0 } else { (ui.available_height() - 425.0).clamp(96.0, 420.0) };
        card(ui, |ui| {
            ui.set_height(h);
            ui.horizontal(|ui| {
                let (n, k) = v.items.iter().filter_map(|i| i.1).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
                ui.label(RichText::new(if v.items.is_empty() { t("ไฟล์ที่จะบีบ").to_string() } else { tf("ไฟล์ที่จะบีบ {0} ไฟล์ ({1})", &[k.to_string(), text::size(n)]) }).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t("เพิ่มโฟลเดอร์")).clicked() { if let Some(f) = rfd::FileDialog::new().pick_folders() { v.add(f); } }
                    if ui.button(t("เพิ่มไฟล์")).clicked() { if let Some(f) = rfd::FileDialog::new().pick_files() { v.add(f); } }
                    if !v.items.is_empty() && ui.button(t("ล้างรายการ")).clicked() { v.items.clear(); v.name.clear(); }
                });
            });
            if v.items.is_empty() { ui.centered_and_justified(|ui| ui.label(RichText::new(t("ลากไฟล์หรือโฟลเดอร์มาวางที่นี่")).color(MUTED).size(17.0))); return; }
            let mut del = None;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| for (i, (p, s)) in v.items.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").clicked() { del = Some(i); }
                    ui.label(RichText::new(if p.is_dir() { "📁" } else { "📄" }).color(ACCENT));
                    ui.label(name(p));
                    ui.label(RichText::new(match s { Some((n, _)) => text::size(*n), None => "…".into() }).color(MUTED));
                    ui.add(egui::Label::new(RichText::new(p.parent().map(|p| p.display().to_string()).unwrap_or_default()).color(MUTED).size(12.5)).truncate());
                });
            });
            if let Some(i) = del { v.items.remove(i); if v.items.is_empty() { v.name.clear(); } }
        });
        ui.add_space(4.0);
        card(ui, |ui| { egui::ScrollArea::vertical().id_salt("opts").max_height((ui.available_height() - 62.0).max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("opts").num_columns(2).spacing([18.0, 9.0]).show(ui, |ui| {
                let lab = |ui: &mut egui::Ui, s: &str| { ui.label(RichText::new(s).color(MUTED)); };
                lab(ui, t("ชนิดไฟล์"));
                ui.vertical(|ui| {
                    choice(ui, &mut v.format, &[(Format::Zip, "ZIP"), (Format::SevenZ, "7z"), (Format::TarZst, "TAR.ZST"), (Format::TarXz, "TAR.XZ"), (Format::TarGz, "TAR.GZ"), (Format::Tar, "TAR")]);
                    ui.label(RichText::new(match v.format { Format::Zip => t("เปิดได้ทุกเครื่องโดยไม่ต้องลงโปรแกรม เหมาะกับส่งให้คนอื่น"), Format::SevenZ => t("ไฟล์เล็กที่สุด แต่บีบนานกว่า ผู้รับต้องมีโปรแกรมเปิด 7z หรือใช้ Windows 11"), _ => t("สำหรับ Linux และงานเซิร์ฟเวอร์") }).color(MUTED).size(13.0));
                });
                ui.end_row();
                lab(ui, t("ระดับการบีบ"));
                choice(ui, &mut v.level, &[(Level::Store, t("ไม่บีบ")), (Level::Fast, t("เร็ว")), (Level::Normal, t("ปกติ")), (Level::Best, t("เล็กที่สุด"))]);
                ui.end_row();
                lab(ui, t("ส่งไปที่ไหน"));
                ui.vertical(|ui| {
                    choice(ui, &mut v.limit, &[(Limit::None, t("ไม่จำกัดขนาด")), (Limit::Mail, t("แนบอีเมล 25 MB")), (Limit::Mb100, "100 MB"), (Limit::Fat32, t("แฟลชไดรฟ์ FAT32 (4 GB)")), (Limit::Own, t("กำหนดเอง"))]);
                    if v.limit == Limit::Own { ui.horizontal(|ui| { ui.add(egui::DragValue::new(&mut v.own_mb).range(1..=100_000)); ui.label("MB"); }); }
                    if v.limit == Limit::Mail { ui.label(RichText::new(t("แบ่งไฟล์ละไม่เกิน 18 MB เพราะอีเมลทำให้ไฟล์แนบใหญ่ขึ้นราวหนึ่งในสาม")).color(MUTED).size(13.0)); }
                    if v.limit != Limit::None && v.format == Format::Zip {
                        ui.radio_value(&mut v.separate, true, t("แยกเป็น ZIP หลายไฟล์ เปิดได้ทีละไฟล์"));
                        ui.radio_value(&mut v.separate, false, t("ต้องมีครบทุกส่วนจึงจะเปิดได้ (.001, .002) ใช้เมื่อมีไฟล์ใหญ่มาก"));
                    }
                });
                ui.end_row();
                if v.format.locks() {
                    lab(ui, t("รหัสผ่าน"));
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut v.password).password(!v.see).hint_text(t("เว้นว่างถ้าไม่ต้องการ")).desired_width(240.0));
                            ui.checkbox(&mut v.see, t("แสดงรหัสผ่าน"));
                            if v.format == Format::SevenZ && !v.password.is_empty() { ui.checkbox(&mut v.hide, t("ซ่อนชื่อไฟล์ด้วย")); }
                        });
                        if !v.password.is_empty() { ui.label(RichText::new(if v.format == Format::Zip { t("ล็อกแบบ AES-256 ถ้าลืมรหัสจะเปิดไม่ได้อีก Windows เปิด ZIP แบบนี้เองไม่ได้ ผู้รับต้องใช้ 7-Zip, WinRAR หรือ Aditech Archiver") } else { t("ล็อกแบบ AES-256 ถ้าลืมรหัสจะเปิดไม่ได้อีก") }).color(AMBER).size(13.0)); }
                    });
                    ui.end_row();
                }
                lab(ui, t("ชื่อและที่เก็บ"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut v.name).desired_width(260.0));
                    ui.label(RichText::new(format!(".{}", v.format.ext())).color(MUTED));
                    let f = v.folder();
                    if ui.button(t("เลือกโฟลเดอร์…")).clicked() { if let Some(d) = rfd::FileDialog::new().set_directory(&f).pick_folder() { v.dir = Some(d); } }
                    ui.add(egui::Label::new(RichText::new(f.display().to_string()).color(MUTED).size(13.0)).truncate());
                });
                ui.end_row();
                lab(ui, "");
                ui.checkbox(&mut v.check, t("ตรวจไฟล์ให้ด้วยหลังบีบเสร็จ"));
                ui.end_row();
            });
        }); });
        ui.add_space(4.0);
        ui.add_enabled_ui(!v.items.is_empty() && !v.name.trim().is_empty(), |ui| go = primary(ui, &format!("📦  {}", t("บีบไฟล์"))));
        if go {
            let n = match v.limit { Limit::None => 0, Limit::Mail => 18 * MB, Limit::Mb100 => 100 * MB, Limit::Fat32 => 4096 * MB - 1, Limit::Own => v.own_mb as u64 * MB };
            let split = if n == 0 { Split::No } else if v.format == Format::Zip && v.separate { Split::Separate(n) } else { Split::Parts(n) };
            let plan = Plan {
                inputs: v.items.iter().map(|i| i.0.clone()).collect(),
                to: v.folder().join(safety::clean_part(v.name.trim())),
                format: v.format,
                level: v.level,
                password: if v.format.locks() { v.password.clone() } else { String::new() },
                hide_names: v.hide,
                split,
            };
            let (check, lang) = (v.check, crate::i18n::code());
            self.spawn(ctx, t("กำลังบีบไฟล์").into(), move |c| {
                let m = create(&plan, c);
                let seen = match &m {
                    Ok(m) if check => {
                        c.done.store(0, Ordering::Relaxed);
                        // separate files are looked at one by one, parts all together
                        let list: Vec<&PathBuf> = if matches!(split, Split::Separate(_)) { m.files.iter().collect() } else { m.files.iter().take(1).collect() };
                        let mut sum = extract::Report::default();
                        let r = (|| {
                            for f in list {
                                c.done.store(0, Ordering::Relaxed);
                                let a = extract::open(f, &plan.password, lang, c)?;
                                let r = extract::test(&a, &plan.password, c)?;
                                sum.files += r.files;
                                sum.bad.extend(r.bad);
                            }
                            Ok(())
                        })();
                        Some(r.map(|_| sum))
                    }
                    _ => None,
                };
                Done::Packed(Box::new((plan, m, seen)))
            });
        }
    }
}

pub fn made_card(p: &Plan, m: &Made, check: Option<Res<extract::Report>>) -> Card {
    let mut lines = Vec::new();
    if m.from > 0 {
        let less = 100.0 - m.bytes as f64 * 100.0 / m.from as f64;
        lines.push(if less >= 0.5 { tf("{0} → {1} เล็กลง {2}%", &[text::size(m.from), text::size(m.bytes), format!("{less:.0}")]) } else { tf("{0} → {1} ไฟล์ข้างในถูกบีบมาแล้ว จึงไม่เล็กลงอีก", &[text::size(m.from), text::size(m.bytes)]) });
    }
    if m.files.len() > 1 {
        lines.push(if matches!(p.split, Split::Separate(_)) { tf("แบ่งเป็น {0} ไฟล์ แต่ละไฟล์เปิดได้เอง", &[m.files.len().to_string()]) } else { tf("แบ่งเป็น {0} ส่วน ผู้รับต้องมีครบทุกส่วน แล้วเปิดส่วน .001", &[m.files.len().to_string()]) });
    }
    let mut list: Vec<(String, String)> = m.skipped.iter().map(|n| (n.clone(), t("เป็นลิงก์หรืออ่านไม่ได้ จึงไม่ได้ใส่").to_string())).collect();
    let mut good = true;
    match check {
        Some(Ok(r)) if r.bad.is_empty() => lines.push(tf("ตรวจแล้ว ไฟล์ครบและไม่เสีย {0} ไฟล์", &[r.files.to_string()])),
        Some(Ok(r)) => { good = false; list.extend(r.bad.iter().map(|(n, e)| (n.clone(), text::fail(e)))); }
        Some(Err(Fail::Cancelled)) | None => {}
        Some(Err(e)) => { good = false; lines.push(text::fail(&e)); }
    }
    Card { good, title: if good { tf("บีบเสร็จแล้ว: {0}", &[name(&m.files[0])]) } else { t("บีบเสร็จ แต่ตรวจพบปัญหา ลองบีบใหม่อีกครั้ง").into() }, lines, list, show: m.files.first().cloned(), fix: None }
}

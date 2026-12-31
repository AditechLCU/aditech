//! Map editor: definitions (TunerPro XDF or written by hand), table, 2D and 3D views, editing and comparison.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Pos2, RichText, Sense, Shape, Stroke, Vec2};
use ecu_core::Image;
use ecu_maps::map::{self, Edit, CELL_TYPES};
use ecu_maps::tune::{Group, Ini};
use ecu_maps::{Axis, AxisSource, CellType, Conversion, MapDef};

use crate::doc::Doc;
use crate::i18n::{t, tf};
use crate::ui::*;
use crate::App;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum View {
    #[default]
    Table,
    Graph,
    Surface,
    Compare,
}

#[derive(Default)]
pub struct State {
    /// saved definition sets in the data folder: (name, path)
    pub sets: Vec<(String, PathBuf)>,
    pub set_name: String,
    pub defs: Vec<MapDef>,
    pub skipped: Vec<String>,
    pub selected: Option<usize>,
    filter: String,
    view: View,
    /// (row0, col0, row1, col1)
    sel: Option<(usize, usize, usize, usize)>,
    value: String,
    yaw: f32,
    pitch: f32,
    draft: Option<Draft>,
    raw: bool,
    /// the tune whose maps are shown, with the language they are grouped in
    tune: Option<(u64, usize)>,
    /// the definitions to go back to when the tune is closed
    kept: Option<(String, Vec<MapDef>, Vec<String>)>,
    /// showing the text settings of the tune
    texts: bool,
    /// how many maps lie outside the open file: (state of the file, maps, count)
    outside: Option<(u64, usize, usize)>,
}

fn group_name(g: Group) -> &'static str {
    match g {
        Group::Fuel => t("น้ำมัน"),
        Group::Ignition => t("จุดระเบิด"),
        Group::Boost => t("บูสต์"),
        Group::Other => t("ตารางอื่น"),
        Group::Curves => t("เส้นโค้งปรับแก้"),
        Group::Axes => t("แกนของตาราง"),
        Group::Lists => t("รายการอื่น"),
        Group::Numbers => t("ค่าเดี่ยว"),
    }
}

/// What the main tables of a tune do, for beginners.
fn tune_help(name: &str) -> &'static str {
    match name {
        "veTable" | "veTable1" | "veTable2" | "veTable3" => t("เครื่องดูดอากาศได้กี่เปอร์เซ็นต์ที่รอบและภาระนั้น ค่ามากขึ้น = ฉีดน้ำมันมากขึ้น"),
        "advTable1" | "advTable2" | "advanceTable1" | "advanceTable2" | "advanceTable3" | "ignitionTable" => t("จุดระเบิดก่อนศูนย์ตายบนกี่องศา มากไปเครื่องน็อกและพังได้"),
        "afrTable" | "afrTable1" | "afrTable2" => t("ส่วนผสมอากาศต่อน้ำมันที่ต้องการ เลขน้อย = หนา เลขมาก = บาง ซึ่งอันตรายเมื่อกดคันเร่งหนัก"),
        "lambdaTable" => t("ส่วนผสมที่ต้องการแบบแลมบ์ดา 1.00 = พอดี ต่ำกว่า 1 = หนา สูงกว่า 1 = บาง"),
        "boostTable" => t("คุมวาล์วเทอร์โบ เป็นเปอร์เซ็นต์หรือแรงดันเป้าหมายตามที่ตั้งไว้ในไฟล์ บูสต์สูงเกินทำให้เครื่องพังได้"),
        _ => "",
    }
}

/// The contents of `b` laid out like `a`, to compare their maps.
pub fn like(a: &Doc, b: &Doc) -> Image {
    match (&a.tune, &b.tune) {
        (Some(x), Some(y)) => y.tune.image_like(&x.tune),
        // a tune against a memory image has nothing in common
        (Some(x), None) => {
            let mut i = x.doc.image.clone();
            i.data.chunks_mut(4).for_each(|c| c.copy_from_slice(&f32::NAN.to_be_bytes()));
            i
        }
        _ => b.image.clone(),
    }
}

/// Shows the maps of a tune while one is open, and the imported definitions otherwise.
fn sync(app: &mut App) {
    let st = &mut app.maps;
    let now = app.doc.as_ref().and_then(|d| d.tune.as_ref()).map(|tn| (tn.id, crate::i18n::current()));
    if st.tune == now {
        return;
    }
    match app.doc.as_ref().and_then(|d| d.tune.as_ref()) {
        Some(tn) => {
            if st.tune.is_none() {
                st.kept = Some((std::mem::take(&mut st.set_name), std::mem::take(&mut st.defs), std::mem::take(&mut st.skipped)));
            }
            st.set_name = tn.tune.signature.clone();
            st.defs = tn.defs.iter().zip(&tn.groups).map(|(d, g)| MapDef { category: group_name(*g).into(), ..d.clone() }).collect();
            st.skipped.clear();
            // the same map stays open when only the language or the names changed
            if st.tune.is_none_or(|x| x.0 != tn.id) {
                st.selected = Some(0);
                st.texts = false;
            }
        }
        None => {
            (st.set_name, st.defs, st.skipped) = st.kept.take().unwrap_or_default();
            st.selected = (!st.defs.is_empty()).then_some(0);
            st.texts = false;
        }
    }
    st.sel = None;
    st.draft = None;
    st.tune = now;
}

/// Imports definitions: TunerPro XDF, a saved set, or a TunerStudio `.ini` for the open tune.
pub fn import(app: &mut App, p: &Path) -> (String, bool) {
    sync(app);
    let Some(tn) = app.doc.as_mut().and_then(|d| d.tune.as_mut()) else { return app.maps.import_defs(p) };
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini")) {
        return (t("ไฟล์ .msq มีแมปในตัวแล้ว ใช้ XDF ไม่ได้ (XDF ใช้กับไฟล์ดิบเช่น .bin) ปิดไฟล์ .msq ก่อนถ้าจะนำเข้า").into(), false);
    }
    match std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| Ini::parse(&b).map_err(|e| e.to_string())) {
        Ok(ini) => {
            let fits = ini.fits(&tn.tune);
            let sig = ini.signature.clone();
            tn.define(Some(ini));
            if fits {
                (tf("ใช้นิยาม {0} แล้ว", &[sig]), true)
            } else {
                (tf("ใช้นิยามแล้ว แต่เป็นของเฟิร์มแวร์ {0} ส่วนไฟล์จูนเป็นของ {1} ชื่อหรือช่วงค่าบางตัวอาจไม่ตรง", &[sig, tn.tune.signature.clone()]), false)
            }
        }
        Err(e) => (tf("อ่านไฟล์นิยามไม่ได้: {0}", &[e]), false),
    }
}

/// The manual definition form.
#[derive(Clone)]
struct Draft {
    def: MapDef,
    address: String,
    x_kind: usize,
    x_addr: String,
    x_eq: String,
    x_cell: CellType,
    x_list: String,
    y_kind: usize,
    y_addr: String,
    y_eq: String,
    y_cell: CellType,
    y_list: String,
    edit_index: Option<usize>,
}

fn maps_dir() -> PathBuf {
    crate::settings::data_dir().join("maps")
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SetFile {
    format: String,
    name: String,
    maps: Vec<MapDef>,
}

impl State {
    pub fn set_view_3d(&mut self) {
        self.view = View::Surface;
        self.yaw = 0.8;
        self.pitch = 0.6;
    }

    /// Opens the comparison of a map by its name.
    pub fn open_compare(&mut self, name: &str) {
        self.selected = self.defs.iter().position(|d| d.name == name).or(self.selected);
        self.view = View::Compare;
        self.texts = false;
        self.sel = None;
    }

    pub fn reload_sets(&mut self) {
        let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(maps_dir())
            .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().to_string(), p)).collect())
            .unwrap_or_default();
        v.sort();
        self.sets = v;
    }

    fn save_set(&mut self) -> Result<(), String> {
        let dir = maps_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name: String = self.set_name.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).collect();
        let name = if name.trim().is_empty() { "maps".to_string() } else { name.trim().to_string() };
        let f = SetFile { format: "aditech-mapdefs".into(), name: self.set_name.clone(), maps: self.defs.clone() };
        std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        self.reload_sets();
        Ok(())
    }

    fn load_set(&mut self, p: &Path) -> Result<(), String> {
        let f: SetFile = serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        self.set_name = f.name;
        self.defs = f.maps;
        self.skipped.clear();
        self.selected = (!self.defs.is_empty()).then_some(0);
        self.sel = None;
        Ok(())
    }

    /// Imports a TunerPro XDF or a saved .json set. Returns (message, good).
    pub fn import_defs(&mut self, p: &Path) -> (String, bool) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext == "json" {
            return match self.load_set(p) {
                Ok(()) => {
                    let _ = self.save_set();
                    (tf("โหลดนิยามแมป {0} รายการ", &[self.defs.len().to_string()]), true)
                }
                Err(e) => (e, false),
            };
        }
        let text = match std::fs::read(p) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => return (e.to_string(), false),
        };
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match ecu_maps::xdf::parse(&text, &name) {
            Ok(x) => {
                self.set_name = if x.title.is_empty() { p.file_stem().unwrap_or_default().to_string_lossy().to_string() } else { x.title };
                self.defs = x.maps;
                self.skipped = x.skipped;
                self.selected = (!self.defs.is_empty()).then_some(0);
                self.sel = None;
                let _ = self.save_set();
                (tf("นำเข้า {0} แมปจาก {1}", &[self.defs.len().to_string(), name]), true)
            }
            Err(e) => (tf("อ่านไฟล์ XDF ไม่ได้: {0}", &[e.to_string()]), false),
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    sync(app);
    let pro = app.pro();
    let mut msg: Option<(String, bool)> = None;
    if app.maps.tune.is_some() {
        tune_bar(app, ui);
    } else {
    ui.horizontal_wrapped(|ui| {
        if primary(ui, t("📥 นำเข้านิยามแมป (XDF)"), true) {
            if let Some(p) = rfd::FileDialog::new().add_filter("TunerPro XDF", &["xdf"]).add_filter(t("ชุดนิยามที่บันทึกไว้"), &["json"]).pick_file() {
                msg = Some(app.maps.import_defs(&p));
            }
        }
        if !app.maps.sets.is_empty() {
            egui::ComboBox::from_id_salt("sets").selected_text(t("ชุดนิยามที่เคยใช้")).width(220.0).show_ui(ui, |ui| {
                for (n, p) in app.maps.sets.clone() {
                    if ui.button(&n).clicked() {
                        msg = Some(match app.maps.load_set(&p) {
                            Ok(()) => (tf("โหลด {0} แล้ว", &[n.clone()]), true),
                            Err(e) => (e, false),
                        });
                    }
                }
            });
        }
        if pro && ui.button(t("➕ กำหนดแมปเอง")).clicked() {
            app.maps.draft = Some(new_draft(app.doc.as_ref().map(|d| d.image.base).unwrap_or(0)));
        }
        if !app.maps.defs.is_empty() && ui.button(t("💾 ส่งออกชุดนิยาม")).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{}.json", app.maps.set_name)).save_file() {
                let f = SetFile { format: "aditech-mapdefs".into(), name: app.maps.set_name.clone(), maps: app.maps.defs.clone() };
                msg = Some(match std::fs::write(&p, serde_json::to_string_pretty(&f).unwrap_or_default()) {
                    Ok(()) => (t("บันทึกแล้ว").into(), true),
                    Err(e) => (e.to_string(), false),
                });
            }
        }
        if app.doc.is_none() && ui.button(t("📂 เปิดไฟล์ ECU")).clicked() {
            if let Some(p) = pick_ecu_file() {
                app.open_file(p);
            }
        }
    });
    }
    // a file opened with the button above
    sync(app);
    let is_tune = app.maps.tune.is_some();
    if let Some((m, g)) = msg.take() {
        app.toast(m, g);
    }
    ui.add_space(4.0);
    help(ui, pro || is_tune, t("แมปคือตารางค่าที่กล่องใช้ตัดสินใจ เช่น ฉีดน้ำมันเท่าไหร่ที่รอบและภาระต่าง ๆ โปรแกรมไม่เดาตำแหน่งแมปเอง ต้องมีไฟล์นิยาม (XDF) ที่ตรงกับเลขซอฟต์แวร์ของไฟล์ หรือกำหนดเองในโหมดมืออาชีพ"));
    if app.maps.draft.is_some() {
        draft_form(app, ui);
        return;
    }
    if !app.maps.skipped.is_empty() {
        egui::CollapsingHeader::new(RichText::new(tf("⚠ ส่วนที่ยังไม่รองรับในไฟล์นิยาม ({0})", &[app.maps.skipped.len().to_string()])).color(AMBER)).show(ui, |ui| {
            for s in &app.maps.skipped {
                ui.label(RichText::new(format!("• {s}")).size(12.5).color(MUTED));
            }
        });
    }
    if !is_tune {
        mismatch(app, ui);
    }
    if app.maps.defs.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("🗺").size(44.0));
            ui.label(RichText::new(t("ยังไม่มีนิยามแมป")).size(16.0));
            ui.label(RichText::new(t("นำเข้าไฟล์ .xdf ของ TunerPro (ลากมาวางได้) หรือกำหนดเองในโหมดมืออาชีพ")).color(MUTED));
        });
        return;
    }

    egui::Panel::left("maplist").resizable(true).default_size(250.0).frame(egui::Frame::new().inner_margin(egui::Margin::same(0))).show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.maps.filter).hint_text(t("ค้นหาแมป")).desired_width(f32::INFINITY));
        ui.label(RichText::new(format!("{} · {}", app.maps.set_name, tf("{0} แมป", &[app.maps.defs.len().to_string()]))).size(12.0).color(MUTED));
        egui::ScrollArea::vertical().id_salt("maplist_s").auto_shrink([false, false]).show(ui, |ui| {
            let q = app.maps.filter.to_lowercase();
            let mut cat = String::new();
            let mut order: Vec<usize> = (0..app.maps.defs.len()).collect();
            // the maps of a tune come in order already
            if !is_tune { order.sort_by(|a, b| (&app.maps.defs[*a].category, &app.maps.defs[*a].name).cmp(&(&app.maps.defs[*b].category, &app.maps.defs[*b].name))); }
            for i in order {
                let d = &app.maps.defs[i];
                if !q.is_empty() && !format!("{} {} {}", d.name, d.category, d.description).to_lowercase().contains(&q) {
                    continue;
                }
                if d.category != cat {
                    cat = d.category.clone();
                    ui.label(RichText::new(if cat.is_empty() { t("(ไม่มีหมวด)") } else { cat.as_str() }).size(12.0).strong().color(ACCENT));
                }
                let size = if d.cells() == 1 { "1".to_string() } else { format!("{}×{}", d.rows, d.cols) };
                if ui.selectable_label(app.maps.selected == Some(i) && !app.maps.texts, format!("{}  ({size})", d.name)).clicked() {
                    app.maps.texts = false;
                    app.maps.selected = Some(i);
                    app.maps.sel = None;
                }
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 12, ..Default::default() })).show(ui, |ui| if app.maps.texts { texts_view(app, ui) } else { map_view(app, ui) });
}

/// The top row while a tune is open.
fn tune_bar(app: &mut App, ui: &mut egui::Ui) {
    let mut msg = None;
    let mut ini = None;
    ui.horizontal_wrapped(|ui| {
        let Some(d) = &mut app.doc else { return };
        if primary(ui, t("💾 บันทึกเป็นไฟล์ใหม่"), d.has_changes()) {
            msg = crate::pages::studio::save_as(d, app.lib.as_ref().ok(), None);
        }
        let Some(tn) = &d.tune else { return };
        if ui.selectable_label(app.maps.texts, format!("{} ({})", t("⚙ ค่าตั้งแบบข้อความ"), tn.tune.texts.len())).clicked() {
            app.maps.texts = !app.maps.texts;
        }
        if ui.button(t("📥 นิยามเฟิร์มแวร์ (.ini)")).on_hover_text(t("ไม่จำเป็นสำหรับ Speeduino ใช้เมื่อแกนของตารางไม่ขึ้น ไฟล์ .ini มากับเฟิร์มแวร์ของกล่อง เช่น rusEFI หรือ MegaSquirt")).clicked() {
            ini = rfd::FileDialog::new().add_filter("TunerStudio INI", &["ini"]).pick_file();
        }
        chip(ui, &tn.tune.signature, ACCENT);
        if tn.changed() > 0 {
            chip(ui, &tf("แก้แล้ว {0}", &[tf("{0} ค่า", &[tn.changed().to_string()])]), AMBER);
        }
    });
    if let Some(p) = ini {
        msg = Some(import(app, &p));
    }
    if let Some((m, g)) = msg {
        app.toast(m, g);
    }
    ui.add_space(4.0);
    help(ui, app.pro(), t("ไฟล์จูนนี้มีแมปอยู่ในตัว เลือกแมปทางซ้ายได้เลย โปรแกรมไม่แก้ไฟล์เดิม แต่จะบันทึกเป็นไฟล์ .msq ใหม่ให้ แล้วใช้โปรแกรม TunerStudio ส่งเข้ากล่อง"));
}

/// The settings that are words ("Speed Density"), to read.
fn texts_view(app: &mut App, ui: &mut egui::Ui) {
    let Some(tn) = app.doc.as_ref().and_then(|d| d.tune.as_ref()) else { return };
    let q = app.maps.filter.to_lowercase();
    ui.label(RichText::new(t("⚙ ค่าตั้งแบบข้อความ")).size(17.0).strong());
    ui.label(RichText::new(t("ดูได้อย่างเดียว ค้นหาด้วยช่องทางซ้าย เปลี่ยนค่าเหล่านี้ใน TunerStudio")).color(MUTED));
    egui::ScrollArea::vertical().id_salt("texts").auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("textgrid").num_columns(2).striped(true).spacing([24.0, 4.0]).show(ui, |ui| {
            for x in tn.tune.texts.iter().filter(|x| q.is_empty() || format!("{} {}", x.name, x.value).to_lowercase().contains(&q)) {
                ui.label(RichText::new(&x.name).monospace());
                ui.label(&x.value);
                ui.end_row();
            }
        });
    });
}

/// Says so when the definitions cannot be for the open file.
fn mismatch(app: &mut App, ui: &mut egui::Ui) {
    let (Some(d), false) = (&app.doc, app.maps.defs.is_empty()) else { return };
    let total = app.maps.defs.len();
    let key = (d.image.len() as u64 ^ d.image.base.rotate_left(32), total);
    let n = match app.maps.outside {
        Some((a, b, n)) if (a, b) == key => n,
        _ => {
            let n = app.maps.defs.iter().filter(|m| m.check(&d.image).is_err()).count();
            app.maps.outside = Some((key.0, key.1, n));
            n
        }
    };
    if n * 4 >= total && n > 0 {
        let need = app.maps.defs.iter().map(|m| m.address + m.bytes() as u64).max().unwrap_or(0);
        note(ui, &tf("นิยามชุดนี้ไม่ใช่ของไฟล์นี้: {0} จาก {1} แมปอยู่นอกไฟล์ (ไฟล์มี {2} แต่นิยามต้องการอย่างน้อย {3}) ใช้นิยามที่เลขซอฟต์แวร์ตรงกับไฟล์ อย่าแก้ค่าจากแมปที่เหลือ", &[n.to_string(), total.to_string(), human(d.image.len() as u64), human(need.saturating_sub(d.image.base))]), RED);
        ui.add_space(4.0);
    }
}

fn map_view(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let Some(i) = app.maps.selected.filter(|i| *i < app.maps.defs.len()) else {
        ui.label(RichText::new(t("เลือกแมปทางซ้าย")).color(MUTED));
        return;
    };
    let def = app.maps.defs[i].clone();
    let is_tune = app.maps.tune.is_some();
    ui.horizontal(|ui| {
        ui.label(RichText::new(&def.name).size(17.0).strong());
        if !def.units.is_empty() {
            chip(ui, &def.units, MUTED);
        }
        if is_tune {
            if def.source != def.name {
                chip(ui, &def.source, MUTED);
            }
            if let Some((a, b)) = def.limits.as_ref().and_then(|l| Some((l.min?, l.max?))) {
                chip(ui, &tf("ใส่ได้ {0} ถึง {1}", &[fmt_num(a, 2), fmt_num(b, 2)]), MUTED);
            }
        } else {
            chip(ui, &format!("0x{:X} · {} · {}", def.address, def.cell.name(), if def.big_endian { "BE" } else { "LE" }), MUTED);
        }
        if !def.conversion.valid() {
            chip(ui, t("สูตรนี้ยังไม่รองรับ แสดงค่าดิบ"), AMBER);
        } else if def.conversion.factor_offset().is_none() {
            chip(ui, t("แก้ไม่ได้ (สูตรไม่ใช่เส้นตรง)"), AMBER);
        }
        if pro && !is_tune {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t("ลบนิยาม")).clicked() {
                    app.maps.defs.remove(i);
                    app.maps.selected = None;
                    let _ = app.maps.save_set();
                }
                if ui.small_button(t("แก้นิยาม")).clicked() {
                    app.maps.draft = Some(draft_from(&def, Some(i)));
                }
            });
        }
    });
    if app.maps.selected.is_none() {
        return;
    }
    if is_tune {
        let h = tune_help(&def.source);
        if !h.is_empty() {
            ui.label(RichText::new(h).color(MUTED));
        }
    } else if !def.description.is_empty() {
        ui.label(RichText::new(&def.description).color(MUTED));
    }
    let Some(doc) = &app.doc else {
        note(ui, t("เปิดไฟล์ ECU ก่อน (ไฟล์ต้องเป็นเลขซอฟต์แวร์เดียวกับที่นิยามนี้ทำไว้ ไม่อย่างนั้นค่าที่เห็นจะผิด)"), MUTED);
        return;
    };
    let doc = doc.for_maps();
    let img = &doc.image;
    let vals = match def.values(img) {
        Ok(v) => v,
        Err(ecu_maps::Error::OutOfRange(a)) => {
            note(ui, &tf("แมปนี้อยู่ที่ 0x{0} แต่ไฟล์ที่เปิดมีถึงแค่ 0x{1} แปลว่านิยามกับไฟล์เป็นคนละรุ่นกัน", &[format!("{a:X}"), format!("{:X}", img.end().saturating_sub(1))]), RED);
            return;
        }
        Err(e) => {
            note(ui, &tf("อ่านแมปนี้จากไฟล์ไม่ได้: {0}", &[e.to_string()]), RED);
            return;
        }
    };
    let xs = def.axis(img, true);
    let ys = def.axis(img, false);
    let flat: Vec<f64> = vals.iter().flatten().copied().filter(|v| v.is_finite()).collect();
    let (lo, hi) = (flat.iter().copied().fold(f64::INFINITY, f64::min), flat.iter().copied().fold(f64::NEG_INFINITY, f64::max));

    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.maps.view, View::Table, t("ตาราง"));
        if def.cells() > 1 {
            ui.selectable_value(&mut app.maps.view, View::Graph, t("กราฟ 2D"));
            if def.rows > 1 && def.cols > 1 {
                ui.selectable_value(&mut app.maps.view, View::Surface, t("3D"));
            }
        }
        ui.selectable_value(&mut app.maps.view, View::Compare, t("เทียบกับไฟล์ B"));
        ui.separator();
        if pro && !is_tune {
            ui.checkbox(&mut app.maps.raw, t("ค่าดิบ"));
        }
        ui.label(RichText::new(format!("{} {} · {} {}", t("ต่ำสุด"), fmt_num(lo, def.decimals), t("สูงสุด"), fmt_num(hi, def.decimals))).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(t("ส่งออก CSV")).clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{}.csv", def.name.replace(['/', '\\', ':'], "_"))).save_file() {
                    let _ = map::to_csv(&def, img).map(|s| std::fs::write(p, s));
                }
            }
        });
    });
    ui.add_space(4.0);
    match app.maps.view {
        View::Table => table(app, ui, &def, &vals, &xs, &ys, (lo, hi)),
        View::Graph => graph(ui, &def, &vals, &xs, &ys),
        View::Surface => surface(app, ui, &vals, (lo, hi)),
        View::Compare => compare(app, ui, &def, &xs, &ys),
    }
}

#[allow(clippy::too_many_arguments)]
fn table(app: &mut App, ui: &mut egui::Ui, def: &MapDef, vals: &[Vec<f64>], xs: &[f64], ys: &[f64], (lo, hi): (f64, f64)) {
    let pro = app.pro();
    let st = &mut app.maps;
    let is_tune = st.tune.is_some();
    let Some(doc) = app.doc.as_mut().map(|d| d.for_maps_mut()) else { return };
    let editable = pro && def.conversion.factor_offset().is_some();
    let range = (hi - lo).max(1e-12);
    let mut clicked: Option<(usize, usize, bool)> = None;
    let raw_vals: Option<Vec<Vec<f64>>> = (st.raw && !is_tune).then(|| (0..def.rows).map(|r| (0..def.cols).map(|c| def.raw(&doc.image, r, c).unwrap_or(f64::NAN)).collect()).collect());
    let cell_w = 58.0;
    egui::ScrollArea::both().id_salt("maptable").max_height(ui.available_height() - if editable { 70.0 } else { 26.0 }).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("mapgrid").spacing([2.0, 2.0]).show(ui, |ui| {
            if def.cols > 1 || def.rows > 1 {
                ui.label(RichText::new(format!("{} \\ {}", def.y.units, def.x.units)).size(11.0).color(MUTED));
                for x in xs {
                    ui.add_sized([cell_w, 18.0], egui::Label::new(RichText::new(fmt_num(*x, 2)).size(12.0).strong().color(ACCENT)));
                }
                ui.end_row();
            }
            for (r, row) in vals.iter().enumerate() {
                if def.cols > 1 || def.rows > 1 {
                    ui.add_sized([cell_w, 22.0], egui::Label::new(RichText::new(fmt_num(ys[r], 2)).size(12.0).strong().color(ACCENT)));
                }
                for (c, v) in row.iter().enumerate() {
                    let shown = raw_vals.as_ref().map(|rv| rv[r][c]).unwrap_or(*v);
                    let f = (v - lo) / range;
                    let selected = st.sel.is_some_and(|(r0, c0, r1, c1)| (r0.min(r1)..=r0.max(r1)).contains(&r) && (c0.min(c1)..=c0.max(c1)).contains(&c));
                    let off = def.cell_offset(&doc.image, r, c).unwrap_or(0);
                    let changed = (0..def.cell.size()).any(|k| doc.original.get(off + k) != doc.image.data.get(off + k));
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, 22.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(rect, 3.0, heat(f).linear_multiply(0.75));
                    if selected {
                        p.rect_stroke(rect, 3.0, Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
                    }
                    if changed {
                        p.circle_filled(rect.right_top() + Vec2::new(-5.0, 5.0), 3.0, AMBER);
                    }
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, fmt_num(shown, if raw_vals.is_some() { 0 } else { def.decimals }), egui::FontId::monospace(12.0), Color32::WHITE);
                    if resp.clicked() {
                        clicked = Some((r, c, ui.input(|i| i.modifiers.shift)));
                    }
                    resp.on_hover_text(format!("{} = {}\nX = {}\nY = {}", t("ค่า"), fmt_num(*v, def.decimals + 2), fmt_num(xs.get(c).copied().unwrap_or(0.0), 2), fmt_num(ys.get(r).copied().unwrap_or(0.0), 2)));
                }
                ui.end_row();
            }
        });
    });
    if let Some((r, c, shift)) = clicked {
        st.sel = match (shift, st.sel) {
            (true, Some((r0, c0, _, _))) => Some((r0, c0, r, c)),
            _ => Some((r, c, r, c)),
        };
        if let Some((r0, c0, r1, c1)) = st.sel {
            if r0 == r1 && c0 == c1 {
                st.value = fmt_num(vals[r][c], def.decimals + 2);
            }
        }
    }
    if !pro {
        ui.label(RichText::new(t("โหมดมือใหม่ดูได้อย่างเดียว เปิดโหมดมืออาชีพ (มุมขวาบน) เพื่อแก้ค่า")).color(MUTED));
        return;
    }
    if !editable {
        if pro && def.conversion.factor_offset().is_none() {
            ui.label(RichText::new(t("แมปนี้แก้ไม่ได้เพราะสูตรแปลงค่าย้อนกลับไม่ได้")).color(MUTED));
        }
        return;
    }
    let Some((r0, c0, r1, c1)) = st.sel else {
        ui.label(RichText::new(t("คลิกช่องเพื่อเลือก กด Shift ค้างแล้วคลิกอีกช่องเพื่อเลือกเป็นกรอบ")).color(MUTED));
        return;
    };
    let cells: Vec<(usize, usize)> = (r0.min(r1)..=r0.max(r1)).flat_map(|r| (c0.min(c1)..=c0.max(c1)).map(move |c| (r, c))).collect();
    let mut op: Option<char> = None;
    ui.horizontal(|ui| {
        ui.label(tf("เลือก {0} ช่อง", &[cells.len().to_string()]));
        ui.add(egui::TextEdit::singleline(&mut st.value).desired_width(90.0));
        if ui.button(t("ตั้งค่าเป็น")).clicked() {
            op = Some('=');
        }
        if ui.button(t("+ บวก")).clicked() {
            op = Some('+');
        }
        if ui.button(t("− ลบ")).clicked() {
            op = Some('-');
        }
        if ui.button(t("× เปอร์เซ็นต์")).on_hover_text(t("เช่น 5 = เพิ่ม 5%, -3 = ลด 3%")).clicked() {
            op = Some('%');
        }
        if ui.add_enabled(!doc.undo.is_empty(), egui::Button::new(t("↶ ย้อน"))).clicked() {
            doc.do_undo();
        }
        if ui.add_enabled(!doc.redo.is_empty(), egui::Button::new(t("↷ ทำซ้ำ"))).clicked() {
            doc.do_redo();
        }
    });
    let Some(op) = op else { return };
    let Ok(x) = st.value.trim().replace(',', ".").parse::<f64>() else {
        app.toast(t("ใส่ตัวเลขก่อน"), false);
        return;
    };
    let offs: Vec<usize> = cells.iter().filter_map(|(r, c)| def.cell_offset(&doc.image, *r, *c).ok()).collect();
    let (Some(a), Some(b)) = (offs.iter().min().copied(), offs.iter().max().map(|o| o + def.cell.size())) else { return };
    let before = doc.image.data[a..b].to_vec();
    for (r, c) in &cells {
        let v = vals[*r][*c];
        let nv = match op {
            '=' => x,
            '+' => v + x,
            '-' => v - x,
            _ => v * (1.0 + x / 100.0),
        };
        let _ = def.set(&mut doc.image, *r, *c, nv);
    }
    let after = doc.image.data[a..b].to_vec();
    if before != after {
        doc.push(Edit { offset: a, old: before, new: after });
    }
}

fn graph(ui: &mut egui::Ui, def: &MapDef, vals: &[Vec<f64>], xs: &[f64], ys: &[f64]) {
    use egui_plot::{Legend, Line, Plot, PlotPoints};
    let palette = [ACCENT, ORANGE, BLUE, GREEN, AMBER, RED, Color32::from_rgb(192, 132, 252), Color32::from_rgb(244, 114, 182)];
    Plot::new("map2d").legend(Legend::default()).x_axis_label(def.x.units.clone()).y_axis_label(def.units.clone()).show(ui, |p| {
        if def.rows == 1 || def.cols == 1 {
            let (axis, line): (Vec<f64>, Vec<f64>) = if def.rows == 1 { (xs.to_vec(), vals[0].clone()) } else { (ys.to_vec(), vals.iter().map(|r| r[0]).collect()) };
            p.line(Line::new(def.name.clone(), PlotPoints::from_iter(axis.iter().zip(line).map(|(a, b)| [*a, b]))).color(ACCENT).width(2.0));
            return;
        }
        for (r, row) in vals.iter().enumerate() {
            let pts: PlotPoints = xs.iter().zip(row).map(|(x, v)| [*x, *v]).collect();
            p.line(Line::new(format!("{} {}", fmt_num(ys[r], 2), def.y.units), pts).color(palette[r % palette.len()]).width(1.5));
        }
    });
}

fn surface(app: &mut App, ui: &mut egui::Ui, vals: &[Vec<f64>], (lo, hi): (f64, f64)) {
    let st = &mut app.maps;
    if st.pitch == 0.0 && st.yaw == 0.0 {
        st.yaw = 0.7;
        st.pitch = 0.55;
    }
    ui.label(RichText::new(t("ลากเมาส์เพื่อหมุน")).size(12.0).color(MUTED));
    let size = ui.available_size().min(Vec2::new(900.0, 560.0)).max(Vec2::new(300.0, 260.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::drag());
    if resp.dragged() {
        let d = resp.drag_delta();
        st.yaw += d.x * 0.01;
        st.pitch = (st.pitch + d.y * 0.01).clamp(0.05, 1.45);
    }
    let rows = vals.len();
    let cols = vals[0].len();
    let range = (hi - lo).max(1e-12);
    let (cy, sy, cp, sp) = (st.yaw.cos(), st.yaw.sin(), st.pitch.cos(), st.pitch.sin());
    // point in a unit cube → screen position and depth (bigger = farther)
    let proj = |c: f32, r: f32, v: f64| -> (Pos2, f32) {
        let x = c / (cols - 1).max(1) as f32 - 0.5;
        let y = r / (rows - 1).max(1) as f32 - 0.5;
        let z = ((v - lo) / range) as f32 * 0.7 - 0.35;
        let x1 = x * cy - y * sy;
        let y1 = x * sy + y * cy;
        // tilt: pitch 0 looks from the side, pitch π/2 from the top
        let depth = y1 * cp - z * sp;
        let up = y1 * sp + z * cp;
        let s = rect.width().min(rect.height() * 1.3) * 0.5;
        (Pos2::new(rect.center().x + x1 * s, rect.center().y - up * s), depth)
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, Color32::from_rgb(12, 14, 19));
    let mut quads: Vec<(f32, Vec<Pos2>, Color32)> = vec![];
    for r in 0..rows.saturating_sub(1) {
        for c in 0..cols.saturating_sub(1) {
            let corners = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)];
            let mut pts = vec![];
            let mut depth = 0.0;
            let mut avg = 0.0;
            for (cc, rr) in corners {
                let v = vals[rr][cc];
                let (p, dpt) = proj(cc as f32, rr as f32, v);
                pts.push(p);
                depth += dpt;
                avg += v;
            }
            quads.push((depth, pts, heat((avg / 4.0 - lo) / range)));
        }
    }
    quads.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, pts, col) in quads {
        // two triangles: a steep quad is not convex, which draws long spikes as one polygon
        let mut mesh = egui::Mesh::default();
        for p in &pts {
            mesh.colored_vertex(*p, col);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
        for k in 0..4 {
            painter.line_segment([pts[k], pts[(k + 1) % 4]], Stroke::new(0.6, Color32::from_black_alpha(140)));
        }
    }
}

fn compare(app: &mut App, ui: &mut egui::Ui, def: &MapDef, xs: &[f64], ys: &[f64]) {
    let (Some(a), Some(b)) = (&app.doc, &app.cmp) else {
        note(ui, t("ยังไม่มีไฟล์เทียบ (B): เปิดได้ที่ File Studio › เปิดไฟล์เทียบ หรือที่คลังไฟล์"), MUTED);
        return;
    };
    let diff = match map::compare(def, &a.for_maps().image, &like(a, b)) {
        Ok(d) if d.iter().flatten().any(|v| v.is_nan()) => {
            note(ui, t("ไฟล์ B ไม่มีแมปนี้ หรือมีขนาดไม่เท่ากัน"), AMBER);
            return;
        }
        Ok(d) => d,
        Err(e) => {
            note(ui, &tf("อ่านแมปนี้จากไฟล์ B ไม่ได้: {0}", &[e.to_string()]), RED);
            return;
        }
    };
    let maxabs = diff.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
    ui.label(RichText::new(tf("ค่าในช่อง = A − B (A: {0}, B: {1}) · สีแดง = A สูงกว่า · สีน้ำเงิน = A ต่ำกว่า", &[a.name.clone(), b.name.clone()])).color(MUTED));
    if maxabs == 0.0 {
        note(ui, t("✓ แมปนี้เหมือนกันทั้งสองไฟล์"), GREEN);
        return;
    }
    egui::ScrollArea::both().id_salt("mapcmp").auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("cmpgrid").spacing([2.0, 2.0]).show(ui, |ui| {
            ui.label("");
            for x in xs {
                ui.add_sized([58.0, 18.0], egui::Label::new(RichText::new(fmt_num(*x, 2)).size(12.0).strong().color(ACCENT)));
            }
            ui.end_row();
            for (r, row) in diff.iter().enumerate() {
                ui.add_sized([58.0, 22.0], egui::Label::new(RichText::new(fmt_num(ys[r], 2)).size(12.0).strong().color(ACCENT)));
                for v in row {
                    // A − B: the stored diff is B − A
                    let d = -v;
                    let k = (d.abs() / maxabs) as f32;
                    let col = if d > 0.0 { RED.linear_multiply(0.25 + 0.6 * k) } else if d < 0.0 { BLUE.linear_multiply(0.25 + 0.6 * k) } else { PANEL_2 };
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(58.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(rect, 3.0, col);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, if d == 0.0 { "·".into() } else { format!("{:+}", fmt_num(d, def.decimals)) }, egui::FontId::monospace(12.0), Color32::WHITE);
                }
                ui.end_row();
            }
        });
    });
}

// ------------------------------------------------------------------ manual definitions

fn new_draft(base: u64) -> Draft {
    let def = MapDef {
        name: String::new(),
        category: String::new(),
        description: String::new(),
        units: String::new(),
        address: base,
        rows: 8,
        cols: 8,
        cell: CellType::U8,
        big_endian: true,
        row_major: true,
        conversion: Conversion::default(),
        decimals: 1,
        x: Axis::default(),
        y: Axis::default(),
        source: "manual".into(),
        limits: None,
    };
    draft_from(&def, None)
}

fn draft_from(def: &MapDef, edit_index: Option<usize>) -> Draft {
    let axis = |a: &Axis| -> (usize, String, String, CellType, String) {
        match &a.source {
            AxisSource::Index => (0, String::new(), "X".into(), CellType::U8, String::new()),
            AxisSource::Memory { address, cell, conversion, .. } => (1, format!("{address:X}"), conversion.equation.clone(), *cell, String::new()),
            AxisSource::Fixed(v) => (2, String::new(), "X".into(), CellType::U8, v.iter().map(|x| fmt_num(*x, 3)).collect::<Vec<_>>().join(", ")),
        }
    };
    let (xk, xa, xe, xc, xl) = axis(&def.x);
    let (yk, ya, ye, yc, yl) = axis(&def.y);
    Draft { def: def.clone(), address: format!("{:X}", def.address), x_kind: xk, x_addr: xa, x_eq: xe, x_cell: xc, x_list: xl, y_kind: yk, y_addr: ya, y_eq: ye, y_cell: yc, y_list: yl, edit_index }
}

fn build_axis(kind: usize, addr: &str, eq: &str, cell: CellType, list: &str, big: bool, units: &str) -> Result<Axis, String> {
    let source = match kind {
        1 => AxisSource::Memory {
            address: u64::from_str_radix(addr.trim().trim_start_matches("0x"), 16).map_err(|_| t("ที่อยู่แกนต้องเป็นเลขฐานสิบหก").to_string())?,
            cell,
            big_endian: big,
            conversion: Conversion::new(eq),
        },
        2 => AxisSource::Fixed(list.split([',', ';', ' ']).filter(|s| !s.is_empty()).map(|s| s.trim().parse::<f64>().map_err(|_| tf("\"{0}\" ไม่ใช่ตัวเลข", &[s.to_string()]))).collect::<Result<_, _>>()?),
        _ => AxisSource::Index,
    };
    Ok(Axis { name: String::new(), units: units.to_string(), source })
}

fn draft_form(app: &mut App, ui: &mut egui::Ui) {
    let Some(dr) = &mut app.maps.draft else { return };
    let mut done: Option<bool> = None;
    let mut msg = None;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section(ui, if dr.edit_index.is_some() { t("แก้นิยามแมป") } else { t("กำหนดแมปเอง") });
        note(ui, t("ใส่เฉพาะตำแหน่งที่คุณรู้แน่ชัด (จากเอกสาร ไฟล์นิยามที่เชื่อถือได้ หรือการวิเคราะห์ของคุณเอง) นิยามผิดทำให้อ่านค่าผิดและแก้ผิดที่"), AMBER);
        egui::Grid::new("draft").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(t("ชื่อ"));
            ui.add(egui::TextEdit::singleline(&mut dr.def.name).desired_width(220.0));
            ui.label(t("หมวด"));
            ui.add(egui::TextEdit::singleline(&mut dr.def.category).desired_width(180.0));
            ui.end_row();
            ui.label(t("ที่อยู่ (ฐานสิบหก)"));
            ui.add(egui::TextEdit::singleline(&mut dr.address).desired_width(120.0));
            ui.label(t("หน่วย"));
            ui.add(egui::TextEdit::singleline(&mut dr.def.units).desired_width(100.0));
            ui.end_row();
            ui.label(t("แถว × คอลัมน์"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut dr.def.rows).range(1..=256));
                ui.label("×");
                ui.add(egui::DragValue::new(&mut dr.def.cols).range(1..=256));
            });
            ui.label(t("ชนิดข้อมูล"));
            egui::ComboBox::from_id_salt("dcell").selected_text(dr.def.cell.name()).show_ui(ui, |ui| {
                for c in CELL_TYPES {
                    ui.selectable_value(&mut dr.def.cell, c, c.name());
                }
            });
            ui.end_row();
            ui.label(t("ลำดับไบต์"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut dr.def.big_endian, true, "Big-endian (Motorola)");
                ui.selectable_value(&mut dr.def.big_endian, false, "Little-endian (Intel)");
            });
            ui.label(t("เรียงข้อมูล"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut dr.def.row_major, true, t("ทีละแถว"));
                ui.selectable_value(&mut dr.def.row_major, false, t("ทีละคอลัมน์"));
            });
            ui.end_row();
            ui.label(t("สูตรแปลงค่า"));
            let mut eq = dr.def.conversion.equation.clone();
            if ui.add(egui::TextEdit::singleline(&mut eq).hint_text("X*0.75-40").desired_width(160.0)).changed() {
                dr.def.conversion = Conversion::new(&eq);
            }
            ui.label(t("ทศนิยม"));
            ui.add(egui::DragValue::new(&mut dr.def.decimals).range(0..=6));
            ui.end_row();
            for (label, kind, addr, eq, cell, list, id) in [
                (t("แกน X (คอลัมน์)"), &mut dr.x_kind, &mut dr.x_addr, &mut dr.x_eq, &mut dr.x_cell, &mut dr.x_list, "x"),
                (t("แกน Y (แถว)"), &mut dr.y_kind, &mut dr.y_addr, &mut dr.y_eq, &mut dr.y_cell, &mut dr.y_list, "y"),
            ] {
                ui.label(label);
                ui.horizontal(|ui| {
                    ui.selectable_value(kind, 0, t("เลขลำดับ"));
                    ui.selectable_value(kind, 1, t("อ่านจากไฟล์"));
                    ui.selectable_value(kind, 2, t("กำหนดค่าเอง"));
                });
                match *kind {
                    1 => {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(addr).hint_text(t("ที่อยู่")).desired_width(90.0));
                            egui::ComboBox::from_id_salt(format!("ac{id}")).selected_text(cell.name()).width(130.0).show_ui(ui, |ui| {
                                for c in CELL_TYPES {
                                    ui.selectable_value(cell, c, c.name());
                                }
                            });
                            ui.add(egui::TextEdit::singleline(eq).hint_text("X").desired_width(80.0));
                        });
                    }
                    2 => {
                        ui.add(egui::TextEdit::singleline(list).hint_text("500, 1000, 1500").desired_width(260.0));
                    }
                    _ => {
                        ui.label("");
                    }
                }
                ui.label("");
                ui.end_row();
            }
        });
        if !dr.def.conversion.valid() {
            ui.label(RichText::new(t("สูตรใช้ได้เฉพาะตัวเลข X + − × ÷ ^ และวงเล็บ")).color(AMBER));
        }
        ui.horizontal(|ui| {
            if primary(ui, t("บันทึกนิยาม"), !dr.def.name.trim().is_empty() && dr.def.conversion.valid()) {
                done = Some(true);
            }
            if ui.button(t("ยกเลิก")).clicked() {
                done = Some(false);
            }
        });
    });
    match done {
        Some(true) => {
            let dr = app.maps.draft.clone().unwrap();
            let build = || -> Result<MapDef, String> {
                let mut d = dr.def.clone();
                d.address = u64::from_str_radix(dr.address.trim().trim_start_matches("0x"), 16).map_err(|_| t("ที่อยู่ต้องเป็นเลขฐานสิบหก").to_string())?;
                d.x = build_axis(dr.x_kind, &dr.x_addr, &dr.x_eq, dr.x_cell, &dr.x_list, d.big_endian, "")?;
                d.y = build_axis(dr.y_kind, &dr.y_addr, &dr.y_eq, dr.y_cell, &dr.y_list, d.big_endian, "")?;
                d.source = "manual".into();
                Ok(d)
            };
            match build() {
                Ok(d) => {
                    if let Some(doc) = &app.doc {
                        if let Err(e) = d.check(&doc.image) {
                            msg = Some((tf("นิยามนี้อ่านจากไฟล์ที่เปิดไม่ได้: {0}", &[e.to_string()]), false));
                        }
                    }
                    if msg.is_none() {
                        match dr.edit_index {
                            Some(i) if i < app.maps.defs.len() => app.maps.defs[i] = d,
                            _ => {
                                app.maps.defs.push(d);
                                app.maps.selected = Some(app.maps.defs.len() - 1);
                            }
                        }
                        if app.maps.set_name.is_empty() {
                            app.maps.set_name = t("แมปที่กำหนดเอง").into();
                        }
                        let _ = app.maps.save_set();
                        app.maps.draft = None;
                        msg = Some((t("บันทึกนิยามแล้ว").into(), true));
                    }
                }
                Err(e) => msg = Some((e, false)),
            }
        }
        Some(false) => app.maps.draft = None,
        None => {}
    }
    if let Some((m, g)) = msg {
        app.toast(m, g);
    }
}

/// Unused import guard for Image in docs.
#[allow(dead_code)]
fn _img(_: &Image) {}

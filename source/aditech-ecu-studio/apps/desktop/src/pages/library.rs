//! The library: stock (original) files, backups, versions, and ECU details. Packs to share.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, RichText};
use ecu_core::Format;
use ecu_library::{FileEntry, Kind};

use crate::doc::Doc;
use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::*;
use crate::{App, Page};

#[derive(Default)]
pub struct State {
    pub selected: Option<FileEntry>,
    pub pending_import: Option<PathBuf>,
    filter: String,
    kind: Option<Kind>,
    checked: BTreeSet<i64>,
}

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Stock => t("ต้นฉบับ (stock)"),
        Kind::Backup => t("สำรองก่อนแก้"),
        Kind::Version => t("เวอร์ชันที่แก้"),
    }
}

fn kind_color(k: Kind) -> eframe::egui::Color32 {
    match k {
        Kind::Stock => GREEN,
        Kind::Backup => BLUE,
        Kind::Version => ORANGE,
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    help(ui, pro, t("คลังเก็บไฟล์ไว้ในเครื่องแบบห้ามแก้ ไฟล์ \"ต้นฉบับ\" คือไฟล์จากโรงงานที่คุณยืนยันเอง ใช้จูนกลับเดิมได้เสมอ เมื่อเปิดไฟล์ใด ๆ โปรแกรมจะบอกว่าตรงหรือใกล้เคียงกับต้นฉบับตัวไหน"));
    if let Some(p) = app.library.pending_import.take() {
        if let Ok(lib) = &app.lib {
            let r = lib.import_pack(&p);
            match r {
                Ok((a, s)) => app.toast(tf("นำเข้าแพ็กแล้ว: เพิ่ม {0} ไฟล์ มีอยู่แล้ว {1} ไฟล์", &[a.to_string(), s.to_string()]), true),
                Err(e) => app.toast(e.to_string(), false),
            }
        }
    }
    let Ok(lib) = &app.lib else {
        note(ui, t("เปิดคลังไม่ได้ ดูที่หน้าตั้งค่า"), RED);
        return;
    };
    let files = lib.files().unwrap_or_default();
    let vehicles = lib.vehicles().unwrap_or_default();
    let projects = lib.projects().unwrap_or_default();
    let st = &mut app.library;
    let mut msg: Option<(String, bool)> = None;
    let mut open: Option<(Doc, bool)> = None;
    let mut confirm = None;

    ui.horizontal_wrapped(|ui| {
        if ui.button(t("📥 นำเข้าแพ็ก")).clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("Aditech ECU pack", &["ecupack"]).pick_file() {
                st.pending_import = Some(p);
            }
        }
        if ui.add_enabled(!st.checked.is_empty(), egui::Button::new(tf("📦 ส่งออกแพ็ก ({0})", &[st.checked.len().to_string()]))).on_hover_text(t("รวมไฟล์ที่ติ๊กไว้เป็นไฟล์ .ecupack ไว้แชร์กับร้านหรือเพื่อน เฉพาะไฟล์ที่คุณมีสิทธิ์แชร์")).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name("library.ecupack").add_filter("Aditech ECU pack", &["ecupack"]).save_file() {
                let ids: Vec<i64> = st.checked.iter().copied().collect();
                msg = Some(match lib.export_pack(&ids, &p) {
                    Ok(n) => (tf("ส่งออก {0} ไฟล์แล้ว", &[n.to_string()]), true),
                    Err(e) => (e.to_string(), false),
                });
            }
        }
        if ui.button(t("➕ เพิ่มไฟล์ต้นฉบับ")).on_hover_text(t("เพิ่มไฟล์ที่คุณแน่ใจว่าเป็นไฟล์เดิมจากโรงงาน")).clicked() {
            if let Some(p) = pick_ecu_file() {
                match Doc::open(&p) {
                    Ok(d) => {
                        let e = FileEntry::new(Kind::Stock, &d.name);
                        msg = Some(match lib.add(&d.contents(), e) {
                            Ok(e) => {
                                st.selected = Some(e);
                                (t("เพิ่มเป็นไฟล์ต้นฉบับแล้ว กรอกข้อมูลรถและ ECU ด้านขวา").to_string(), true)
                            }
                            Err(e) => (e.to_string(), false),
                        });
                    }
                    Err(e) => msg = Some((e, false)),
                }
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.filter).hint_text(t("ค้นหา ชื่อ เลขซอฟต์แวร์ ECU รถ")).desired_width(280.0));
        for (k, label) in [(None, t("ทั้งหมด")), (Some(Kind::Stock), kind_name(Kind::Stock)), (Some(Kind::Backup), kind_name(Kind::Backup)), (Some(Kind::Version), kind_name(Kind::Version))] {
            ui.selectable_value(&mut st.kind, k, label);
        }
    });
    ui.add_space(6.0);
    let q = st.filter.to_lowercase();
    let shown: Vec<&FileEntry> = files
        .iter()
        .filter(|f| st.kind.is_none_or(|k| f.kind == k))
        .filter(|f| {
            q.is_empty() || {
                let veh = f.vehicle_id.and_then(|id| vehicles.iter().find(|v| v.id == id)).map(crate::pages::garage::vehicle_name).unwrap_or_default();
                format!("{} {} {} {} {} {} {} {}", f.name, f.ecu_maker, f.ecu_model, f.hw_number, f.sw_number, f.notes, veh, f.sha256).to_lowercase().contains(&q)
            }
        })
        .collect();

    ui.columns(2, |cols| {
        card().show(&mut cols[0], |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tf("{0} ไฟล์", &[shown.len().to_string()])).color(MUTED));
            egui::ScrollArea::vertical().id_salt("libfiles").auto_shrink([false, false]).show(ui, |ui| {
                if files.is_empty() {
                    ui.label(RichText::new(t("คลังยังว่าง: เปิดไฟล์ใน File Studio (โปรแกรมสำรองให้อัตโนมัติ) หรือกด \"เพิ่มไฟล์ต้นฉบับ\"")).color(MUTED));
                }
                egui::Grid::new("libgrid").striped(true).num_columns(5).spacing([10.0, 6.0]).show(ui, |ui| {
                    for f in &shown {
                        let mut c = st.checked.contains(&f.id);
                        if ui.checkbox(&mut c, "").changed() {
                            if c {
                                st.checked.insert(f.id);
                            } else {
                                st.checked.remove(&f.id);
                            }
                        }
                        chip(ui, kind_name(f.kind), kind_color(f.kind));
                        let on = st.selected.as_ref().is_some_and(|s| s.id == f.id);
                        let short: String = if f.name.chars().count() > 34 { format!("{}…", f.name.chars().take(33).collect::<String>()) } else { f.name.clone() };
                        if ui.selectable_label(on, short).on_hover_text(&f.name).clicked() {
                            st.selected = Some((*f).clone());
                        }
                        let ecu: String = format!("{} {}", f.ecu_maker, f.sw_number).trim().chars().take(22).collect();
                        ui.label(RichText::new(ecu).color(MUTED));
                        ui.label(RichText::new(human(f.size)).color(MUTED));
                        ui.end_row();
                    }
                });
            });
        });
        card().show(&mut cols[1], |ui| {
            ui.set_width(ui.available_width());
            let Some(e) = &mut st.selected else {
                ui.label(RichText::new(t("เลือกไฟล์ทางซ้ายเพื่อดูและแก้ข้อมูล")).color(MUTED));
                return;
            };
            egui::ScrollArea::vertical().id_salt("libedit").show(ui, |ui| {
                egui::Grid::new("libform").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(t("ประเภท"));
                    ui.horizontal(|ui| {
                        for k in [Kind::Stock, Kind::Backup, Kind::Version] {
                            ui.selectable_value(&mut e.kind, k, kind_name(k));
                        }
                    });
                    ui.end_row();
                    ui.label(t("ชื่อ"));
                    ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label(t("รถ"));
                    let cur = e.vehicle_id.and_then(|id| vehicles.iter().find(|v| v.id == id)).map(crate::pages::garage::vehicle_name).unwrap_or_else(|| t("(ไม่ระบุ)").into());
                    egui::ComboBox::from_id_salt("lib_veh").selected_text(cur).width(240.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.vehicle_id, None, t("(ไม่ระบุ)"));
                        for v in &vehicles {
                            ui.selectable_value(&mut e.vehicle_id, Some(v.id), crate::pages::garage::vehicle_name(v));
                        }
                    });
                    ui.end_row();
                    ui.label(t("งาน"));
                    let cur = e.project_id.and_then(|id| projects.iter().find(|p| p.id == id)).map(|p| p.name.clone()).unwrap_or_else(|| t("(ไม่ระบุ)").into());
                    egui::ComboBox::from_id_salt("lib_proj").selected_text(cur).width(240.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.project_id, None, t("(ไม่ระบุ)"));
                        for p in &projects {
                            ui.selectable_value(&mut e.project_id, Some(p.id), &p.name);
                        }
                    });
                    ui.end_row();
                    for (label, field, hint) in [
                        (t("ผู้ผลิตกล่อง"), &mut e.ecu_maker, "Bosch, Denso, Continental…"),
                        (t("รุ่นกล่อง"), &mut e.ecu_model, "EDC17C, MED17…"),
                        (t("เลขฮาร์ดแวร์"), &mut e.hw_number, ""),
                        (t("เลขซอฟต์แวร์"), &mut e.sw_number, ""),
                    ] {
                        ui.label(label);
                        ui.add(egui::TextEdit::singleline(field).hint_text(hint).desired_width(f32::INFINITY));
                        ui.end_row();
                    }
                    ui.label(t("บันทึก"));
                    ui.add(egui::TextEdit::multiline(&mut e.notes).desired_rows(3).desired_width(f32::INFINITY));
                    ui.end_row();
                    kv(ui, t("ขนาด"), &human(e.size));
                    kv(ui, t("รูปแบบเดิม"), &e.format);
                    kv(ui, t("บันทึกเมื่อ"), &e.created);
                    ui.label("SHA-256");
                    mono(ui, &e.sha256);
                    ui.end_row();
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, t("บันทึกข้อมูล"), true) {
                        msg = Some(match lib.update_info(e) {
                            Ok(()) => (t("บันทึกแล้ว").to_string(), true),
                            Err(err) => (err.to_string(), false),
                        });
                    }
                    if ui.button(t("🧾 เปิดใน File Studio")).clicked() {
                        match lib.load(e) {
                            Ok(img) => open = Some((Doc::from_image(&e.name, img), false)),
                            Err(err) => msg = Some((err.to_string(), false)),
                        }
                    }
                    if ui.button(t("⇄ ใช้เป็นไฟล์เทียบ")).clicked() {
                        match lib.load(e) {
                            Ok(img) => open = Some((Doc::from_image(&e.name, img), true)),
                            Err(err) => msg = Some((err.to_string(), false)),
                        }
                    }
                    ui.menu_button(t("💾 ส่งออกเป็นไฟล์"), |ui| {
                        for f in [Format::Bin, Format::IntelHex, Format::SRecord] {
                            if ui.button(f.name()).clicked() {
                                ui.close();
                                if let (Ok(img), Some(p)) = (lib.load(e), rfd::FileDialog::new().set_file_name(format!("{}.{}", e.name.trim_end_matches(".bin"), f.extension())).save_file()) {
                                    msg = Some(match std::fs::write(&p, img.to_format(f)) {
                                        Ok(()) => (tf("บันทึก {0} แล้ว", &[p.display().to_string()]), true),
                                        Err(err) => (err.to_string(), false),
                                    });
                                }
                            }
                        }
                    });
                    if ui.button(t("🗑 ลบ")).clicked() {
                        confirm = Some(Confirm { title: t("ลบไฟล์นี้ออกจากคลัง?").into(), body: tf("\"{0}\" จะถูกลบออกจากคลัง ไฟล์ต้นฉบับบนเครื่องของคุณ (ถ้ามี) ไม่ถูกแตะต้อง", &[e.name.clone()]), yes: t("ลบ").into(), danger: true, action: Action::DeleteFile(e.id) });
                    }
                });
                if e.kind == Kind::Stock {
                    ui.add_space(6.0);
                    note(ui, t("ไฟล์ต้นฉบับใช้เทียบและจูนกลับเดิม โปรดตรวจว่าเป็นไฟล์เดิมจากกล่องคันนี้จริง (เลขซอฟต์แวร์ตรงกัน) ก่อนนำไปเขียนกลับ"), AMBER);
                }
            });
        });
    });
    if let Some((d, cmp)) = open {
        if cmp {
            app.cmp = Some(d);
            app.studio.diff = None;
            app.toast(t("ตั้งเป็นไฟล์เทียบแล้ว ดูได้ที่ File Studio › เปรียบเทียบ"), true);
        } else {
            let mut d = d;
            if let Ok(lib) = &app.lib {
                d.identify(lib);
            }
            app.doc = Some(d);
            app.studio.reset();
            app.page = Page::Studio;
        }
    }
    if let Some(c) = confirm {
        app.confirm = Some(c);
    }
    if let Some((m, g)) = msg {
        app.toast(m, g);
    }
}

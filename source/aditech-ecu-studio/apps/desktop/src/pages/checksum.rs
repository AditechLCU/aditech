//! Checksums the user describes (algorithm, range, where it is stored). Nothing is guessed.

use eframe::egui::{self, RichText};
use ecu_core::checksum::{self, Algorithm, Finish, Outcome, Spec, ALGORITHMS};

use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::*;
use crate::App;

pub struct State {
    pub specs: Vec<Spec>,
    form: Form,
    calc_start: String,
    calc_end: String,
}

struct Form {
    name: String,
    alg: Algorithm,
    start: String,
    end: String,
    store: String,
    big: bool,
    finish: Finish,
    skip: bool,
}

impl Default for State {
    fn default() -> Self {
        let specs = std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        State {
            specs,
            form: Form { name: String::new(), alg: Algorithm::Sum16Be, start: String::new(), end: String::new(), store: String::new(), big: true, finish: Finish::None, skip: true },
            calc_start: String::new(),
            calc_end: String::new(),
        }
    }
}

fn path() -> std::path::PathBuf {
    crate::settings::data_dir().join("checksums.json")
}

fn save(specs: &[Spec]) {
    let _ = std::fs::create_dir_all(crate::settings::data_dir());
    let _ = std::fs::write(path(), serde_json::to_string_pretty(specs).unwrap_or_default());
}

fn hexnum(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).ok()
}

fn finish_name(f: Finish) -> &'static str {
    match f {
        Finish::None => t("ไม่แปลง"),
        Finish::OnesComplement => t("กลับบิต (NOT)"),
        Finish::TwosComplement => t("ติดลบ (ให้ผลรวมเป็น 0)"),
    }
}

pub fn fix(app: &mut App, i: usize) {
    let Some(spec) = app.checksum.specs.get(i).cloned() else { return };
    let Some(d) = &mut app.doc else { return };
    let mut tmp = d.image.clone();
    match checksum::fix(&mut tmp, &spec) {
        Ok(v) => {
            let off = d.image.offset_of(spec.store_at).unwrap_or(0);
            let w = spec.algorithm.width();
            let bytes = tmp.data[off..off + w].to_vec();
            d.write(off, &bytes);
            if let Ok(lib) = &app.lib {
                let _ = lib.log("checksum written", &format!("{} = {v:#X} at {:#X} in {}", spec.name, spec.store_at, d.name));
            }
            app.toast(tf("เขียนค่า checksum {0} แล้ว (ย้อนได้ด้วยปุ่มย้อน)", &[format!("{v:#X}")]), true);
        }
        Err(e) => app.toast(e.to_string(), false),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    note(ui, t("โปรแกรมไม่มี checksum เฉพาะยี่ห้อในตัว เพราะส่วนใหญ่ไม่มีเอกสารเปิด และค่าที่ผิดทำให้กล่องไม่ยอมทำงาน ที่นี่คำนวณได้เฉพาะแบบมาตรฐานที่คุณระบุตำแหน่งเองเท่านั้น ถ้าไม่รู้ว่ากล่องใช้แบบไหน อย่าเขียนค่าลงไฟล์"), AMBER);
    if app.maps.skipped.iter().any(|s| s.contains("checksum")) {
        note(ui, t("ไฟล์นิยาม XDF ที่โหลดอยู่มี checksum แบบปลั๊กอินที่โปรแกรมนี้ตรวจไม่ได้: ถือว่ายังไม่ได้ตรวจ"), RED);
    }
    ui.add_space(6.0);
    let st = &mut app.checksum;
    let Some(d) = &app.doc else {
        note(ui, t("เปิดไฟล์ใน File Studio ก่อน"), MUTED);
        return;
    };
    if d.tune.is_some() {
        note(ui, t("ไฟล์จูน .msq เป็นไฟล์ข้อความ ไม่มี checksum ให้คำนวณ"), MUTED);
        return;
    }
    let mut remove = None;
    let mut confirm = None;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section(ui, t("checksum ที่กำหนดไว้"));
        if st.specs.is_empty() {
            ui.label(RichText::new(t("ยังไม่มี เพิ่มด้านล่าง")).color(MUTED));
        }
        egui::Grid::new("cks").striped(true).num_columns(5).spacing([12.0, 6.0]).show(ui, |ui| {
            for (i, s) in st.specs.iter().enumerate() {
                ui.label(RichText::new(&s.name).strong());
                ui.label(RichText::new(format!("{} · 0x{:X}–0x{:X} → 0x{:X}", s.algorithm.name(), s.start, s.end.saturating_sub(1), s.store_at)).monospace().size(12.0));
                match checksum::check(&d.image, s) {
                    Ok(Outcome::Match { value }) => {
                        chip(ui, &tf("✓ ตรงกัน ({0})", &[format!("{value:#X}")]), GREEN);
                        ui.label("");
                    }
                    Ok(Outcome::Mismatch { stored, computed }) => {
                        chip(ui, &tf("✗ ไม่ตรง: ในไฟล์ {0} คำนวณได้ {1}", &[format!("{stored:#X}"), format!("{computed:#X}")]), RED);
                        if ui.button(t("เขียนค่าที่คำนวณได้")).clicked() {
                            confirm = Some(Confirm {
                                title: t("เขียนค่า checksum ลงไฟล์?").into(),
                                body: tf("จะเขียน {0} ที่ 0x{1} ในหน่วยความจำ (ยังไม่บันทึกเป็นไฟล์) ทำเฉพาะเมื่อแน่ใจว่ากล่องรุ่นนี้ใช้ checksum แบบนี้ที่ตำแหน่งนี้จริง", &[format!("{computed:#X}"), format!("{:X}", s.store_at)]),
                                yes: t("เขียนค่า").into(),
                                danger: true,
                                action: Action::FixChecksum(i),
                            });
                        }
                    }
                    Err(e) => {
                        chip(ui, &e.to_string(), AMBER);
                        ui.label("");
                    }
                }
                if ui.small_button("🗑").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    });
    if let Some(i) = remove {
        st.specs.remove(i);
        save(&st.specs);
    }
    ui.add_space(8.0);
    ui.columns(2, |cols| {
        card().show(&mut cols[0], |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("เพิ่ม checksum"));
            let f = &mut st.form;
            egui::Grid::new("ckform").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(t("ชื่อ"));
                ui.text_edit_singleline(&mut f.name);
                ui.end_row();
                ui.label(t("วิธีคำนวณ"));
                egui::ComboBox::from_id_salt("alg").selected_text(f.alg.name()).width(240.0).show_ui(ui, |ui| {
                    for a in ALGORITHMS {
                        ui.selectable_value(&mut f.alg, a, a.name());
                    }
                });
                ui.end_row();
                for (label, v) in [(t("ที่อยู่เริ่ม (ฐาน 16)"), &mut f.start), (t("ที่อยู่จบ ไม่รวม (ฐาน 16)"), &mut f.end), (t("เก็บค่าไว้ที่ (ฐาน 16)"), &mut f.store)] {
                    ui.label(label);
                    ui.text_edit_singleline(v);
                    ui.end_row();
                }
                ui.label(t("ลำดับไบต์ของค่า"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut f.big, true, "Big-endian");
                    ui.selectable_value(&mut f.big, false, "Little-endian");
                });
                ui.end_row();
                ui.label(t("แปลงผลก่อนเก็บ"));
                ui.horizontal(|ui| {
                    for x in [Finish::None, Finish::OnesComplement, Finish::TwosComplement] {
                        ui.selectable_value(&mut f.finish, x, finish_name(x));
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut f.skip, t("ไม่นับไบต์ของค่าที่เก็บไว้"));
                ui.end_row();
            });
            let parsed = (hexnum(&f.start), hexnum(&f.end), hexnum(&f.store));
            if primary(ui, t("เพิ่ม"), !f.name.trim().is_empty() && parsed.0.is_some() && parsed.1.is_some() && parsed.2.is_some()) {
                st.specs.push(Spec { name: f.name.trim().into(), algorithm: f.alg, start: parsed.0.unwrap(), end: parsed.1.unwrap(), store_at: parsed.2.unwrap(), big_endian: f.big, finish: f.finish, skip_store: f.skip });
                save(&st.specs);
            }
        });
        card().show(&mut cols[1], |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("เครื่องคิด checksum ทุกแบบในช่วงที่เลือก"));
            ui.label(RichText::new(t("ใช้ดูค่าเฉย ๆ ไม่เขียนอะไรลงไฟล์")).size(12.0).color(MUTED));
            ui.horizontal(|ui| {
                ui.label(t("จาก"));
                ui.add(egui::TextEdit::singleline(&mut st.calc_start).hint_text(format!("{:X}", d.image.base)).desired_width(100.0));
                ui.label(t("ถึง (ไม่รวม)"));
                ui.add(egui::TextEdit::singleline(&mut st.calc_end).hint_text(format!("{:X}", d.image.end())).desired_width(100.0));
            });
            let a = hexnum(&st.calc_start).unwrap_or(d.image.base);
            let b = hexnum(&st.calc_end).unwrap_or(d.image.end());
            match (d.image.offset_of(a), (b > a && b <= d.image.end()).then(|| (b - d.image.base) as usize)) {
                (Some(x), Some(y)) => {
                    egui::Grid::new("calc").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
                        for alg in ALGORITHMS {
                            ui.label(alg.name());
                            mono(ui, &format!("0x{:0w$X}", checksum::raw(alg, &d.image.data[x..y]), w = alg.width() * 2));
                            ui.end_row();
                        }
                    });
                }
                _ => {
                    ui.label(RichText::new(t("ช่วงที่อยู่ไม่ถูกต้อง")).color(AMBER));
                }
            }
        });
    });
    if let Some(c) = confirm {
        app.confirm = Some(c);
    }
}

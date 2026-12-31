//! Dyno runs: power and torque against RPM, before/after comparison.

use std::path::Path;

use eframe::egui::{self, Color32, RichText};
use ecu_datalog::dyno::{PowerUnit, Run};
use ecu_datalog::Log;

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::App;

pub struct State {
    pending: Option<Log>,
    rpm: String,
    torque: String,
    power: String,
    unit: PowerUnit,
    shown_unit: PowerUnit,
    pub runs: Vec<Run>,
    pub error: Option<String>,
    source: String,
}

impl Default for State {
    fn default() -> Self {
        State { pending: None, rpm: String::new(), torque: String::new(), power: String::new(), unit: PowerUnit::Ps, shown_unit: PowerUnit::Ps, runs: vec![], error: None, source: String::new() }
    }
}

fn guess(l: &Log, keys: &[&str]) -> String {
    l.channels.iter().find(|c| keys.iter().any(|k| c.name.to_lowercase().contains(k))).map(|c| c.name.clone()).unwrap_or_default()
}

impl State {
    pub fn load(&mut self, p: &Path) {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| e.to_string()).and_then(|t| ecu_datalog::csv::parse(&t, &name).map_err(|e| e.to_string())) {
            Ok(l) => {
                self.rpm = guess(&l, &["rpm", "รอบ", "engine speed"]);
                self.torque = guess(&l, &["torque", "nm", "แรงบิด"]);
                self.power = guess(&l, &["power", "hp", "ps", "kw", "แรงม้า"]);
                self.source = name;
                self.pending = Some(l);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }
}

const COLORS: [Color32; 6] = [MUTED, ACCENT, ORANGE, BLUE, GREEN, AMBER];

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let st = &mut app.dyno;
    help(ui, pro, t("นำเข้าผลวัดจากไดโน (CSV ที่มีคอลัมน์รอบ และแรงบิดหรือแรงม้า) ไฟล์แรกถือเป็น \"ก่อน\" ไฟล์ต่อไปเทียบกับไฟล์แรก ค่าที่ไม่มีในไฟล์จะคำนวณจากอีกค่าและติดป้ายว่า \"คำนวณ\""));
    ui.horizontal(|ui| {
        if primary(ui, t("📂 นำเข้าผลไดโน (CSV)"), true) {
            if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv", "tsv", "txt"]).pick_file() {
                st.load(&p);
            }
        }
        if !st.runs.is_empty() && ui.button(t("ล้างทั้งหมด")).clicked() {
            st.runs.clear();
        }
        ui.label(t("แสดงกำลังเป็น"));
        for u in [PowerUnit::Ps, PowerUnit::Hp, PowerUnit::Kw] {
            ui.selectable_value(&mut st.shown_unit, u, u.name());
        }
    });
    if let Some(e) = &st.error {
        note(ui, e, RED);
    }
    let mut add: Option<Run> = None;
    let mut cancel = false;
    if let Some(l) = &st.pending {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, &tf("เลือกคอลัมน์ของ {0}", &[st.source.clone()]));
            let names: Vec<String> = l.channels.iter().map(|c| c.name.clone()).collect();
            let combo = |ui: &mut egui::Ui, id: &str, v: &mut String, none: bool| {
                egui::ComboBox::from_id_salt(id).selected_text(if v.is_empty() { t("(ไม่มี)").to_string() } else { v.clone() }).width(200.0).show_ui(ui, |ui| {
                    if none {
                        ui.selectable_value(v, String::new(), t("(ไม่มี)"));
                    }
                    for n in &names {
                        ui.selectable_value(v, n.clone(), n);
                    }
                });
            };
            egui::Grid::new("dynocols").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(t("รอบเครื่อง (rpm)"));
                combo(ui, "drpm", &mut st.rpm, false);
                ui.end_row();
                ui.label(t("แรงบิด (N·m)"));
                combo(ui, "dtq", &mut st.torque, true);
                ui.end_row();
                ui.label(t("กำลัง"));
                ui.horizontal(|ui| {
                    combo(ui, "dpw", &mut st.power, true);
                    for u in [PowerUnit::Ps, PowerUnit::Hp, PowerUnit::Kw] {
                        ui.selectable_value(&mut st.unit, u, u.name());
                    }
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                let ok = !st.rpm.is_empty() && (!st.torque.is_empty() || !st.power.is_empty());
                if primary(ui, t("เพิ่มรอบวัดนี้"), ok) {
                    let rpm = l.channel(&st.rpm).map(|c| c.values.clone()).unwrap_or_default();
                    let tq = l.channel(&st.torque).map(|c| c.values.clone());
                    let pw = l.channel(&st.power).map(|c| c.values.clone());
                    match Run::new(&st.source, &rpm, tq.as_deref(), pw.as_deref().map(|p| (p, st.unit))) {
                        Some(r) => add = Some(r),
                        None => st.error = Some(t("ข้อมูลในคอลัมน์ที่เลือกไม่พอสร้างกราฟ").into()),
                    }
                }
                if ui.button(t("ยกเลิก")).clicked() {
                    cancel = true;
                }
            });
        });
    }
    if let Some(r) = add {
        st.runs.push(r);
        st.pending = None;
    }
    if cancel {
        st.pending = None;
    }
    if st.runs.is_empty() {
        return;
    }
    let u = st.shown_unit;
    use egui_plot::{Legend, Line, Plot};
    Plot::new("dyno").height((ui.available_height() * 0.6).max(240.0)).legend(Legend::default()).x_axis_label("rpm").show(ui, |pl| {
        for (i, r) in st.runs.iter().enumerate() {
            let c = COLORS[i % COLORS.len()];
            pl.line(Line::new(format!("{} {} ({})", r.name, u.name(), if r.computed == "power" { t("คำนวณ") } else { t("วัด") }), r.rpm.iter().zip(&r.kw).map(|(x, k)| [*x, u.from_kw(*k)]).collect::<Vec<_>>()).color(c).width(2.0));
            pl.line(Line::new(format!("{} N·m ({})", r.name, if r.computed == "torque" { t("คำนวณ") } else { t("วัด") }), r.rpm.iter().zip(&r.nm).map(|(x, n)| [*x, *n]).collect::<Vec<_>>()).color(c).width(1.5).style(egui_plot::LineStyle::dashed_dense()));
        }
    });
    ui.add_space(6.0);
    egui::Grid::new("peaks").striped(true).num_columns(6).spacing([16.0, 4.0]).show(ui, |ui| {
        for h in [t("รอบวัด"), &format!("{} {}", t("กำลังสูงสุด"), u.name()), t("ที่รอบ"), t("แรงบิดสูงสุด N·m"), t("ที่รอบ"), t("เทียบกับรอบแรก")] {
            ui.label(RichText::new(h).strong());
        }
        ui.end_row();
        let base = st.runs[0].clone();
        for (i, r) in st.runs.iter().enumerate() {
            let (pk, pt) = (r.peak_kw(), r.peak_nm());
            ui.label(RichText::new(&r.name).color(COLORS[i % COLORS.len()]));
            ui.label(fmt_num(u.from_kw(pk.value), 1));
            ui.label(fmt_num(pk.rpm, 0));
            ui.label(fmt_num(pt.value, 1));
            ui.label(fmt_num(pt.rpm, 0));
            if i == 0 {
                ui.label("–");
            } else {
                let dk = u.from_kw(pk.value - base.peak_kw().value);
                let dn = pt.value - base.peak_nm().value;
                ui.label(RichText::new(format!("{:+.1} {} / {:+.1} N·m", dk, u.name(), dn)).color(if dk >= 0.0 { GREEN } else { RED }));
            }
            ui.end_row();
        }
    });
    ui.label(RichText::new(t("ผลไดโนขึ้นกับเครื่องวัด อุณหภูมิ และการแก้ค่าสภาพอากาศ เทียบกันได้เฉพาะผลจากเครื่องเดียวกันในสภาพใกล้เคียงกัน")).size(12.0).color(MUTED));
}

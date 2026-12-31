//! Diagnostic trouble codes: offline lookup and explanation of imported reports.

use eframe::egui::{self, RichText};
use ecu_dtc::{Info, Scope};

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::App;

#[derive(Default)]
pub struct State {
    query: String,
    pasted: String,
    /// codes explained from a pasted/imported report (also used by Reports)
    pub codes: Vec<String>,
    pub source: String,
    selected: Option<String>,
}

impl State {
    pub fn set_demo(&mut self) {
        self.query = "P0300".into();
        self.pasted = "Scan report: P0171 P0302 U0100 P1234".into();
    }
}

pub fn scope_text(s: Scope) -> &'static str {
    match s {
        Scope::Generic => t("รหัสมาตรฐาน (ความหมายเหมือนกันทุกยี่ห้อ)"),
        Scope::Manufacturer => t("รหัสเฉพาะยี่ห้อ: ความหมายต่างกันแต่ละผู้ผลิต ต้องดูคู่มือของยี่ห้อนั้น"),
        Scope::Reserved => t("รหัสที่มาตรฐานสงวนไว้"),
    }
}

/// One code, explained. Shared with the live page.
pub fn explain(ui: &mut egui::Ui, i: &Info) {
    egui::Frame::new().fill(PANEL_2).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&i.code).size(18.0).strong().monospace().color(if i.scope == Scope::Generic { ACCENT } else { AMBER }));
            chip(ui, i.system.name_th_t(), MUTED);
            if let Some(g) = i.group_th {
                chip(ui, t(g), MUTED);
            }
        });
        match (i.th, i.en) {
            (Some(th), Some(en)) => {
                if crate::i18n::current() == 0 {
                    ui.label(RichText::new(th).size(15.0));
                }
                ui.label(RichText::new(en).color(if crate::i18n::current() == 0 { MUTED } else { TEXT }));
            }
            _ => {
                ui.label(RichText::new(scope_text(i.scope)).color(AMBER));
            }
        }
        if i.th.is_some() {
            ui.label(RichText::new(scope_text(i.scope)).size(12.0).color(MUTED));
        }
        if !i.causes_th.is_empty() && crate::i18n::current() == 0 {
            ui.add_space(4.0);
            ui.label(RichText::new("สาเหตุที่พบบ่อย (ข้อมูลทั่วไป ไม่ใช่ผลวินิจฉัย):").strong());
            for c in &i.causes_th {
                ui.label(format!("• {c}"));
            }
        }
    });
}

trait SystemName {
    fn name_th_t(&self) -> &'static str;
}

impl SystemName for ecu_dtc::System {
    fn name_th_t(&self) -> &'static str {
        match self {
            ecu_dtc::System::Powertrain => t("ระบบขับเคลื่อน (เครื่องยนต์และเกียร์)"),
            ecu_dtc::System::Body => t("ระบบตัวถัง (ถุงลม แอร์ ไฟ ประตู)"),
            ecu_dtc::System::Chassis => t("ระบบช่วงล่าง (เบรก ABS พวงมาลัย)"),
            ecu_dtc::System::Network => t("ระบบสื่อสารระหว่างกล่อง (CAN)"),
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    help(ui, pro, t("พิมพ์รหัส เช่น P0300 หรือคำค้น เช่น \"มิสไฟร์\" หรือวางรายงานจากเครื่องสแกนเพื่ออธิบายทุกรหัสในครั้งเดียว ทำงานแบบออฟไลน์ทั้งหมด"));
    let st = &mut app.dtc;
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("ค้นหารหัส"));
            ui.add(egui::TextEdit::singleline(&mut st.query).hint_text(t("P0300 หรือ มิสไฟร์ หรือ oxygen")).desired_width(f32::INFINITY));
            let q = st.query.trim().to_string();
            if let Some(i) = ecu_dtc::normalize(&q).and_then(|c| ecu_dtc::lookup(&c)) {
                explain(ui, &i);
            } else {
                let res = ecu_dtc::search(&q, 300);
                ui.label(RichText::new(tf("{0} รายการ (ฐานข้อมูลมีคำอธิบาย {1} รหัสมาตรฐาน)", &[res.len().to_string(), ecu_dtc::known_count().to_string()])).size(12.0).color(MUTED));
                egui::ScrollArea::vertical().id_salt("dtcres").max_height(ui.available_height() - 10.0).show(ui, |ui| {
                    for i in res {
                        let on = st.selected.as_deref() == Some(i.code.as_str());
                        let text = if crate::i18n::current() == 0 { i.th.unwrap_or("") } else { i.en.unwrap_or("") };
                        if ui.selectable_label(on, RichText::new(format!("{}  {}", i.code, text))).clicked() {
                            st.selected = Some(i.code.clone());
                        }
                        if on {
                            explain(ui, &i);
                        }
                    }
                });
            }
        });
        let ui = &mut cols[1];
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("อธิบายรายงานจากเครื่องสแกน"));
            ui.horizontal(|ui| {
                if ui.button(t("📂 เปิดไฟล์รายงาน (txt/csv)")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter(t("ข้อความ"), &["txt", "csv", "log", "html", "htm"]).pick_file() {
                        if let Ok(b) = std::fs::read(&p) {
                            st.pasted = String::from_utf8_lossy(&b).into_owned();
                            st.source = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        }
                    }
                }
                if ui.button(t("ล้าง")).clicked() {
                    st.pasted.clear();
                    st.codes.clear();
                }
            });
            ui.add(egui::TextEdit::multiline(&mut st.pasted).hint_text(t("วางข้อความที่มีรหัส เช่น \"P0171 P0300 U0100\"")).desired_rows(4).desired_width(f32::INFINITY));
            let found = ecu_dtc::find_in_text(&st.pasted);
            if found != st.codes {
                st.codes = found;
                if st.source.is_empty() {
                    st.source = t("ข้อความที่วาง").into();
                }
            }
            if !st.codes.is_empty() {
                ui.label(RichText::new(tf("พบ {0} รหัส", &[st.codes.len().to_string()])).strong());
                egui::ScrollArea::vertical().id_salt("dtcrep").show(ui, |ui| {
                    for c in &st.codes {
                        if let Some(i) = ecu_dtc::lookup(c) {
                            explain(ui, &i);
                            ui.add_space(4.0);
                        }
                    }
                });
            }
        });
    });
}

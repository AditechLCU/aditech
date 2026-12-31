//! Datalog analysis: CSV logs, graphs, statistics, session comparison, correlation.

use std::path::Path;

use eframe::egui::{self, Color32, RichText};
use ecu_datalog::{correlation, Log};

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::App;

#[derive(Default)]
pub struct State {
    pub logs: Vec<Log>,
    /// channel names chosen for the graph
    chosen: Vec<String>,
    /// scale each channel to 0–100 % of its own range
    normalize: bool,
    corr_a: String,
    corr_b: String,
    limit_ch: String,
    limit: f64,
    pub error: Option<String>,
}

const COLORS: [Color32; 8] = [ACCENT, ORANGE, BLUE, GREEN, AMBER, RED, Color32::from_rgb(192, 132, 252), Color32::from_rgb(244, 114, 182)];

impl State {
    pub fn add(&mut self, l: Log) {
        if self.chosen.is_empty() {
            self.chosen = l.channels.iter().take(3).map(|c| c.name.clone()).collect();
        }
        self.logs.push(l);
    }

    pub fn load(&mut self, p: &Path) {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()) {
            Ok(text) => match ecu_datalog::csv::parse(&text, &name) {
                Ok(l) => {
                    if self.chosen.is_empty() {
                        self.chosen = l.channels.iter().take(3).map(|c| c.name.clone()).collect();
                    }
                    self.logs.push(l);
                    self.error = None;
                }
                Err(e) => self.error = Some(tf("{0}: {1}", &[name, e.to_string()])),
            },
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn all_channels(&self) -> Vec<String> {
        let mut v: Vec<String> = vec![];
        for l in &self.logs {
            for c in &l.channels {
                if !v.contains(&c.name) {
                    v.push(c.name.clone());
                }
            }
        }
        v
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let st = &mut app.datalog;
    ui.horizontal(|ui| {
        if primary(ui, t("📂 นำเข้า CSV"), true) {
            if let Some(ps) = rfd::FileDialog::new().add_filter("CSV / TSV", &["csv", "tsv", "txt", "log"]).pick_files() {
                for p in ps {
                    st.load(&p);
                }
            }
        }
        if !st.logs.is_empty() && ui.button(t("ล้างทั้งหมด")).clicked() {
            st.logs.clear();
            st.chosen.clear();
        }
        ui.checkbox(&mut st.normalize, t("ปรับทุกเส้นให้อยู่สเกลเดียวกัน (0–100%)"));
    });
    if let Some(e) = &st.error {
        note(ui, e, RED);
    }
    help(ui, pro, t("นำเข้าไฟล์ CSV จากแอปบันทึกค่า (เช่น Torque, OBD Fusion, เครื่องมือจูนต่าง ๆ) หรือจากหน้า \"อ่านจากรถ\" เปิดหลายไฟล์พร้อมกันเพื่อเทียบก่อน/หลังจูน ค่าทุกค่ามาจากไฟล์ที่นำเข้า"));
    if st.logs.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("📈").size(44.0));
            ui.label(RichText::new(t("ลากไฟล์ CSV มาวางที่นี่")).size(16.0));
        });
        return;
    }
    let channels = st.all_channels();
    ui.horizontal_wrapped(|ui| {
        for (i, l) in st.logs.iter().enumerate() {
            chip(ui, &format!("{} {} · {:.1} s · {} {}", ["①", "②", "③", "④", "⑤", "⑥"].get(i).unwrap_or(&"•"), l.name, l.duration(), l.channels.len(), t("ช่อง")), COLORS[i % COLORS.len()]);
            if l.time_column.is_none() {
                chip(ui, t("ไม่มีคอลัมน์เวลา: ใช้ลำดับแถวแทน"), AMBER);
            }
        }
    });
    egui::Panel::left("dl_ch").resizable(true).default_size(230.0).show(ui, |ui| {
        ui.label(RichText::new(t("เลือกช่องที่จะแสดง")).strong());
        egui::ScrollArea::vertical().id_salt("dlch").show(ui, |ui| {
            for c in &channels {
                let mut on = st.chosen.contains(c);
                if ui.checkbox(&mut on, c).changed() {
                    if on {
                        st.chosen.push(c.clone());
                    } else {
                        st.chosen.retain(|x| x != c);
                    }
                }
            }
        });
    });
    egui::CentralPanel::default().show(ui, |ui| {
        use egui_plot::{Legend, Line, Plot};
        let multi = st.logs.len() > 1;
        Plot::new("dlplot").height((ui.available_height() * 0.55).max(220.0)).legend(Legend::default()).x_axis_label(t("เวลา (วินาที)")).show(ui, |pl| {
            let mut k = 0;
            for (li, l) in st.logs.iter().enumerate() {
                for name in &st.chosen {
                    let Some(c) = l.channel(name) else { continue };
                    let s = c.stats();
                    let span = (s.max - s.min).max(1e-9);
                    let pts: Vec<[f64; 2]> = l.time.iter().zip(&c.values).filter(|(_, v)| v.is_finite()).map(|(x, v)| [*x, if st.normalize { (v - s.min) / span * 100.0 } else { *v }]).collect();
                    let label = if multi { format!("{} · {}", li + 1, name) } else { name.clone() };
                    let mut line = Line::new(label, pts).color(COLORS[k % COLORS.len()]).width(1.5);
                    if multi && li > 0 {
                        line = line.style(egui_plot::LineStyle::dashed_dense());
                    }
                    pl.line(line);
                    k += 1;
                }
            }
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("dlstats").show(ui, |ui| {
            section(ui, t("สถิติ"));
            egui::Grid::new("stats").striped(true).num_columns(6).spacing([14.0, 4.0]).show(ui, |ui| {
                for h in [t("ไฟล์"), t("ช่อง"), t("ต่ำสุด"), t("สูงสุด"), t("เฉลี่ย"), t("จำนวนค่า")] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for (li, l) in st.logs.iter().enumerate() {
                    for name in &st.chosen {
                        let Some(c) = l.channel(name) else { continue };
                        let s = c.stats();
                        ui.label((li + 1).to_string());
                        ui.label(name);
                        ui.label(fmt_num(s.min, 3));
                        ui.label(fmt_num(s.max, 3));
                        ui.label(fmt_num(s.mean, 3));
                        ui.label(s.count.to_string());
                        ui.end_row();
                    }
                }
            });
            if pro {
                ui.add_space(8.0);
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    section(ui, t("ความสัมพันธ์ระหว่างสองช่อง (ไฟล์แรก)"));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("ca").selected_text(&st.corr_a).width(150.0).show_ui(ui, |ui| {
                            for c in &channels {
                                ui.selectable_value(&mut st.corr_a, c.clone(), c);
                            }
                        });
                        egui::ComboBox::from_id_salt("cb").selected_text(&st.corr_b).width(150.0).show_ui(ui, |ui| {
                            for c in &channels {
                                ui.selectable_value(&mut st.corr_b, c.clone(), c);
                            }
                        });
                    });
                    let l = &st.logs[0];
                    if let (Some(a), Some(b)) = (l.channel(&st.corr_a), l.channel(&st.corr_b)) {
                        match correlation(&a.values, &b.values) {
                            Some(r) => {
                                ui.label(RichText::new(format!("r = {r:.3}")).size(18.0).strong());
                                ui.label(RichText::new(if r.abs() > 0.8 { t("สัมพันธ์กันมาก") } else if r.abs() > 0.5 { t("สัมพันธ์กันพอสมควร") } else { t("สัมพันธ์กันน้อย") }).color(MUTED));
                            }
                            None => {
                                ui.label(RichText::new(t("ข้อมูลไม่พอคำนวณ")).color(MUTED));
                            }
                        }
                    }
                    let ui = &mut cols[1];
                    section(ui, t("เวลาที่ค่าเกินเกณฑ์"));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("lim").selected_text(&st.limit_ch).width(150.0).show_ui(ui, |ui| {
                            for c in &channels {
                                ui.selectable_value(&mut st.limit_ch, c.clone(), c);
                            }
                        });
                        ui.label(">");
                        ui.add(egui::DragValue::new(&mut st.limit).speed(0.5));
                    });
                    for (li, l) in st.logs.iter().enumerate() {
                        if let Some(c) = l.channel(&st.limit_ch) {
                            ui.label(tf("ไฟล์ {0}: {1} วินาที", &[(li + 1).to_string(), format!("{:.1}", l.time_above(c, st.limit))]));
                        }
                    }
                });
            }
        });
    });
}

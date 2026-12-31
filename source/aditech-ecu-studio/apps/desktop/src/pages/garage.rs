//! Vehicles and projects (jobs).

use eframe::egui::{self, RichText};
use ecu_library::{Project, Vehicle};

use crate::i18n::t;
use crate::pages::Action;
use crate::ui::*;
use crate::App;

#[derive(Default)]
pub struct State {
    pub vehicle: Option<Vehicle>,
    pub project: Option<Project>,
    filter: String,
}

pub const STATUSES: [&str; 4] = ["รอทำ", "กำลังทำ", "เสร็จแล้ว", "ยกเลิก"];

pub fn vehicle_name(v: &Vehicle) -> String {
    let s = format!("{} {} {}", v.make, v.model, v.year).trim().to_string();
    if s.is_empty() {
        format!("#{}", v.id)
    } else {
        s
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    help(ui, pro, t("บันทึกรถและงานแต่ละงานไว้ เพื่อผูกไฟล์ ECU ผลอ่านโค้ด และรายงานเข้ากับรถคันนั้น ข้อมูลทั้งหมดเก็บในเครื่องคุณเท่านั้น"));
    let Ok(lib) = &app.lib else {
        note(ui, t("เปิดคลังไม่ได้ ดูที่หน้าตั้งค่า"), RED);
        return;
    };
    let vehicles = lib.vehicles().unwrap_or_default();
    let projects = lib.projects().unwrap_or_default();
    let files = lib.files().unwrap_or_default();
    let mut confirm = None;
    let mut msg: Option<(String, bool)> = None;
    let (mut close_v, mut close_p) = (false, false);
    ui.columns(2, |cols| {
        // ---------------- vehicles
        let ui = &mut cols[0];
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                section(ui, t("รถ"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("➕ เพิ่มรถ")).clicked() {
                        app.garage.vehicle = Some(Vehicle::default());
                    }
                    ui.add(egui::TextEdit::singleline(&mut app.garage.filter).hint_text(t("ค้นหา")).desired_width(140.0));
                });
            });
            let q = app.garage.filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt("veh").max_height(220.0).show(ui, |ui| {
                if vehicles.is_empty() {
                    ui.label(RichText::new(t("ยังไม่มีรถ กด \"เพิ่มรถ\"")).color(MUTED));
                }
                for v in vehicles.iter().filter(|v| q.is_empty() || format!("{} {} {} {} {}", v.make, v.model, v.year, v.engine, v.vin).to_lowercase().contains(&q)) {
                    let n = files.iter().filter(|f| f.vehicle_id == Some(v.id)).count();
                    let on = app.garage.vehicle.as_ref().is_some_and(|x| x.id == v.id);
                    if ui.selectable_label(on, format!("{}  ·  {}  ·  {} {}", vehicle_name(v), v.engine, n, t("ไฟล์"))).clicked() {
                        app.garage.vehicle = Some(v.clone());
                    }
                }
            });
            if let Some(v) = &mut app.garage.vehicle {
                ui.separator();
                egui::Grid::new("veh_form").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    for (label, field, hint) in [
                        (t("ยี่ห้อ"), &mut v.make, "Toyota"),
                        (t("รุ่น"), &mut v.model, "Hilux Revo"),
                        (t("ปี"), &mut v.year, "2018"),
                        (t("เครื่องยนต์"), &mut v.engine, "2.4 1GD-FTV"),
                        ("VIN", &mut v.vin, ""),
                    ] {
                        ui.label(label);
                        ui.add(egui::TextEdit::singleline(field).hint_text(hint).desired_width(f32::INFINITY));
                        ui.end_row();
                    }
                    ui.label(t("บันทึก"));
                    ui.add(egui::TextEdit::multiline(&mut v.notes).desired_rows(2).desired_width(f32::INFINITY));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if primary(ui, t("บันทึก"), true) {
                        msg = Some(match lib.save_vehicle(v) {
                            Ok(id) => {
                                v.id = id;
                                (t("บันทึกรถแล้ว").to_string(), true)
                            }
                            Err(e) => (e.to_string(), false),
                        });
                    }
                    if v.id != 0 && ui.button(t("ลบ")).clicked() {
                        confirm = Some(Confirm { title: t("ลบรถคันนี้?").into(), body: t("ไฟล์ที่ผูกกับรถคันนี้ยังอยู่ในคลัง แค่ไม่ผูกกับรถแล้ว").into(), yes: t("ลบ").into(), danger: true, action: Action::DeleteVehicle(v.id) });
                    }
                    if ui.button(t("ปิด")).clicked() {
                        close_v = true;
                    }
                });
            }
        });

        // ---------------- projects
        let ui = &mut cols[1];
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                section(ui, t("งาน"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("➕ เพิ่มงาน")).clicked() {
                        app.garage.project = Some(Project { status: STATUSES[0].into(), ..Default::default() });
                    }
                });
            });
            egui::ScrollArea::vertical().id_salt("proj").max_height(220.0).show(ui, |ui| {
                if projects.is_empty() {
                    ui.label(RichText::new(t("ยังไม่มีงาน")).color(MUTED));
                }
                for p in &projects {
                    let veh = p.vehicle_id.and_then(|id| vehicles.iter().find(|v| v.id == id)).map(vehicle_name).unwrap_or_default();
                    let on = app.garage.project.as_ref().is_some_and(|x| x.id == p.id);
                    let status = STATUSES.iter().find(|s| **s == p.status).map(|s| t(s)).unwrap_or(&p.status);
                    if ui.selectable_label(on, format!("{}  ·  {}  ·  {}  ·  {}", p.name, p.customer, veh, status)).clicked() {
                        app.garage.project = Some(p.clone());
                    }
                }
            });
            if let Some(p) = &mut app.garage.project {
                ui.separator();
                egui::Grid::new("proj_form").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(t("ชื่องาน"));
                    ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label(t("ลูกค้า"));
                    ui.add(egui::TextEdit::singleline(&mut p.customer).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label(t("รถ"));
                    let cur = p.vehicle_id.and_then(|id| vehicles.iter().find(|v| v.id == id)).map(vehicle_name).unwrap_or_else(|| t("(ไม่ระบุ)").into());
                    egui::ComboBox::from_id_salt("proj_veh").selected_text(cur).width(260.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.vehicle_id, None, t("(ไม่ระบุ)"));
                        for v in &vehicles {
                            ui.selectable_value(&mut p.vehicle_id, Some(v.id), vehicle_name(v));
                        }
                    });
                    ui.end_row();
                    ui.label(t("สถานะ"));
                    ui.horizontal(|ui| {
                        for s in STATUSES {
                            ui.selectable_value(&mut p.status, s.to_string(), t(s));
                        }
                    });
                    ui.end_row();
                    ui.label(t("บันทึก"));
                    ui.add(egui::TextEdit::multiline(&mut p.notes).desired_rows(3).desired_width(f32::INFINITY));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if primary(ui, t("บันทึก"), !p.name.trim().is_empty()) {
                        msg = Some(match lib.save_project(p) {
                            Ok(id) => {
                                p.id = id;
                                (t("บันทึกงานแล้ว").to_string(), true)
                            }
                            Err(e) => (e.to_string(), false),
                        });
                    }
                    if p.id != 0 && ui.button(t("ลบ")).clicked() {
                        confirm = Some(Confirm { title: t("ลบงานนี้?").into(), body: t("ไฟล์ที่ผูกกับงานนี้ยังอยู่ในคลัง").into(), yes: t("ลบ").into(), danger: true, action: Action::DeleteProject(p.id) });
                    }
                    if ui.button(t("ปิด")).clicked() {
                        close_p = true;
                    }
                });
                if p.id != 0 {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("ไฟล์ในงานนี้")).strong());
                    for f in files.iter().filter(|f| f.project_id == Some(p.id)) {
                        ui.label(format!("• {} ({})", f.name, crate::pages::library::kind_name(f.kind)));
                    }
                }
            }
        });
    });
    if close_v {
        app.garage.vehicle = None;
    }
    if close_p {
        app.garage.project = None;
    }
    if let Some(c) = confirm {
        app.confirm = Some(c);
    }
    if let Some((m, g)) = msg {
        app.toast(m, g);
    }
}

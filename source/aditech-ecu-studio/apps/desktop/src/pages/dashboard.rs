use eframe::egui::{self, RichText};

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::{App, Page};

fn tile(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str) -> bool {
    let r = card().show(ui, |ui| {
        ui.set_width(250.0);
        ui.set_height(92.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(icon).size(24.0));
            ui.label(RichText::new(title).size(15.5).strong());
            ui.add(egui::Label::new(RichText::new(sub).size(12.5).color(MUTED)).wrap());
        });
    });
    ui.interact(r.response.rect, ui.scope_id().with(title), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let full = ui.available_width();
        ui.set_max_width(full);
        ui.label(RichText::new(t("เครื่องมือวิศวกรรมยานยนต์ฟรี สำหรับทุกคน")).size(16.0).color(MUTED));
        ui.add_space(10.0);
        let mut hit = None;
        let tiles: [(&str, &str, &str); 7] = [
            ("🧾", t("เปิดไฟล์ ECU"), t("BIN, Intel HEX, S-record: ดู แก้ เทียบ ค้นหา")),
            ("🗺", t("ดูแมป"), t("นำเข้า XDF หรือกำหนดเอง แสดงตาราง 2D/3D")),
            ("⚠", t("อธิบายรหัสปัญหา"), t("ค้นหาความหมาย DTC แบบออฟไลน์")),
            ("🔌", t("อ่านจากรถ"), t("ELM327: อ่าน/ลบโค้ด ค่าสด VIN (ต้องมีอุปกรณ์)")),
            ("📈", t("วิเคราะห์ Datalog"), t("นำเข้า CSV กราฟหลายช่อง เทียบหลายรอบ")),
            ("🗄", t("คลังไฟล์ต้นฉบับ"), t("เก็บไฟล์เดิมไว้ จูนกลับได้เสมอ")),
            ("🎓", t("ไฟล์ฝึกหัด"), t("ไฟล์ปลอมพร้อมแมปตัวอย่าง ไว้ฝึกใช้โปรแกรม ห้ามนำไปเขียนลงรถ")),
        ];
        grid_rows(ui, tiles.len(), 278.0, 12.0, |ui, i| {
            if tile(ui, tiles[i].0, tiles[i].1, tiles[i].2) {
                hit = Some(i);
            }
        });
        match hit {
            Some(0) => {
                if let Some(p) = pick_ecu_file() {
                    app.open_file(p);
                }
            }
            Some(1) => app.page = Page::Maps,
            Some(2) => app.page = Page::Dtc,
            Some(3) => app.page = Page::Live,
            Some(4) => app.page = Page::Datalog,
            Some(5) => app.page = Page::Library,
            Some(6) => {
                crate::pages::demo::open_sample(app);
                app.page = Page::Maps;
                app.toast(t("เปิดไฟล์ฝึกหัดแล้ว (ไม่ใช่ไฟล์จากกล่องจริง)"), true);
            }
            _ => {}
        }
        ui.add_space(14.0);
        let half = (full - 14.0) / 2.0 - 30.0;
        ui.horizontal_top(|ui| {
            card().show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(half);
                section(ui, t("คลังของคุณ"));
                match &app.lib {
                    Ok(lib) => {
                        let files = lib.files().unwrap_or_default();
                        let stock = files.iter().filter(|f| f.kind == ecu_library::Kind::Stock).count();
                        egui::Grid::new("dash_counts").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                            kv(ui, t("รถ"), &lib.vehicles().map(|v| v.len()).unwrap_or(0).to_string());
                            kv(ui, t("งาน"), &lib.projects().map(|v| v.len()).unwrap_or(0).to_string());
                            kv(ui, t("ไฟล์ต้นฉบับ (stock)"), &stock.to_string());
                            kv(ui, t("ไฟล์ทั้งหมดในคลัง"), &files.len().to_string());
                        });
                        ui.add_space(6.0);
                        section(ui, t("ล่าสุด"));
                        for (time, action, detail) in lib.audit(8).unwrap_or_default() {
                            ui.add(egui::Label::new(RichText::new(format!("{time} · {action} · {detail}")).size(12.0).color(MUTED)).truncate());
                        }
                    }
                    Err(e) => note(ui, &tf("เปิดคลังไม่ได้: {0}", &[e.clone()]), RED),
                }
            }));
            card().show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(half);
                section(ui, t("ใช้ได้โดยไม่ต้องมีอุปกรณ์"));
                for s in [
                    "เปิด ดู แก้ไฟล์ BIN / HEX / S-record และสำรองต้นฉบับอัตโนมัติ",
                    "เทียบไฟล์สองไฟล์ ค้นหาไบต์/ข้อความ คำนวณ MD5 SHA-1 SHA-256 CRC32",
                    "ดูแมปจากไฟล์นิยาม XDF หรือที่กำหนดเอง เป็นตาราง กราฟ 2D และ 3D",
                    "ฐานข้อมูลรหัสปัญหา (DTC) มาตรฐาน พร้อมคำอธิบายภาษาไทย",
                    "นำเข้า Datalog (CSV) และผล Dyno เปรียบเทียบก่อน/หลัง ออกรายงาน",
                ] {
                    ui.add(egui::Label::new(format!("✓ {}", t(s))).wrap());
                }
                ui.add_space(6.0);
                section(ui, t("ต้องมีอุปกรณ์ ELM327"));
                ui.add(egui::Label::new(format!("🔌 {}", t("อ่าน/ลบรหัสปัญหา ค่าสด Freeze Frame Readiness VIN"))).wrap());
                ui.add_space(6.0);
                section(ui, t("ยังไม่มีในเวอร์ชันนี้"));
                ui.add(egui::Label::new(RichText::new(t("เขียน/แฟลชกล่อง ECU, กล่องเกียร์ (TCU), J1939 สำหรับรถใหญ่, UDS ขั้นสูง: จะเพิ่มเมื่อทดสอบกับอุปกรณ์จริงได้แล้วเท่านั้น")).color(MUTED)).wrap());
            }));
        });
        ui.add_space(10.0);
        note(ui, t("โปรแกรมนี้ไม่มีฟังก์ชันตัดระบบไอเสีย (DPF/EGR/AdBlue) ปลดล็อกกันขโมย หรือปิดระบบความปลอดภัย และจะไม่แฟลชกล่องเองโดยอัตโนมัติ"), AMBER);
    });
}

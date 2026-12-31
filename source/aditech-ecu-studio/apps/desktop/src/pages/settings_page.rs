use eframe::egui::{self, RichText};

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::App;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("การทำงาน"));
            if ui.checkbox(&mut app.settings.auto_backup, t("เก็บสำเนาไฟล์ที่เปิดไว้ในคลังโดยอัตโนมัติ (แนะนำ)")).changed() {
                app.settings.save();
            }
            ui.horizontal(|ui| {
                ui.label(t("โหมด"));
                if ui.selectable_value(&mut app.settings.pro, false, t("มือใหม่: มีคำอธิบาย ดูได้อย่างเดียวในส่วนที่เสี่ยง")).changed() || ui.selectable_value(&mut app.settings.pro, true, t("มืออาชีพ: แก้ไขได้ทุกส่วน")).changed() {
                    app.settings.save();
                }
            });
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("ที่เก็บข้อมูล"));
            let dir = crate::settings::data_dir();
            ui.horizontal(|ui| {
                ui.label(RichText::new(dir.display().to_string()).monospace());
                if ui.button(t("เปิดโฟลเดอร์")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("file:///{}", dir.display().to_string().replace('\\', "/"))));
                }
            });
            match &app.lib {
                Ok(_) => {
                    ui.label(RichText::new(t("คลังไฟล์ ฐานข้อมูลรถ นิยามแมป และการตั้งค่าเก็บอยู่ในเครื่องนี้เท่านั้น ไม่ส่งขึ้นอินเทอร์เน็ต")).color(MUTED));
                }
                Err(e) => note(ui, &tf("เปิดคลังไม่ได้: {0}", &[e.clone()]), RED),
            }
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("หลักการของโปรแกรม"));
            for s in [
                "ฟรีทุกฟังก์ชัน ไม่มีโฆษณา ไม่ต้องสมัครสมาชิก ใช้งานได้แบบออฟไลน์",
                "ไม่แก้ไฟล์ต้นฉบับบนเครื่องคุณ บันทึกเป็นไฟล์ใหม่เสมอ และเก็บสำเนาไว้ในคลังแบบห้ามแก้",
                "ไม่เดาตำแหน่งแมปหรือ checksum ไม่รายงานว่าถูกต้องถ้ายังไม่ได้ตรวจจริง",
                "แยกข้อมูลจำลองกับข้อมูลจริงให้เห็นชัดเจนเสมอ",
                "ไม่มีฟังก์ชันตัดระบบไอเสีย ปลดล็อกกันขโมย หรือปิดระบบความปลอดภัย",
                "ยังไม่มีการเขียนกล่อง ECU: จะเพิ่มเฉพาะกับอุปกรณ์และกล่องที่ทดสอบแล้วเท่านั้น",
            ] {
                ui.label(format!("• {}", t(s)));
            }
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("เกี่ยวกับ"));
            ui.label(format!("{} {}", crate::APP_NAME, crate::VERSION));
            ui.label(RichText::new(t("ซอร์สโค้ดเปิดภายใต้สัญญาอนุญาต MIT · ฐานข้อมูลรหัสปัญหามาตรฐานเรียบเรียงโดย Aditech")).color(MUTED));
            if ui.link(crate::SITE).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(crate::SITE));
            }
        });
    });
}

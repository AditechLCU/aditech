//! One module per page.

pub mod advanced;
pub mod checksum;
pub mod dashboard;
pub mod database;
pub mod datalog;
pub mod demo;
pub mod dtc;
pub mod dyno;
pub mod garage;
pub mod library;
pub mod live;
pub mod maps;
pub mod reports;
pub mod settings_page;
pub mod studio;

use crate::i18n::{t, tf};
use crate::App;

/// Things that need the user's "yes" first.
pub enum Action {
    ClearDtcs,
    FixChecksum(usize),
    DeleteFile(i64),
    DeleteVehicle(i64),
    DeleteProject(i64),
    CloseDoc,
    DiagClearDtcs,
    DiagReprogram,
}

pub fn run_action(app: &mut App, a: Action) {
    match a {
        Action::ClearDtcs => app.live.send(live::Cmd::Clear),
        Action::FixChecksum(i) => checksum::fix(app, i),
        Action::DeleteFile(id) => {
            if let Ok(lib) = &app.lib {
                match lib.delete_file(id) {
                    Ok(()) => {
                        app.library.selected = None;
                        app.toast(t("ลบออกจากคลังแล้ว"), true);
                    }
                    Err(e) => app.toast(e.to_string(), false),
                }
            }
        }
        Action::DeleteVehicle(id) => {
            if let Ok(lib) = &app.lib {
                let r = lib.delete_vehicle(id);
                app.garage.vehicle = None;
                app.toast(r.map(|_| t("ลบรถแล้ว").to_string()).unwrap_or_else(|e| e.to_string()), true);
            }
        }
        Action::DeleteProject(id) => {
            if let Ok(lib) = &app.lib {
                let r = lib.delete_project(id);
                app.garage.project = None;
                app.toast(r.map(|_| t("ลบงานแล้ว").to_string()).unwrap_or_else(|e| e.to_string()), true);
            }
        }
        Action::CloseDoc => {
            app.doc = None;
            app.studio.reset();
            app.toast(tf("ปิดไฟล์แล้ว (การแก้ที่ยังไม่บันทึกถูกทิ้ง)", &[""]), true);
        }
        Action::DiagClearDtcs => app.advanced.send(advanced::Cmd::ClearDtcs),
        Action::DiagReprogram => {
            match app.doc.as_ref().filter(|d| d.tune.is_none()).map(|d| d.image.clone()) {
                Some(image) if !image.is_empty() => {
                    let guards = app.advanced.reprog_guards();
                    app.advanced.reprog.steps.clear();
                    app.advanced.reprog.done = None;
                    app.advanced.send(advanced::Cmd::Reprogram { image, guards });
                }
                _ => app.toast(t("ไม่มีไฟล์จะเขียน: เปิดไฟล์ใน File Studio ก่อน"), false),
            }
        }
    }
}

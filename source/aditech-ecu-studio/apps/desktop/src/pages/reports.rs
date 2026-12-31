//! HTML reports (open in a browser and print to PDF if needed).

use eframe::egui::{self, RichText};

use crate::i18n::{t, tf};
use crate::ui::*;
use crate::App;

pub struct State {
    vehicle: Option<i64>,
    project: Option<i64>,
    title: String,
    shop: String,
    notes: String,
    s_file: bool,
    s_compare: bool,
    s_maps: bool,
    s_dtc: bool,
    s_datalog: bool,
    s_dyno: bool,
}

impl Default for State {
    fn default() -> Self {
        State { vehicle: None, project: None, title: String::new(), shop: String::new(), notes: String::new(), s_file: true, s_compare: true, s_maps: true, s_dtc: true, s_datalog: true, s_dyno: true }
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn table(rows: &[(String, String)]) -> String {
    let mut s = String::from("<table>");
    for (k, v) in rows {
        s.push_str(&format!("<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(v)));
    }
    s.push_str("</table>");
    s
}

fn build(app: &App) -> String {
    let st = &app.reports;
    let mut b = String::new();
    let title = if st.title.trim().is_empty() { t("รายงานงานรถยนต์").to_string() } else { st.title.clone() };
    b.push_str(&format!("<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title><style>
body{{font-family:'Segoe UI','Leelawadee UI',Tahoma,sans-serif;max-width:900px;margin:24px auto;padding:0 16px;color:#1a1d24}}
h1{{margin:0 0 4px;font-size:26px}} h2{{margin:28px 0 8px;font-size:18px;border-bottom:2px solid #2dd4bf;padding-bottom:4px}}
table{{border-collapse:collapse;width:100%;margin:6px 0}} th,td{{text-align:left;padding:5px 8px;border-bottom:1px solid #e3e6ec;vertical-align:top;font-size:14px}}
th{{width:34%;color:#555;font-weight:600}} .muted{{color:#667}} .code{{font-family:Consolas,monospace}} .warn{{background:#fff6dd;padding:8px 10px;border-radius:6px}}
.sim{{background:#ffe7d6;padding:8px 10px;border-radius:6px;font-weight:600}} footer{{margin-top:36px;color:#889;font-size:12px}}
</style></head><body>", crate::i18n::code(), esc(&title)));
    b.push_str(&format!("<h1>{}</h1><div class=\"muted\">{} · {}</div>", esc(&title), esc(&st.shop), chrono::Local::now().format("%Y-%m-%d %H:%M")));

    if let Ok(lib) = &app.lib {
        let veh = st.vehicle.and_then(|id| lib.vehicles().ok()?.into_iter().find(|v| v.id == id));
        let proj = st.project.and_then(|id| lib.projects().ok()?.into_iter().find(|p| p.id == id));
        if veh.is_some() || proj.is_some() {
            b.push_str(&format!("<h2>{}</h2>", t("รถและงาน")));
            let mut rows = vec![];
            if let Some(v) = veh {
                rows.push((t("รถ").to_string(), crate::pages::garage::vehicle_name(&v)));
                rows.push((t("เครื่องยนต์").to_string(), v.engine));
                rows.push(("VIN".to_string(), v.vin));
            }
            if let Some(p) = proj {
                rows.push((t("งาน").to_string(), p.name));
                rows.push((t("ลูกค้า").to_string(), p.customer));
                rows.push((t("สถานะ").to_string(), t_status(&p.status)));
            }
            b.push_str(&table(&rows));
        }
    }
    if st.s_file {
        if let Some(d) = &app.doc {
            let h = ecu_core::hash::all(&d.contents().data);
            b.push_str(&format!("<h2>{}</h2>", t("ไฟล์ ECU")));
            b.push_str(&table(&[
                (t("ชื่อ").into(), d.name.clone()),
                (t("รูปแบบ").into(), if d.tune.is_some() { "TunerStudio MSQ" } else { d.image.format.name() }.into()),
                (t("ช่วงที่อยู่").into(), format!("0x{:08X} – 0x{:08X}", d.image.base, d.image.end().saturating_sub(1))),
                (t("ขนาดหน่วยความจำ").into(), human(d.image.len() as u64)),
                ("SHA-256".into(), h.sha256),
                ("MD5".into(), h.md5),
                ("CRC32".into(), h.crc32),
                (t("แก้จากตอนเปิด").into(), d.changed_text()),
            ]));
        }
    }
    if st.s_compare {
        if let (Some(a), Some(c)) = (&app.doc, &app.cmp) {
            let r = ecu_core::compare::diff(&a.image.data, &c.image.data, 0);
            b.push_str(&format!("<h2>{}</h2>", t("เปรียบเทียบไฟล์")));
            b.push_str(&table(&[(format!("A"), a.name.clone()), (format!("B"), c.name.clone()), (t("ไบต์ที่ต่าง").into(), r.bytes_changed.to_string()), (t("จำนวนช่วง").into(), r.ranges.len().to_string())]));
            if !r.ranges.is_empty() {
                b.push_str("<table><tr><th>Address</th><td class=\"code\">bytes</td></tr>");
                for d in r.ranges.iter().take(100) {
                    b.push_str(&format!("<tr><th class=\"code\">0x{:08X}</th><td>{}</td></tr>", a.image.base + d.start as u64, d.len));
                }
                b.push_str("</table>");
                if r.ranges.len() > 100 {
                    b.push_str(&format!("<p class=\"muted\">{}</p>", tf("แสดง 100 จาก {0} ช่วง", &[r.ranges.len().to_string()])));
                }
            }
            if st.s_maps && !app.maps.defs.is_empty() {
                let mut rows = vec![];
                let other = crate::pages::maps::like(a, c);
                for def in &app.maps.defs {
                    if let Ok(diff) = ecu_maps::map::compare(def, &a.for_maps().image, &other) {
                        let n = diff.iter().flatten().filter(|v| **v != 0.0 && !v.is_nan()).count();
                        if n > 0 {
                            rows.push((def.name.clone(), tf("{0} จาก {1} ช่อง", &[n.to_string(), def.cells().to_string()])));
                        }
                    }
                }
                b.push_str(&format!("<h2>{}</h2>", t("แมปที่ต่างกัน (ตามนิยามที่โหลดไว้)")));
                if rows.is_empty() {
                    b.push_str(&format!("<p>{}</p>", t("ไม่มีแมปที่ต่างกัน")));
                } else {
                    b.push_str(&table(&rows));
                }
            }
        }
    }
    if st.s_dtc {
        let live = app.live.report.as_ref();
        let pasted = &app.dtc.codes;
        if live.is_some() || !pasted.is_empty() {
            b.push_str(&format!("<h2>{}</h2>", t("รหัสปัญหา")));
            if app.live.sim && live.is_some() {
                b.push_str(&format!("<p class=\"sim\">{}</p>", t("ข้อมูลจากโหมดจำลอง ไม่ใช่รถจริง")));
            }
            let mut list: Vec<(String, String)> = vec![];
            if let Some(r) = live {
                if let Some(v) = &r.vin {
                    list.push(("VIN".into(), v.clone()));
                }
                for (label, codes) in [(t("ยืนยันแล้ว"), &r.stored), (t("รอยืนยัน"), &r.pending), (t("ถาวร"), &r.permanent)] {
                    for c in codes {
                        list.push((format!("{c} ({label})"), describe(c)));
                    }
                }
                if r.stored.is_empty() && r.pending.is_empty() && r.permanent.is_empty() {
                    list.push((t("ผลอ่าน").into(), tf("ไม่พบรหัสปัญหา ({0})", &[r.time.clone()])));
                }
            }
            for c in pasted {
                list.push((format!("{c} ({})", app.dtc.source), describe(c)));
            }
            b.push_str(&table(&list));
            b.push_str(&format!("<p class=\"muted\">{}</p>", t("คำอธิบายเป็นข้อมูลทั่วไปตามมาตรฐาน รหัสเฉพาะยี่ห้อต้องตรวจกับคู่มือผู้ผลิต")));
        }
    }
    if st.s_datalog && !app.datalog.logs.is_empty() {
        b.push_str(&format!("<h2>{}</h2>", t("สรุป Datalog")));
        for l in &app.datalog.logs {
            b.push_str(&format!("<p><b>{}</b> · {:.1} s</p><table><tr><th>{}</th><td>{} / {} / {}</td></tr>", esc(&l.name), l.duration(), t("ช่อง"), t("ต่ำสุด"), t("สูงสุด"), t("เฉลี่ย")));
            for c in &l.channels {
                let s = c.stats();
                b.push_str(&format!("<tr><th>{}</th><td>{} / {} / {}</td></tr>", esc(&c.name), fmt_num(s.min, 3), fmt_num(s.max, 3), fmt_num(s.mean, 3)));
            }
            b.push_str("</table>");
        }
    }
    if st.s_dyno && !app.dyno.runs.is_empty() {
        b.push_str(&format!("<h2>{}</h2><table>", t("ผล Dyno")));
        for r in &app.dyno.runs {
            let (p, q) = (r.peak_kw(), r.peak_nm());
            b.push_str(&format!(
                "<tr><th>{}</th><td>{} PS ({} kW) @ {} rpm · {} N·m @ {} rpm</td></tr>",
                esc(&r.name),
                fmt_num(ecu_datalog::dyno::PowerUnit::Ps.from_kw(p.value), 1),
                fmt_num(p.value, 1),
                fmt_num(p.rpm, 0),
                fmt_num(q.value, 1),
                fmt_num(q.rpm, 0)
            ));
        }
        b.push_str("</table>");
    }
    if !st.notes.trim().is_empty() {
        b.push_str(&format!("<h2>{}</h2><p>{}</p>", t("หมายเหตุช่าง"), esc(&st.notes).replace('\n', "<br>")));
    }
    b.push_str(&format!("<footer>{} {} · {}</footer></body></html>", crate::APP_NAME, crate::VERSION, t("โปรแกรมฟรีเพื่อมวลมนุษย์")));
    b
}

fn t_status(s: &str) -> String {
    crate::pages::garage::STATUSES.iter().find(|x| **x == s).map(|x| t(x).to_string()).unwrap_or_else(|| s.to_string())
}

fn describe(c: &str) -> String {
    match ecu_dtc::lookup(c) {
        Some(i) => match (i.th, i.en) {
            (Some(th), Some(en)) if crate::i18n::current() == 0 => format!("{th} ({en})"),
            (_, Some(en)) => en.to_string(),
            _ => crate::pages::dtc::scope_text(i.scope).to_string(),
        },
        None => String::new(),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    help(ui, pro, t("รวมข้อมูลที่เปิดอยู่ในโปรแกรมเป็นรายงาน HTML ไว้ส่งลูกค้าหรือเก็บประวัติ เปิดในเบราว์เซอร์แล้วสั่งพิมพ์เป็น PDF ได้"));
    let (vehicles, projects) = match &app.lib {
        Ok(l) => (l.vehicles().unwrap_or_default(), l.projects().unwrap_or_default()),
        Err(_) => (vec![], vec![]),
    };
    let mut save = false;
    {
        let st = &mut app.reports;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("repf").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(t("หัวรายงาน"));
                ui.add(egui::TextEdit::singleline(&mut st.title).hint_text(t("รายงานงานรถยนต์")).desired_width(360.0));
                ui.end_row();
                ui.label(t("ชื่อร้าน / ช่าง"));
                ui.add(egui::TextEdit::singleline(&mut st.shop).desired_width(360.0));
                ui.end_row();
                ui.label(t("รถ"));
                let cur = st.vehicle.and_then(|id| vehicles.iter().find(|v| v.id == id)).map(crate::pages::garage::vehicle_name).unwrap_or_else(|| t("(ไม่ระบุ)").into());
                egui::ComboBox::from_id_salt("rveh").selected_text(cur).width(300.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.vehicle, None, t("(ไม่ระบุ)"));
                    for v in &vehicles {
                        ui.selectable_value(&mut st.vehicle, Some(v.id), crate::pages::garage::vehicle_name(v));
                    }
                });
                ui.end_row();
                ui.label(t("งาน"));
                let cur = st.project.and_then(|id| projects.iter().find(|p| p.id == id)).map(|p| p.name.clone()).unwrap_or_else(|| t("(ไม่ระบุ)").into());
                egui::ComboBox::from_id_salt("rproj").selected_text(cur).width(300.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.project, None, t("(ไม่ระบุ)"));
                    for p in &projects {
                        ui.selectable_value(&mut st.project, Some(p.id), &p.name);
                    }
                });
                ui.end_row();
            });
        });
    }
    ui.add_space(6.0);
    let have = [
        (app.doc.is_some(), t("ข้อมูลไฟล์ ECU")),
        (app.doc.is_some() && app.cmp.is_some(), t("เปรียบเทียบไฟล์ A/B")),
        (app.doc.is_some() && app.cmp.is_some() && !app.maps.defs.is_empty(), t("แมปที่ต่างกัน")),
        (app.live.report.is_some() || !app.dtc.codes.is_empty(), t("รหัสปัญหา")),
        (!app.datalog.logs.is_empty(), t("สรุป Datalog")),
        (!app.dyno.runs.is_empty(), t("ผล Dyno")),
    ];
    let st = &mut app.reports;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section(ui, t("ใส่อะไรในรายงาน"));
        let flags = [&mut st.s_file, &mut st.s_compare, &mut st.s_maps, &mut st.s_dtc, &mut st.s_datalog, &mut st.s_dyno];
        for ((ok, label), f) in have.iter().zip(flags) {
            ui.add_enabled_ui(*ok, |ui| {
                ui.checkbox(f, if *ok { label.to_string() } else { format!("{label} ({})", t("ยังไม่มีข้อมูล")) });
            });
        }
        ui.add_space(4.0);
        ui.label(t("หมายเหตุช่าง"));
        ui.add(egui::TextEdit::multiline(&mut st.notes).desired_rows(4).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        if primary(ui, t("💾 บันทึกรายงาน (HTML)"), true) {
            save = true;
        }
    });
    if save {
        let html = build(app);
        if let Some(p) = rfd::FileDialog::new().set_file_name(format!("report_{}.html", chrono::Local::now().format("%Y%m%d_%H%M"))).add_filter("HTML", &["html"]).save_file() {
            match std::fs::write(&p, html) {
                Ok(()) => {
                    if let Ok(lib) = &app.lib {
                        let _ = lib.log("report saved", &p.display().to_string());
                    }
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("file:///{}", p.display().to_string().replace('\\', "/"))));
                    app.toast(t("บันทึกรายงานแล้ว"), true);
                }
                Err(e) => app.toast(e.to_string(), false),
            }
        }
    }
    let _ = RichText::new("");
}

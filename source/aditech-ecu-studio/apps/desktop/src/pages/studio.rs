//! File Studio: file information, hex viewer/editor, comparison and search.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Vec2};
use ecu_core::compare::{self, Report};
use ecu_core::{search, Format};
use ecu_library::{FileEntry, Kind, Match};

use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::*;
use crate::App;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Info,
    Hex,
    Compare,
    Search,
}

#[derive(Default)]
pub struct State {
    pub tab: Tab,
    pub cursor: usize,
    /// first nibble typed, waiting for the second
    nibble: Option<u8>,
    focus: bool,
    scroll_to: Option<usize>,
    goto: String,
    pub diff: Option<Report>,
    join: usize,
    query: String,
    text_mode: bool,
    pub hits: Vec<usize>,
    hit_len: usize,
    note: String,
}

impl State {
    pub fn reset(&mut self) {
        let tab = self.tab;
        *self = State { tab, ..Default::default() };
    }

    pub fn jump(&mut self, offset: usize) {
        self.cursor = offset;
        self.scroll_to = Some(offset / 16);
        self.tab = Tab::Hex;
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    toolbar(app, ui);
    if app.doc.is_none() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("🧾").size(48.0));
            ui.label(RichText::new(t("ลากไฟล์ ECU มาวางที่นี่ หรือกด \"เปิดไฟล์\"")).size(17.0));
            ui.label(RichText::new(t("รองรับ BIN, Intel HEX (.hex), Motorola S-record (.s19 .s28 .s37 .mot) และไฟล์จูน TunerStudio (.msq)")).color(MUTED));
            ui.add_space(8.0);
            help(ui, pro, t("โปรแกรมไม่แก้ไฟล์ต้นฉบับบนเครื่องคุณ การแก้ทั้งหมดอยู่ในหน่วยความจำจนกว่าจะกด \"บันทึกเป็นไฟล์ใหม่\" และจะเก็บสำเนาไฟล์ที่เปิดไว้ในคลังให้อัตโนมัติ"));
        });
        return;
    }
    ui.horizontal(|ui| {
        for (tab, label) in [(Tab::Info, t("ข้อมูลไฟล์")), (Tab::Hex, t("Hex")), (Tab::Compare, t("เปรียบเทียบ")), (Tab::Search, t("ค้นหา"))] {
            ui.selectable_value(&mut app.studio.tab, tab, label);
        }
    });
    ui.add_space(4.0);
    match app.studio.tab {
        Tab::Info => info(app, ui),
        Tab::Hex => hex(app, ui),
        Tab::Compare => compare_tab(app, ui),
        Tab::Search => search_tab(app, ui),
    }
}

fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let mut msg: Option<(String, bool)> = None;
    ui.horizontal_wrapped(|ui| {
        if primary(ui, t("📂 เปิดไฟล์"), true) {
            if let Some(p) = pick_ecu_file() {
                app.open_file(p);
            }
        }
        if ui.button(t("⇄ เปิดไฟล์เทียบ")).clicked() {
            if let Some(p) = pick_ecu_file() {
                app.open_compare(p);
                app.studio.tab = Tab::Compare;
            }
        }
        let Some(d) = &mut app.doc else { return };
        if d.tune.is_some() {
            if ui.button(t("💾 บันทึกเป็นไฟล์ใหม่")).clicked() {
                msg = save_as(d, app.lib.as_ref().ok(), None);
            }
        } else {
        ui.menu_button(t("💾 บันทึกเป็นไฟล์ใหม่"), |ui| {
            for f in [Format::Bin, Format::IntelHex, Format::SRecord] {
                let label = if f == d.image.format { format!("{} ({})", f.name(), t("รูปแบบเดิม")) } else { f.name().to_string() };
                if ui.button(label).clicked() {
                    ui.close();
                    msg = save_as(d, app.lib.as_ref().ok(), Some(f));
                }
            }
            if f_bin_note(d.image.format) {
                ui.label(RichText::new(t("BIN จะเติมช่องว่างระหว่างช่วงข้อมูลด้วย FF")).size(12.0).color(MUTED));
            }
        });
        }
        if pro {
            let m = d.for_maps_mut();
            if ui.add_enabled(!m.undo.is_empty(), egui::Button::new(t("↶ ย้อน"))).clicked() {
                m.do_undo();
            }
            if ui.add_enabled(!m.redo.is_empty(), egui::Button::new(t("↷ ทำซ้ำ"))).clicked() {
                m.do_redo();
            }
        }
        if let Ok(lib) = &app.lib {
            ui.menu_button(t("🗄 เก็บในคลัง"), |ui| {
                if ui.button(t("เก็บเป็นไฟล์ต้นฉบับ (stock)")).on_hover_text(t("ใช้เฉพาะเมื่อแน่ใจว่าเป็นไฟล์เดิมจากโรงงาน")).clicked() {
                    ui.close();
                    let mut e = FileEntry::new(Kind::Stock, &d.name);
                    e.parent_id = d.backup_id;
                    msg = Some(match lib.add(&d.contents(), e) {
                        Ok(e) => {
                            d.lib_match = Some(Match::Exact(e));
                            (t("เก็บเป็นต้นฉบับแล้ว กรอกข้อมูลรถ/ECU ได้ที่หน้าคลังไฟล์").to_string(), true)
                        }
                        Err(e) => (e.to_string(), false),
                    });
                }
                if ui.add_enabled(d.modified() || d.has_changes(), egui::Button::new(t("เก็บเป็นเวอร์ชันที่แก้"))).clicked() {
                    ui.close();
                    let mut e = FileEntry::new(Kind::Version, &format!("{} ({})", d.name, chrono::Local::now().format("%Y-%m-%d %H:%M")));
                    e.parent_id = match &d.lib_match {
                        Some(Match::Exact(x)) => Some(x.id),
                        _ => d.backup_id,
                    };
                    e.notes = tf("แก้ {0} จากไฟล์ที่เปิด", &[d.changed_text()]);
                    msg = Some(match lib.add(&d.contents(), e) {
                        Ok(_) => (t("เก็บเวอร์ชันในคลังแล้ว").to_string(), true),
                        Err(e) => (e.to_string(), false),
                    });
                }
            });
        }
        if ui.button(t("✖ ปิดไฟล์")).clicked() {
            if d.modified() {
                app.confirm = Some(Confirm { title: t("ปิดไฟล์โดยไม่บันทึก?").into(), body: tf("มีการแก้ {0} ที่ยังไม่ได้บันทึกเป็นไฟล์", &[d.changed_text()]), yes: t("ปิดโดยไม่บันทึก").into(), danger: true, action: Action::CloseDoc });
            } else {
                app.doc = None;
                app.studio.reset();
            }
        }
    });
    if let Some((m, g)) = msg {
        app.toast(m, g);
    }
    ui.add_space(6.0);
}

/// Asks for a new file name and writes the file (`f`: in another format). `None` when cancelled.
pub fn save_as(d: &mut crate::doc::Doc, lib: Option<&ecu_library::Library>, f: Option<Format>) -> Option<(String, bool)> {
    let stem = d.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "ecu".into());
    let format = f.unwrap_or(d.image.format);
    let ext = if d.tune.is_some() { "msq" } else { format.extension() };
    let mut dlg = rfd::FileDialog::new().set_file_name(format!("{stem}_edit.{ext}"));
    if d.tune.is_some() {
        dlg = dlg.add_filter("TunerStudio MSQ", &["msq"]);
    }
    if let Some(dir) = d.path.parent().filter(|p| p.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    let p = dlg.save_file()?;
    if p == d.path {
        return Some((t("โปรแกรมไม่เขียนทับไฟล์ที่เปิดอยู่ กรุณาตั้งชื่อใหม่").to_string(), false));
    }
    let bytes = d.contents().to_format(format);
    Some(match std::fs::write(&p, bytes) {
        Ok(()) => {
            if let Some(lib) = lib {
                let _ = lib.log("file saved", &format!("{} → {}", d.name, p.display()));
            }
            d.saved();
            (tf("บันทึก {0} แล้ว", &[p.display().to_string()]), true)
        }
        Err(e) => (e.to_string(), false),
    })
}

fn f_bin_note(f: Format) -> bool {
    f != Format::Bin
}

fn info(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let Some(d) = &app.doc else { return };
    let mut jump = None;
    let mut to_maps = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if let Some(tn) = &d.tune {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section(ui, t("ไฟล์จูน TunerStudio (.msq)"));
                ui.label(t("ไฟล์นี้เป็นไฟล์จูนแบบข้อความ มีชื่อ หน่วย และค่าของทุกแมปอยู่ในตัว ไม่ใช่ไฟล์ดิบจากกล่อง จึงดูและแก้ที่หน้าแมปได้เลย ไม่ต้องใช้ไฟล์นิยาม XDF"));
                egui::Grid::new("tuneinfo").num_columns(2).spacing([14.0, 5.0]).show(ui, |ui| {
                    kv(ui, t("เฟิร์มแวร์ของกล่อง"), &tn.tune.signature);
                    if !tn.tune.firmware.is_empty() {
                        kv(ui, t("รุ่นที่บันทึกไว้"), &tn.tune.firmware);
                    }
                    kv(ui, t("บันทึกด้วย"), &format!("{} · {}", tn.tune.written_by, tn.tune.written));
                });
                ui.add_space(4.0);
                if primary(ui, t("🗺 เปิดหน้าแมป"), true) {
                    to_maps = true;
                }
            });
            ui.add_space(8.0);
        }
        if let Some(e) = &d.tune_error {
            note(ui, &tf("ไฟล์นี้ดูเหมือนไฟล์จูน .msq แต่อ่านไม่ได้: {0}", &[e.clone()]), RED);
            ui.add_space(8.0);
        }
        match &d.lib_match {
            Some(Match::Exact(e)) if e.kind == Kind::Stock => note(ui, &tf("✓ ตรงกับไฟล์ต้นฉบับในคลัง: {0} {1}", &[e.name.clone(), e.sw_number.clone()]), GREEN),
            Some(Match::Exact(e)) => note(ui, &tf("ไฟล์นี้อยู่ในคลังแล้ว ({0}: {1})", &[crate::pages::library::kind_name(e.kind).to_string(), e.name.clone()]), BLUE),
            Some(Match::Near { entry, bytes }) => note(ui, &tf("ใกล้เคียงกับไฟล์ต้นฉบับ \"{0}\" ต่างกัน {1} ไบต์ (อาจเป็นไฟล์ที่ถูกจูนจากต้นฉบับนี้) ดูความต่างได้โดยกด \"ใช้เป็นไฟล์เทียบ\" ที่หน้าคลังไฟล์", &[entry.name.clone(), entry_bytes(*bytes)]), AMBER),
            _ => note(ui, t("ไม่พบในคลังต้นฉบับ ถ้านี่คือไฟล์เดิมจากโรงงาน กด \"เก็บในคลัง › เก็บเป็นไฟล์ต้นฉบับ\" เพื่อใช้เทียบและจูนกลับในอนาคต"), MUTED),
        }
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            card().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                section(ui, t("ไฟล์"));
                egui::Grid::new("finfo").num_columns(2).spacing([14.0, 5.0]).show(ui, |ui| {
                    kv(ui, t("ชื่อ"), &d.name);
                    kv(ui, t("รูปแบบ"), if d.tune.is_some() { "TunerStudio MSQ" } else { d.image.format.name() });
                    if d.tune.is_some() {
                        kv(ui, t("ข้อมูลจริงในไฟล์"), &format!("{} {}", d.image.real_bytes(), t("ไบต์")));
                        kv(ui, t("แก้ไปแล้ว"), &d.changed_text());
                        return;
                    }
                    kv(ui, t("ที่อยู่เริ่มต้น"), &format!("0x{:08X}", d.image.base));
                    kv(ui, t("ที่อยู่สุดท้าย"), &format!("0x{:08X}", d.image.end().saturating_sub(1)));
                    kv(ui, t("ขนาดหน่วยความจำ"), &format!("{} ({} {})", human(d.image.len() as u64), d.image.len(), t("ไบต์")));
                    kv(ui, t("ข้อมูลจริงในไฟล์"), &format!("{} {}", d.image.real_bytes(), t("ไบต์")));
                    kv(ui, t("จำนวนช่วงข้อมูล"), &d.image.segments.len().to_string());
                    kv(ui, t("แก้ไปแล้ว"), &d.changed_text());
                });
                if d.image.segments.len() > 1 {
                    ui.add_space(4.0);
                    for s in d.image.segments.iter().take(30) {
                        ui.label(RichText::new(format!("0x{:08X} – 0x{:08X}  ({})", s.start, s.start + s.len - 1, human(s.len))).monospace().color(MUTED));
                    }
                }
            });
            card().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                section(ui, t("ค่าแฮช (ไว้ตรวจว่าไฟล์ไม่ถูกเปลี่ยน)"));
                let now = ecu_core::hash::all(&d.image.data);
                egui::Grid::new("hashes").num_columns(2).spacing([14.0, 5.0]).show(ui, |ui| {
                    for (k, v) in [("MD5", &now.md5), ("SHA-1", &now.sha1), ("SHA-256", &now.sha256), ("CRC32", &now.crc32)] {
                        ui.label(k);
                        mono(ui, v);
                        ui.end_row();
                    }
                });
                if d.image.format != Format::Bin || now != d.data_hashes {
                    ui.add_space(4.0);
                    ui.label(RichText::new(t("แฮชด้านบนคำนวณจากข้อมูลในหน่วยความจำ (ตรงกันระหว่าง BIN กับ HEX ของข้อมูลชุดเดียวกัน) แฮชของไฟล์บนดิสก์:")).size(12.0).color(MUTED));
                    ui.label(RichText::new(format!("SHA-256 {}", d.file_hashes.sha256)).size(11.5).monospace().color(MUTED));
                }
                if now != d.data_hashes {
                    note(ui, t("ข้อมูลถูกแก้ไขแล้ว แฮชจึงต่างจากตอนเปิดไฟล์"), AMBER);
                }
            });
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, t("ข้อความที่พบในไฟล์"));
            help(ui, pro, t("มักเป็นเลขซอฟต์แวร์ เลขชิ้นส่วน หรือวันที่ ช่วยระบุว่าเป็นกล่องรุ่นไหน โปรแกรมแสดงตามที่เจอเท่านั้น ไม่ได้เดาความหมาย"));
            if d.ids.is_empty() {
                ui.label(RichText::new(t("ไม่พบข้อความที่น่าจะเป็นรหัส")).color(MUTED));
            }
            egui::Grid::new("ids").num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
                for f in &d.ids {
                    if ui.link(RichText::new(format!("0x{:08X}", d.image.base + f.offset as u64)).monospace()).clicked() {
                        jump = Some(f.offset);
                    }
                    ui.label(RichText::new(&f.text).monospace());
                    ui.end_row();
                }
            });
        });
    });
    if to_maps {
        app.page = crate::Page::Maps;
    }
    if let Some(o) = jump {
        app.studio.jump(o);
    }
}

fn entry_bytes(n: usize) -> String {
    n.to_string()
}

// ------------------------------------------------------------------ hex view

const PER_ROW: usize = 16;

fn hex(app: &mut App, ui: &mut egui::Ui) {
    let mut pro = app.pro();
    let Some(d) = &mut app.doc else { return };
    if d.tune.is_some() {
        // a changed byte could break the text file; its values are edited as maps
        pro = false;
        note(ui, t("นี่คือไฟล์ข้อความ หน้า Hex จึงดูได้อย่างเดียวและแสดงไฟล์ตามที่เปิดมา แก้ค่าได้ที่หน้าแมป"), BLUE);
    }
    let st = &mut app.studio;
    let len = d.image.len();
    if len == 0 {
        return;
    }
    st.cursor = st.cursor.min(len - 1);
    let cmp = app.cmp.as_ref().map(|c| &c.image.data);
    // top line: go to, cursor info
    let mut msg = None;
    ui.horizontal(|ui| {
        ui.label(t("ไปที่ที่อยู่"));
        let r = ui.add(egui::TextEdit::singleline(&mut st.goto).hint_text("0x1234").desired_width(110.0));
        if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button(t("ไป")).clicked() {
            let s = st.goto.trim().trim_start_matches("0x").trim_start_matches("0X");
            match u64::from_str_radix(s, 16).ok().and_then(|a| d.image.offset_of(a)) {
                Some(o) => {
                    st.cursor = o;
                    st.scroll_to = Some(o / PER_ROW);
                }
                None => msg = Some(t("ที่อยู่นี้อยู่นอกไฟล์").to_string()),
            }
        }
        ui.separator();
        ui.label(RichText::new(format!("{} 0x{:08X}", t("ตำแหน่ง"), d.image.base + st.cursor as u64)).monospace());
        if cmp.is_some() {
            chip(ui, t("สีส้ม = ต่างจากไฟล์เทียบ"), ORANGE);
        }
        chip(ui, t("สีเหลือง = แก้แล้ว"), AMBER);
        if !st.hits.is_empty() {
            chip(ui, t("สีฟ้า = ผลค้นหา"), BLUE);
        }
    });
    if let Some(m) = msg {
        st.note = m;
    }
    if !st.note.is_empty() && st.hits.is_empty() {
        ui.label(RichText::new(&st.note).color(AMBER));
    }
    help(ui, pro || d.tune.is_some(), t("แต่ละแถวคือ 16 ไบต์: ซ้ายคือที่อยู่ กลางคือค่าเลขฐานสิบหก ขวาคือตัวอักษร คลิกเลือกไบต์เพื่อดูค่าในหลายรูปแบบด้านขวา (โหมดมือใหม่ดูได้อย่างเดียว เปิดโหมดมืออาชีพเพื่อแก้)"));

    let font = FontId::monospace(13.0);
    let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let row_h = 19.0;
    let rows = len.div_ceil(PER_ROW);
    let hex_x = cw * 11.0;
    let asc_x = hex_x + cw * (PER_ROW as f32 * 3.0 + 2.0);
    let width = asc_x + cw * PER_ROW as f32 + 8.0;
    let hit_len = st.hit_len.max(1);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical().id_salt("hexview").auto_shrink([false, false]).max_width(width + 20.0);
        if let Some(r) = st.scroll_to.take() {
            area = area.vertical_scroll_offset((r.saturating_sub(5)) as f32 * row_h);
        }
        let out = area.show_rows(ui, row_h, rows, |ui, range| {
            ui.vertical(|ui| for r in range {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());
                let p = ui.painter_at(rect);
                let start = r * PER_ROW;
                let addr = d.image.base + start as u64;
                p.text(rect.min + Vec2::new(0.0, 2.0), egui::Align2::LEFT_TOP, format!("{addr:08X}"), font.clone(), MUTED);
                for i in 0..PER_ROW {
                    let o = start + i;
                    if o >= len {
                        break;
                    }
                    let b = d.image.data[o];
                    let hx = rect.min.x + hex_x + i as f32 * cw * 3.0;
                    let ax = rect.min.x + asc_x + i as f32 * cw;
                    let mut bg = None;
                    let changed = d.original.get(o).is_some_and(|x| *x != b);
                    if cmp.is_some_and(|c| c.get(o) != Some(&b)) {
                        bg = Some(ORANGE.linear_multiply(0.35));
                    }
                    if changed {
                        bg = Some(AMBER.linear_multiply(0.45));
                    }
                    if !st.hits.is_empty() {
                        let k = st.hits.partition_point(|h| *h + hit_len <= o);
                        if st.hits.get(k).is_some_and(|h| *h <= o) {
                            bg = Some(BLUE.linear_multiply(0.45));
                        }
                    }
                    let cur = o == st.cursor;
                    if cur {
                        bg = Some(if st.focus { ACCENT } else { ACCENT.linear_multiply(0.6) });
                    }
                    if let Some(c) = bg {
                        p.rect_filled(Rect::from_min_size(Pos2::new(hx - 2.0, rect.min.y + 1.0), Vec2::new(cw * 2.0 + 4.0, row_h - 2.0)), 3.0, c);
                        p.rect_filled(Rect::from_min_size(Pos2::new(ax, rect.min.y + 1.0), Vec2::new(cw, row_h - 2.0)), 2.0, c);
                    }
                    let col = if cur { DARK_ON_ACCENT } else if b == 0xFF || b == 0x00 { Color32::from_rgb(105, 113, 130) } else { TEXT };
                    let txt = if cur && st.nibble.is_some() { format!("{:X}_", st.nibble.unwrap()) } else { format!("{b:02X}") };
                    p.text(Pos2::new(hx, rect.min.y + 2.0), egui::Align2::LEFT_TOP, txt, font.clone(), col);
                    let ch = if (0x20..0x7F).contains(&b) { b as char } else { '.' };
                    p.text(Pos2::new(ax, rect.min.y + 2.0), egui::Align2::LEFT_TOP, ch.to_string(), font.clone(), if cur { DARK_ON_ACCENT } else { MUTED });
                }
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let x = pos.x - rect.min.x;
                        let i = if x >= asc_x { ((x - asc_x) / cw) as usize } else if x >= hex_x { ((x - hex_x) / (cw * 3.0)) as usize } else { 0 };
                        if i < PER_ROW && start + i < len {
                            st.cursor = start + i;
                            st.nibble = None;
                        }
                    }
                    st.focus = true;
                }
            });
        });
        let view_rows = (out.inner_rect.height() / row_h) as usize;
        if ui.input(|i| i.pointer.any_click()) && !out.inner_rect.contains(ui.input(|i| i.pointer.interact_pos().unwrap_or_default())) {
            st.focus = false;
        }
        // keyboard
        if st.focus {
            let mut wrote = None;
            ui.input(|i| {
                let mut moved = None;
                if i.key_pressed(egui::Key::ArrowRight) {
                    moved = Some(st.cursor + 1);
                }
                if i.key_pressed(egui::Key::ArrowLeft) {
                    moved = Some(st.cursor.saturating_sub(1));
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    moved = Some(st.cursor + PER_ROW);
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    moved = Some(st.cursor.saturating_sub(PER_ROW));
                }
                if i.key_pressed(egui::Key::PageDown) {
                    moved = Some(st.cursor + PER_ROW * view_rows.max(1));
                }
                if i.key_pressed(egui::Key::PageUp) {
                    moved = Some(st.cursor.saturating_sub(PER_ROW * view_rows.max(1)));
                }
                if let Some(m) = moved {
                    st.cursor = m.min(len - 1);
                    st.nibble = None;
                    st.scroll_to = Some(st.cursor / PER_ROW);
                }
                if pro {
                    for e in &i.events {
                        if let egui::Event::Text(s) = e {
                            for c in s.chars() {
                                if let Some(v) = c.to_digit(16) {
                                    match st.nibble.take() {
                                        None => st.nibble = Some(v as u8),
                                        Some(hi) => wrote = Some((st.cursor, hi << 4 | v as u8)),
                                    }
                                }
                            }
                        }
                    }
                }
            });
            if let Some((o, v)) = wrote {
                d.write(o, &[v]);
                st.cursor = (o + 1).min(len - 1);
            }
            if pro && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                d.do_undo();
            }
            if pro && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)) {
                d.do_redo();
            }
        }
        // inspector
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.vertical(|ui| {
            card().show(ui, |ui| {
                ui.set_width(250.0);
                section(ui, t("ค่าที่ตำแหน่งนี้"));
                let o = st.cursor;
                let get = |n: usize| d.image.data.get(o..o + n).map(|b| b.to_vec());
                egui::Grid::new("insp").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
                    if let Some(b) = get(1) {
                        kv(ui, "u8 / i8", &format!("{} / {}", b[0], b[0] as i8));
                        kv(ui, "bin", &format!("{:08b}", b[0]));
                    }
                    if let Some(b) = get(2) {
                        kv(ui, "u16 BE", &u16::from_be_bytes([b[0], b[1]]).to_string());
                        kv(ui, "u16 LE", &u16::from_le_bytes([b[0], b[1]]).to_string());
                        kv(ui, "i16 BE", &i16::from_be_bytes([b[0], b[1]]).to_string());
                        kv(ui, "i16 LE", &i16::from_le_bytes([b[0], b[1]]).to_string());
                    }
                    if let Some(b) = get(4) {
                        let a = [b[0], b[1], b[2], b[3]];
                        kv(ui, "u32 BE", &u32::from_be_bytes(a).to_string());
                        kv(ui, "u32 LE", &u32::from_le_bytes(a).to_string());
                        kv(ui, "f32 BE", &format!("{:.6}", f32::from_be_bytes(a)));
                        kv(ui, "f32 LE", &format!("{:.6}", f32::from_le_bytes(a)));
                    }
                    if let (Some(c), Some(b)) = (cmp, get(1)) {
                        kv(ui, t("ไฟล์เทียบ"), &c.get(o).map(|x| format!("{x:02X} ({})", if *x == b[0] { t("เท่ากัน") } else { t("ต่าง") })).unwrap_or_else(|| "–".into()));
                    }
                    if let Some(x) = d.original.get(o) {
                        kv(ui, t("ตอนเปิดไฟล์"), &format!("{x:02X}"));
                    }
                });
                if pro {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("คลิกที่ไบต์แล้วพิมพ์เลขฐานสิบหก (0-9 A-F) เพื่อแก้ · Ctrl+Z ย้อน · Ctrl+Y ทำซ้ำ")).size(12.0).color(MUTED));
                    if let Some(x) = d.original.get(o) {
                        if *x != d.image.data[o] && ui.button(t("คืนค่าเดิมไบต์นี้")).clicked() {
                            let v = *x;
                            d.write(o, &[v]);
                        }
                    }
                }
            });
        });
    });
}

// ------------------------------------------------------------------ compare

fn compare_tab(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    help(ui, pro, t("เทียบไฟล์ที่เปิดกับอีกไฟล์ (เช่นไฟล์ต้นฉบับ) เพื่อดูว่าไบต์ไหนต่างกัน ช่วงที่ต่างกันมักเป็นตำแหน่งแมปที่ถูกจูน"));
    let (Some(d), Some(c)) = (&mut app.doc, &app.cmp) else {
        note(ui, t("ยังไม่มีไฟล์เทียบ: กด \"เปิดไฟล์เทียบ\" ด้านบน หรือเลือกไฟล์ในคลังแล้วกด \"ใช้เป็นไฟล์เทียบ\""), MUTED);
        return;
    };
    let st = &mut app.studio;
    let mut msg = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("A: {}", d.name)).strong());
        ui.label("⇄");
        ui.label(RichText::new(format!("B: {}", c.name)).strong());
        ui.separator();
        ui.label(t("รวมช่วงที่ห่างกันไม่เกิน"));
        if ui.add(egui::DragValue::new(&mut st.join).range(0..=256).suffix(" B")).changed() {
            st.diff = None;
        }
        if ui.button(t("เทียบใหม่")).clicked() {
            st.diff = None;
        }
        if ui.button(t("ปิดไฟล์เทียบ")).clicked() {
            msg = Some(());
        }
    });
    if msg.is_some() {
        app.cmp = None;
        app.studio.diff = None;
        return;
    }
    if let (Some(a), Some(b)) = (&d.tune, &c.tune) {
        if let Some(name) = tune_diff(ui, a, b) {
            app.maps.open_compare(&name);
            app.page = crate::Page::Maps;
        }
        return;
    }
    if d.image.base != c.image.base {
        note(ui, &tf("สองไฟล์เริ่มที่ที่อยู่ต่างกัน (0x{0} กับ 0x{1}) โปรแกรมเทียบตามลำดับไบต์ในไฟล์", &[format!("{:X}", d.image.base), format!("{:X}", c.image.base)]), AMBER);
    }
    let rep = st.diff.get_or_insert_with(|| compare::diff(&d.image.data, &c.image.data, st.join)).clone();
    if rep.ranges.is_empty() {
        note(ui, t("✓ สองไฟล์เหมือนกันทุกไบต์"), GREEN);
        return;
    }
    ui.horizontal(|ui| {
        chip(ui, &tf("ต่างกัน {0} ไบต์", &[rep.bytes_changed.to_string()]), ORANGE);
        chip(ui, &tf("{0} ช่วง", &[rep.ranges.len().to_string()]), ORANGE);
        if rep.size_a != rep.size_b {
            chip(ui, &tf("ขนาดไม่เท่ากัน ({0} กับ {1})", &[human(rep.size_a as u64), human(rep.size_b as u64)]), RED);
        }
        if pro && rep.size_a == rep.size_b && ui.button(t("คืนทั้งไฟล์ให้เหมือน B")).on_hover_text(t("คัดลอกทุกช่วงที่ต่างจากไฟล์ B มาใส่ (ย้อนได้)")).clicked() {
            for r in &rep.ranges {
                let b = c.image.data[r.start..r.start + r.len].to_vec();
                d.write(r.start, &b);
            }
            st.diff = None;
        }
    });
    ui.add_space(4.0);
    let mut jump = None;
    let mut restore = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 24.0, rep.ranges.len(), |ui, range| {
        egui::Grid::new("diffs").striped(true).num_columns(5).spacing([12.0, 4.0]).min_row_height(20.0).show(ui, |ui| {
            for i in range {
                let r = rep.ranges[i];
                if ui.link(RichText::new(format!("0x{:08X}", d.image.base + r.start as u64)).monospace()).clicked() {
                    jump = Some(r.start);
                }
                ui.label(RichText::new(tf("{0} ไบต์", &[r.len.to_string()])).color(MUTED));
                let n = r.len.min(8);
                let a = d.image.data.get(r.start..r.start + n).map(hexs).unwrap_or_default();
                let b = c.image.data.get(r.start..r.start + n).map(hexs).unwrap_or_default();
                ui.label(RichText::new(format!("A {a}")).monospace());
                ui.label(RichText::new(format!("B {b}")).monospace().color(ORANGE));
                if pro && r.start + r.len <= c.image.data.len().min(d.image.data.len()) {
                    if ui.small_button(t("ใช้ค่าจาก B")).clicked() {
                        restore = Some(r);
                    }
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
    });
    if let Some(r) = restore {
        let b = c.image.data[r.start..r.start + r.len].to_vec();
        d.write(r.start, &b);
        st.diff = None;
    }
    if let Some(o) = jump {
        st.jump(o);
    }
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ search

/// What differs between two tunes, by name. Returns the map that was clicked.
fn tune_diff(ui: &mut egui::Ui, a: &crate::doc::TuneDoc, b: &crate::doc::TuneDoc) -> Option<String> {
    let mut open = None;
    let img = b.tune.image_like(&a.tune);
    let mut rows: Vec<(&str, String)> = vec![];
    let mut missing = 0;
    for def in &a.defs {
        let Ok(diff) = ecu_maps::map::compare(def, &a.doc.image, &img) else { continue };
        if diff.iter().flatten().any(|v| v.is_nan()) {
            missing += 1;
            continue;
        }
        let n = diff.iter().flatten().filter(|v| **v != 0.0).count();
        if n > 0 {
            rows.push((&def.name, tf("{0} จาก {1} ช่อง", &[n.to_string(), def.cells().to_string()])));
        }
    }
    let texts: Vec<(&str, &str, &str)> = a.tune.texts.iter().filter_map(|x| b.tune.texts.iter().find(|y| y.name == x.name && y.value != x.value).map(|y| (x.name.as_str(), x.value.as_str(), y.value.as_str()))).collect();
    if rows.is_empty() && texts.is_empty() && missing == 0 {
        note(ui, t("✓ ค่าในสองไฟล์จูนเหมือนกันทั้งหมด"), GREEN);
        return None;
    }
    if missing > 0 {
        note(ui, &tf("ไฟล์ B ไม่มี {0} รายการที่ไฟล์ A มี หรือมีขนาดไม่เท่ากัน (มักเป็นเพราะเฟิร์มแวร์คนละรุ่น)", &[missing.to_string()]), AMBER);
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        section(ui, &format!("{} ({})", t("แมปที่ต่างกัน"), rows.len()));
        egui::Grid::new("tunediff").num_columns(2).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
            for (name, n) in &rows {
                if ui.link(*name).clicked() {
                    open = Some(name.to_string());
                }
                ui.label(n);
                ui.end_row();
            }
        });
        section(ui, &format!("{} ({})", t("ค่าตั้งแบบข้อความที่ต่างกัน"), texts.len()));
        egui::Grid::new("tunetexts").num_columns(3).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
            for (name, x, y) in &texts {
                ui.label(*name);
                ui.label(format!("A: {x}"));
                ui.label(format!("B: {y}"));
                ui.end_row();
            }
        });
    });
    open
}

fn search_tab(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let Some(d) = &app.doc else { return };
    let st = &mut app.studio;
    help(ui, pro, t("ค้นหาเลขฐานสิบหก (เช่น \"12 34 ?? 56\" โดย ?? แทนค่าอะไรก็ได้) หรือข้อความ เช่นเลขซอฟต์แวร์"));
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.text_mode, false, t("เลขฐานสิบหก"));
        ui.selectable_value(&mut st.text_mode, true, t("ข้อความ"));
        let r = ui.add(egui::TextEdit::singleline(&mut st.query).desired_width(320.0).hint_text(if st.text_mode { "0261S06123" } else { "DE AD ?? EF" }));
        let go = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || primary(ui, t("ค้นหา"), !st.query.trim().is_empty());
        if go {
            let p = if st.text_mode { Some(search::text(&st.query)) } else { search::parse_hex(&st.query) };
            match p {
                Some(p) => {
                    st.hits = search::find_all(&d.image.data, &p, 5000);
                    st.hit_len = p.len();
                    st.note = if st.hits.len() >= 5000 { t("แสดง 5000 รายการแรก").into() } else { tf("พบ {0} ตำแหน่ง", &[st.hits.len().to_string()]) };
                }
                None => {
                    st.hits.clear();
                    st.note = t("รูปแบบเลขฐานสิบหกไม่ถูกต้อง (ใช้ 0-9 A-F และ ?? เป็นคู่)").into();
                }
            }
        }
        ui.label(RichText::new(&st.note).color(MUTED));
    });
    ui.add_space(4.0);
    let mut jump = None;
    let hits = st.hits.clone();
    let n = st.hit_len;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 20.0, hits.len(), |ui, range| {
        for i in range {
            let o = hits[i];
            ui.horizontal(|ui| {
                if ui.link(RichText::new(format!("0x{:08X}", d.image.base + o as u64)).monospace()).clicked() {
                    jump = Some(o);
                }
                let s = o.saturating_sub(4);
                let e = (o + n + 4).min(d.image.len());
                ui.label(RichText::new(hexs(&d.image.data[s..e])).monospace().color(MUTED));
            });
        }
    });
    if let Some(o) = jump {
        st.jump(o);
    }
}

//! Talking to a car through an ELM327 adapter (or the simulator). Read-only except "clear codes".

use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use ecu_obd::elm::DtcKind;
use ecu_obd::pid::{self, Readiness};
use ecu_obd::transport::{Serial, Tcp, Transport};
use ecu_obd::Elm;

use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::*;
use crate::App;

#[derive(Clone, PartialEq)]
pub enum Link {
    Serial(String, u32),
    Tcp(String),
    Simulator,
}

pub enum Cmd {
    Connect(Link),
    Disconnect,
    ReadAll,
    Clear,
    Live(Vec<u8>),
    StopLive,
}

enum Ev {
    Connected { version: String, protocol: String, adapter: String, pids: Vec<u8> },
    Failed(String),
    Status(String),
    Report(Box<Report>),
    Live(Vec<(u8, f64)>),
    Cleared,
    Disconnected,
    Log(Vec<String>),
}

#[derive(Default, Clone)]
pub struct Report {
    pub time: String,
    pub voltage: Option<f64>,
    pub readiness: Option<Readiness>,
    pub stored: Vec<String>,
    pub pending: Vec<String>,
    pub permanent: Vec<String>,
    pub freeze_dtc: Option<String>,
    pub freeze: Vec<(u8, f64)>,
    pub vin: Option<String>,
    pub calids: Vec<String>,
    pub errors: Vec<String>,
}

pub struct State {
    tx: Option<Sender<Cmd>>,
    rx: Option<Receiver<Ev>>,
    pub connected: bool,
    busy: bool,
    pub sim: bool,
    link_kind: usize,
    ports: Vec<String>,
    port: String,
    baud: u32,
    tcp: String,
    pub info: Option<(String, String, String)>,
    status: String,
    pub report: Option<Report>,
    supported: Vec<u8>,
    chosen: Vec<u8>,
    live_on: bool,
    started: Option<Instant>,
    pub history: BTreeMap<u8, VecDeque<(f64, f64)>>,
    latest: BTreeMap<u8, f64>,
    recording: Option<Vec<(f64, Vec<(u8, f64)>)>>,
    log: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            tx: None,
            rx: None,
            connected: false,
            busy: false,
            sim: false,
            link_kind: 0,
            ports: Serial::ports(),
            port: String::new(),
            baud: 38400,
            tcp: "192.168.0.10:35000".into(),
            info: None,
            status: String::new(),
            report: None,
            supported: vec![],
            chosen: vec![0x0C, 0x0D, 0x05, 0x04, 0x11, 0x42],
            live_on: false,
            started: None,
            history: BTreeMap::new(),
            latest: BTreeMap::new(),
            recording: None,
            log: vec![],
        }
    }
}

fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Ev>, ctx: egui::Context) {
    let send = |e: Ev| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    let mut elm: Option<Elm> = None;
    let mut live: Vec<u8> = vec![];
    loop {
        let cmd = if live.is_empty() {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        } else {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        };
        match cmd {
            Some(Cmd::Connect(link)) => {
                send(Ev::Status(t("กำลังเชื่อมต่อ… (หาโปรโตคอลของรถอาจใช้เวลาถึง 15 วินาที)").into()));
                let tr: Result<Box<dyn Transport>, ecu_obd::Error> = match &link {
                    Link::Serial(p, b) => Serial::open(p, *b).map(|s| Box::new(s) as Box<dyn Transport>),
                    Link::Tcp(a) => Tcp::connect(a).map(|s| Box::new(s) as Box<dyn Transport>),
                    Link::Simulator => Ok(Box::new(ecu_obd::sim::Simulator::default())),
                };
                match tr.and_then(Elm::connect) {
                    Ok(mut e) => {
                        let pids = e.supported_pids().unwrap_or_default();
                        send(Ev::Connected { version: e.version.clone(), protocol: e.protocol.clone(), adapter: e.adapter(), pids });
                        send(Ev::Log(std::mem::take(&mut e.log)));
                        elm = Some(e);
                    }
                    Err(e) => send(Ev::Failed(e.to_string())),
                }
            }
            Some(Cmd::Disconnect) => {
                live.clear();
                if let Some(e) = elm.take() {
                    e.close();
                }
                send(Ev::Disconnected);
            }
            Some(Cmd::ReadAll) => {
                let Some(e) = &mut elm else { continue };
                send(Ev::Status(t("กำลังอ่านข้อมูลจากรถ…").into()));
                let mut r = Report { time: now_text(), ..Default::default() };
                r.voltage = e.voltage().ok();
                match e.readiness() {
                    Ok(x) => r.readiness = Some(x),
                    Err(x) => r.errors.push(r_err("Readiness", x)),
                }
                for (k, dst) in [(DtcKind::Stored, 0), (DtcKind::Pending, 1), (DtcKind::Permanent, 2)] {
                    match e.dtcs(k) {
                        Ok(v) => match dst {
                            0 => r.stored = v,
                            1 => r.pending = v,
                            _ => r.permanent = v,
                        },
                        Err(x) => r.errors.push(r_err("DTC", x)),
                    }
                }
                if let Ok(Some(c)) = e.freeze_dtc() {
                    r.freeze_dtc = Some(c);
                    for id in [0x04, 0x05, 0x06, 0x07, 0x0B, 0x0C, 0x0D, 0x0F, 0x11, 0x42] {
                        if let Some(p) = pid::get(id) {
                            if let Ok(v) = e.freeze(p) {
                                r.freeze.push((id, v));
                            }
                        }
                    }
                }
                r.vin = e.vin().ok();
                r.calids = e.calibration_ids().unwrap_or_default();
                send(Ev::Log(std::mem::take(&mut e.log)));
                send(Ev::Report(Box::new(r)));
            }
            Some(Cmd::Clear) => {
                let Some(e) = &mut elm else { continue };
                match e.clear_dtcs() {
                    Ok(()) => send(Ev::Cleared),
                    Err(x) => send(Ev::Failed(tf("ลบรหัสไม่สำเร็จ: {0}", &[x.to_string()]))),
                }
                send(Ev::Log(std::mem::take(&mut e.log)));
            }
            Some(Cmd::Live(p)) => live = p,
            Some(Cmd::StopLive) => live.clear(),
            None => {}
        }
        if !live.is_empty() {
            let Some(e) = &mut elm else {
                live.clear();
                continue;
            };
            let mut vals = vec![];
            for id in &live {
                if let Some(p) = pid::get(*id) {
                    if let Ok(v) = e.live(p) {
                        vals.push((*id, v));
                    }
                }
            }
            e.log.clear();
            send(Ev::Live(vals));
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

fn r_err(what: &str, e: ecu_obd::Error) -> String {
    format!("{what}: {e}")
}

impl State {
    pub fn demo(&mut self, ctx: &egui::Context) {
        self.link_kind = 2;
        self.start(ctx, Link::Simulator);
        self.live_on = true;
        self.started = Some(Instant::now());
        self.send(Cmd::Live(self.chosen.clone()));
    }

    pub fn active(&self) -> bool {
        self.busy || self.live_on
    }

    pub fn send(&mut self, c: Cmd) {
        if let Some(tx) = &self.tx {
            if matches!(c, Cmd::ReadAll | Cmd::Clear | Cmd::Connect(_)) {
                self.busy = true;
            }
            let _ = tx.send(c);
        }
    }

    fn start(&mut self, ctx: &egui::Context, link: Link) {
        if self.tx.is_none() {
            let (ctx_tx, worker_rx) = channel();
            let (worker_tx, ctx_rx) = channel();
            let c = ctx.clone();
            let _ = std::thread::Builder::new().name("obd".into()).spawn(move || worker(worker_rx, worker_tx, c));
            self.tx = Some(ctx_tx);
            self.rx = Some(ctx_rx);
        }
        self.sim = link == Link::Simulator;
        self.report = None;
        self.history.clear();
        self.latest.clear();
        self.send(Cmd::Connect(link));
    }

    pub fn poll(&mut self, _ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let mut evs: Vec<Ev> = vec![];
        loop {
            match rx.try_recv() {
                Ok(e) => evs.push(e),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // the worker stopped unexpectedly (details are in the error log)
                    self.tx = None;
                    self.rx = None;
                    self.connected = false;
                    self.live_on = false;
                    self.busy = false;
                    self.status = t("การเชื่อมต่อหยุดทำงานผิดปกติ กรุณาเชื่อมต่อใหม่").into();
                    break;
                }
            }
        }
        for e in evs {
            match e {
                Ev::Connected { version, protocol, adapter, pids } => {
                    self.connected = true;
                    self.busy = false;
                    self.info = Some((version, protocol, adapter));
                    self.supported = pids;
                    self.status = t("เชื่อมต่อแล้ว").into();
                    self.send(Cmd::ReadAll);
                }
                Ev::Failed(m) => {
                    self.busy = false;
                    self.status = m;
                }
                Ev::Status(s) => self.status = s,
                Ev::Report(r) => {
                    self.busy = false;
                    self.status = tf("อ่านข้อมูลเมื่อ {0}", &[r.time.clone()]);
                    self.report = Some(*r);
                }
                Ev::Live(v) => {
                    let tsec = self.started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
                    for (id, val) in &v {
                        self.latest.insert(*id, *val);
                        let h = self.history.entry(*id).or_default();
                        h.push_back((tsec, *val));
                        while h.len() > 1500 {
                            h.pop_front();
                        }
                    }
                    if let Some(rec) = &mut self.recording {
                        rec.push((tsec, v));
                    }
                }
                Ev::Cleared => {
                    self.busy = false;
                    self.status = t("ลบรหัสแล้ว").into();
                    self.send(Cmd::ReadAll);
                }
                Ev::Disconnected => {
                    self.connected = false;
                    self.live_on = false;
                    self.busy = false;
                    self.info = None;
                    self.status = t("ตัดการเชื่อมต่อแล้ว").into();
                }
                Ev::Log(l) => {
                    self.log.extend(l);
                    let n = self.log.len();
                    if n > 400 {
                        self.log.drain(..n - 400);
                    }
                }
            }
        }
    }

    /// The recording as CSV (time column first).
    fn recording_csv(&self) -> Option<String> {
        let rec = self.recording.as_ref()?;
        let ids: Vec<u8> = self.chosen.clone();
        let mut s = String::from("Time (s)");
        for id in &ids {
            let p = pid::get(*id)?;
            s.push_str(&format!(",{} ({})", p.name_en, p.unit));
        }
        s.push('\n');
        for (time, vals) in rec {
            s.push_str(&format!("{time:.3}"));
            for id in &ids {
                s.push(',');
                if let Some(v) = vals.iter().find(|x| x.0 == *id) {
                    s.push_str(&format!("{:.3}", v.1));
                }
            }
            s.push('\n');
        }
        Some(s)
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let ctx = ui.ctx().clone();
    help(ui, pro, t("ใช้กับอุปกรณ์ ELM327 (ตัวต่อ OBD ราคาไม่แพง) แบบสาย USB, บลูทูธ (จับคู่ใน Windows แล้วจะเป็นพอร์ต COM) หรือ Wi-Fi บิดกุญแจไปที่ ON หรือติดเครื่องก่อนเชื่อมต่อ หรือลองโหมดจำลองเพื่อดูหน้าจอโดยไม่ต้องมีรถ"));
    let st = &mut app.live;
    let mut clear = false;
    let mut to_datalog: Option<String> = None;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!st.connected && !st.busy, |ui| {
                ui.selectable_value(&mut st.link_kind, 0, t("สาย USB / บลูทูธ (COM)"));
                ui.selectable_value(&mut st.link_kind, 1, "Wi-Fi");
                ui.selectable_value(&mut st.link_kind, 2, t("โหมดจำลอง (ไม่ต้องมีรถ)"));
                match st.link_kind {
                    0 => {
                        if st.port.is_empty() {
                            st.port = app.settings.port.clone();
                        }
                        egui::ComboBox::from_id_salt("port").selected_text(if st.port.is_empty() { t("เลือกพอร์ต") } else { st.port.as_str() }).show_ui(ui, |ui| {
                            for p in st.ports.clone() {
                                ui.selectable_value(&mut st.port, p.clone(), p);
                            }
                        });
                        if ui.small_button("⟳").on_hover_text(t("หาพอร์ตใหม่")).clicked() {
                            st.ports = Serial::ports();
                        }
                        egui::ComboBox::from_id_salt("baud").selected_text(st.baud.to_string()).width(90.0).show_ui(ui, |ui| {
                            for b in [38400u32, 9600, 115200, 230400, 500000] {
                                ui.selectable_value(&mut st.baud, b, b.to_string());
                            }
                        });
                    }
                    1 => {
                        ui.add(egui::TextEdit::singleline(&mut st.tcp).desired_width(170.0));
                    }
                    _ => {}
                }
            });
            if !st.connected {
                let ok = st.link_kind != 0 || !st.port.is_empty();
                if primary(ui, t("🔌 เชื่อมต่อ"), ok && !st.busy) {
                    let link = match st.link_kind {
                        0 => Link::Serial(st.port.clone(), st.baud),
                        1 => Link::Tcp(st.tcp.trim().to_string()),
                        _ => Link::Simulator,
                    };
                    if let Link::Serial(p, b) = &link {
                        app.settings.port = p.clone();
                        app.settings.baud = *b;
                        app.settings.save();
                    }
                    st.start(&ctx, link);
                }
            } else {
                if ui.add_enabled(!st.busy, egui::Button::new(t("อ่านใหม่"))).clicked() {
                    st.send(Cmd::ReadAll);
                }
                if ui.button(t("ตัดการเชื่อมต่อ")).clicked() {
                    st.live_on = false;
                    st.send(Cmd::Disconnect);
                }
            }
            if st.busy {
                ui.spinner();
            }
            ui.label(RichText::new(&st.status).color(MUTED));
        });
        if st.sim && st.connected {
            note(ui, t("โหมดจำลอง: ค่าทั้งหมดในหน้านี้ถูกสร้างขึ้นเพื่อการเรียนรู้ ไม่ใช่ข้อมูลจากรถจริง"), AMBER);
        }
        if let Some((v, p, a)) = &st.info {
            ui.label(RichText::new(format!("{v} · {p} · {a}")).size(12.5).color(MUTED));
        }
    });
    if !st.connected {
        return;
    }
    ui.add_space(6.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if let Some(r) = &st.report {
            ui.columns(2, |cols| {
                card().show(&mut cols[0], |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, t("ข้อมูลรถ"));
                    egui::Grid::new("carinfo").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        kv(ui, "VIN", r.vin.as_deref().unwrap_or(t("(รถไม่ส่งมา)")));
                        kv(ui, t("เลขซอฟต์แวร์ (CALID)"), &if r.calids.is_empty() { t("(รถไม่ส่งมา)").to_string() } else { r.calids.join(", ") });
                        kv(ui, t("แรงดันแบตที่ขั้ว OBD"), &r.voltage.map(|v| format!("{v:.1} V")).unwrap_or_else(|| "–".into()));
                        if let Some(rd) = &r.readiness {
                            kv(ui, t("ไฟเตือนเครื่องยนต์"), if rd.mil_on { t("ติด") } else { t("ดับ") });
                            kv(ui, t("จำนวนรหัสตามกล่อง"), &rd.dtc_count.to_string());
                        }
                    });
                    if let Some(rd) = &r.readiness {
                        ui.add_space(4.0);
                        ui.label(RichText::new(t("ความพร้อมของระบบตรวจ (Readiness)")).strong());
                        ui.horizontal_wrapped(|ui| {
                            for (name, sup, done) in &rd.monitors {
                                if *sup {
                                    chip(ui, &format!("{} {}", if *done { "✓" } else { "…" }, t(name)), if *done { GREEN } else { AMBER });
                                }
                            }
                        });
                        help(ui, pro, t("\"…\" = ระบบยังตรวจตัวเองไม่ครบ (ปกติหลังลบโค้ดหรือถอดแบต ต้องขับสักระยะ) บางที่ใช้ตรวจสภาพรถ"));
                    }
                });
                card().show(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, t("รหัสปัญหา"));
                    let total = r.stored.len() + r.pending.len() + r.permanent.len();
                    if total == 0 {
                        note(ui, t("✓ ไม่พบรหัสปัญหา"), GREEN);
                    }
                    for (label, list) in [(t("ยืนยันแล้ว (ทำให้ไฟเตือนติด)"), &r.stored), (t("รอยืนยัน (pending)"), &r.pending), (t("ถาวร (ลบด้วยเครื่องสแกนไม่ได้)"), &r.permanent)] {
                        if list.is_empty() {
                            continue;
                        }
                        ui.label(RichText::new(label).strong());
                        for c in list {
                            if let Some(i) = ecu_dtc::lookup(c) {
                                crate::pages::dtc::explain(ui, &i);
                                ui.add_space(3.0);
                            }
                        }
                    }
                    if let Some(f) = &r.freeze_dtc {
                        ui.add_space(4.0);
                        ui.label(RichText::new(tf("ค่าตอนเกิดปัญหา (Freeze Frame) ของ {0}", &[f.clone()])).strong());
                        egui::Grid::new("ff").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                            for (id, v) in &r.freeze {
                                if let Some(p) = pid::get(*id) {
                                    kv(ui, t(p.name_th), &format!("{} {}", fmt_num(*v, 1), p.unit));
                                }
                            }
                        });
                    }
                    if total > 0 {
                        ui.add_space(6.0);
                        if danger(ui, t("ลบรหัสปัญหา"), !st.busy) {
                            clear = true;
                        }
                    }
                    for e in &r.errors {
                        ui.label(RichText::new(e).size(12.0).color(MUTED));
                    }
                });
            });
        }
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                section(ui, t("ค่าสด"));
                if !st.live_on {
                    if primary(ui, t("▶ เริ่ม"), !st.chosen.is_empty()) {
                        st.live_on = true;
                        st.started = Some(Instant::now());
                        st.history.clear();
                        st.send(Cmd::Live(st.chosen.clone()));
                    }
                } else if ui.button(t("⏸ หยุด")).clicked() {
                    st.live_on = false;
                    st.send(Cmd::StopLive);
                }
                if st.live_on {
                    if st.recording.is_none() {
                        if ui.button(t("⏺ บันทึกเป็น datalog")).clicked() {
                            st.recording = Some(vec![]);
                        }
                    } else {
                        chip(ui, &tf("⏺ กำลังบันทึก {0} แถว", &[st.recording.as_ref().map(|r| r.len()).unwrap_or(0).to_string()]), RED);
                    }
                }
                if st.recording.is_some() && ui.button(t("⏹ หยุดบันทึกและเก็บไฟล์")).clicked() {
                    if let Some(csv) = st.recording_csv() {
                        if let Some(p) = rfd::FileDialog::new().set_file_name(format!("datalog_{}{}.csv", chrono::Local::now().format("%Y%m%d_%H%M%S"), if st.sim { "_SIMULATED" } else { "" })).save_file() {
                            let _ = std::fs::write(&p, &csv);
                            to_datalog = Some(p.display().to_string());
                        }
                    }
                    st.recording = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for p in pid::PIDS {
                    if !st.supported.is_empty() && !st.supported.contains(&p.id) {
                        continue;
                    }
                    let mut on = st.chosen.contains(&p.id);
                    if ui.checkbox(&mut on, t(p.name_th)).changed() {
                        if on {
                            st.chosen.push(p.id);
                        } else {
                            st.chosen.retain(|x| *x != p.id);
                        }
                        if st.live_on {
                            st.send(Cmd::Live(st.chosen.clone()));
                        }
                    }
                }
            });
            ui.label(RichText::new(t("เลือกน้อยช่องจะอัปเดตเร็วขึ้น (ELM327 อ่านทีละค่า)")).size(12.0).color(MUTED));
            ui.add_space(4.0);
            let ids: Vec<u8> = st.chosen.iter().copied().filter(|id| pid::get(*id).is_some()).collect();
            grid_rows(ui, ids.len(), 190.0, 8.0, |ui, i| {
                {
                    let id = ids[i];
                    let p = pid::get(id).unwrap();
                    egui::Frame::new().fill(PANEL_2).corner_radius(10.0).inner_margin(10.0).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(170.0);
                            ui.add(egui::Label::new(RichText::new(t(p.name_th)).size(12.0).color(MUTED)).truncate());
                            let v = st.latest.get(&id).copied();
                            ui.label(RichText::new(v.map(|v| fmt_num(v, 1)).unwrap_or_else(|| "–".into())).size(26.0).strong().color(if st.sim { AMBER } else { TEXT }));
                            ui.label(RichText::new(p.unit).color(MUTED));
                        });
                    });
                }
            });
            if !st.history.is_empty() {
                use egui_plot::{Legend, Line, Plot};
                Plot::new("liveplot").height(220.0).legend(Legend::default()).show(ui, |pl| {
                    for (id, h) in &st.history {
                        let Some(p) = pid::get(*id) else { continue };
                        // scale each line to its own range so they fit one chart
                        let span = (p.max - p.min).max(1e-9);
                        let pts: Vec<[f64; 2]> = h.iter().map(|(x, v)| [*x, (v - p.min) / span * 100.0]).collect();
                        pl.line(Line::new(format!("{} (% {} {}–{})", t(p.name_th), t("ของช่วง"), p.min, p.max), pts));
                    }
                });
            }
        });
        if pro {
            egui::CollapsingHeader::new(t("บันทึกการสื่อสารกับอุปกรณ์")).show(ui, |ui| {
                for l in st.log.iter().rev().take(120) {
                    ui.label(RichText::new(l).monospace().size(11.5).color(MUTED));
                }
            });
        }
    });
    if clear {
        app.confirm = Some(Confirm {
            title: t("ลบรหัสปัญหาทั้งหมด?").into(),
            body: t("การลบจะล้างรหัส ค่า Freeze Frame และผลตรวจ Readiness ในกล่อง (รถต้องขับสักระยะกว่าจะตรวจครบอีกครั้ง) ถ้าต้นเหตุยังอยู่ รหัสจะกลับมา ควรดับเครื่องแต่เปิดสวิตช์กุญแจไว้ที่ ON ก่อนลบ").into(),
            yes: t("ลบรหัส").into(),
            danger: true,
            action: Action::ClearDtcs,
        });
    }
    if let Some(p) = to_datalog {
        app.datalog.load(std::path::Path::new(&p));
        app.toast(t("บันทึก datalog แล้ว เปิดดูได้ที่หน้า Datalog"), true);
    }
}

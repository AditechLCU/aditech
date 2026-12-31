//! Advanced UDS diagnostics, actuator/routine control, immobilizer diagnostics
//! and gated reprogramming. Works against the built-in simulator or a real
//! SLCAN USB-CAN adapter, driven by a loaded plugin (manufacturer data).

use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

use eframe::egui::{self, RichText};

use ecu_diag::{connect, dtc_to_string, LinkKind};
use ecu_plugin::{demo_plugin, EcuProfile, Plugin, Protocol, Trust};
use ecu_reprog::{FileChecksum, Guards, Job, Observer, Report, ReprogError, Step};
use ecu_transport::slcan::Bitrate;
use ecu_uds::{routine, DiagChannel, UdsClient};

use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::*;
use crate::App;

type Boxed = Box<dyn DiagChannel + Send>;

pub enum Cmd {
    Connect { kind: LinkKind, profile: Box<EcuProfile> },
    Disconnect,
    Identify,
    ReadDtcs,
    ClearDtcs,
    Routine { id: u16, data: Vec<u8>, name: String },
    Actuator { did: u16, on: Vec<u8>, off: Vec<u8>, name: String },
    Reprogram { image: ecu_core::Image, guards: Guards },
}

enum Ev {
    Connected,
    Failed(String),
    Status(String),
    Ident(Vec<(String, String)>),
    Immo(String),
    Dtcs(Vec<(String, u8)>),
    Routine { name: String, ok: bool, msg: String },
    Actuator { name: String, ok: bool },
    ReprogStep(String),
    ReprogDone { level: Level, msg: String },
    Disconnected,
}

/// How the result of a write is shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    /// Written, and the ECU confirmed the data.
    Verified,
    /// Written, but nothing checked the data in the ECU.
    Unverified,
    Failed,
}

fn label(d: &ecu_plugin::DidDef) -> String {
    if d.name_th.is_empty() { d.name.clone() } else { d.name_th.clone() }
}

fn immo_text(b: &[u8]) -> String {
    match b.first() {
        Some(1) => t("ระบบกันขโมยทำงานปกติ: เรียนรู้กุญแจแล้วและสื่อสารได้").into(),
        Some(0) => t("กล่องยังไม่ได้เรียนรู้กุญแจ (virgin) หรือระบบกันขโมยยังไม่พร้อม").into(),
        Some(_) => t("ระบบกันขโมยรายงานสถานะผิดปกติ ตรวจสอบรหัสปัญหาที่เกี่ยวข้อง").into(),
        None => t("อ่านสถานะระบบกันขโมยไม่ได้").into(),
    }
}

fn step_text(s: &Step) -> String {
    match s {
        Step::Preconditions => t("ตรวจเงื่อนไขความปลอดภัย").into(),
        Step::EnterSession => t("เข้าสู่โหมดโปรแกรม").into(),
        Step::SecurityAccess => t("ปลดล็อก security access").into(),
        Step::Erase => t("ลบหน่วยความจำเดิม").into(),
        Step::RequestDownload => t("ขอเริ่มเขียนข้อมูล").into(),
        Step::Transfer { done, total } => tf("กำลังเขียน {0}/{1} ไบต์", &[done.to_string(), total.to_string()]),
        Step::TransferExit => t("สิ้นสุดการถ่ายโอน").into(),
        Step::VerifyChecksum => t("ตรวจ checksum หลังเขียน").into(),
        Step::Reset => t("รีเซ็ตกล่อง").into(),
        Step::Done => t("เสร็จสมบูรณ์").into(),
    }
}

fn hex(b: &[u8]) -> String {
    if b.is_empty() { "–".into() } else { b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ") }
}

fn error_text(e: &ReprogError) -> String {
    match e {
        ReprogError::NoVerification => t("plugin ไม่มีทั้งสูตร checksum ของไฟล์และรูทีนตรวจหลังเขียน จึงเขียนไม่ได้").into(),
        ReprogError::UnknownRoutineResult(id) => tf("plugin ไม่ได้บอกว่าผลใดของรูทีน {0} แปลว่าข้อมูลถูกต้อง (checksum_routine_ok) จึงเขียนไม่ได้", &[format!("{id:#06X}")]),
        ReprogError::NoMemoryAddress => t("plugin ไม่ได้กำหนดที่อยู่หน่วยความจำที่จะเขียน (memory_address) ให้ถูกต้อง จึงเขียนไม่ได้").into(),
        ReprogError::FileHasGaps => t("ไฟล์มีช่วงที่อยู่ไม่ต่อเนื่องกัน โปรแกรมเขียนได้เฉพาะข้อมูลที่ต่อเนื่องเป็นช่วงเดียว").into(),
        ReprogError::AddressMismatch { file, plugin } => tf("ไฟล์เริ่มที่ {0} แต่ plugin กำหนดให้เขียนที่ {1}", &[format!("{file:#X}"), format!("{plugin:#X}")]),
        ReprogError::ChecksumRange => t("ช่วง checksum ใน plugin ไม่พอดีกับไฟล์นี้ (อาจเป็นไฟล์คนละรุ่นหรือไม่ครบ)").into(),
        ReprogError::FileChecksumMismatch { stored, computed } => tf("checksum ของไฟล์ไม่ตรง: ในไฟล์คือ {0} แต่คำนวณได้ {1}", &[format!("{stored:#X}"), format!("{computed:#X}")]),
        ReprogError::EcuVerifyFailed(status) => tf("กล่องไม่ยืนยันว่าข้อมูลที่เขียนถูกต้อง (ผลจากรูทีน: {0})", &[hex(status)]),
        other => other.to_string(),
    }
}

/// Says only what was really verified.
fn report_text(r: &Report) -> (Level, String) {
    if r.ecu_verified {
        (Level::Verified, t("เขียนครบแล้ว และกล่องยืนยันว่าข้อมูลถูกต้อง").into())
    } else {
        (Level::Unverified, t("เขียนครบแล้ว แต่ยังไม่ได้ตรวจข้อมูลในกล่องหลังเขียน เพราะ plugin ไม่ได้กำหนดรูทีนตรวจ").into())
    }
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Ev>, ctx: egui::Context) {
    let send = |e: Ev| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    let mut client: Option<UdsClient<Boxed>> = None;
    let mut profile: Option<EcuProfile> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Connect { kind, profile: p } => {
                let (tx_id, rx_id, ext) = match &p.protocol {
                    Protocol::UdsCan { tx_id, rx_id, ext } => (*tx_id, *rx_id, *ext),
                    Protocol::Kwp { .. } => {
                        send(Ev::Failed(t("โปรไฟล์นี้ใช้ KWP2000 บน K-Line ซึ่งต้องมีอุปกรณ์จริง (ตัวจำลองรองรับ UDS/CAN เท่านั้น)").into()));
                        continue;
                    }
                };
                match connect(&kind, tx_id, rx_id, ext) {
                    Ok(ch) => {
                        let mut c = UdsClient::new(ch);
                        let _ = c.diagnostic_session(0x03); // extended session (best effort)
                        client = Some(c);
                        profile = Some(*p);
                        send(Ev::Connected);
                    }
                    Err(e) => send(Ev::Failed(e.to_string())),
                }
            }
            Cmd::Disconnect => {
                client = None;
                profile = None;
                send(Ev::Disconnected);
            }
            Cmd::Identify => {
                if let (Some(c), Some(p)) = (&mut client, &profile) {
                    let mut out = vec![];
                    for d in p.dids.iter().filter(|d| d.did != 0x1A01) {
                        match c.read_data_by_id(d.did) {
                            Ok(b) => out.push((label(d), d.render(&b))),
                            Err(_) => out.push((label(d), "—".into())),
                        }
                    }
                    send(Ev::Ident(out));
                    if let Some(d) = p.dids.iter().find(|d| d.did == 0x1A01) {
                        match c.read_data_by_id(d.did) {
                            Ok(b) => send(Ev::Immo(immo_text(&b))),
                            Err(_) => send(Ev::Immo(t("อ่านสถานะระบบกันขโมยไม่ได้").into())),
                        }
                    }
                }
            }
            Cmd::ReadDtcs => {
                if let Some(c) = &mut client {
                    match c.read_dtcs_by_status_mask(0xFF) {
                        Ok(v) => send(Ev::Dtcs(v.iter().map(|d| (dtc_to_string(d.code), d.status)).collect())),
                        Err(e) => send(Ev::Failed(e.to_string())),
                    }
                }
            }
            Cmd::ClearDtcs => {
                if let Some(c) = &mut client {
                    match c.clear_diagnostic_information(0xFFFFFF) {
                        Ok(()) => {
                            send(Ev::Status(t("ลบรหัสปัญหาแล้ว").into()));
                            if let Ok(v) = c.read_dtcs_by_status_mask(0xFF) {
                                send(Ev::Dtcs(v.iter().map(|d| (dtc_to_string(d.code), d.status)).collect()));
                            }
                        }
                        Err(e) => send(Ev::Failed(e.to_string())),
                    }
                }
            }
            Cmd::Routine { id, data, name } => {
                if let Some(c) = &mut client {
                    match c.routine_control(routine::START, id, &data) {
                        // A positive response means "accepted"; the result is in the status bytes,
                        // whose meaning is manufacturer-specific, so they are shown as they are.
                        Ok(r) => send(Ev::Routine { name, ok: true, msg: tf("กล่องรับคำสั่งแล้ว (สถานะที่ตอบกลับ: {0})", &[hex(r.get(4..).unwrap_or(&[]))]) }),
                        Err(e) => send(Ev::Routine { name, ok: false, msg: e.to_string() }),
                    }
                }
            }
            Cmd::Actuator { did, on, off, name } => {
                if let Some(c) = &mut client {
                    let control = *on.first().unwrap_or(&0x03);
                    let r = c.io_control(did, control, on.get(1..).unwrap_or(&[]));
                    // Always hand control back to the ECU afterwards.
                    let off_ctrl = *off.first().unwrap_or(&0x00);
                    let _ = c.io_control(did, off_ctrl, off.get(1..).unwrap_or(&[]));
                    send(Ev::Actuator { name, ok: r.is_ok() });
                }
            }
            Cmd::Reprogram { image, guards } => {
                if let (Some(c), Some(p)) = (&mut client, &profile) {
                    let Some(cfg) = p.reprogram.clone() else {
                        send(Ev::ReprogDone { level: Level::Failed, msg: t("plugin ไม่ได้กำหนดการเขียนสำหรับ ECU นี้").into() });
                        continue;
                    };
                    let prov = p.security_provider();
                    let has = p.security.iter().any(|s| s.level == cfg.security_level);
                    let job = Job { config: &cfg, image: &image };
                    struct Obs {
                        /// The old content may already be gone.
                        touched: bool,
                        tx: Sender<Ev>,
                        ctx: egui::Context,
                    }
                    impl Observer for Obs {
                        fn on_step(&mut self, s: &Step) {
                            self.touched |= matches!(s, Step::Erase | Step::RequestDownload);
                            let _ = self.tx.send(Ev::ReprogStep(step_text(s)));
                            self.ctx.request_repaint();
                        }
                    }
                    let mut obs = Obs { touched: false, tx: tx.clone(), ctx: ctx.clone() };
                    match ecu_reprog::run(c, &job, &prov, has, guards, 0, &mut obs) {
                        Ok(r) => {
                            let (level, msg) = report_text(&r);
                            send(Ev::ReprogDone { level, msg });
                        }
                        Err(e) => {
                            let mut msg = error_text(&e);
                            if obs.touched {
                                msg = format!("{msg}\n{}", t("ข้อมูลในกล่องอาจไม่สมบูรณ์ อย่าปิดสวิตช์กุญแจหรือถอดสาย แล้วเขียนไฟล์ที่ถูกต้องซ้ำอีกครั้ง"));
                            }
                            send(Ev::ReprogDone { level: Level::Failed, msg });
                        }
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub struct ReprogUi {
    pub backup_saved: bool,
    pub voltage_ok: bool,
    pub file_validated: bool,
    pub running: bool,
    pub steps: Vec<String>,
    pub done: Option<(Level, String)>,
    /// Checksum result for the document state (`Doc::rev`) it was computed from.
    file_check: Option<(u64, Result<Option<FileChecksum>, String>)>,
}

pub struct State {
    tx: Option<Sender<Cmd>>,
    rx: Option<Receiver<Ev>>,
    pub connected: bool,
    busy: bool,
    sim: bool,
    status: String,
    link_kind: usize,
    port: String,
    ports: Vec<String>,
    serial_baud: u32,
    bitrate_idx: usize,
    plugin: Plugin,
    plugin_path: Option<String>,
    ecu_idx: usize,
    ident: Vec<(String, String)>,
    immo: Option<String>,
    dtcs: Vec<(String, u8)>,
    routine_log: Vec<(String, bool, String)>,
    pub reprog: ReprogUi,
}

const BITRATES: [(Bitrate, &str); 4] = [
    (Bitrate::B500k, "500 kbit/s"),
    (Bitrate::B250k, "250 kbit/s"),
    (Bitrate::B125k, "125 kbit/s"),
    (Bitrate::B1M, "1 Mbit/s"),
];

impl Default for State {
    fn default() -> Self {
        State {
            tx: None,
            rx: None,
            connected: false,
            busy: false,
            sim: false,
            status: String::new(),
            link_kind: 0,
            port: String::new(),
            ports: ecu_obd::transport::Serial::ports(),
            serial_baud: 115200,
            bitrate_idx: 0,
            plugin: demo_plugin(),
            plugin_path: None,
            ecu_idx: 0,
            ident: vec![],
            immo: None,
            dtcs: vec![],
            routine_log: vec![],
            reprog: ReprogUi::default(),
        }
    }
}

impl State {
    pub fn active(&self) -> bool {
        self.tx.is_some() && self.connected
    }

    fn ecu(&self) -> &EcuProfile {
        &self.plugin.ecus[self.ecu_idx.min(self.plugin.ecus.len().saturating_sub(1))]
    }

    pub fn send(&mut self, c: Cmd) {
        if let Some(tx) = &self.tx {
            if matches!(c, Cmd::Connect { .. } | Cmd::Identify | Cmd::ReadDtcs | Cmd::ClearDtcs) {
                self.busy = true;
            }
            let _ = tx.send(c);
        }
    }

    fn start(&mut self, ctx: &egui::Context, kind: LinkKind) {
        if self.tx.is_none() {
            let (ctx_tx, worker_rx) = channel();
            let (worker_tx, ctx_rx) = channel();
            let c = ctx.clone();
            let _ = std::thread::Builder::new().name("uds".into()).spawn(move || worker(worker_rx, worker_tx, c));
            self.tx = Some(ctx_tx);
            self.rx = Some(ctx_rx);
        }
        self.sim = matches!(kind, LinkKind::Simulator);
        self.ident.clear();
        self.immo = None;
        self.dtcs.clear();
        self.routine_log.clear();
        self.reprog.done = None;
        self.reprog.file_check = None;
        self.reprog.file_validated = false;
        self.reprog.steps.clear();
        let profile = Box::new(self.ecu().clone());
        self.busy = true;
        self.send(Cmd::Connect { kind, profile });
    }

    /// Start a simulator session (for demo screenshots).
    pub fn demo(&mut self, ctx: &egui::Context) {
        self.start(ctx, LinkKind::Simulator);
    }

    pub fn poll(&mut self, _ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let mut evs = vec![];
        loop {
            match rx.try_recv() {
                Ok(e) => evs.push(e),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.tx = None;
                    self.rx = None;
                    self.connected = false;
                    self.busy = false;
                    self.status = t("การเชื่อมต่อหยุดทำงานผิดปกติ").into();
                    break;
                }
            }
        }
        for e in evs {
            match e {
                Ev::Connected => {
                    self.connected = true;
                    self.busy = false;
                    self.status = t("เชื่อมต่อแล้ว").into();
                    self.send(Cmd::Identify);
                    self.send(Cmd::ReadDtcs);
                }
                Ev::Failed(m) => {
                    self.busy = false;
                    self.status = m;
                }
                Ev::Status(s) => self.status = s,
                Ev::Ident(v) => {
                    self.busy = false;
                    self.ident = v;
                }
                Ev::Immo(s) => self.immo = Some(s),
                Ev::Dtcs(v) => {
                    self.busy = false;
                    self.dtcs = v;
                }
                Ev::Routine { name, ok, msg } => self.routine_log.push((name, ok, msg)),
                Ev::Actuator { name, ok } => self.routine_log.push((
                    name,
                    ok,
                    if ok { t("สั่งทดสอบแล้ว (คืนการควบคุมให้กล่อง)").into() } else { t("กล่องปฏิเสธคำสั่ง").into() },
                )),
                Ev::ReprogStep(s) => {
                    self.reprog.running = true;
                    self.reprog.steps.push(s);
                }
                Ev::ReprogDone { level, msg } => {
                    self.reprog.running = false;
                    self.reprog.done = Some((level, msg));
                    if level != Level::Failed {
                        self.send(Cmd::Identify);
                    }
                }
                Ev::Disconnected => {
                    self.connected = false;
                    self.busy = false;
                    self.status = t("ตัดการเชื่อมต่อแล้ว").into();
                }
            }
        }
    }

    fn selected_bitrate(&self) -> Bitrate {
        BITRATES[self.bitrate_idx.min(BITRATES.len() - 1)].0
    }

    /// Guards collected from the UI (user_confirmed is set by the confirm modal).
    pub fn reprog_guards(&self) -> Guards {
        Guards {
            backup_saved: self.reprog.backup_saved,
            file_confirmed: self.reprog.file_validated,
            voltage_ok: self.reprog.voltage_ok,
            user_confirmed: true,
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pro = app.pro();
    let ctx = ui.ctx().clone();
    let doc_name = app.doc.as_ref().map(|d| d.name.clone());
    let doc_bytes_len = app.doc.as_ref().map(|d| d.image.real_bytes()).unwrap_or(0);

    help(ui, pro, t("หน้านี้คุยกับกล่องด้วยโปรโตคอล UDS (ISO 14229) ผ่าน CAN ต้องใช้ SLCAN (USB-CAN เช่น CANable) หรือเลือกโหมดจำลองเพื่อดูการทำงานทั้งหมดโดยไม่ต้องมีรถ ข้อมูลเฉพาะรถ (DID, routine, security) มาจาก plugin ที่โหลด"));

    let mut want_clear = false;
    let mut want_reprogram = false;
    let mut load_plugin: Option<std::path::PathBuf> = None;
    let mut use_demo = false;

    // The program computes the checksum itself, again after every change to the file.
    if app.advanced.connected {
        let rev = app.doc.as_ref().map(|d| d.rev);
        if app.advanced.reprog.file_check.as_ref().map(|c| c.0) != rev {
            // The user's "I checked this file" was about the previous contents.
            app.advanced.reprog.file_validated = false;
            app.advanced.reprog.file_check = match (&app.doc, &app.advanced.ecu().reprogram) {
                (Some(d), Some(_)) if d.tune.is_some() => Some((d.rev, Err(t("ไฟล์จูน .msq เขียนลงกล่องด้วยวิธีนี้ไม่ได้ ต้องใช้ไฟล์ดิบของกล่อง").to_string()))),
                (Some(d), Some(cfg)) => Some((d.rev, ecu_reprog::check_file(cfg, &d.image).map_err(|e| error_text(&e)))),
                _ => None,
            };
        }
    }

    {
        let st = &mut app.advanced;

        // ---- link + plugin ----
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!st.connected && !st.busy, |ui| {
                    ui.selectable_value(&mut st.link_kind, 0, t("โหมดจำลอง (ไม่ต้องมีรถ)"));
                    ui.selectable_value(&mut st.link_kind, 1, t("SLCAN (USB-CAN)"));
                    if st.link_kind == 1 {
                        egui::ComboBox::from_id_salt("uport")
                            .selected_text(if st.port.is_empty() { t("เลือกพอร์ต") } else { st.port.as_str() })
                            .show_ui(ui, |ui| {
                                for p in st.ports.clone() {
                                    ui.selectable_value(&mut st.port, p.clone(), p);
                                }
                            });
                        if ui.small_button("⟳").clicked() {
                            st.ports = ecu_obd::transport::Serial::ports();
                        }
                        egui::ComboBox::from_id_salt("ubit")
                            .selected_text(BITRATES[st.bitrate_idx].1)
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for (i, (_, n)) in BITRATES.iter().enumerate() {
                                    ui.selectable_value(&mut st.bitrate_idx, i, *n);
                                }
                            });
                    }
                });
                if !st.connected {
                    let ok = st.link_kind == 0 || !st.port.is_empty();
                    if primary(ui, t("🔌 เชื่อมต่อ"), ok && !st.busy) {
                        let kind = if st.link_kind == 0 {
                            LinkKind::Simulator
                        } else {
                            LinkKind::Slcan { path: st.port.clone(), serial_baud: st.serial_baud, bitrate: st.selected_bitrate() }
                        };
                        st.start(&ctx, kind);
                    }
                } else if ui.button(t("ตัดการเชื่อมต่อ")).clicked() {
                    st.send(Cmd::Disconnect);
                }
                if st.busy {
                    ui.spinner();
                }
                ui.label(RichText::new(&st.status).color(MUTED));
            });

            // plugin row
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let trust = st.plugin.trust();
                let (tcol, ttxt) = match trust {
                    Trust::IntegrityVerified => (GREEN, t("ตรวจความสมบูรณ์แล้ว")),
                    Trust::Unsigned => (AMBER, t("ยังไม่ได้ลงลายเซ็น")),
                };
                ui.label(t("Plugin:"));
                ui.label(RichText::new(&st.plugin.name).strong());
                chip(ui, ttxt, tcol);
                ui.add_enabled_ui(!st.connected, |ui| {
                    if ui.button(t("โหลด plugin (.ecuplugin)")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("plugin", &["ecuplugin", "json"]).pick_file() {
                            load_plugin = Some(p);
                        }
                    }
                    if ui.button(t("ใช้ plugin ตัวอย่าง")).clicked() {
                        use_demo = true;
                    }
                    if st.plugin.ecus.len() > 1 {
                        egui::ComboBox::from_id_salt("ecusel")
                            .selected_text(st.ecu().ecu_name.clone())
                            .show_ui(ui, |ui| {
                                for (i, e) in st.plugin.ecus.iter().enumerate() {
                                    ui.selectable_value(&mut st.ecu_idx, i, e.ecu_name.clone());
                                }
                            });
                    }
                });
            });
            if st.plugin.trust() == Trust::Unsigned {
                note(ui, t("plugin นี้ไม่มีลายเซ็นความสมบูรณ์ โหลดได้แต่โปรดใช้เฉพาะไฟล์จากแหล่งที่เชื่อถือได้"), AMBER);
            }
            if st.sim && st.connected {
                note(ui, t("โหมดจำลอง: ทุกค่าในหน้านี้เป็นข้อมูลสมมติเพื่อการเรียนรู้ ไม่ใช่รถจริง"), AMBER);
            }
        });

        if !st.connected {
            return;
        }

        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // ---- identification ----
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section(ui, t("ข้อมูลกล่อง (ECU identification)"));
                if ui.add_enabled(!st.busy, egui::Button::new(t("อ่านข้อมูลใหม่"))).clicked() {
                    st.send(Cmd::Identify);
                }
                egui::Grid::new("ident").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    for (k, v) in &st.ident {
                        kv(ui, k, v);
                    }
                });
            });

            // ---- immobilizer (diagnostics only) ----
            ui.add_space(6.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section(ui, t("ระบบกันขโมย (วินิจฉัยเท่านั้น)"));
                note(ui, t("โปรแกรมนี้อ่านสถานะและรหัสปัญหาของระบบกันขโมยเพื่อช่วยวินิจฉัยอาการสตาร์ทไม่ติด/ไฟกันขโมยขึ้น แต่ไม่มีฟังก์ชันอ่านรหัสลับกุญแจหรือโปรแกรม/จับคู่กุญแจ"), BLUE);
                ui.label(st.immo.clone().unwrap_or_else(|| t("— (ยังไม่ได้อ่าน หรือ plugin ไม่มี DID สถานะกันขโมย)").into()));
            });

            // ---- DTCs ----
            ui.add_space(6.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section(ui, t("รหัสปัญหา (DTC)"));
                ui.horizontal(|ui| {
                    if ui.add_enabled(!st.busy, egui::Button::new(t("อ่านรหัสปัญหา"))).clicked() {
                        st.send(Cmd::ReadDtcs);
                    }
                    if danger(ui, t("ลบรหัสปัญหา"), !st.dtcs.is_empty()) {
                        want_clear = true;
                    }
                });
                if st.dtcs.is_empty() {
                    ui.label(RichText::new(t("ไม่พบรหัสปัญหา")).color(MUTED));
                } else {
                    for (code, status) in &st.dtcs {
                        let tag = if status & 0x08 != 0 {
                            (t("ยืนยันแล้ว"), RED)
                        } else if status & 0x04 != 0 {
                            (t("รอยืนยัน"), AMBER)
                        } else {
                            (t("อื่น ๆ"), MUTED)
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(code).monospace().strong());
                            chip(ui, tag.0, tag.1);
                            ui.label(RichText::new(format!("status {status:#04X}")).size(11.5).color(MUTED));
                        });
                    }
                }
            });

            // ---- routines (incl. DPF regen) ----
            let routines = st.ecu().routines.clone();
            if !routines.is_empty() {
                ui.add_space(6.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, t("รูทีน / การบำรุงรักษา (routine control)"));
                    note(ui, t("รูทีนเหล่านี้เป็นขั้นตอนที่กล่องทำเอง เช่น การรีเจน DPF ตามขั้นตอนผู้ผลิต โปรแกรมเพียงสั่งเริ่มตาม routine ID ใน plugin"), BLUE);
                    for r in &routines {
                        let rname = if r.name_th.is_empty() { r.name.clone() } else { r.name_th.clone() };
                        ui.horizontal(|ui| {
                            if ui.add_enabled(pro, egui::Button::new(tf("▶ {0}", &[rname.clone()]))).clicked() {
                                st.send(Cmd::Routine { id: r.id, data: r.start_data.clone(), name: rname.clone() });
                            }
                            ui.label(RichText::new(format!("ID {:#06X} · {}", r.id, r.category)).size(11.5).color(MUTED));
                        });
                    }
                    if !pro {
                        ui.label(RichText::new(t("เปิดโหมดมืออาชีพเพื่อสั่งรูทีน")).size(11.5).color(MUTED));
                    }
                });
            }

            // ---- actuators ----
            let actuators = st.ecu().actuators.clone();
            if !actuators.is_empty() {
                ui.add_space(6.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, t("ทดสอบอุปกรณ์ (actuator test)"));
                    note(ui, t("สั่งให้อุปกรณ์ทำงานชั่วขณะเพื่อตรวจสอบ แล้วคืนการควบคุมให้กล่องทันที ทำกับรถที่จอดนิ่งและปลอดภัยเท่านั้น"), AMBER);
                    for a in &actuators {
                        let aname = if a.name_th.is_empty() { a.name.clone() } else { a.name_th.clone() };
                        if ui.add_enabled(pro, egui::Button::new(tf("⚙ {0}", &[aname.clone()]))).clicked() {
                            st.send(Cmd::Actuator { did: a.did, on: a.on.clone(), off: a.off.clone(), name: aname.clone() });
                        }
                    }
                    if !pro {
                        ui.label(RichText::new(t("เปิดโหมดมืออาชีพเพื่อทดสอบอุปกรณ์")).size(11.5).color(MUTED));
                    }
                });
            }

            if !st.routine_log.is_empty() {
                ui.add_space(6.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, t("ผลการสั่งงาน"));
                    for (name, ok, msg) in st.routine_log.iter().rev().take(8) {
                        ui.horizontal(|ui| {
                            chip(ui, if *ok { t("สำเร็จ") } else { t("ไม่สำเร็จ") }, if *ok { GREEN } else { RED });
                            ui.label(format!("{name} — {msg}"));
                        });
                    }
                });
            }

            // ---- reprogramming (gated) ----
            if pro {
                ui.add_space(6.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, t("เขียนลงกล่อง (reprogramming)"));
                    note(ui, t("การเขียนผิดพลาดทำให้กล่องเสีย (brick) ได้ โปรแกรมจะเขียนได้ก็ต่อเมื่อครบเงื่อนไขด้านล่างเท่านั้น และต้องมี plugin ที่ให้ seed→key กับ checksum ของกล่องรุ่นนั้น"), RED);
                    let has_cfg = st.ecu().reprogram.is_some();
                    if !has_cfg {
                        ui.label(RichText::new(t("plugin นี้ไม่ได้กำหนดการเขียนสำหรับ ECU ที่เลือก")).color(MUTED));
                    } else {
                        match &doc_name {
                            Some(n) => ui.label(tf("ไฟล์ที่จะเขียน: {0} ({1} ไบต์) — จากไฟล์ที่เปิดใน File Studio", &[n.clone(), doc_bytes_len.to_string()])),
                            None => ui.label(RichText::new(t("ยังไม่มีไฟล์: เปิดไฟล์คาลิเบรตใน File Studio ก่อน")).color(AMBER)),
                        };
                        ui.add_space(4.0);
                        let check = st.reprog.file_check.as_ref().map(|c| c.1.clone());
                        let whole = matches!(&check, Some(Ok(Some(c))) if c.whole_file());
                        match &check {
                            Some(Ok(Some(c))) => note(ui, &tf("✓ checksum ของไฟล์ตรงตามสูตรใน plugin: {0} (ครอบคลุม {1} จาก {2} ไบต์)", &[format!("{:#X}", c.value), c.covered.to_string(), c.total.to_string()]), GREEN),
                            Some(Ok(None)) => note(ui, t("plugin ไม่มีสูตร checksum ของไฟล์: โปรแกรมตรวจไฟล์ก่อนเขียนให้ไม่ได้ จะรู้ผลหลังเขียนเมื่อกล่องตรวจเองเท่านั้น"), AMBER),
                            Some(Err(e)) => note(ui, e, RED),
                            None => {}
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new(t("ข้อที่คุณต้องตรวจเอง (โปรแกรมไม่ได้วัดหรือตรวจให้):")).color(MUTED));
                        ui.checkbox(&mut st.reprog.backup_saved, t("มีไฟล์ต้นฉบับสำรองไว้แล้ว (คืนค่าได้ถ้าพลาด)"));
                        if !whole {
                            ui.checkbox(&mut st.reprog.file_validated, t("ตรวจไฟล์ที่จะเขียนแล้วว่าถูกต้อง (checksum/ที่มา)"));
                        }
                        ui.checkbox(&mut st.reprog.voltage_ok, t("แรงดันแบตเตอรี่คงที่และเพียงพอ (ต่อที่ชาร์จถ้าจำเป็น)"));
                        ui.add_space(6.0);
                        let ready = matches!(check, Some(Ok(_))) && st.reprog.backup_saved && (whole || st.reprog.file_validated) && st.reprog.voltage_ok && !st.reprog.running;
                        if danger(ui, t("เขียนลงกล่อง"), ready) {
                            want_reprogram = true;
                        }
                        if st.reprog.running {
                            ui.spinner();
                        }
                        for s in st.reprog.steps.iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
                            ui.label(RichText::new(format!("· {s}")).size(12.0).color(MUTED));
                        }
                        if let Some((level, msg)) = &st.reprog.done {
                            let color = match level {
                                Level::Verified => GREEN,
                                Level::Unverified => AMBER,
                                Level::Failed => RED,
                            };
                            note(ui, msg, color);
                        }
                    }
                });
            }
        });
    }

    // ---- deferred actions (outside the st borrow) ----
    if let Some(p) = load_plugin {
        match Plugin::from_file(&p) {
            Ok(pl) => {
                app.advanced.plugin = pl;
                app.advanced.plugin_path = Some(p.display().to_string());
                app.advanced.ecu_idx = 0;
                app.toast(t("โหลด plugin แล้ว"), true);
            }
            Err(e) => app.toast(e.to_string(), false),
        }
    }
    if use_demo {
        app.advanced.plugin = demo_plugin();
        app.advanced.ecu_idx = 0;
        app.advanced.plugin_path = None;
    }
    if want_clear {
        app.confirm = Some(Confirm {
            title: t("ลบรหัสปัญหา?").into(),
            body: t("จะลบรหัสปัญหาที่เก็บไว้ในกล่องทั้งหมด (รหัสจะกลับมาถ้าปัญหายังอยู่)").into(),
            yes: t("ลบรหัส").into(),
            danger: true,
            action: Action::DiagClearDtcs,
        });
    }
    if want_reprogram {
        app.confirm = Some(Confirm {
            title: t("ยืนยันการเขียนลงกล่อง").into(),
            body: t("การเขียนจะแก้ข้อมูลในกล่อง ECU จริง ถ้าไฟฟ้าหลุดหรือไฟล์ผิดอาจทำให้กล่องเสีย ยืนยันว่าสำรองไฟล์ต้นฉบับแล้วและพร้อมดำเนินการ").into(),
            yes: t("เขียนลงกล่อง").into(),
            danger: true,
            action: Action::DiagReprogram,
        });
    }
}

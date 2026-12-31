//! Windows collectors: WMI (CIMV2, Storage, WMI, TPM namespaces), registry, Win32 APIs.
//! Every query is best-effort: a failure adds a note to the "diagnostics" list instead of
//! aborting, so one missing class never hides the rest of the report.

use std::collections::HashMap;

use wmi::{Variant, WMIConnection};
use winreg::enums::*;
use winreg::RegKey;

use crate::cpuid::{self, CpuIdInfo};
use crate::model::*;

type WRow = HashMap<String, Variant>;

pub struct Wmi {
    cimv2: Option<WMIConnection>,
    storage: Option<WMIConnection>,
    root_wmi: Option<WMIConnection>,
    tpm: Option<WMIConnection>,
    pub errors: Vec<String>,
}

impl Wmi {
    pub fn connect() -> Self {
        let mut errors = Vec::new();
        let mut open = |ns: &str| -> Option<WMIConnection> {
            match WMIConnection::with_namespace_path(ns) {
                Ok(c) => Some(c),
                Err(e) => {
                    errors.push(format!("{ns}: {e}"));
                    None
                }
            }
        };
        let cimv2 = open("ROOT\\CIMV2");
        let storage = open("ROOT\\Microsoft\\Windows\\Storage");
        let root_wmi = open("ROOT\\WMI");
        let tpm = open("ROOT\\CIMV2\\Security\\MicrosoftTpm");
        Wmi { cimv2, storage, root_wmi, tpm, errors }
    }

    fn run(&mut self, which: u8, q: &str) -> Vec<WRow> {
        let conn = match which {
            0 => &self.cimv2,
            1 => &self.storage,
            2 => &self.root_wmi,
            _ => &self.tpm,
        };
        let Some(c) = conn else { return vec![] };
        match c.raw_query::<WRow>(q) {
            Ok(rows) => rows,
            Err(e) => {
                // a property that this Windows version lacks rejects the whole query:
                // retry asking for every property instead
                if !q.starts_with("SELECT *") {
                    if let Some(pos) = q.find(" FROM ") {
                        let q2 = format!("SELECT *{}", &q[pos..]);
                        if let Ok(rows) = c.raw_query::<WRow>(&q2) {
                            return rows;
                        }
                    }
                }
                self.errors.push(format!("{q} → {e}"));
                vec![]
            }
        }
    }
    pub fn q(&mut self, q: &str) -> Vec<WRow> { self.run(0, q) }
    pub fn qs(&mut self, q: &str) -> Vec<WRow> { self.run(1, q) }
    pub fn qw(&mut self, q: &str) -> Vec<WRow> { self.run(2, q) }
    pub fn qt(&mut self, q: &str) -> Vec<WRow> { self.run(3, q) }
}

// ---------------------------------------------------------------------------
// Variant helpers
// ---------------------------------------------------------------------------

fn vs(v: &Variant) -> String {
    match v {
        Variant::String(s) => s.trim().to_string(),
        Variant::I1(n) => n.to_string(),
        Variant::I2(n) => n.to_string(),
        Variant::I4(n) => n.to_string(),
        Variant::I8(n) => n.to_string(),
        Variant::UI1(n) => n.to_string(),
        Variant::UI2(n) => n.to_string(),
        Variant::UI4(n) => n.to_string(),
        Variant::UI8(n) => n.to_string(),
        Variant::R4(n) => n.to_string(),
        Variant::R8(n) => n.to_string(),
        Variant::Bool(b) => if *b { crate::i18n::t("ใช่").into() } else { crate::i18n::t("ไม่").into() },
        Variant::Array(a) => a.iter().map(vs).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}
fn s(r: &WRow, k: &str) -> String {
    r.get(k).map(vs).unwrap_or_default()
}
fn u(r: &WRow, k: &str) -> Option<u64> {
    match r.get(k)? {
        Variant::UI1(n) => Some(*n as u64),
        Variant::UI2(n) => Some(*n as u64),
        Variant::UI4(n) => Some(*n as u64),
        Variant::UI8(n) => Some(*n),
        Variant::I1(n) => u64::try_from(*n).ok(),
        Variant::I2(n) => u64::try_from(*n).ok(),
        Variant::I4(n) => u64::try_from(*n).ok(),
        Variant::I8(n) => u64::try_from(*n).ok(),
        Variant::String(t) => t.trim().parse().ok(),
        _ => None,
    }
}
fn b(r: &WRow, k: &str) -> Option<bool> {
    match r.get(k)? {
        Variant::Bool(b) => Some(*b),
        _ => None,
    }
}
fn arr(r: &WRow, k: &str) -> Vec<String> {
    match r.get(k) {
        Some(Variant::Array(a)) => a.iter().map(vs).filter(|s| !s.is_empty()).collect(),
        Some(v) => {
            let t = vs(v);
            if t.is_empty() { vec![] } else { vec![t] }
        }
        None => vec![],
    }
}
/// WmiMonitorID stores names as arrays of UTF-16 code units.
fn u16_text(r: &WRow, k: &str) -> String {
    match r.get(k) {
        Some(Variant::Array(a)) => {
            let units: Vec<u16> = a.iter().filter_map(|v| match v {
                Variant::UI2(n) => Some(*n),
                Variant::UI1(n) => Some(*n as u16),
                Variant::I4(n) => Some(*n as u16),
                Variant::UI4(n) => Some(*n as u16),
                _ => None,
            }).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&units).trim().to_string()
        }
        _ => String::new(),
    }
}
/// CIM datetime "20231015000000.000000+420" → "15/10/2023"
fn cim_date(v: &str) -> String {
    if v.len() >= 8 && v[..8].chars().all(|c| c.is_ascii_digit()) {
        format!("{}/{}/{}", &v[6..8], &v[4..6], &v[0..4])
    } else {
        v.to_string()
    }
}
fn cim_datetime(v: &str) -> String {
    if v.len() >= 14 && v[..14].chars().all(|c| c.is_ascii_digit()) {
        format!("{}/{}/{} {}:{}", &v[6..8], &v[4..6], &v[0..4], &v[8..10], &v[10..12])
    } else {
        cim_date(v)
    }
}

fn reg_str(root: &RegKey, path: &str, name: &str) -> Option<String> {
    root.open_subkey(path).ok()?.get_value::<String, _>(name).ok().filter(|s| !s.trim().is_empty())
}
fn reg_u32(root: &RegKey, path: &str, name: &str) -> Option<u32> {
    root.open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

// ---------------------------------------------------------------------------
// Lookups
// ---------------------------------------------------------------------------

fn mem_type(smbios: u64) -> &'static str {
    match smbios {
        20 => "DDR",
        21 => "DDR2",
        24 => "DDR3",
        26 => "DDR4",
        27 => "LPDDR",
        28 => "LPDDR2",
        29 => "LPDDR3",
        30 => "LPDDR4",
        34 => "DDR5",
        35 => "LPDDR5",
        _ => "",
    }
}
fn form_factor(ff: u64) -> &'static str {
    match ff {
        8 => crate::i18n::t("DIMM (เดสก์ท็อป)"),
        12 => crate::i18n::t("SO-DIMM (โน้ตบุ๊ก)"),
        13 => "Micro-DIMM",
        0 | 1 => "",
        _ => "",
    }
}
fn chassis(t: u64) -> &'static str {
    match t {
        3 | 4 | 5 | 6 | 7 | 15 | 16 | 35 => crate::i18n::t("เดสก์ท็อป"),
        8 | 9 | 10 | 14 | 31 | 32 => crate::i18n::t("โน้ตบุ๊ก"),
        11 => crate::i18n::t("อุปกรณ์พกพา"),
        13 => "All-in-One",
        17 | 23 | 28 => crate::i18n::t("เซิร์ฟเวอร์"),
        30 => crate::i18n::t("แท็บเล็ต"),
        36 => "Mini PC",
        _ => "",
    }
}
fn bus_type(t: u64) -> &'static str {
    match t {
        1 => "SCSI",
        2 => "ATAPI",
        3 => "ATA",
        6 => "Fibre Channel",
        7 => "USB",
        8 => "RAID",
        9 => "iSCSI",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        15 => "File-backed virtual",
        16 => "Storage Spaces",
        17 => "NVMe",
        _ => "",
    }
}
fn media_type(t: u64) -> &'static str {
    match t {
        3 => crate::i18n::t("HDD (จานหมุน)"),
        4 => "SSD",
        5 => "SCM",
        _ => "",
    }
}
fn cpu_arch(a: u64) -> &'static str {
    match a {
        0 => "x86 (32-bit)",
        5 => "ARM",
        9 => "x64 (64-bit)",
        12 => "ARM64",
        _ => "",
    }
}
fn upgrade_socket(code: u64) -> Option<&'static str> {
    // Win32_Processor.UpgradeMethod values that name a real socket
    Some(match code {
        // only the common modern ones; others fall back to SocketDesignation
        0x2D => "LGA1155",
        0x2E => "LGA1356",
        0x2F => "LGA2011",
        0x31 => "AM3+",
        0x32 => "FM2",
        0x33 => "LGA1150",
        0x35 => "FM2+",
        0x36 => "AM1",
        0x38 => "LGA1151",
        0x39 => "AM4",
        0x3D => "LGA2066",
        0x3F => "LGA1200",
        0x40 => "LGA4677",
        0x41 => "LGA1700",
        0x46 => "AM5",
        0x49 => "LGA1851",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Collectors
// ---------------------------------------------------------------------------

pub fn collect(report: &mut Report, cid: &CpuIdInfo) {
    let mut w = Wmi::connect();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut sm = Summary { is_admin: is_admin(), ..Default::default() };

    // ---- system / board / BIOS ----
    let cs = w.q("SELECT Manufacturer, Model, SystemFamily, SystemSKUNumber, PCSystemType, TotalPhysicalMemory, Domain, Workgroup, PartOfDomain, HypervisorPresent, UserName FROM Win32_ComputerSystem");
    let bb = w.q("SELECT Manufacturer, Product, Version, SerialNumber FROM Win32_BaseBoard");
    let bios = w.q("SELECT Manufacturer, SMBIOSBIOSVersion, ReleaseDate, SMBIOSMajorVersion, SMBIOSMinorVersion, SerialNumber FROM Win32_BIOS");
    let enc = w.q("SELECT ChassisTypes, SerialNumber FROM Win32_SystemEnclosure");
    let csp = w.q("SELECT UUID, IdentifyingNumber FROM Win32_ComputerSystemProduct");

    let firmware = firmware_type();
    let mut sys = Section::new("board", crate::i18n::t("เมนบอร์ด / BIOS"), "board");
    if let Some(c) = cs.first() {
        let mut g = Group::new(crate::i18n::t("เครื่อง"));
        g.row(crate::i18n::t("ผู้ผลิต"), s(c, "Manufacturer"));
        g.row(crate::i18n::t("รุ่น"), s(c, "Model"));
        g.row(crate::i18n::t("ตระกูล"), s(c, "SystemFamily"));
        g.row("SKU", s(c, "SystemSKUNumber"));
        let kind = enc.first().and_then(|e| arr(e, "ChassisTypes").first().and_then(|t| t.parse().ok())).map(chassis).unwrap_or("");
        g.row(crate::i18n::t("ประเภทเครื่อง"), kind);
        if let Some(p) = csp.first() {
            g.row("Serial Number", s(p, "IdentifyingNumber"));
            g.row("UUID", s(p, "UUID"));
        }
        sys.groups.push(g);
    }
    if let Some(m) = bb.first() {
        let mut g = Group::new(crate::i18n::t("เมนบอร์ด"));
        g.row(crate::i18n::t("ผู้ผลิต"), s(m, "Manufacturer"));
        g.row(crate::i18n::t("รุ่น"), s(m, "Product"));
        g.row("Revision", s(m, "Version"));
        g.row("Serial Number", s(m, "SerialNumber"));
        sm.board = format!("{} {}", s(m, "Manufacturer"), s(m, "Product")).trim().to_string();
        sys.groups.push(g);
    }
    if let Some(bi) = bios.first() {
        let mut g = Group::new(crate::i18n::t("BIOS / เฟิร์มแวร์"));
        g.row(crate::i18n::t("ผู้ผลิต"), s(bi, "Manufacturer"));
        g.row(crate::i18n::t("เวอร์ชัน"), s(bi, "SMBIOSBIOSVersion"));
        g.row(crate::i18n::t("วันที่"), cim_date(&s(bi, "ReleaseDate")));
        g.row(crate::i18n::t("โหมดบูต"), firmware.clone());
        if let (Some(a), Some(b2)) = (u(bi, "SMBIOSMajorVersion"), u(bi, "SMBIOSMinorVersion")) {
            g.row("SMBIOS", format!("{a}.{b2}"));
        }
        sm.board_detail = format!("BIOS {} · {}", s(bi, "SMBIOSBIOSVersion"), cim_date(&s(bi, "ReleaseDate")));
        sys.groups.push(g);
    }

    // ---- CPU ----
    let procs = w.q("SELECT Name, Manufacturer, NumberOfCores, NumberOfEnabledCore, NumberOfLogicalProcessors, MaxClockSpeed, CurrentClockSpeed, ExtClock, SocketDesignation, UpgradeMethod, L2CacheSize, L3CacheSize, Architecture, VirtualizationFirmwareEnabled, ProcessorId, Caption, Revision, Status, LoadPercentage FROM Win32_Processor");
    let mut cpu = Section::new("cpu", crate::i18n::t("ซีพียู"), "cpu");
    let mut total_cores = 0u64;
    let mut total_threads = 0u64;
    for (idx, p) in procs.iter().enumerate() {
        let name = if !cid.brand.is_empty() { cid.brand.clone() } else { s(p, "Name") };
        let cores = u(p, "NumberOfCores").unwrap_or(0);
        let threads = u(p, "NumberOfLogicalProcessors").unwrap_or(0);
        total_cores += cores;
        total_threads += threads;
        let mut g = Group::new(if procs.len() > 1 { crate::i18n::tf("ซีพียู #{0}", &[(idx + 1).to_string()]) } else { crate::i18n::t("ซีพียู").into() }).sub(name.clone());
        g.row(crate::i18n::t("ชื่อรุ่น"), name.clone());
        g.opt(crate::i18n::t("รุ่น / สถาปัตยกรรม"), cpuid::generation_hint(&name));
        g.row(crate::i18n::t("ผู้ผลิต"), s(p, "Manufacturer"));
        g.row(crate::i18n::t("คอร์ / เธรด"), crate::i18n::tf("{0} คอร์ / {1} เธรด", &[(cores).to_string(), (threads).to_string()]));
        if let Some(m) = u(p, "MaxClockSpeed") { g.row(crate::i18n::t("ความเร็วพื้นฐาน"), mhz(m)); }
        if let Some(m) = u(p, "CurrentClockSpeed") { g.row(crate::i18n::t("ความเร็วตอนอ่านค่า"), mhz(m)); }
        if let Some(m) = u(p, "ExtClock") { g.row("Bus speed", format!("{m} MHz")); }
        let socket = u(p, "UpgradeMethod").and_then(upgrade_socket).map(|x| x.to_string()).unwrap_or_else(|| s(p, "SocketDesignation"));
        g.row(crate::i18n::t("ซ็อกเก็ต"), socket);
        g.row(crate::i18n::t("สถาปัตยกรรม"), cpu_arch(u(p, "Architecture").unwrap_or(99)));
        g.row("Processor ID", s(p, "ProcessorId"));
        g.row("Stepping (WMI)", s(p, "Caption"));
        match b(p, "VirtualizationFirmwareEnabled") {
            Some(true) => { g.row_lv(crate::i18n::t("Virtualization ใน BIOS"), crate::i18n::t("เปิดอยู่"), Level::Good); }
            Some(false) => { g.row_lv(crate::i18n::t("Virtualization ใน BIOS"), crate::i18n::t("ปิดอยู่"), Level::Warn); }
            None => {}
        }
        cpu.groups.push(g);
        if idx == 0 {
            sm.cpu = name;
            sm.cpu_detail = crate::i18n::tf("{0} คอร์ / {1} เธรด{2}", &[(cores).to_string(), (threads).to_string(), (u(p, "MaxClockSpeed").map(|m| format!(" · {}", mhz(m))).unwrap_or_default()).to_string()]);
        }
    }
    let mut g = Group::new(crate::i18n::t("รายละเอียดจาก CPUID"));
    g.row("Vendor", cid.vendor.clone());
    if cid.family > 0 {
        g.row("Family / Model / Stepping", crate::i18n::tf("{0}h / {1}h / {2}  (ฐานสิบ {3} / {4} / {5})", &[format!("{:X}", cid.family), format!("{:X}", cid.model), (cid.stepping).to_string(), (cid.family).to_string(), (cid.model).to_string(), (cid.stepping).to_string()]));
    }
    g.opt(crate::i18n::t("Hypervisor ที่ตรวจพบ"), cid.hypervisor.clone());
    g.opt(crate::i18n::t("Virtualization (CPU รองรับ)"), cid.virtualization.map(|v| v.to_string()));
    cpu.groups.push(g);
    let mut cache = Group::new(crate::i18n::t("แคช"));
    if cid.l1d_kb > 0 { cache.row("L1 Data", crate::i18n::tf("{0} KB ต่อคอร์", &[(cid.l1d_kb).to_string()])); }
    if cid.l1i_kb > 0 { cache.row("L1 Instruction", crate::i18n::tf("{0} KB ต่อคอร์", &[(cid.l1i_kb).to_string()])); }
    if cid.l2_kb > 0 { cache.row("L2", format!("{} KB{}", cid.l2_kb, if cid.l2_shared_by > 2 { crate::i18n::tf(" (แชร์ {0} เธรด)", &[(cid.l2_shared_by).to_string()]) } else { crate::i18n::t(" ต่อคอร์").into() })); }
    if cid.l3_kb > 0 { cache.row("L3", if cid.l3_kb >= 1024 { format!("{} MB", cid.l3_kb / 1024) } else { format!("{} KB", cid.l3_kb) }); }
    if let Some(p) = procs.first() {
        if cache.rows.is_empty() {
            if let Some(l2) = u(p, "L2CacheSize") { cache.row(crate::i18n::t("L2 (รวม)"), format!("{l2} KB")); }
            if let Some(l3) = u(p, "L3CacheSize") { cache.row("L3", format!("{l3} KB")); }
        }
    }
    cpu.groups.push(cache);
    if !cid.features.is_empty() {
        let mut f = Group::new(crate::i18n::t("ชุดคำสั่งที่รองรับ"));
        f.row(crate::i18n::t("ชุดคำสั่ง"), cid.features.join("  ·  "));
        cpu.groups.push(f);
    }
    let _ = (total_cores, total_threads);

    // ---- memory ----
    let mods = w.q("SELECT BankLabel, DeviceLocator, Capacity, Speed, ConfiguredClockSpeed, Manufacturer, PartNumber, SerialNumber, SMBIOSMemoryType, MemoryType, FormFactor, ConfiguredVoltage, MinVoltage, MaxVoltage, DataWidth, TotalWidth, Attributes FROM Win32_PhysicalMemory");
    let arrs = w.q("SELECT MaxCapacityEx, MaxCapacity, MemoryDevices, MemoryErrorCorrection FROM Win32_PhysicalMemoryArray");
    let mut mem = Section::new("ram", crate::i18n::t("แรม"), "ram");
    let mut total_installed: u64 = mods.iter().filter_map(|m| u(m, "Capacity")).sum();
    if total_installed == 0 {
        total_installed = cs.first().and_then(|c| u(c, "TotalPhysicalMemory")).unwrap_or(0);
    }
    let slots: u64 = arrs.iter().filter_map(|a| u(a, "MemoryDevices")).sum();
    let max_kb: u64 = arrs.iter().filter_map(|a| u(a, "MaxCapacityEx").or_else(|| u(a, "MaxCapacity"))).sum();
    let first_type = mods.iter().map(|m| mem_type(u(m, "SMBIOSMemoryType").unwrap_or(0))).find(|t| !t.is_empty()).unwrap_or("");
    let speed = mods.iter().filter_map(|m| u(m, "ConfiguredClockSpeed").filter(|v| *v > 0).or_else(|| u(m, "Speed"))).min();
    let rated = mods.iter().filter_map(|m| u(m, "Speed")).max();
    {
        let mut g = Group::new(crate::i18n::t("ภาพรวม"));
        g.row(crate::i18n::t("ติดตั้งทั้งหมด"), bytes(total_installed));
        g.row(crate::i18n::t("ชนิด"), first_type);
        if let Some(sp) = speed { g.row(crate::i18n::t("ความเร็วที่ใช้งานอยู่"), format!("{sp} MT/s")); }
        if let (Some(r), Some(sp)) = (rated, speed) {
            if r > sp + 50 {
                g.row_lv(crate::i18n::t("ความเร็วสูงสุดของแรม"), crate::i18n::tf("{0} MT/s (ยังไม่ได้เปิด XMP/EXPO หรือบอร์ดจำกัดไว้)", &[(r).to_string()]), Level::Warn);
            }
        }
        if slots > 0 && !mods.is_empty() { g.row(crate::i18n::t("สล็อตที่ใช้"), crate::i18n::tf("{0} / {1} สล็อต", &[(mods.len()).to_string(), (slots).to_string()])); }
        if slots > 0 && mods.is_empty() { g.row(crate::i18n::t("จำนวนสล็อต"), crate::i18n::tf("{0} สล็อต (อ่านรายละเอียดแต่ละแผงไม่ได้)", &[(slots).to_string()])); }
        if max_kb > 0 { g.row(crate::i18n::t("รองรับสูงสุด (ตาม BIOS)"), bytes(max_kb * 1024)); }
        let ch = match mods.len() { 0 => "", 1 => crate::i18n::t("Single channel (ใส่แรมแผงเดียว)"), 2 => crate::i18n::t("น่าจะเป็น Dual channel"), 4 => crate::i18n::t("น่าจะเป็น Dual/Quad channel"), _ => "" };
        if mods.len() == 1 && slots >= 2 {
            g.row_lv(crate::i18n::t("ช่องสัญญาณ"), ch, Level::Warn);
        } else {
            g.row(crate::i18n::t("ช่องสัญญาณ"), ch);
        }
        if let Some(a) = arrs.first() {
            let ecc = match u(a, "MemoryErrorCorrection").unwrap_or(0) { 5 | 6 | 7 => crate::i18n::t("มี (ECC)"), 3 => crate::i18n::t("ไม่มี"), _ => "" };
            g.row("ECC", ecc);
        }
        mem.groups.push(g);
    }
    for m in &mods {
        let cap = u(m, "Capacity").unwrap_or(0);
        let t = mem_type(u(m, "SMBIOSMemoryType").unwrap_or(0));
        let slot = { let d = s(m, "DeviceLocator"); if d.is_empty() { s(m, "BankLabel") } else { d } };
        let mut g = Group::new(crate::i18n::tf("แผง {0}", &[(slot).to_string()])).sub(format!("{} {} {}", bytes(cap), t, s(m, "Manufacturer")).trim().to_string());
        g.row(crate::i18n::t("ความจุ"), bytes(cap));
        g.row(crate::i18n::t("ชนิด"), t);
        g.row(crate::i18n::t("รูปแบบ"), form_factor(u(m, "FormFactor").unwrap_or(0)));
        if let Some(sp) = u(m, "Speed") { g.row(crate::i18n::t("ความเร็วตามสเปก"), format!("{sp} MT/s")); }
        if let Some(sp) = u(m, "ConfiguredClockSpeed") { g.row(crate::i18n::t("ความเร็วที่ตั้งไว้"), format!("{sp} MT/s")); }
        g.row(crate::i18n::t("ผู้ผลิต"), s(m, "Manufacturer"));
        g.row("Part Number", s(m, "PartNumber"));
        g.row("Serial Number", s(m, "SerialNumber"));
        if let Some(mv) = u(m, "ConfiguredVoltage").filter(|v| *v > 0) { g.row(crate::i18n::t("แรงดันไฟ"), format!("{:.2} V", mv as f64 / 1000.0)); }
        if let Some(r) = u(m, "Attributes").filter(|r| *r > 0 && *r <= 8) { g.row("Rank", format!("{r}R")); }
        g.row(crate::i18n::t("ตำแหน่ง"), s(m, "BankLabel"));
        mem.groups.push(g);
    }
    sm.ram = bytes(total_installed);
    sm.ram_detail = [
        first_type.to_string(),
        speed.map(|v| format!("{v} MT/s")).unwrap_or_default(),
        if slots > 0 && !mods.is_empty() { crate::i18n::tf("{0}/{1} สล็อต", &[(mods.len()).to_string(), (slots).to_string()]) } else { String::new() },
    ].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");

    // ---- GPU ----
    let vcs = w.q("SELECT Name, AdapterCompatibility, DriverVersion, DriverDate, VideoProcessor, AdapterRAM, CurrentHorizontalResolution, CurrentVerticalResolution, CurrentRefreshRate, CurrentBitsPerPixel, PNPDeviceID, Status, VideoModeDescription FROM Win32_VideoController");
    let vram = gpu_vram_from_registry(&hklm);
    let mut gpu = Section::new("gpu", crate::i18n::t("การ์ดจอ"), "gpu");
    let mut gpu_names = Vec::new();
    for v in &vcs {
        let name = s(v, "Name");
        let mut g = Group::new(name.clone());
        g.row(crate::i18n::t("ชื่อรุ่น"), name.clone());
        g.row(crate::i18n::t("ผู้ผลิตชิป"), s(v, "AdapterCompatibility"));
        g.row(crate::i18n::t("โปรเซสเซอร์"), s(v, "VideoProcessor"));
        let mem = vram.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|(_, b)| *b).or_else(|| u(v, "AdapterRAM"));
        let low0 = name.to_ascii_lowercase();
        let integrated = (low0.contains("intel") && !low0.contains("arc(tm) a") && !low0.contains("arc a")) || low0.contains("radeon(tm) graphics") || low0.contains("radeon graphics") || (low0.contains("vega") && !low0.contains("rx"));
        if let Some(m) = mem.filter(|m| *m > 0) {
            if integrated { g.row(crate::i18n::t("หน่วยความจำ"), crate::i18n::tf("ใช้แรมของเครื่องร่วมกัน (จองไว้ {0})", &[(bytes(m)).to_string()])); } else { g.row(crate::i18n::t("หน่วยความจำการ์ดจอ (VRAM)"), bytes(m)); }
        }
        g.row(crate::i18n::t("ไดรเวอร์"), s(v, "DriverVersion"));
        g.row(crate::i18n::t("วันที่ไดรเวอร์"), cim_date(&s(v, "DriverDate")));
        if let (Some(x), Some(y)) = (u(v, "CurrentHorizontalResolution"), u(v, "CurrentVerticalResolution")) {
            g.row(crate::i18n::t("ความละเอียดปัจจุบัน"), format!("{x} × {y}{}", u(v, "CurrentRefreshRate").map(|r| format!(" @ {r} Hz")).unwrap_or_default()));
        }
        g.row(crate::i18n::t("รหัสอุปกรณ์ (PCI)"), pci_ids(&s(v, "PNPDeviceID")));
        let low = name.to_ascii_lowercase();
        let kind = if low.contains("microsoft basic") { crate::i18n::t("⚠ ยังไม่ได้ลงไดรเวอร์การ์ดจอ") } else if integrated { crate::i18n::t("การ์ดจอออนบอร์ด (ในซีพียู)") } else { crate::i18n::t("การ์ดจอแยก") };
        if kind.starts_with('⚠') { g.row_lv(crate::i18n::t("ประเภท"), kind, Level::Bad); } else { g.row(crate::i18n::t("ประเภท"), kind); }
        gpu_names.push((name, if integrated { None } else { mem }));
        gpu.groups.push(g);
    }
    // prefer a discrete GPU for the summary
    gpu_names.sort_by_key(|(n, m)| { let l = n.to_ascii_lowercase(); (l.contains("intel") as u8, std::cmp::Reverse(m.unwrap_or(0))) });
    if let Some((n, m)) = gpu_names.first() {
        sm.gpu = n.clone();
        sm.gpu_detail = m.filter(|x| *x > 0).map(|x| format!("VRAM {}", bytes(x))).unwrap_or_else(|| crate::i18n::t("การ์ดจอออนบอร์ด · ใช้แรมร่วม").into());
        if gpu_names.len() > 1 { sm.gpu_detail = crate::i18n::tf("{0}{1}+ อีก {2} ตัว", &[(sm.gpu_detail).to_string(), (if sm.gpu_detail.is_empty() { "" } else { " · " }).to_string(), (gpu_names.len() - 1).to_string()]); }
    }

    // ---- displays ----
    let mut disp = Section::new("display", crate::i18n::t("จอภาพ"), "display");
    let mons = w.qw("SELECT InstanceName, ManufacturerName, UserFriendlyName, ProductCodeID, SerialNumberID, YearOfManufacture, WeekOfManufacture FROM WmiMonitorID");
    let params = w.qw("SELECT InstanceName, MaxHorizontalImageSize, MaxVerticalImageSize, VideoInputType FROM WmiMonitorBasicDisplayParams");
    let modes = display_modes();
    for (i, m) in mons.iter().enumerate() {
        let inst = s(m, "InstanceName");
        let name = u16_text(m, "UserFriendlyName");
        let maker = u16_text(m, "ManufacturerName");
        let mut g = Group::new(if name.is_empty() { crate::i18n::tf("จอ {0}", &[(i + 1).to_string()]) } else { name.clone() });
        g.row(crate::i18n::t("ชื่อรุ่น"), name.clone());
        g.row(crate::i18n::t("ผู้ผลิต"), pnp_vendor(&maker));
        g.row(crate::i18n::t("รหัสสินค้า"), format!("{}{}", maker, u16_text(m, "ProductCodeID")));
        g.row("Serial", u16_text(m, "SerialNumberID"));
        if let Some(y) = u(m, "YearOfManufacture").filter(|y| *y > 1990) {
            g.row(crate::i18n::t("ปีที่ผลิต"), format!("{y}{}", u(m, "WeekOfManufacture").filter(|w| *w > 0 && *w <= 53).map(|w| crate::i18n::tf(" (สัปดาห์ที่ {0})", &[(w).to_string()])).unwrap_or_default()));
        }
        if let Some(p) = params.iter().find(|p| s(p, "InstanceName") == inst) {
            if let (Some(wcm), Some(hcm)) = (u(p, "MaxHorizontalImageSize"), u(p, "MaxVerticalImageSize")) {
                if wcm > 0 && hcm > 0 {
                    let inch = ((wcm * wcm + hcm * hcm) as f64).sqrt() / 2.54;
                    g.row(crate::i18n::t("ขนาดจอ"), crate::i18n::tf("{0} นิ้ว ({1} × {2} ซม.)", &[format!("{:.1}", inch), (wcm).to_string(), (hcm).to_string()]));
                }
            }
            g.row(crate::i18n::t("การเชื่อมต่อ"), match u(p, "VideoInputType") { Some(1) => crate::i18n::t("ดิจิทัล (HDMI / DisplayPort / DVI / ในตัว)"), Some(0) => crate::i18n::t("อนาล็อก (VGA)"), _ => "" });
        }
        if let Some(md) = modes.get(i) {
            g.row(crate::i18n::t("ความละเอียดที่ใช้"), format!("{} × {} @ {} Hz, {}-bit{}", md.0, md.1, md.2, md.3, if md.4 { crate::i18n::t(" (จอหลัก)") } else { "" }));
        }
        disp.groups.push(g);
    }
    if mons.is_empty() {
        for (i, md) in modes.iter().enumerate() {
            let mut g = Group::new(crate::i18n::tf("จอ {0}", &[(i + 1).to_string()]));
            g.row(crate::i18n::t("ความละเอียดที่ใช้"), format!("{} × {} @ {} Hz, {}-bit{}", md.0, md.1, md.2, md.3, if md.4 { crate::i18n::t(" (จอหลัก)") } else { "" }));
            disp.groups.push(g);
        }
    }
    if let Some(md) = modes.iter().find(|m| m.4).or(modes.first()) {
        sm.display = format!("{} × {} @ {} Hz", md.0, md.1, md.2);
        sm.display_detail = if modes.len() > 1 { crate::i18n::tf("{0} จอ", &[(modes.len()).to_string()]) } else { mons.first().map(|m| u16_text(m, "UserFriendlyName")).unwrap_or_default() };
    }

    // ---- storage ----
    let mut st = Section::new("storage", crate::i18n::t("ฮาร์ดดิสก์ / SSD"), "storage");
    let pds = w.qs("SELECT DeviceId, FriendlyName, MediaType, BusType, Size, HealthStatus, OperationalStatus, SerialNumber, FirmwareVersion, SpindleSpeed, PhysicalSectorSize, LogicalSectorSize FROM MSFT_PhysicalDisk");
    let disks = w.qs("SELECT Number, PartitionStyle, IsBoot, IsSystem FROM MSFT_Disk");
    let rel = w.qs("SELECT DeviceId, Temperature, TemperatureMax, Wear, PowerOnHours, ReadErrorsTotal, WriteErrorsTotal, StartStopCycleCount FROM MSFT_StorageReliabilityCounter");
    let fail = w.qw("SELECT InstanceName, PredictFailure FROM MSStorageDriver_FailurePredictStatus");
    let mut total_storage = 0u64;
    let mut kinds = Vec::new();
    if !pds.is_empty() {
        for d in &pds {
            let size = u(d, "Size").unwrap_or(0);
            total_storage += size;
            let mt = media_type(u(d, "MediaType").unwrap_or(0));
            let bt = bus_type(u(d, "BusType").unwrap_or(0));
            let kind = match (mt, bt) { ("SSD", "NVMe") | ("", "NVMe") => "NVMe SSD".to_string(), ("SSD", b2) if !b2.is_empty() => format!("SSD ({b2})"), (m, b2) => format!("{m} {b2}").trim().to_string() };
            kinds.push(format!("{} {}", bytes_decimal(size), if kind.is_empty() { crate::i18n::t("ดิสก์") } else { &kind }));
            let health = u(d, "HealthStatus");
            let (htxt, hl) = match health { Some(0) => (crate::i18n::t("ปกติ (Healthy)"), Level::Good), Some(1) => (crate::i18n::t("มีคำเตือน (Warning)"), Level::Warn), Some(2) => (crate::i18n::t("ผิดปกติ (Unhealthy) ควรสำรองข้อมูลด่วน"), Level::Bad), _ => ("", Level::Info) };
            let mut g = Group::new(s(d, "FriendlyName")).sub(format!("{} · {}", bytes_decimal(size), kind));
            if !htxt.is_empty() { g = g.badge(if hl == Level::Good { crate::i18n::t("สุขภาพดี") } else if hl == Level::Warn { crate::i18n::t("มีคำเตือน") } else { crate::i18n::t("ผิดปกติ") }, hl); }
            g.row(crate::i18n::t("ชื่อรุ่น"), s(d, "FriendlyName"));
            g.row(crate::i18n::t("ความจุ"), format!("{} ({})", bytes_decimal(size), bytes(size)));
            g.row(crate::i18n::t("ประเภท"), kind.clone());
            if let Some(rpm) = u(d, "SpindleSpeed").filter(|r| *r > 0 && *r < 30000) { g.row(crate::i18n::t("ความเร็วรอบ"), format!("{rpm} RPM")); }
            if !htxt.is_empty() { g.row_lv(crate::i18n::t("สถานะ"), htxt, hl); }
            g.row("Firmware", s(d, "FirmwareVersion"));
            g.row("Serial Number", s(d, "SerialNumber"));
            if let (Some(p), Some(l)) = (u(d, "PhysicalSectorSize"), u(d, "LogicalSectorSize")) { g.row("Sector size", format!("{l} / {p} bytes")); }
            let did = s(d, "DeviceId");
            if let Some(dk) = disks.iter().find(|k| s(k, "Number") == did) {
                g.row(crate::i18n::t("ตารางพาร์ทิชัน"), match u(dk, "PartitionStyle") { Some(1) => "MBR", Some(2) => "GPT", _ => "" });
                if b(dk, "IsBoot") == Some(true) || b(dk, "IsSystem") == Some(true) { g.row(crate::i18n::t("ไดรฟ์ระบบ"), crate::i18n::t("ใช่ (มี Windows อยู่)")); }
            }
            if let Some(r) = rel.iter().find(|r| s(r, "DeviceId") == did) {
                if let Some(t) = u(r, "Temperature").filter(|t| *t > 0 && *t < 120) {
                    g.row_lv(crate::i18n::t("อุณหภูมิ"), format!("{t} °C"), if t >= 70 { Level::Bad } else if t >= 55 { Level::Warn } else { Level::Good });
                }
                if let Some(wear) = u(r, "Wear").filter(|x| *x <= 100) {
                    let left = 100 - wear;
                    g.row_lv(crate::i18n::t("อายุการใช้งานที่เหลือ"), crate::i18n::tf("{0}% (ใช้ไป {1}%)", &[(left).to_string(), (wear).to_string()]), if left < 10 { Level::Bad } else if left < 30 { Level::Warn } else { Level::Good });
                    g = g.meter(left as f32 / 100.0, if left < 10 { Level::Bad } else if left < 30 { Level::Warn } else { Level::Good }, crate::i18n::tf("อายุที่เหลือ {0}%", &[(left).to_string()]));
                }
                if let Some(h) = u(r, "PowerOnHours").filter(|h| *h > 0) { g.row(crate::i18n::t("ชั่วโมงที่เปิดใช้งาน"), crate::i18n::tf("{0} ชม. (≈ {1} ปี)", &[(h).to_string(), format!("{:.1}", h as f64 / 8760.0)])); }
                if let Some(c) = u(r, "StartStopCycleCount").filter(|c| *c > 0) { g.row(crate::i18n::t("จำนวนครั้งที่เปิด-ปิด"), c.to_string()); }
                let errs = u(r, "ReadErrorsTotal").unwrap_or(0) + u(r, "WriteErrorsTotal").unwrap_or(0);
                if errs > 0 { g.row_lv(crate::i18n::t("ข้อผิดพลาดอ่าน/เขียน"), errs.to_string(), Level::Warn); }
            }
            st.groups.push(g);
        }
    } else {
        for d in w.q("SELECT Model, Size, InterfaceType, MediaType, SerialNumber, FirmwareRevision, Partitions, Status FROM Win32_DiskDrive") {
            let size = u(&d, "Size").unwrap_or(0);
            total_storage += size;
            kinds.push(bytes_decimal(size));
            let mut g = Group::new(s(&d, "Model")).sub(bytes_decimal(size));
            g.row(crate::i18n::t("ความจุ"), bytes_decimal(size));
            g.row(crate::i18n::t("การเชื่อมต่อ"), s(&d, "InterfaceType"));
            g.row("Firmware", s(&d, "FirmwareRevision"));
            g.row("Serial Number", s(&d, "SerialNumber"));
            g.row(crate::i18n::t("สถานะ"), s(&d, "Status"));
            st.groups.push(g);
        }
    }
    if fail.iter().any(|f| b(f, "PredictFailure") == Some(true)) {
        st.groups.insert(0, {
            let mut g = Group::new(crate::i18n::t("⚠ S.M.A.R.T. เตือนว่าดิสก์ใกล้เสีย")).badge(crate::i18n::t("อันตราย"), Level::Bad);
            g.row_lv(crate::i18n::t("คำแนะนำ"), crate::i18n::t("ดิสก์อย่างน้อย 1 ตัวรายงานว่ากำลังจะเสีย ควรสำรองข้อมูลทันที"), Level::Bad);
            g
        });
    }
    if !sm.is_admin && rel.is_empty() {
        let mut g = Group::new(crate::i18n::t("ข้อมูลเพิ่มเติม"));
        g.row_lv(crate::i18n::t("อุณหภูมิ / อายุ SSD / ชั่วโมงใช้งาน"), crate::i18n::t("เปิดโปรแกรมแบบ Run as administrator เพื่ออ่านค่าเหล่านี้"), Level::Info);
        st.groups.push(g);
    }
    sm.storage = bytes_decimal(total_storage);
    sm.storage_detail = kinds.join(" + ");

    // ---- network ----
    let mut net = Section::new("network", crate::i18n::t("เครือข่าย"), "network");
    let ads = w.q("SELECT Index, Name, Manufacturer, MACAddress, Speed, NetConnectionID, NetConnectionStatus, PhysicalAdapter, PNPDeviceID FROM Win32_NetworkAdapter WHERE PhysicalAdapter = TRUE");
    let cfgs = w.q("SELECT Index, IPAddress, IPSubnet, DefaultIPGateway, DNSServerSearchOrder, DHCPEnabled, DHCPServer FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE");
    for a in &ads {
        let status = u(a, "NetConnectionStatus");
        let connected = status == Some(2);
        let name = s(a, "Name");
        let low = name.to_ascii_lowercase();
        let kind = if low.contains("wi-fi") || low.contains("wireless") || low.contains("wlan") || low.contains("802.11") { "Wi-Fi" } else if low.contains("bluetooth") { "Bluetooth" } else { crate::i18n::t("สาย LAN (Ethernet)") };
        let mut g = Group::new(name.clone()).sub(format!("{kind} · {}", if connected { crate::i18n::t("เชื่อมต่ออยู่") } else { crate::i18n::t("ไม่ได้เชื่อมต่อ") }));
        g = g.badge(if connected { crate::i18n::t("เชื่อมต่อ") } else { crate::i18n::t("ไม่ได้ต่อ") }, if connected { Level::Good } else { Level::Info });
        g.row(crate::i18n::t("ชื่อการเชื่อมต่อ"), s(a, "NetConnectionID"));
        g.row(crate::i18n::t("ประเภท"), kind);
        g.row(crate::i18n::t("ผู้ผลิต"), s(a, "Manufacturer"));
        g.row("MAC Address", s(a, "MACAddress"));
        if connected {
            if let Some(sp) = u(a, "Speed").filter(|x| *x > 0 && *x < u64::MAX / 2) {
                g.row(crate::i18n::t("ความเร็วลิงก์"), if sp >= 1_000_000_000 { format!("{:.1} Gbps", sp as f64 / 1e9) } else { format!("{} Mbps", sp / 1_000_000) });
            }
        }
        if let Some(c) = cfgs.iter().find(|c| u(c, "Index") == u(a, "Index")) {
            let ips = arr(c, "IPAddress");
            g.row("IPv4", ips.iter().filter(|i| i.contains('.')).cloned().collect::<Vec<_>>().join(", "));
            g.row("IPv6", ips.iter().filter(|i| i.contains(':')).cloned().collect::<Vec<_>>().join(", "));
            g.row("Subnet", arr(c, "IPSubnet").into_iter().find(|x| x.contains('.')).unwrap_or_default());
            g.row("Gateway", arr(c, "DefaultIPGateway").join(", "));
            g.row("DNS", arr(c, "DNSServerSearchOrder").join(", "));
            g.row("DHCP", match b(c, "DHCPEnabled") { Some(true) => crate::i18n::tf("เปิด (เซิร์ฟเวอร์ {0})", &[(s(c, "DHCPServer")).to_string()]), Some(false) => crate::i18n::t("ปิด (ตั้ง IP เอง)").into(), None => String::new() });
        }
        g.row(crate::i18n::t("รหัสอุปกรณ์"), pci_ids(&s(a, "PNPDeviceID")));
        net.groups.push(g);
    }
    net.groups.sort_by_key(|g| g.badge.as_ref().map(|b2| b2.1 != Level::Good).unwrap_or(true));

    // ---- audio & devices ----
    let mut dev = Section::new("devices", crate::i18n::t("เสียง / อุปกรณ์"), "devices");
    let snd = w.q("SELECT Name, Manufacturer, Status FROM Win32_SoundDevice");
    if !snd.is_empty() {
        let mut g = Group::new(crate::i18n::t("การ์ดเสียง"));
        for x in &snd { g.row(s(x, "Name"), s(x, "Manufacturer")); }
        dev.groups.push(g);
    }
    let pnp = w.q("SELECT Name, PNPClass, Manufacturer, Status FROM Win32_PnPEntity WHERE PNPClass = 'Camera' OR PNPClass = 'Image' OR PNPClass = 'Keyboard' OR PNPClass = 'Mouse' OR PNPClass = 'Bluetooth' OR PNPClass = 'Biometric' OR PNPClass = 'Printer' OR PNPClass = 'AudioEndpoint'");
    for (cls, title) in [("AudioEndpoint", crate::i18n::t("ลำโพง / ไมโครโฟน")), ("Camera", crate::i18n::t("กล้อง")), ("Image", crate::i18n::t("กล้อง / สแกนเนอร์")), ("Keyboard", crate::i18n::t("คีย์บอร์ด")), ("Mouse", crate::i18n::t("เมาส์ / ทัชแพด")), ("Bluetooth", "Bluetooth"), ("Biometric", crate::i18n::t("สแกนลายนิ้วมือ / ใบหน้า")), ("Printer", crate::i18n::t("เครื่องพิมพ์"))] {
        let items: Vec<&WRow> = pnp.iter().filter(|p| s(p, "PNPClass") == cls).collect();
        if items.is_empty() { continue; }
        let mut g = Group::new(title);
        let mut seen = std::collections::HashSet::new();
        for p in items {
            let n = s(p, "Name");
            if n.is_empty() || !seen.insert(n.clone()) { continue; }
            let ok = s(p, "Status");
            if ok.eq_ignore_ascii_case("OK") { g.row(n, s(p, "Manufacturer")); } else { g.row_lv(n, crate::i18n::tf("สถานะ: {0}", &[(ok).to_string()]), Level::Warn); }
        }
        dev.groups.push(g);
    }
    let bad = w.q("SELECT Name, ConfigManagerErrorCode, PNPClass FROM Win32_PnPEntity WHERE ConfigManagerErrorCode <> 0");
    if !bad.is_empty() {
        let mut g = Group::new(crate::i18n::t("อุปกรณ์ที่มีปัญหา / ยังไม่มีไดรเวอร์")).badge(crate::i18n::tf("{0} รายการ", &[(bad.len()).to_string()]), Level::Warn);
        for x in &bad {
            let n = { let n = s(x, "Name"); if n.is_empty() { crate::i18n::t("อุปกรณ์ไม่ทราบชื่อ").into() } else { n } };
            let code = u(x, "ConfigManagerErrorCode").unwrap_or(0);
            let why = match code { 28 => crate::i18n::t("ยังไม่ได้ลงไดรเวอร์"), 22 => crate::i18n::t("ถูกปิดใช้งาน"), 10 => crate::i18n::t("เริ่มทำงานไม่ได้"), 43 => crate::i18n::t("Windows หยุดอุปกรณ์เพราะรายงานปัญหา"), 45 => crate::i18n::t("ไม่ได้เสียบอยู่"), _ => crate::i18n::t("มีปัญหา") };
            g.row_lv(n, format!("{why} (code {code})"), if code == 45 || code == 22 { Level::Info } else { Level::Warn });
        }
        dev.groups.push(g);
    }

    // ---- battery ----
    let mut bat = Section::new("battery", crate::i18n::t("แบตเตอรี่"), "battery");
    let b32 = w.q("SELECT Name, EstimatedChargeRemaining, BatteryStatus, Chemistry, DesignVoltage, EstimatedRunTime FROM Win32_Battery");
    let bstatic = w.qw("SELECT InstanceName, DesignedCapacity, ManufactureName, DeviceName, SerialNumber FROM BatteryStaticData");
    let bfull = w.qw("SELECT InstanceName, FullChargedCapacity FROM BatteryFullChargedCapacity");
    let bcycle = w.qw("SELECT InstanceName, CycleCount FROM BatteryCycleCount");
    for (i, bt) in b32.iter().enumerate() {
        let mut g = Group::new(if b32.len() > 1 { crate::i18n::tf("แบตเตอรี่ {0}", &[(i + 1).to_string()]) } else { crate::i18n::t("แบตเตอรี่").into() });
        let design = bstatic.get(i).and_then(|x| u(x, "DesignedCapacity")).filter(|v| *v > 0);
        let full = bfull.get(i).and_then(|x| u(x, "FullChargedCapacity")).filter(|v| *v > 0);
        if let (Some(d), Some(f)) = (design, full) {
            let health = (f as f64 / d as f64 * 100.0).min(100.0);
            let lv = if health >= 80.0 { Level::Good } else if health >= 60.0 { Level::Warn } else { Level::Bad };
            g = g.badge(crate::i18n::tf("สุขภาพ {0}%", &[format!("{:.0}", health)]), lv).meter(health as f32 / 100.0, lv, crate::i18n::tf("เก็บไฟได้ {0}% ของตอนใหม่", &[format!("{:.0}", health)]));
            g.row_lv(crate::i18n::t("สุขภาพแบต"), crate::i18n::tf("{0}% (เสื่อมไป {1}%)", &[format!("{:.0}", health), format!("{:.0}", 100.0 - health)]), lv);
            g.row(crate::i18n::t("ความจุตอนใหม่"), format!("{} mWh", d));
            g.row(crate::i18n::t("ความจุตอนชาร์จเต็มตอนนี้"), format!("{} mWh", f));
        }
        if let Some(c) = bcycle.get(i).and_then(|x| u(x, "CycleCount")).filter(|c| *c > 0) { g.row(crate::i18n::t("รอบการชาร์จ"), c.to_string()); }
        if let Some(p) = u(bt, "EstimatedChargeRemaining") { g.row(crate::i18n::t("แบตที่เหลือ"), format!("{p}%")); }
        g.row(crate::i18n::t("สถานะ"), match u(bt, "BatteryStatus") { Some(1) => crate::i18n::t("ใช้ไฟจากแบต"), Some(2) => crate::i18n::t("เสียบสายชาร์จอยู่"), Some(3) => crate::i18n::t("ชาร์จเต็ม"), Some(6..=9) => crate::i18n::t("กำลังชาร์จ"), _ => "" });
        if let Some(st2) = bstatic.get(i) {
            g.row(crate::i18n::t("ผู้ผลิต"), s(st2, "ManufactureName"));
            g.row(crate::i18n::t("รุ่น"), s(st2, "DeviceName"));
        }
        g.row(crate::i18n::t("ชนิด"), match u(bt, "Chemistry") { Some(6) => "Lithium-ion", Some(8) => "Lithium Polymer", Some(3) => "Lead Acid", Some(4) => "NiCd", Some(5) => "NiMH", _ => "" });
        bat.groups.push(g);
    }

    // ---- OS ----
    let mut os = Section::new("os", crate::i18n::t("ระบบปฏิบัติการ"), "os");
    let osr = w.q("SELECT Caption, Version, BuildNumber, OSArchitecture, InstallDate, LastBootUpTime, RegisteredUser, Organization, SerialNumber, SystemDrive, WindowsDirectory, Locale, MUILanguages, TotalVisibleMemorySize FROM Win32_OperatingSystem");
    let cur = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    if let Some(o) = osr.first() {
        let mut caption = s(o, "Caption").replace("Microsoft ", "");
        let build: u64 = s(o, "BuildNumber").parse().unwrap_or(0);
        // Windows 11 still reports "Windows 10" in some places; build 22000+ is Windows 11
        if build >= 22000 && caption.contains("Windows 10") { caption = caption.replace("Windows 10", "Windows 11"); }
        let disp_ver = reg_str(&hklm, cur, "DisplayVersion").or_else(|| reg_str(&hklm, cur, "ReleaseId")).unwrap_or_default();
        let ubr = reg_u32(&hklm, cur, "UBR");
        let mut g = Group::new("Windows").sub(caption.clone());
        g.row(crate::i18n::t("รุ่น"), caption.clone());
        g.row(crate::i18n::t("เวอร์ชัน"), disp_ver.clone());
        g.row("Build", format!("{}{}", build, ubr.map(|x| format!(".{x}")).unwrap_or_default()));
        g.row(crate::i18n::t("สถาปัตยกรรม"), s(o, "OSArchitecture"));
        g.row("Edition", reg_str(&hklm, cur, "EditionID").unwrap_or_default());
        g.row(crate::i18n::t("ติดตั้งเมื่อ"), cim_datetime(&s(o, "InstallDate")));
        g.row(crate::i18n::t("เปิดเครื่องล่าสุด"), cim_datetime(&s(o, "LastBootUpTime")));
        g.row(crate::i18n::t("ผู้ใช้ที่ลงทะเบียน"), s(o, "RegisteredUser"));
        g.row(crate::i18n::t("องค์กร"), s(o, "Organization"));
        g.row("Product ID", s(o, "SerialNumber"));
        g.row(crate::i18n::t("ไดรฟ์ระบบ"), s(o, "SystemDrive"));
        g.row(crate::i18n::t("ภาษา"), arr(o, "MUILanguages").join(", "));
        os.groups.push(g);
        sm.os = format!("{caption}{}", if disp_ver.is_empty() { String::new() } else { format!(" {disp_ver}") });
        sm.os_detail = format!("Build {}{} · {}", build, ubr.map(|x| format!(".{x}")).unwrap_or_default(), s(o, "OSArchitecture"));
    }
    {
        let mut g = Group::new(crate::i18n::t("เครื่องนี้"));
        let name = std::env::var("COMPUTERNAME").unwrap_or_default();
        g.row(crate::i18n::t("ชื่อเครื่อง"), name.clone());
        g.row(crate::i18n::t("ผู้ใช้"), std::env::var("USERNAME").unwrap_or_default());
        if let Some(c) = cs.first() {
            if b(c, "PartOfDomain") == Some(true) { g.row("Domain", s(c, "Domain")); } else { g.row("Workgroup", s(c, "Workgroup")); }
            if b(c, "HypervisorPresent") == Some(true) { g.row("Hyper-V / VBS", crate::i18n::t("ทำงานอยู่")); }
        }
        g.row(crate::i18n::t("โหมดบูต"), firmware.clone());
        g.row(crate::i18n::t("สิทธิ์โปรแกรม"), if sm.is_admin { "Administrator" } else { crate::i18n::t("ผู้ใช้ทั่วไป (บางค่าต้องเปิดแบบ Admin)") });
        sm.computer = name;
        os.groups.push(g);
    }

    // ---- security & Windows 11 readiness ----
    let mut sec = Section::new("security", crate::i18n::t("ความปลอดภัย / Win 11"), "security");
    let sb_state = reg_u32(&hklm, "SYSTEM\\CurrentControlSet\\Control\\SecureBoot\\State", "UEFISecureBootEnabled");
    let tpm = w.qt("SELECT IsEnabled_InitialValue, IsActivated_InitialValue, SpecVersion, ManufacturerIdTxt, ManufacturerVersion FROM Win32_Tpm");
    let tpm_ver: Option<String> = tpm.first().map(|t| s(t, "SpecVersion").split(',').next().unwrap_or("").trim().to_string());
    {
        let mut g = Group::new(crate::i18n::t("ความปลอดภัย"));
        match sb_state {
            Some(1) => { g.row_lv("Secure Boot", crate::i18n::t("เปิดอยู่"), Level::Good); }
            Some(0) => { g.row_lv("Secure Boot", crate::i18n::t("ปิดอยู่ (เครื่องรองรับ)"), Level::Warn); }
            _ => { g.row_lv("Secure Boot", crate::i18n::t("ไม่รองรับ / โหมด Legacy BIOS"), Level::Warn); }
        }
        match &tpm_ver {
            Some(v) if !v.is_empty() => {
                let lv = if v.starts_with('2') { Level::Good } else { Level::Warn };
                g.row_lv("TPM", format!("TPM {v} ({} {})", tpm.first().map(|t| s(t, "ManufacturerIdTxt")).unwrap_or_default(), tpm.first().map(|t| s(t, "ManufacturerVersion")).unwrap_or_default()).trim().to_string(), lv);
            }
            _ if !sm.is_admin => { g.row_lv("TPM", crate::i18n::t("ต้องเปิดโปรแกรมแบบ Run as administrator เพื่ออ่าน"), Level::Info); }
            _ => { g.row_lv("TPM", crate::i18n::t("ไม่พบ TPM หรือปิดอยู่ใน BIOS"), Level::Warn); }
        }
        if let Some(p) = procs.first() {
            match b(p, "VirtualizationFirmwareEnabled") {
                Some(true) => { g.row_lv("Virtualization (VT-x / AMD-V)", crate::i18n::t("เปิดอยู่"), Level::Good); }
                Some(false) => { g.row_lv("Virtualization (VT-x / AMD-V)", crate::i18n::t("ปิดอยู่ใน BIOS"), Level::Info); }
                None => {}
            }
        }
        sec.groups.push(g);
    }
    {
        let mut g = Group::new(crate::i18n::t("พร้อมสำหรับ Windows 11 ไหม"));
        let mut fails = 0;
        let mut unknown = 0;
        let mut check = |g: &mut Group, name: &str, ok: Option<bool>, detail: String| {
            match ok {
                Some(true) => { g.row_lv(name, crate::i18n::tf("✔ ผ่าน · {0}", &[(detail).to_string()]), Level::Good); }
                Some(false) => { fails += 1; g.row_lv(name, crate::i18n::tf("✘ ไม่ผ่าน · {0}", &[(detail).to_string()]), Level::Bad); }
                None => { unknown += 1; g.row_lv(name, crate::i18n::tf("? ตรวจไม่ได้ · {0}", &[(detail).to_string()]), Level::Info); }
            }
        };
        let cores = procs.first().and_then(|p| u(p, "NumberOfCores")).unwrap_or(0);
        let clock = procs.first().and_then(|p| u(p, "MaxClockSpeed")).unwrap_or(0);
        check(&mut g, crate::i18n::t("ซีพียู 64-bit, 2 คอร์, 1 GHz ขึ้นไป"), Some(cid.x64 && cores >= 2 && clock >= 1000), crate::i18n::tf("{0} คอร์ · {1}", &[(cores).to_string(), (mhz(clock)).to_string()]));
        check(&mut g, crate::i18n::t("แรม 4 GB ขึ้นไป"), if total_installed == 0 { None } else { Some(total_installed >= 4 * 1024 * 1024 * 1024 - 64 * 1024 * 1024) }, bytes(total_installed));
        let sys_disk = pds.iter().zip(0..).find_map(|(d, _)| {
            let did = s(d, "DeviceId");
            disks.iter().find(|k| s(k, "Number") == did && (b(k, "IsBoot") == Some(true) || b(k, "IsSystem") == Some(true))).map(|_| u(d, "Size").unwrap_or(0))
        }).or_else(|| pds.first().and_then(|d| u(d, "Size")));
        check(&mut g, crate::i18n::t("พื้นที่ดิสก์ 64 GB ขึ้นไป"), sys_disk.map(|x| x >= 64_000_000_000), sys_disk.map(bytes_decimal).unwrap_or_default());
        check(&mut g, crate::i18n::t("บูตแบบ UEFI"), Some(firmware.starts_with("UEFI")), firmware.clone());
        check(&mut g, crate::i18n::t("รองรับ Secure Boot"), Some(sb_state.is_some()), match sb_state { Some(1) => crate::i18n::t("เปิดอยู่").into(), Some(_) => crate::i18n::t("รองรับ แต่ปิดอยู่").into(), None => crate::i18n::t("ไม่พบ").into() });
        check(&mut g, "TPM 2.0", tpm_ver.as_ref().filter(|v| !v.is_empty()).map(|v| v.starts_with('2')).or(if sm.is_admin { Some(false) } else { None }), tpm_ver.clone().filter(|v| !v.is_empty()).map(|v| format!("TPM {v}")).unwrap_or_else(|| if sm.is_admin { crate::i18n::t("ไม่พบ").into() } else { crate::i18n::t("ต้องเปิดแบบ Admin").into() }));
        let gen_ok = cpu_gen_supported(&sm.cpu);
        check(&mut g, crate::i18n::t("รุ่นซีพียูอยู่ในรายชื่อที่รองรับ"), gen_ok, cpuid::generation_hint(&sm.cpu).unwrap_or_else(|| crate::i18n::t("ประเมินจากชื่อรุ่น").into()));
        let (txt, lv) = if fails == 0 && unknown == 0 { (crate::i18n::t("พร้อม"), Level::Good) } else if fails == 0 { (crate::i18n::t("น่าจะพร้อม"), Level::Info) } else { (crate::i18n::t("ยังไม่พร้อม"), Level::Bad) };
        g = g.badge(txt, lv);
        sec.groups.push(g);
    }

    // ---- diagnostics (helps fixing problems from user reports) ----
    let mut diag = Section::new("diag", crate::i18n::t("ข้อมูลการตรวจ"), "diag");
    let mut g = Group::new(crate::i18n::t("ส่วนที่อ่านไม่ได้")).sub(crate::i18n::t("ส่วนนี้ช่วยให้ผู้พัฒนาแก้ปัญหาได้ ถ้ามีค่าแปลก ๆ ส่งรายงานนี้มาได้"));
    if w.errors.is_empty() {
        g.row_lv(crate::i18n::t("สถานะ"), crate::i18n::t("อ่านข้อมูลได้ครบทุกส่วน"), Level::Good);
    } else {
        for (i, e) in w.errors.iter().enumerate() {
            g.row(format!("#{}", i + 1), e.clone());
        }
    }
    diag.groups.push(g);

    report.summary = sm;
    report.sections = vec![cpu, mem, sys, gpu, disp, st, net, os, sec, bat, dev, diag]
        .into_iter()
        .filter(|sct| !sct.groups.is_empty())
        .collect();
}

// ---------------------------------------------------------------------------
// Win32 helpers
// ---------------------------------------------------------------------------

pub fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

fn firmware_type() -> String {
    use windows_sys::Win32::System::SystemInformation::{GetFirmwareType, FIRMWARE_TYPE};
    let mut t: FIRMWARE_TYPE = 0;
    let ok = unsafe { GetFirmwareType(&mut t) } != 0;
    match (ok, t) {
        (true, 2) => "UEFI".into(),
        (true, 1) => "Legacy BIOS".into(),
        _ => String::new(),
    }
}

/// (width, height, refresh Hz, bits per pixel, is_primary) for every active display.
fn display_modes() -> Vec<(u32, u32, u32, u32, bool)> {
    use windows_sys::Win32::Graphics::Gdi::*;
    let mut out = Vec::new();
    unsafe {
        let mut i = 0u32;
        loop {
            let mut dd: DISPLAY_DEVICEW = std::mem::zeroed();
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) == 0 {
                break;
            }
            i += 1;
            if dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
                continue;
            }
            let mut dm: DEVMODEW = std::mem::zeroed();
            dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(dd.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
                out.push((dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency, dm.dmBitsPerPel, dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0));
            }
            if i > 32 {
                break;
            }
        }
    }
    out
}

/// Real VRAM size (Win32_VideoController.AdapterRAM is capped at 4 GB).
fn gpu_vram_from_registry(hklm: &RegKey) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let base = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(class) = hklm.open_subkey(base) else { return out };
    for k in class.enum_keys().flatten() {
        if !k.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(sub) = class.open_subkey(&k) else { continue };
        let desc: String = sub.get_value("DriverDesc").unwrap_or_default();
        if desc.is_empty() {
            continue;
        }
        let size = sub.get_value::<u64, _>("HardwareInformation.qwMemorySize").ok()
            .or_else(|| sub.get_value::<u32, _>("HardwareInformation.MemorySize").ok().map(|v| v as u64))
            .or_else(|| {
                sub.get_raw_value("HardwareInformation.MemorySize").ok().and_then(|r| {
                    let b2 = r.bytes;
                    if b2.len() >= 8 { Some(u64::from_le_bytes(b2[..8].try_into().ok()?)) } else if b2.len() >= 4 { Some(u32::from_le_bytes(b2[..4].try_into().ok()?) as u64) } else { None }
                })
            });
        if let Some(sz) = size.filter(|s2| *s2 > 0) {
            out.push((desc, sz));
        }
    }
    out
}

fn pci_ids(pnp: &str) -> String {
    // PCI\VEN_10DE&DEV_2484&SUBSYS_... → "VEN 10DE · DEV 2484"
    let up = pnp.to_ascii_uppercase();
    let get = |tag: &str| up.split(['\\', '&']).find_map(|p| p.strip_prefix(tag).map(|x| x.to_string()));
    match (get("VEN_"), get("DEV_")) {
        (Some(v), Some(d)) => format!("VEN {v} · DEV {d}"),
        _ => String::new(),
    }
}

/// EDID manufacturer codes for common monitor brands.
fn pnp_vendor(code: &str) -> String {
    let name = match code.trim() {
        "SAM" | "SEC" => "Samsung",
        "GSM" => "LG",
        "DEL" => "Dell",
        "ACR" => "Acer",
        "AUS" => "ASUS",
        "BNQ" => "BenQ",
        "AOC" => "AOC",
        "HWP" | "HPN" => "HP",
        "LEN" => "Lenovo",
        "PHL" => "Philips",
        "VSC" => "ViewSonic",
        "MSI" | "MSG" => "MSI",
        "GBT" => "Gigabyte",
        "BOE" => "BOE",
        "AUO" => "AU Optronics",
        "CMN" => "Chimei Innolux",
        "IVO" => "InfoVision",
        "SHP" => "Sharp",
        "LGD" => "LG Display",
        "APP" => "Apple",
        "XMI" => "Xiaomi",
        "SNY" => "Sony",
        "NEC" => "NEC",
        "HKC" => "HKC",
        _ => "",
    };
    if name.is_empty() { code.to_string() } else { format!("{name} ({code})") }
}

/// Microsoft's Windows 11 CPU list, approximated by generation.
fn cpu_gen_supported(brand: &str) -> Option<bool> {
    let b2 = brand.to_ascii_lowercase();
    if b2.contains("core ultra") || b2.contains("core(tm) ultra") { return Some(true); }
    if b2.contains("intel") && b2.contains("core") {
        let hint = cpuid::generation_hint(brand)?;
        let gen: u32 = hint.split_whitespace().last()?.parse().ok()?;
        return Some(gen >= 8);
    }
    if b2.contains("ryzen") {
        let tok = b2.split_whitespace().find(|t| t.len() >= 4 && t.chars().next().map_or(false, |c| c.is_ascii_digit()))?;
        let first = tok.chars().next()?.to_digit(10)?;
        // Ryzen 2000 (Zen+) and newer; 1000 series is not on the list
        return Some(first >= 2);
    }
    None
}

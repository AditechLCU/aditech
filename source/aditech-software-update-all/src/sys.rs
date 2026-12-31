//! Windows Update, device list and vendor tools.
//!
//! Windows Update and the device list are read through PowerShell + Windows' own COM / CIM
//! objects (Microsoft.Update.Session, Win32_PnPSignedDriver). The scripts print JSON, so
//! parsing is simple and testable; everything runs with no console window.

use serde_json::Value;

// ---------------------------------------------------------------------------- data

#[derive(Clone, Debug, PartialEq)]
pub struct WuUpdate {
    pub id: String,
    pub title: String,
    pub is_driver: bool,
    pub size: u64,
    /// optional update (shown under "Optional updates" in Settings)
    pub optional: bool,
    pub reboot: bool,
    pub driver_class: String,
    pub driver_model: String,
    pub driver_mfr: String,
    pub driver_date: String,
    pub hwid: String,
    pub kb: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub class: String,
    pub manufacturer: String,
    pub version: String,
    pub date: String,
    pub provider: String,
    pub hwid: Vec<String>,
    /// Device Manager problem code (0 = fine)
    pub problem: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub devices: Vec<Device>,
    pub pc_maker: String,
    pub pc_model: String,
    pub bios: Bios,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bios {
    pub vendor: String,
    pub version: String,
    /// yyyy-mm-dd
    pub date: String,
    pub board_maker: String,
    pub board_model: String,
    /// plugged in (None = desktop / unknown)
    pub on_ac: Option<bool>,
    pub battery: Option<u32>,
    /// BitLocker protection on the system drive
    pub bitlocker: Option<bool>,
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(";"),
        _ => String::new(),
    }
}

fn n(v: &Value, k: &str) -> u64 {
    match v.get(k) {
        Some(Value::Number(x)) => x.as_u64().or_else(|| x.as_i64().map(|i| i.max(0) as u64)).or_else(|| x.as_f64().map(|f| f.max(0.0) as u64)).unwrap_or(0),
        Some(Value::String(x)) => x.parse().unwrap_or(0),
        Some(Value::Bool(b)) => *b as u64,
        _ => 0,
    }
}

/// PowerShell 5.1 turns 1-element arrays into objects; normalise.
fn list(v: Option<&Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::Null) | None => vec![],
        Some(x) => vec![x.clone()],
    }
}

pub fn parse_wu(json: &str) -> Result<Vec<WuUpdate>, String> {
    let v: Value = serde_json::from_str(json.trim().trim_start_matches('\u{feff}')).map_err(|e| crate::i18n::tf("อ่านผล Windows Update ไม่ได้: {0}", &[(e).to_string()]))?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    let items = if v.is_array() { list(Some(&v)) } else { list(v.get("updates")) };
    Ok(items
        .iter()
        .map(|u| WuUpdate {
            id: s(u, "id"),
            title: s(u, "title"),
            is_driver: n(u, "type") == 2,
            size: n(u, "size"),
            optional: n(u, "browseOnly") == 1 || s(u, "browseOnly").eq_ignore_ascii_case("true"),
            reboot: n(u, "reboot") > 0,
            driver_class: s(u, "driverClass"),
            driver_model: s(u, "driverModel"),
            driver_mfr: s(u, "driverMfr"),
            driver_date: s(u, "driverDate"),
            hwid: s(u, "hwid"),
            kb: list(u.get("kb")).iter().filter_map(|k| k.as_str().map(|x| x.to_string()).or_else(|| k.as_u64().map(|x| x.to_string()))).collect(),
        })
        .filter(|u| !u.id.is_empty())
        .collect())
}

pub fn parse_inventory(json: &str) -> Result<Inventory, String> {
    let v: Value = serde_json::from_str(json.trim().trim_start_matches('\u{feff}')).map_err(|e| crate::i18n::tf("อ่านรายการอุปกรณ์ไม่ได้: {0}", &[(e).to_string()]))?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    let mut devices: Vec<Device> = Vec::new();
    for d in list(v.get("drivers")) {
        let name = s(&d, "DeviceName");
        if name.is_empty() {
            continue;
        }
        devices.push(Device {
            name,
            class: s(&d, "DeviceClass"),
            manufacturer: s(&d, "Manufacturer"),
            version: s(&d, "DriverVersion"),
            date: s(&d, "DriverDate"),
            provider: s(&d, "DriverProviderName"),
            hwid: s(&d, "HardWareID").split(';').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect(),
            problem: 0,
        });
    }
    for p in list(v.get("problems")) {
        let code = n(&p, "ConfigManagerErrorCode") as u32;
        let hw: Vec<String> = s(&p, "HardwareID").split(';').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
        let name = { let x = s(&p, "Name"); if x.is_empty() { crate::i18n::t("อุปกรณ์ไม่ทราบชื่อ").to_string() } else { x } };
        // a device with a driver but a problem is already in the list: mark it
        if let Some(d) = devices.iter_mut().find(|d| d.name == name && (hw.is_empty() || d.hwid.iter().any(|h| hw.iter().any(|x| x.eq_ignore_ascii_case(h))))) {
            d.problem = code;
        } else {
            devices.push(Device { name, class: s(&p, "PNPClass"), manufacturer: s(&p, "Manufacturer"), version: String::new(), date: String::new(), provider: String::new(), hwid: hw, problem: code });
        }
    }
    let sys = v.get("system").cloned().unwrap_or_default();
    let b = v.get("bios").cloned().unwrap_or_default();
    let opt_bool = |k: &str| match b.get(k) {
        Some(Value::Bool(x)) => Some(*x),
        Some(Value::Number(n)) => n.as_i64().map(|i| i != 0),
        _ => None,
    };
    let bios = Bios {
        vendor: s(&b, "Vendor"),
        version: s(&b, "Version"),
        date: s(&b, "Date"),
        board_maker: s(&b, "BoardMaker"),
        board_model: s(&b, "BoardModel"),
        on_ac: opt_bool("OnAC"),
        battery: b.get("Battery").and_then(|x| x.as_u64()).map(|x| x as u32),
        bitlocker: opt_bool("BitLocker"),
    };
    Ok(Inventory { devices, pc_maker: s(&sys, "Manufacturer"), pc_model: s(&sys, "Model"), bios })
}

/// Which Windows Update driver belongs to which device (by hardware id).
pub fn driver_for(dev: &Device, ups: &[WuUpdate]) -> Option<usize> {
    let ids: Vec<String> = dev.hwid.iter().map(|h| h.to_uppercase()).collect();
    ups.iter().position(|u| {
        if !u.is_driver || u.hwid.is_empty() {
            return false;
        }
        let h = u.hwid.to_uppercase();
        ids.iter().any(|d| *d == h || d.starts_with(&h) || h.starts_with(d.as_str()))
    })
}

/// BIOS / UEFI / firmware updates get their own tab and extra checks.
pub fn is_firmware(u: &WuUpdate) -> bool {
    let t = u.title.to_lowercase();
    u.driver_class.eq_ignore_ascii_case("firmware") || t.contains("firmware") || t.contains("bios") || t.contains("uefi")
}

/// Is it safe to start a BIOS update now? (ok, reason when not)
pub fn bios_ready(b: &Bios) -> (bool, String) {
    if b.on_ac == Some(false) {
        return (false, crate::i18n::t("โน้ตบุ๊กไม่ได้เสียบสายชาร์จ เสียบก่อนแล้วกด “ตรวจใหม่”").into());
    }
    if let Some(p) = b.battery {
        if p < 30 {
            return (false, crate::i18n::tf("แบตเหลือ {0}% ชาร์จให้เกิน 30% ก่อน", &[(p).to_string()]));
        }
    }
    (true, String::new())
}

/// Years since the BIOS release date (None if unknown).
pub fn bios_age_years(date: &str, today: chrono::NaiveDate) -> Option<f32> {
    let d = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some((today - d).num_days() as f32 / 365.25)
}

/// Where to get a BIOS for a self-built PC: the board maker's site, searched for this model.
pub fn board_bios_link(maker: &str, model: &str) -> Option<(&'static str, String)> {
    let m = maker.to_uppercase();
    let site = if m.contains("ASUS") {
        ("ASUS", "asus.com")
    } else if m.contains("MICRO-STAR") || m.contains("MSI") {
        ("MSI", "msi.com")
    } else if m.contains("GIGABYTE") {
        ("GIGABYTE", "gigabyte.com")
    } else if m.contains("ASROCK") {
        ("ASRock", "asrock.com")
    } else if m.contains("BIOSTAR") {
        ("BIOSTAR", "biostar.com.tw")
    } else {
        return None;
    };
    let q: String = format!("{model} BIOS site:{}", site.1).bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect();
    Some((site.0, format!("https://www.google.com/search?q={q}")))
}

pub fn problem_text(code: u32) -> &'static str {
    match code {
        0 => "",
        1 => crate::i18n::t("ตั้งค่าอุปกรณ์ไม่ถูกต้อง"),
        10 => crate::i18n::t("เริ่มทำงานไม่ได้"),
        18 | 28 => crate::i18n::t("ยังไม่มีไดรเวอร์"),
        22 => crate::i18n::t("ถูกปิดใช้งานอยู่"),
        24 => crate::i18n::t("ไม่ได้เสียบอยู่ หรือไดรเวอร์ไม่ครบ"),
        31 => crate::i18n::t("ไดรเวอร์โหลดไม่ขึ้น"),
        43 => crate::i18n::t("Windows หยุดอุปกรณ์เพราะแจ้งว่ามีปัญหา"),
        45 => crate::i18n::t("ไม่ได้เชื่อมต่ออยู่ตอนนี้"),
        52 => crate::i18n::t("ไดรเวอร์ไม่มีลายเซ็นรับรอง"),
        _ => crate::i18n::t("มีปัญหา"),
    }
}

/// Thai name for a device class, and whether to show it (hide software/system noise)
pub fn class_info(class: &str) -> (&'static str, i32) {
    match class.to_uppercase().as_str() {
        "DISPLAY" => (crate::i18n::t("การ์ดจอ"), 1),
        "MONITOR" => (crate::i18n::t("จอภาพ"), 2),
        "MEDIA" | "AUDIOENDPOINT" => (crate::i18n::t("เสียง"), 3),
        "NET" => (crate::i18n::t("เครือข่าย / Wi-Fi"), 4),
        "BLUETOOTH" => (crate::i18n::t("บลูทูธ"), 5),
        "MOUSE" => (crate::i18n::t("เมาส์ / ทัชแพด"), 6),
        "KEYBOARD" => (crate::i18n::t("คีย์บอร์ด"), 7),
        "HIDCLASS" => (crate::i18n::t("อุปกรณ์ควบคุม (HID)"), 8),
        "PRINTER" | "PRINTQUEUE" => (crate::i18n::t("ปริ้นเตอร์"), 9),
        "IMAGE" | "CAMERA" => (crate::i18n::t("กล้อง / สแกนเนอร์"), 10),
        "USB" => ("USB", 11),
        "DISKDRIVE" | "SCSIADAPTER" | "HDC" => (crate::i18n::t("ดิสก์และตัวควบคุม"), 12),
        "SYSTEM" => (crate::i18n::t("ชิปเซ็ต / ระบบ"), 13),
        "BIOMETRIC" => (crate::i18n::t("สแกนลายนิ้วมือ / ใบหน้า"), 14),
        "SMARTCARDREADER" => (crate::i18n::t("เครื่องอ่านบัตร"), 15),
        "BATTERY" => (crate::i18n::t("แบตเตอรี่"), 16),
        "FIRMWARE" => (crate::i18n::t("เฟิร์มแวร์ / BIOS"), 17),
        "" => (crate::i18n::t("อื่น ๆ"), 99),
        "SOFTWAREDEVICE" | "SOFTWARECOMPONENT" | "VOLUME" | "VOLUMESNAPSHOT" | "LEGACYDRIVER" | "COMPUTER" | "PROCESSOR" | "SECURITYDEVICES" | "PRINTQUEUEOLD" => ("", -1),
        _ => (crate::i18n::t("อื่น ๆ"), 98),
    }
}

// ---------------------------------------------------------------------------- vendor tools

#[derive(Clone, Debug, PartialEq)]
pub struct Vendor {
    pub brand: &'static str,
    pub tool: &'static str,
    pub what: &'static str,
    /// winget id, or None = official download page only
    pub winget: Option<&'static str>,
    pub url: &'static str,
}

const VENDORS: &[(&[&str], Vendor)] = &[
    (&["VID_046D", "LOGITECH"], Vendor { brand: "Logitech", tool: "Logitech G HUB", what: "เมาส์ คีย์บอร์ด หูฟังเกมมิ่ง: อัปเดตเฟิร์มแวร์ ปรับ DPI และไฟ", winget: Some("Logitech.GHUB"), url: "https://www.logitechg.com/innovation/g-hub.html" }),
    (&["VID_046D", "LOGITECH"], Vendor { brand: "Logitech", tool: "Logi Options+", what: "เมาส์ คีย์บอร์ดรุ่น MX / ทำงาน: อัปเดตเฟิร์มแวร์ ตั้งปุ่ม", winget: Some("Logitech.OptionsPlus"), url: "https://www.logitech.com/software/logi-options-plus.html" }),
    (&["VID_1532", "RAZER"], Vendor { brand: "Razer", tool: "Razer Synapse", what: "อัปเดตเฟิร์มแวร์และตั้งค่าอุปกรณ์ Razer", winget: Some("RazerInc.RazerInstaller.Synapse4"), url: "https://www.razer.com/synapse-4" }),
    (&["VID_1B1C", "CORSAIR"], Vendor { brand: "Corsair", tool: "Corsair iCUE", what: "อัปเดตเฟิร์มแวร์ ไฟ RGB และพัดลม", winget: Some("Corsair.iCUE.5"), url: "https://www.corsair.com/icue" }),
    (&["VID_1038", "STEELSERIES"], Vendor { brand: "SteelSeries", tool: "SteelSeries GG", what: "อัปเดตเฟิร์มแวร์และตั้งค่าอุปกรณ์ SteelSeries", winget: Some("SteelSeries.GG"), url: "https://steelseries.com/gg" }),
    (&["VEN_8086", "INTEL"], Vendor { brand: "Intel", tool: "Intel Driver & Support Assistant", what: "ไดรเวอร์ล่าสุดของการ์ดจอ Wi-Fi บลูทูธ และชิปเซ็ต Intel", winget: Some("Intel.IntelDriverAndSupportAssistant"), url: "https://www.intel.com/content/www/us/en/support/detect.html" }),
    (&["VEN_10DE", "NVIDIA"], Vendor { brand: "NVIDIA", tool: "NVIDIA App", what: "ไดรเวอร์การ์ดจอ NVIDIA รุ่นล่าสุด (ใหม่กว่าใน Windows Update)", winget: None, url: "https://www.nvidia.com/en-us/software/nvidia-app/" }),
    (&["VEN_1002", "ADVANCED MICRO DEVICES", "AMD "], Vendor { brand: "AMD", tool: "AMD Software: Adrenalin", what: "ไดรเวอร์การ์ดจอและชิปเซ็ต AMD รุ่นล่าสุด", winget: None, url: "https://www.amd.com/en/support/download/drivers.html" }),
    (&["REALTEK"], Vendor { brand: "Realtek", tool: "ไดรเวอร์ Realtek", what: "การ์ดเสียง / LAN (ส่วนใหญ่ Windows Update มีให้อยู่แล้ว)", winget: None, url: "https://www.realtek.com/Download/Index" }),
];

const PRINTER_VENDORS: &[(&str, Vendor)] = &[
    ("HP", Vendor { brand: "HP", tool: "หน้าไดรเวอร์ HP", what: "ไดรเวอร์และเฟิร์มแวร์ปริ้นเตอร์ HP", winget: None, url: "https://support.hp.com/drivers" }),
    ("CANON", Vendor { brand: "Canon", tool: "หน้าไดรเวอร์ Canon", what: "ไดรเวอร์ปริ้นเตอร์และสแกนเนอร์ Canon", winget: None, url: "https://th.canon/th/support" }),
    ("EPSON", Vendor { brand: "Epson", tool: "หน้าไดรเวอร์ Epson", what: "ไดรเวอร์ปริ้นเตอร์และสแกนเนอร์ Epson", winget: None, url: "https://www.epson.co.th/Support" }),
    ("BROTHER", Vendor { brand: "Brother", tool: "หน้าไดรเวอร์ Brother", what: "ไดรเวอร์และเฟิร์มแวร์ปริ้นเตอร์ Brother", winget: None, url: "https://support.brother.com/" }),
    ("SAMSUNG", Vendor { brand: "Samsung (HP)", tool: "หน้าไดรเวอร์ HP สำหรับ Samsung", what: "ปริ้นเตอร์ Samsung ย้ายไปอยู่กับ HP แล้ว", winget: None, url: "https://support.hp.com/drivers" }),
    ("XEROX", Vendor { brand: "Xerox", tool: "หน้าไดรเวอร์ Xerox", what: "ไดรเวอร์ปริ้นเตอร์ Xerox", winget: None, url: "https://www.support.xerox.com/" }),
    ("RICOH", Vendor { brand: "Ricoh", tool: "หน้าไดรเวอร์ Ricoh", what: "ไดรเวอร์ปริ้นเตอร์ Ricoh", winget: None, url: "https://www.ricoh.com/support" }),
    ("KYOCERA", Vendor { brand: "Kyocera", tool: "หน้าไดรเวอร์ Kyocera", what: "ไดรเวอร์ปริ้นเตอร์ Kyocera", winget: None, url: "https://www.kyoceradocumentsolutions.com/download/" }),
];

const PC_VENDORS: &[(&str, Vendor)] = &[
    ("DELL", Vendor { brand: "Dell", tool: "Dell Command | Update", what: "BIOS ไดรเวอร์ และเฟิร์มแวร์ของเครื่อง Dell ทั้งหมด", winget: Some("Dell.CommandUpdate.Universal"), url: "https://www.dell.com/support/home" }),
    ("LENOVO", Vendor { brand: "Lenovo", tool: "Lenovo System Update", what: "BIOS ไดรเวอร์ของเครื่อง Lenovo (ThinkPad / ThinkCentre)", winget: Some("Lenovo.SystemUpdate"), url: "https://pcsupport.lenovo.com/" }),
    ("HP", Vendor { brand: "HP", tool: "HP Support Assistant", what: "BIOS ไดรเวอร์ของเครื่อง HP", winget: Some("HP.SupportAssistant"), url: "https://support.hp.com/drivers" }),
    ("HEWLETT", Vendor { brand: "HP", tool: "HP Support Assistant", what: "BIOS ไดรเวอร์ของเครื่อง HP", winget: Some("HP.SupportAssistant"), url: "https://support.hp.com/drivers" }),
    ("ASUS", Vendor { brand: "ASUS", tool: "ASUS Download Center", what: "BIOS และไดรเวอร์ของเครื่อง/เมนบอร์ด ASUS", winget: None, url: "https://www.asus.com/support/download-center/" }),
    ("ACER", Vendor { brand: "Acer", tool: "Acer Support", what: "BIOS และไดรเวอร์ของเครื่อง Acer", winget: None, url: "https://www.acer.com/support" }),
    ("MICRO-STAR", Vendor { brand: "MSI", tool: "MSI Support", what: "BIOS และไดรเวอร์ของเครื่อง/เมนบอร์ด MSI", winget: None, url: "https://www.msi.com/support" }),
    ("GIGABYTE", Vendor { brand: "GIGABYTE", tool: "GIGABYTE Support", what: "BIOS และไดรเวอร์เมนบอร์ด GIGABYTE", winget: None, url: "https://www.gigabyte.com/Support" }),
];

/// Vendor tools that make sense for the hardware in this PC (no duplicates).
pub fn detect_vendors(inv: &Inventory) -> Vec<Vendor> {
    let mut out: Vec<Vendor> = Vec::new();
    let mut add = |v: &Vendor| {
        if !out.iter().any(|o| o.tool == v.tool) {
            out.push(v.clone());
        }
    };
    let maker = inv.pc_maker.to_uppercase();
    for (k, v) in PC_VENDORS {
        if maker.contains(k) {
            add(v);
            break;
        }
    }
    for d in &inv.devices {
        let class = d.class.to_uppercase();
        let hay = format!("{} {} {} {}", d.hwid.join(" "), d.manufacturer, d.name, d.provider).to_uppercase();
        if class == "PRINTER" || class == "PRINTQUEUE" || class == "IMAGE" {
            for (k, v) in PRINTER_VENDORS {
                if hay.contains(k) && !hay.contains("MICROSOFT PRINT") {
                    add(v);
                }
            }
        }
        // peripherals: only real devices (USB / PCI / display), not every driver from that company
        for (keys, v) in VENDORS {
            let hw_hit = keys.iter().any(|k| k.starts_with("VID_") || k.starts_with("VEN_")) && keys.iter().filter(|k| k.starts_with("VID_") || k.starts_with("VEN_")).any(|k| d.hwid.iter().any(|h| h.to_uppercase().contains(k)));
            let name_hit = matches!(class.as_str(), "DISPLAY" | "MOUSE" | "KEYBOARD" | "MEDIA" | "NET" | "BLUETOOTH" | "HIDCLASS") && keys.iter().filter(|k| !k.starts_with("VID_") && !k.starts_with("VEN_")).any(|k| hay.contains(k));
            if hw_hit || name_hit {
                // Intel/AMD/NVIDIA: only for graphics, network or chipset, not e.g. a USB controller alone
                if matches!(v.brand, "Intel" | "AMD" | "NVIDIA") && !matches!(class.as_str(), "DISPLAY" | "NET" | "BLUETOOTH" | "SYSTEM" | "MEDIA") {
                    continue;
                }
                if v.brand == "Realtek" && !matches!(class.as_str(), "MEDIA" | "NET") {
                    continue;
                }
                add(v);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------- PowerShell scripts

pub const PS_SCAN_WU: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
try {
  $s = New-Object -ComObject Microsoft.Update.Session
  $q = $s.CreateUpdateSearcher()
  $q.Online = $true
  $r = $q.Search("IsInstalled=0 and IsHidden=0")
  $out = @()
  foreach ($u in $r.Updates) {
    $o = [ordered]@{
      id = $u.Identity.UpdateID; title = $u.Title; type = [int]$u.Type
      size = [int64]$u.MaxDownloadSize; browseOnly = [int][bool]$u.BrowseOnly
      reboot = [int]$u.InstallationBehavior.RebootBehavior; kb = @($u.KBArticleIDs)
    }
    if ($u.Type -eq 2) {
      $o.driverClass = $u.DriverClass; $o.driverModel = $u.DriverModel; $o.driverMfr = $u.DriverManufacturer
      $o.hwid = $u.DriverHardwareID
      try { $o.driverDate = ([datetime]$u.DriverVerDate).ToString('yyyy-MM-dd') } catch {}
    }
    $out += [pscustomobject]$o
  }
  ConvertTo-Json -InputObject @{ updates = @($out) } -Depth 4 -Compress
} catch {
  ConvertTo-Json -InputObject @{ error = $_.Exception.Message } -Compress
}
"#;

pub const PS_INVENTORY: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
try {
  $d = @(Get-CimInstance Win32_PnPSignedDriver | Where-Object { $_.DeviceName } | ForEach-Object {
    [pscustomobject]@{ DeviceName = $_.DeviceName; DeviceClass = $_.DeviceClass; Manufacturer = $_.Manufacturer
      DriverVersion = $_.DriverVersion; DriverProviderName = $_.DriverProviderName; HardWareID = $_.HardWareID
      DriverDate = $(if ($_.DriverDate) { $_.DriverDate.ToString('yyyy-MM-dd') } else { '' }) } })
  $p = @(Get-CimInstance Win32_PnPEntity | Where-Object { $_.ConfigManagerErrorCode -ne 0 -and $_.ConfigManagerErrorCode -ne 45 -and $_.ConfigManagerErrorCode -ne 22 } | ForEach-Object {
    [pscustomobject]@{ Name = $_.Name; PNPClass = $_.PNPClass; Manufacturer = $_.Manufacturer
      ConfigManagerErrorCode = [int]$_.ConfigManagerErrorCode; HardwareID = (@($_.HardwareID) -join ';') } })
  $cs = Get-CimInstance Win32_ComputerSystem
  $bi = Get-CimInstance Win32_BIOS
  $bb = Get-CimInstance Win32_BaseBoard
  $bios = [ordered]@{ Vendor = $bi.Manufacturer; Version = $bi.SMBIOSBIOSVersion
    Date = $(if ($bi.ReleaseDate) { $bi.ReleaseDate.ToString('yyyy-MM-dd') } else { '' })
    BoardMaker = $bb.Manufacturer; BoardModel = $bb.Product }
  $bat = @(Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue)
  if ($bat.Count -gt 0) {
    $bios.Battery = [int]$bat[0].EstimatedChargeRemaining
    # BatteryStatus 2 = on AC power; 6-9 = charging
    $bios.OnAC = @(2,6,7,8,9) -contains [int]$bat[0].BatteryStatus
  }
  try {
    $vol = Get-CimInstance -Namespace 'root\cimv2\Security\MicrosoftVolumeEncryption' -ClassName Win32_EncryptableVolume -Filter "DriveLetter='$env:SystemDrive'" -ErrorAction Stop
    if ($vol) { $bios.BitLocker = ([int]$vol.ProtectionStatus -eq 1) }
  } catch {}
  ConvertTo-Json -InputObject @{ drivers = $d; problems = $p; system = @{ Manufacturer = $cs.Manufacturer; Model = $cs.Model }; bios = $bios } -Depth 4 -Compress
} catch {
  ConvertTo-Json -InputObject @{ error = $_.Exception.Message } -Compress
}
"#;

/// Install the Windows Update entries listed (one id per line) in the file named by %ADITECH_IDS%.
/// Prints one JSON line per update as it finishes, so the window can show progress.
pub const PS_INSTALL_WU: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ids = @(Get-Content -LiteralPath $env:ADITECH_IDS | Where-Object { $_ })
try {
  $s = New-Object -ComObject Microsoft.Update.Session
  $q = $s.CreateUpdateSearcher(); $q.Online = $true
  $r = $q.Search("IsInstalled=0")
  foreach ($u in $r.Updates) {
    if ($ids -notcontains $u.Identity.UpdateID) { continue }
    $res = @{ id = $u.Identity.UpdateID; ok = $false; reboot = $false; msg = '' }
    try {
      if (-not $u.EulaAccepted) { $u.AcceptEula() }
      $c = New-Object -ComObject Microsoft.Update.UpdateColl; [void]$c.Add($u)
      $d = $s.CreateUpdateDownloader(); $d.Updates = $c; [void]$d.Download()
      $i = $s.CreateUpdateInstaller(); $i.Updates = $c; $ir = $i.Install()
      $code = [int]$ir.GetUpdateResult(0).ResultCode
      $res.ok = ($code -eq 2 -or $code -eq 3); $res.reboot = [bool]$ir.RebootRequired; $res.msg = "code $code"
    } catch { $res.msg = $_.Exception.Message }
    Write-Output (ConvertTo-Json -InputObject $res -Compress)
  }
} catch {
  Write-Output (ConvertTo-Json -InputObject @{ id = ''; ok = $false; msg = $_.Exception.Message } -Compress)
}
"#;

/// Create a System Restore point. Prints "ok", "disabled" or an error.
pub const PS_RESTORE_POINT: &str = r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore'
$old = (Get-ItemProperty -Path $key -Name SystemRestorePointCreationFrequency -ErrorAction SilentlyContinue).SystemRestorePointCreationFrequency
try {
  # Windows normally allows one restore point per 24 h; allow this one, then put the setting back
  Set-ItemProperty -Path $key -Name SystemRestorePointCreationFrequency -Value 0 -Type DWord -ErrorAction SilentlyContinue
  Checkpoint-Computer -Description 'Aditech Software Update All - before driver updates' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop
  'ok'
} catch {
  if ($_.Exception.Message -match 'disabled|ปิด|service') { 'disabled' } else { 'error: ' + $_.Exception.Message }
} finally {
  if ($null -eq $old) { Remove-ItemProperty -Path $key -Name SystemRestorePointCreationFrequency -ErrorAction SilentlyContinue }
  else { Set-ItemProperty -Path $key -Name SystemRestorePointCreationFrequency -Value $old -Type DWord -ErrorAction SilentlyContinue }
}
"#;

/// Suspend BitLocker on the system drive for one restart (what Dell/HP/Lenovo tools do before a BIOS update).
pub const PS_SUSPEND_BITLOCKER: &str = r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$o = & manage-bde.exe -protectors -disable $env:SystemDrive -RebootCount 1 2>&1
if ($LASTEXITCODE -eq 0) { 'ok' } else { 'error: ' + ($o -join ' ') }
"#;

// ---------------------------------------------------------------------------- running things

/// PowerShell -EncodedCommand wants base64 of UTF-16LE.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn encode_ps(script: &str) -> String {
    use base64::Engine;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

/// Run a PowerShell script; returns stdout.
pub fn powershell(script: &str, envs: &[(&str, String)]) -> Result<String, String> {
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode_ps(script)]);
        for (k, v) in envs {
            c.env(k, v);
        }
        let out = hidden(&mut c).output().map_err(|e| crate::i18n::tf("เปิด PowerShell ไม่ได้: {0}", &[(e).to_string()]))?;
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (script, envs);
        Err(crate::i18n::t("ใช้ได้เฉพาะบน Windows").into())
    }
}

/// Same, but calls `line` for every output line as it arrives.
pub fn powershell_stream(script: &str, envs: &[(&str, String)], mut line: impl FnMut(&str)) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::io::BufRead;
        let mut c = std::process::Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode_ps(script)]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        for (k, v) in envs {
            c.env(k, v);
        }
        let mut child = hidden(&mut c).spawn().map_err(|e| crate::i18n::tf("เปิด PowerShell ไม่ได้: {0}", &[(e).to_string()]))?;
        if let Some(out) = child.stdout.take() {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                line(&l);
            }
        }
        let _ = child.wait();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (script, envs, &mut line);
        Err(crate::i18n::t("ใช้ได้เฉพาะบน Windows").into())
    }
}

/// Path to winget, or None if it isn't installed.
pub fn winget_path() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        let alias = std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join(r"Microsoft\WindowsApps\winget.exe"));
        if let Some(p) = alias.filter(|p| p.exists()) {
            return Some(p);
        }
        let mut c = std::process::Command::new("winget.exe");
        c.arg("--version");
        if hidden(&mut c).output().map(|o| o.status.success()).unwrap_or(false) {
            return Some("winget.exe".into());
        }
        None
    }
    #[cfg(not(windows))]
    None
}

/// Run winget; returns (exit code, stdout).
pub fn winget(args: &[&str]) -> Result<(i32, String), String> {
    #[cfg(windows)]
    {
        let exe = winget_path().ok_or(crate::i18n::t("ไม่พบ winget"))?;
        let mut c = std::process::Command::new(exe);
        c.args(args);
        let out = hidden(&mut c).output().map_err(|e| e.to_string())?;
        Ok((out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).to_string()))
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        Err(crate::i18n::t("ใช้ได้เฉพาะบน Windows").into())
    }
}

/// Plain-language meaning of common winget exit codes.
pub fn winget_result(code: i32) -> (bool, String) {
    match code as u32 {
        0 => (true, crate::i18n::t("อัปเดตแล้ว").into()),
        0x8A15010D => (true, crate::i18n::t("เป็นรุ่นล่าสุดแล้ว").into()),
        0x8A150109 | 0x8A15010A | 0x8A15010B => (true, crate::i18n::t("อัปเดตแล้ว ต้องรีสตาร์ทเครื่อง").into()),
        0x8A150101 | 0x8A150103 | 0x8A150111 => (false, crate::i18n::t("โปรแกรมเปิดอยู่ ปิดแล้วลองใหม่").into()),
        0x8A150102 => (false, crate::i18n::t("มีการติดตั้งอื่นทำงานอยู่ รอสักครู่แล้วลองใหม่").into()),
        0x8A150105 => (false, crate::i18n::t("พื้นที่ดิสก์ไม่พอ").into()),
        0x8A150107 => (false, crate::i18n::t("ไม่มีเน็ต หรือโหลดไม่สำเร็จ").into()),
        0x8A15010C => (false, crate::i18n::t("ยกเลิกแล้ว").into()),
        0x8A15010F => (false, crate::i18n::t("นโยบายองค์กรไม่อนุญาต").into()),
        0x8A150114 | 0x8A15002B => (false, crate::i18n::t("อัปเดตผ่าน winget ไม่ได้ ใช้ตัวอัปเดตของโปรแกรมเอง").into()),
        0x8A150014 => (false, crate::i18n::t("ไม่พบโปรแกรมนี้").into()),
        0x8A150011 => (false, crate::i18n::t("ไฟล์ติดตั้งไม่ผ่านการตรวจความถูกต้อง จึงไม่ติดตั้ง").into()),
        _ => (false, crate::i18n::tf("ไม่สำเร็จ (รหัส 0x{0})", &[format!("{:08X}", code as u32)])),
    }
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = hidden(std::process::Command::new("cmd").args(["/C", "start", "", url])).spawn();
    }
    #[cfg(not(windows))]
    let _ = url;
}

pub fn restart_pc() {
    #[cfg(windows)]
    {
        let _ = hidden(std::process::Command::new("shutdown.exe").args(["/r", "/t", "10", "/c", crate::i18n::t("Aditech Software Update All: รีสตาร์ทเพื่อให้การอัปเดตเสร็จสมบูรณ์")])).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wu_json() {
        let j = r#"{"updates":[{"id":"a1","title":"Intel - Display - 31.0.101.5590","type":2,"size":"523000000","browseOnly":1,"reboot":0,"kb":[],"driverClass":"Display","driverModel":"Intel(R) UHD Graphics","driverMfr":"Intel","hwid":"PCI\\VEN_8086&DEV_9BC8","driverDate":"2024-05-01"},{"id":"b2","title":"2026-12 Cumulative Update (KB5049999)","type":1,"size":800000000,"browseOnly":0,"reboot":1,"kb":"5049999"}]}"#;
        let u = parse_wu(j).unwrap();
        assert_eq!(u.len(), 2);
        assert!(u[0].is_driver && u[0].optional && u[0].size == 523000000);
        assert!(!u[1].is_driver && u[1].reboot && u[1].kb == vec!["5049999"]);
        // single update: PowerShell 5.1 gives an object, not an array
        let one = r#"{"updates":{"id":"x","title":"t","type":1}}"#;
        assert_eq!(parse_wu(one).unwrap().len(), 1);
        assert_eq!(parse_wu(r#"{"updates":[]}"#).unwrap().len(), 0);
        assert!(parse_wu(r#"{"error":"0x8024402C"}"#).is_err());
    }

    #[test]
    fn inventory_and_matching() {
        let j = r#"{"drivers":[
            {"DeviceName":"Intel(R) UHD Graphics 630","DeviceClass":"DISPLAY","Manufacturer":"Intel Corporation","DriverVersion":"27.20.100.8681","DriverDate":"2020-09-01","HardWareID":"PCI\\VEN_8086&DEV_9BC8&SUBSYS_1234","DriverProviderName":"Intel"},
            {"DeviceName":"USB Receiver","DeviceClass":"MOUSE","Manufacturer":"Logitech","DriverVersion":"1.0","DriverDate":"","HardWareID":"USB\\VID_046D&PID_C52B","DriverProviderName":"Microsoft"},
            {"DeviceName":"HP LaserJet M15w","DeviceClass":"PRINTER","Manufacturer":"HP","DriverVersion":"1.0","DriverDate":"","HardWareID":"USBPRINT\\HPLaserJet_M15w","DriverProviderName":"HP"}],
          "problems":{"Name":"PCI Simple Communications Controller","PNPClass":"","ConfigManagerErrorCode":28,"HardwareID":"PCI\\VEN_8086&DEV_A3BA;PCI\\VEN_8086"},
          "system":{"Manufacturer":"Dell Inc.","Model":"OptiPlex 7080"}}"#;
        let inv = parse_inventory(j).unwrap();
        assert_eq!(inv.devices.len(), 4);
        assert_eq!(inv.devices[3].problem, 28);
        assert_eq!(problem_text(28), crate::i18n::t("ยังไม่มีไดรเวอร์"));
        let ups = parse_wu(r#"{"updates":[{"id":"a1","title":"Intel - Display","type":2,"hwid":"PCI\\VEN_8086&DEV_9BC8"}]}"#).unwrap();
        assert_eq!(driver_for(&inv.devices[0], &ups), Some(0));
        assert_eq!(driver_for(&inv.devices[1], &ups), None);
        let v: Vec<&str> = detect_vendors(&inv).iter().map(|v| v.tool).collect();
        assert!(v.contains(&"Dell Command | Update"), "{v:?}");
        assert!(v.contains(&"Logitech G HUB"));
        assert!(v.contains(&crate::i18n::t("หน้าไดรเวอร์ HP")));
        assert!(v.contains(&"Intel Driver & Support Assistant"));
        assert!(!v.contains(&"NVIDIA App"));
    }

    #[test]
    fn bios_bits() {
        let j = r#"{"drivers":[],"problems":[],"system":{"Manufacturer":"System manufacturer","Model":"System Product Name"},
            "bios":{"Vendor":"American Megatrends Inc.","Version":"2803","Date":"2021-04-27","BoardMaker":"ASUSTeK COMPUTER INC.","BoardModel":"TUF GAMING B550M-PLUS","Battery":22,"OnAC":false,"BitLocker":true}}"#;
        let inv = parse_inventory(j).unwrap();
        assert_eq!(inv.bios.version, "2803");
        assert_eq!(inv.bios.bitlocker, Some(true));
        let (ok, why) = bios_ready(&inv.bios);
        assert!(!ok && why.contains(crate::i18n::t("สายชาร์จ")));
        let mut b = inv.bios.clone();
        b.on_ac = Some(true);
        assert!(!bios_ready(&b).0, "battery 22% must also block");
        b.battery = Some(80);
        assert!(bios_ready(&b).0);
        assert!(bios_ready(&Bios::default()).0, "desktop: no battery info is fine");
        let age = bios_age_years("2021-04-27", chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()).unwrap();
        assert!((age - 5.6).abs() < 0.1);
        let (name, url) = board_bios_link(&inv.bios.board_maker, &inv.bios.board_model).unwrap();
        assert_eq!(name, "ASUS");
        assert!(url.contains("TUF+GAMING+B550M-PLUS+BIOS+site%3Aasus.com"), "{url}");
        assert!(board_bios_link("Dell Inc.", "0XYZ").is_none());
        let fw = WuUpdate { id: "f".into(), title: "Dell Inc. - Firmware - 1.21.0".into(), is_driver: true, size: 0, optional: false, reboot: true, driver_class: "Firmware".into(), driver_model: String::new(), driver_mfr: String::new(), driver_date: String::new(), hwid: String::new(), kb: vec![] };
        assert!(is_firmware(&fw));
    }

    #[test]
    fn ps_encoding_and_codes() {
        assert_eq!(encode_ps("ab"), "YQBiAA==");
        assert!(winget_result(0).0);
        assert!(winget_result(0x8A150109u32 as i32).1.contains(crate::i18n::t("รีสตาร์ท")));
        assert!(!winget_result(0x8A150101u32 as i32).0);
        assert_eq!(class_info("MOUSE").0, crate::i18n::t("เมาส์ / ทัชแพด"));
        assert_eq!(class_info("SoftwareDevice").1, -1);
    }
}

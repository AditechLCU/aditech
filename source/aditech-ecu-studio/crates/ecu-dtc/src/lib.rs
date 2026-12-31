//! Diagnostic trouble codes (DTC), offline.
//!
//! The database holds generic SAE J2012 codes whose meaning is the same for every maker.
//! Manufacturer codes (P1xxx, B1xxx, U1xxx …) mean different things per maker, so they are
//! only decoded by structure and the user is told to look them up in that maker's manual.

mod data;

/// Which part of the vehicle a code belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum System {
    Powertrain,
    Body,
    Chassis,
    Network,
}

impl System {
    pub fn letter(self) -> char {
        match self {
            System::Powertrain => 'P',
            System::Body => 'B',
            System::Chassis => 'C',
            System::Network => 'U',
        }
    }

    pub fn name_th(self) -> &'static str {
        match self {
            System::Powertrain => "ระบบขับเคลื่อน (เครื่องยนต์และเกียร์)",
            System::Body => "ระบบตัวถัง (ถุงลม แอร์ ไฟ ประตู)",
            System::Chassis => "ระบบช่วงล่าง (เบรก ABS พวงมาลัย)",
            System::Network => "ระบบสื่อสารระหว่างกล่อง (CAN)",
        }
    }
}

/// Who defines the code's meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Scope {
    /// the same on every vehicle (SAE / ISO)
    Generic,
    /// each manufacturer defines its own
    Manufacturer,
    /// reserved by the standard
    Reserved,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Info {
    pub code: String,
    pub system: System,
    pub scope: Scope,
    /// subsystem from the third character (powertrain generic codes only), in Thai
    pub group_th: Option<&'static str>,
    pub en: Option<&'static str>,
    pub th: Option<&'static str>,
    /// common causes in Thai (general information, not a diagnosis)
    pub causes_th: Vec<&'static str>,
}

/// Normalises "p0300", "P0300 ", "P0300-00" into "P0300". None when it is not a code.
pub fn normalize(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_uppercase();
    let s = s.split(|c: char| c == '-' || c == ' ' || c == ':').next()?;
    let b = s.as_bytes();
    if b.len() != 5 || !matches!(b[0], b'P' | b'B' | b'C' | b'U') || !(b'0'..=b'3').contains(&b[1]) || !b[2..].iter().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(s.to_string())
}

/// The two DTC bytes an ECU sends (OBD-II mode 03) → "P0300".
pub fn from_bytes(a: u8, b: u8) -> String {
    let sys = ['P', 'C', 'B', 'U'][(a >> 6) as usize];
    format!("{sys}{}{:X}{:02X}", (a >> 4) & 0x3, a & 0x0F, b)
}

fn scope(sys: System, d1: u8, d2: u8) -> Scope {
    match (sys, d1) {
        (System::Powertrain, b'0') | (System::Powertrain, b'2') => Scope::Generic,
        // P3400–P3499 are generic (cylinder deactivation), the rest of P3 is manufacturer
        (System::Powertrain, b'3') if d2 == b'4' => Scope::Generic,
        (System::Powertrain, _) => Scope::Manufacturer,
        (_, b'0') => Scope::Generic,
        (_, b'3') => Scope::Reserved,
        _ => Scope::Manufacturer,
    }
}

fn group(sys: System, d1: u8, d2: u8) -> Option<&'static str> {
    if sys != System::Powertrain || d1 != b'0' {
        return None;
    }
    Some(match d2 {
        b'0' | b'1' | b'2' => "การจ่ายน้ำมันและอากาศ",
        b'3' => "ระบบจุดระเบิด / มิสไฟร์",
        b'4' => "ระบบควบคุมไอเสียเสริม (EGR, แคต, EVAP)",
        b'5' => "ความเร็วรถ รอบเดินเบา และอินพุตเสริม",
        b'6' => "กล่องควบคุมและเอาต์พุต",
        b'7' | b'8' | b'9' => "ระบบเกียร์",
        b'A' => "ระบบไฮบริด",
        _ => return None,
    })
}

/// Everything known about a code.
pub fn lookup(code: &str) -> Option<Info> {
    let code = normalize(code)?;
    let b = code.as_bytes();
    let system = match b[0] {
        b'P' => System::Powertrain,
        b'B' => System::Body,
        b'C' => System::Chassis,
        _ => System::Network,
    };
    let entry = data::CODES.binary_search_by(|e| e.0.cmp(code.as_str())).ok().map(|i| data::CODES[i]);
    let causes_th = data::CAUSES.iter().find(|c| c.0 == code).map(|c| c.1.split(';').map(str::trim).collect()).unwrap_or_default();
    Some(Info { system, scope: scope(system, b[1], b[2]), group_th: group(system, b[1], b[2]), en: entry.map(|e| e.1), th: entry.map(|e| e.2), causes_th, code })
}

/// All codes found in free text (a scan-tool report, a copied list …), in order, without repeats.
pub fn find_in_text(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if let Some(c) = normalize(w) {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// Search by code prefix or words (English or Thai).
pub fn search(q: &str, limit: usize) -> Vec<Info> {
    let q = q.trim().to_lowercase();
    data::CODES
        .iter()
        .filter(|(c, en, th)| q.is_empty() || c.to_lowercase().starts_with(&q) || en.to_lowercase().contains(&q) || th.contains(q.as_str()))
        .take(limit)
        .filter_map(|(c, _, _)| lookup(c))
        .collect()
}

/// Number of codes with a written description.
pub fn known_count() -> usize {
    data::CODES.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_sorted_and_valid() {
        assert!(data::CODES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(data::CODES.iter().all(|c| normalize(c.0).as_deref() == Some(c.0)));
        assert!(known_count() > 300);
    }

    #[test]
    fn lookups() {
        let i = lookup("p0300").unwrap();
        assert_eq!(i.en, Some("Random/Multiple Cylinder Misfire Detected"));
        assert_eq!(i.scope, Scope::Generic);
        assert_eq!(i.group_th, Some("ระบบจุดระเบิด / มิสไฟร์"));
        assert!(!i.causes_th.is_empty());
        assert_eq!(lookup("P0420").unwrap().en, Some("Catalyst System Efficiency Below Threshold (Bank 1)"));
        assert_eq!(lookup("P0137").unwrap().en, Some("O2 Sensor Circuit Low Voltage (Bank 1 Sensor 2)"));
        assert_eq!(lookup("P0264").unwrap().en, Some("Cylinder 2 Injector \"A\" Circuit Low"));
        let m = lookup("P1234").unwrap();
        assert_eq!((m.scope, m.en), (Scope::Manufacturer, None));
        assert_eq!(lookup("P3401").unwrap().scope, Scope::Generic);
        assert_eq!(lookup("B3000").unwrap().scope, Scope::Reserved);
        assert_eq!(lookup("U0100").unwrap().system, System::Network);
        assert!(lookup("X0300").is_none());
        assert!(lookup("P5300").is_none());
    }

    #[test]
    fn bytes_and_text() {
        assert_eq!(from_bytes(0x03, 0x00), "P0300");
        assert_eq!(from_bytes(0x01, 0x71), "P0171");
        assert_eq!(from_bytes(0xC1, 0x00), "U0100");
        assert_eq!(from_bytes(0x42, 0x4F), "C024F");
        assert_eq!(find_in_text("DTC: P0300, p0171 (pending)\nP0300 again; U0100-00"), vec!["P0300", "P0171", "U0100"]);
        assert!(search("misfire", 50).len() >= 13);
        assert!(search("มิสไฟร์", 50).len() >= 13);
        assert_eq!(search("P042", 10).len(), 2);
    }
}

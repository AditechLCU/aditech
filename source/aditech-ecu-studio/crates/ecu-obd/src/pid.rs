//! Mode 01 parameters (SAE J1979) and how to turn their bytes into values.

/// One live-data parameter.
#[derive(Clone, Copy, Debug)]
pub struct Pid {
    pub id: u8,
    pub name_th: &'static str,
    pub name_en: &'static str,
    pub unit: &'static str,
    /// number of data bytes
    pub bytes: usize,
    decode: fn(&[u8]) -> f64,
    /// usual display range (for gauges/graphs)
    pub min: f64,
    pub max: f64,
}

impl Pid {
    pub fn value(&self, data: &[u8]) -> Option<f64> {
        (data.len() >= self.bytes).then(|| (self.decode)(data))
    }
}

fn a(d: &[u8]) -> f64 {
    d[0] as f64
}
fn ab(d: &[u8]) -> f64 {
    (d[0] as f64) * 256.0 + d[1] as f64
}

pub static PIDS: &[Pid] = &[
    Pid { id: 0x04, name_th: "ภาระเครื่องยนต์", name_en: "Calculated engine load", unit: "%", bytes: 1, decode: |d| a(d) * 100.0 / 255.0, min: 0.0, max: 100.0 },
    Pid { id: 0x05, name_th: "อุณหภูมิน้ำหล่อเย็น", name_en: "Coolant temperature", unit: "°C", bytes: 1, decode: |d| a(d) - 40.0, min: -40.0, max: 130.0 },
    Pid { id: 0x06, name_th: "ชดเชยน้ำมันระยะสั้น แถว 1", name_en: "Short term fuel trim bank 1", unit: "%", bytes: 1, decode: |d| (a(d) - 128.0) * 100.0 / 128.0, min: -25.0, max: 25.0 },
    Pid { id: 0x07, name_th: "ชดเชยน้ำมันระยะยาว แถว 1", name_en: "Long term fuel trim bank 1", unit: "%", bytes: 1, decode: |d| (a(d) - 128.0) * 100.0 / 128.0, min: -25.0, max: 25.0 },
    Pid { id: 0x0A, name_th: "แรงดันน้ำมันเชื้อเพลิง", name_en: "Fuel pressure", unit: "kPa", bytes: 1, decode: |d| a(d) * 3.0, min: 0.0, max: 765.0 },
    Pid { id: 0x0B, name_th: "แรงดันท่อร่วมไอดี (MAP)", name_en: "Intake manifold pressure", unit: "kPa", bytes: 1, decode: a, min: 0.0, max: 255.0 },
    Pid { id: 0x0C, name_th: "รอบเครื่องยนต์", name_en: "Engine speed", unit: "rpm", bytes: 2, decode: |d| ab(d) / 4.0, min: 0.0, max: 8000.0 },
    Pid { id: 0x0D, name_th: "ความเร็วรถ", name_en: "Vehicle speed", unit: "km/h", bytes: 1, decode: a, min: 0.0, max: 200.0 },
    Pid { id: 0x0E, name_th: "องศาไฟจุดระเบิด", name_en: "Timing advance", unit: "°", bytes: 1, decode: |d| a(d) / 2.0 - 64.0, min: -20.0, max: 60.0 },
    Pid { id: 0x0F, name_th: "อุณหภูมิอากาศเข้า", name_en: "Intake air temperature", unit: "°C", bytes: 1, decode: |d| a(d) - 40.0, min: -40.0, max: 100.0 },
    Pid { id: 0x10, name_th: "ปริมาณอากาศ (MAF)", name_en: "Mass air flow", unit: "g/s", bytes: 2, decode: |d| ab(d) / 100.0, min: 0.0, max: 300.0 },
    Pid { id: 0x11, name_th: "ตำแหน่งลิ้นปีกผีเสื้อ", name_en: "Throttle position", unit: "%", bytes: 1, decode: |d| a(d) * 100.0 / 255.0, min: 0.0, max: 100.0 },
    Pid { id: 0x1F, name_th: "เวลาตั้งแต่ติดเครื่อง", name_en: "Run time since start", unit: "s", bytes: 2, decode: ab, min: 0.0, max: 65535.0 },
    Pid { id: 0x21, name_th: "ระยะทางที่ขับขณะไฟเตือนติด", name_en: "Distance with MIL on", unit: "km", bytes: 2, decode: ab, min: 0.0, max: 65535.0 },
    Pid { id: 0x23, name_th: "แรงดันรางหัวฉีด (ดีเซล/ไดเร็กต์)", name_en: "Fuel rail gauge pressure", unit: "kPa", bytes: 2, decode: |d| ab(d) * 10.0, min: 0.0, max: 200000.0 },
    Pid { id: 0x2F, name_th: "ระดับน้ำมันในถัง", name_en: "Fuel level", unit: "%", bytes: 1, decode: |d| a(d) * 100.0 / 255.0, min: 0.0, max: 100.0 },
    Pid { id: 0x31, name_th: "ระยะทางตั้งแต่ลบโค้ด", name_en: "Distance since codes cleared", unit: "km", bytes: 2, decode: ab, min: 0.0, max: 65535.0 },
    Pid { id: 0x33, name_th: "แรงดันบรรยากาศ", name_en: "Barometric pressure", unit: "kPa", bytes: 1, decode: a, min: 0.0, max: 255.0 },
    Pid { id: 0x42, name_th: "แรงดันไฟกล่องควบคุม", name_en: "Control module voltage", unit: "V", bytes: 2, decode: |d| ab(d) / 1000.0, min: 0.0, max: 18.0 },
    Pid { id: 0x46, name_th: "อุณหภูมิอากาศภายนอก", name_en: "Ambient air temperature", unit: "°C", bytes: 1, decode: |d| a(d) - 40.0, min: -40.0, max: 60.0 },
    Pid { id: 0x5C, name_th: "อุณหภูมิน้ำมันเครื่อง", name_en: "Engine oil temperature", unit: "°C", bytes: 1, decode: |d| a(d) - 40.0, min: -40.0, max: 150.0 },
];

pub fn get(id: u8) -> Option<&'static Pid> {
    PIDS.iter().find(|p| p.id == id)
}

/// Which PIDs the car supports, from the 4-byte answers to PIDs 00, 20, 40 …
/// `base` is the PID that was asked (0x00, 0x20 …).
pub fn supported(base: u8, bits: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for (i, byte) in bits.iter().take(4).enumerate() {
        for bit in 0..8 {
            if byte & (0x80 >> bit) != 0 {
                out.push(base + (i * 8 + bit) as u8 + 1);
            }
        }
    }
    out
}

/// Readiness monitors (PID 01).
#[derive(Clone, Debug, PartialEq)]
pub struct Readiness {
    pub mil_on: bool,
    pub dtc_count: u8,
    pub diesel: bool,
    /// (Thai name, supported, complete)
    pub monitors: Vec<(&'static str, bool, bool)>,
}

pub fn readiness(d: &[u8]) -> Option<Readiness> {
    if d.len() < 4 {
        return None;
    }
    let (a, b, c, e) = (d[0], d[1], d[2], d[3]);
    let diesel = b & 0x08 != 0;
    let mut monitors = vec![
        ("มิสไฟร์", b & 0x01 != 0, b & 0x10 == 0),
        ("ระบบน้ำมันเชื้อเพลิง", b & 0x02 != 0, b & 0x20 == 0),
        ("ชิ้นส่วนรวม", b & 0x04 != 0, b & 0x40 == 0),
    ];
    let names: [&str; 8] = if diesel {
        ["แคต NMHC", "ระบบลด NOx/SCR", "-", "แรงดันบูสต์", "-", "เซนเซอร์ไอเสีย", "ตัวกรองเขม่า (DPF)", "EGR/VVT"]
    } else {
        ["แคตาไลติก", "แคตแบบอุ่น", "ระบบ EVAP", "อากาศเสริม", "น้ำยาแอร์", "เซนเซอร์ออกซิเจน", "ฮีตเตอร์เซนเซอร์ออกซิเจน", "EGR/VVT"]
    };
    for (i, n) in names.iter().enumerate() {
        if *n != "-" {
            monitors.push((n, c & (1 << i) != 0, e & (1 << i) == 0));
        }
    }
    Some(Readiness { mil_on: a & 0x80 != 0, dtc_count: a & 0x7F, diesel, monitors })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode() {
        assert_eq!(get(0x0C).unwrap().value(&[0x1A, 0xF8]), Some(1726.0));
        assert_eq!(get(0x05).unwrap().value(&[0x7B]), Some(83.0));
        assert_eq!(get(0x06).unwrap().value(&[0x80]), Some(0.0));
        assert_eq!(get(0x42).unwrap().value(&[0x36, 0xB0]), Some(14.0));
        assert_eq!(get(0x0C).unwrap().value(&[0x1A]), None);
        assert_eq!(supported(0x00, &[0xBE, 0x1F, 0xA8, 0x13]).len(), 17);
        assert_eq!(&supported(0x00, &[0xBE, 0x1F, 0xA8, 0x13])[..3], &[0x01, 0x03, 0x04]);
        let r = readiness(&[0x82, 0x07, 0x65, 0x04]).unwrap();
        assert!(r.mil_on);
        assert_eq!(r.dtc_count, 2);
        assert!(!r.diesel);
        let evap = r.monitors.iter().find(|m| m.0 == "ระบบ EVAP").unwrap();
        assert_eq!(*evap, ("ระบบ EVAP", true, false));
    }
}

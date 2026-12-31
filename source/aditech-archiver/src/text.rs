//! What the engine says, in the user's language.

use crate::engine::{extract::Skipped, Fail};
use crate::i18n::{t, tf};

pub fn size(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.0} KB", n as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
    }
}

pub fn time(s: i64) -> String {
    chrono::DateTime::from_timestamp(s, 0).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

pub fn fail(e: &Fail) -> String {
    match e {
        Fail::Password => t("รหัสผ่านไม่ถูกต้อง หรือไฟล์นี้ต้องใส่รหัสผ่าน").into(),
        Fail::Cancelled => t("ยกเลิกแล้ว").into(),
        Fail::Damaged(s) if s.is_empty() => t("ไฟล์เสียหรือดาวน์โหลดมาไม่ครบ").into(),
        Fail::Damaged(s) => tf("ไฟล์เสียหรือดาวน์โหลดมาไม่ครบ ({0})", &[s.as_str()]),
        Fail::Unsupported(s) if s.is_empty() => t("ไฟล์นี้ไม่ใช่ไฟล์บีบอัดที่โปรแกรมรู้จัก").into(),
        Fail::Unsupported(s) if s == "spanned" => t("ZIP ชุดนี้ถูกแบ่งแบบเก่า (.z01) กดปุ่มกู้ไฟล์เพื่อรวมเป็น ZIP ไฟล์เดียวก่อน").into(),
        Fail::Unsupported(s) => tf("ยังไม่รองรับวิธีบีบอัดนี้: {0}", &[s.as_str()]),
        Fail::Bomb => t("หยุดไว้ก่อน เพราะข้อมูลที่แตกออกมามากกว่าที่ไฟล์บอกไว้ อาจเป็นไฟล์อันตราย").into(),
        Fail::NoSpace { need, free } => tf("ที่ว่างในไดรฟ์ไม่พอ ต้องใช้ {0} เหลือ {1}", &[size(*need), size(*free)]),
        Fail::TooBigForPart(v) => tf("มี {0} ไฟล์ที่ใหญ่กว่าขนาดต่อไฟล์ที่เลือกไว้: {1}  เลือกขนาดใหญ่ขึ้น หรือใช้แบบ “ต้องมีครบทุกส่วน”", &[v.len().to_string(), v.iter().take(3).cloned().collect::<Vec<_>>().join(", ")]),
        Fail::MissingPart(s) if s.is_empty() => t("หาไฟล์ส่วนถัดไปไม่เจอ วางทุกส่วนไว้ในโฟลเดอร์เดียวกัน").into(),
        Fail::MissingPart(s) => tf("หาไฟล์ {0} ไม่เจอ วางทุกส่วนไว้ในโฟลเดอร์เดียวกัน", &[s.as_str()]),
        Fail::Nothing => t("ไม่มีไฟล์ให้ทำงานด้วย").into(),
        Fail::Io(s) => tf("อ่านหรือเขียนไฟล์ไม่ได้: {0}", &[s.as_str()]),
    }
}

pub fn skipped(s: Skipped) -> &'static str {
    match s {
        Skipped::Escapes => t("พยายามเขียนออกนอกโฟลเดอร์ จึงไม่แตกให้"),
        Skipped::Link => t("เป็นลิงก์ไปที่อื่น จึงไม่แตกให้"),
        Skipped::Exists => t("มีไฟล์นี้อยู่แล้ว จึงข้าม"),
    }
}

//! Sizes, times and reasons in the user's language.
use crate::core::{Warn, Why};
use crate::i18n::{t, tf};

pub fn size(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.0} KB", n as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
    }
}
pub fn left(s: u64) -> String {
    match s {
        0..=89 => tf("อีก {0} วินาที", &[s.max(1).to_string()]),
        90..=5399 => tf("อีก {0} นาที", &[s.div_ceil(60).to_string()]),
        _ => tf("อีก {0} ชม. {1} นาที", &[(s / 3600).to_string(), (s % 3600 / 60).to_string()]),
    }
}
pub fn time(s: i64) -> String {
    chrono::DateTime::from_timestamp(s, 0).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}
pub fn why(w: &Why) -> String {
    match w {
        Why::NewLink => t("ลิงก์ใช้ไม่ได้แล้ว หรือต้องเข้าสู่ระบบก่อน กด “ใส่ลิงก์ใหม่” แล้วโหลดต่อจากเดิมได้").into(),
        Why::Offline => t("ต่ออินเทอร์เน็ตหรือเซิร์ฟเวอร์ไม่ได้").into(),
        Why::Busy => t("เซิร์ฟเวอร์ไม่ว่าง ลองใหม่ภายหลัง").into(),
        Why::BotCheck => t("เว็บนี้ให้ดาวน์โหลดผ่านเบราว์เซอร์เท่านั้น").into(),
        Why::NoSpace(a, b) => tf("ที่ว่างในไดรฟ์ไม่พอ ต้องใช้ {0} เหลือ {1}", &[size(*a), size(*b)]),
        Why::DiskFull => t("ไดรฟ์เต็ม").into(),
        Why::TooBig => t("ไดรฟ์นี้เก็บไฟล์ใหญ่กว่า 4 GB ไม่ได้ (FAT32)").into(),
        Why::Folder => t("เปิดโฟลเดอร์ปลายทางไม่ได้ ตรวจว่าไดรฟ์ยังต่ออยู่").into(),
        Why::Changed => t("ไฟล์บนเซิร์ฟเวอร์เปลี่ยนไปแล้ว ต้องโหลดใหม่ตั้งแต่ต้น").into(),
        Why::Checksum => t("ไฟล์ที่ได้ไม่ตรงกับแฮชที่ให้ไว้ ควรโหลดใหม่").into(),
        Why::Certificate => t("ใบรับรองความปลอดภัยของเว็บนี้ใช้ไม่ได้ จึงไม่โหลดให้").into(),
        Why::Other(s) => tf("ทำไม่สำเร็จ: {0}", &[s.as_str()]),
    }
}
pub fn warn(w: Warn) -> &'static str {
    match w {
        Warn::DoubleName => t("ระวัง ไฟล์นี้เป็นโปรแกรมที่ตั้งชื่อให้ดูเหมือนเอกสารหรือรูป"),
        Warn::HiddenProgram => t("ระวัง ข้างในเป็นโปรแกรม ไม่ตรงกับนามสกุลของไฟล์"),
    }
}

/// An address as a person reads it: %E0%B9%84 becomes the letter it stands for.
pub fn link(u: &url::Url) -> String {
    let s = u.as_str().as_bytes();
    let (mut b, mut i) = (Vec::with_capacity(s.len()), 0);
    while i < s.len() {
        match (s[i], s.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) if c >= 0x80 => { b.push(c); i += 3; }
            (c, _) => { b.push(c); i += 1; }
        }
    }
    String::from_utf8(b).unwrap_or_else(|_| u.to_string())
}

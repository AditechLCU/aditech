//! What the engine and the checks say, in the user's language.
use crate::{check::Find, engine::Fail, i18n::{t, tf}};

pub fn size(n: u64) -> String {
    match n { 0..=1023 => format!("{n} B"), 1024..=1_048_575 => format!("{:.0} KB", n as f64 / 1024.0), 1_048_576..=1_073_741_823 => format!("{:.1} MB", n as f64 / 1_048_576.0), _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0) }
}
pub fn time(s: i64) -> String { chrono::DateTime::from_timestamp(s, 0).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default() }

pub fn fail(f: &Fail) -> String {
    match f {
        Fail::Cancelled => t("ยกเลิกแล้ว").into(),
        Fail::Net(s) if s.is_empty() => t("ดาวน์โหลดไม่ได้ ตรวจอินเทอร์เน็ตแล้วลองใหม่").into(),
        Fail::Net(s) => format!("{}  ({s})", t("ดาวน์โหลดไม่ได้ ตรวจอินเทอร์เน็ตแล้วลองใหม่")),
        Fail::NotGenuine(_) => t("ไฟล์ของเครื่องสแกนไม่ตรงกับที่ ClamAV เผยแพร่ จึงไม่เปิดใช้ กดติดตั้งใหม่อีกครั้ง").into(),
        Fail::TooOften => t("เซิร์ฟเวอร์ ClamAV ขอให้เว้นช่วง ลองใหม่ในวันพรุ่งนี้ ระหว่างนี้ยังสแกนด้วยรายชื่อเดิมได้").into(),
        Fail::NoSpace => t("ที่ว่างในไดรฟ์ไม่พอ ต้องมีอย่างน้อย 1 GB").into(),
        Fail::Memory => t("หน่วยความจำไม่พอ เครื่องสแกนใช้แรมราว 1 GB ปิดโปรแกรมอื่นแล้วลองใหม่").into(),
        Fail::Engine(s) => tf("เปิดเครื่องสแกนไม่ได้: {0}", &[s.as_str()]),
        Fail::Io(s) => tf("อ่านหรือเขียนไฟล์ไม่ได้: {0}", &[s.as_str()]),
    }
}

pub fn find(f: &Find) -> String {
    match f {
        Find::Virus(n) => kind(n).to_string(),
        Find::DoubleName => t("โปรแกรมที่ตั้งชื่อให้ดูเหมือนเอกสาร รูป หรือโฟลเดอร์").into(),
        Find::HiddenProgram => t("ข้างในเป็นโปรแกรม ไม่ตรงกับนามสกุลของไฟล์").into(),
        Find::ScriptLink => t("ช็อตคัตที่สั่งรันสคริปต์ ไวรัสแฟลชไดรฟ์ชอบใช้วิธีนี้").into(),
        Find::AutoRun => t("ไฟล์ที่สั่งให้โปรแกรมเปิดเองเมื่อเสียบแฟลชไดรฟ์").into(),
    }
}

/// ClamAV's names say what a thing is: Win.Ransomware.Wannacry-123.
pub fn kind(n: &str) -> &'static str {
    let l = n.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| l.contains(x));
    if has(&["eicar", "clamav.test"]) { t("ไฟล์ทดสอบแอนตี้ไวรัส ไม่มีอันตราย") }
    else if has(&["ransom"]) { t("มัลแวร์เรียกค่าไถ่ ล็อกไฟล์แล้วเรียกเงิน") }
    else if has(&["miner"]) { t("แอบใช้เครื่องคุณขุดเหรียญ") }
    else if has(&["phish"]) { t("หน้าหรือเอกสารหลอกเอารหัสผ่าน") }
    else if has(&["keylog", "spy", "stealer", "infostealer"]) { t("แอบดูหรือขโมยข้อมูลและรหัสผ่าน") }
    else if has(&["worm"]) { t("หนอน แพร่ตัวเองไปเครื่องอื่นหรือแฟลชไดรฟ์") }
    else if has(&["adware", "pua."]) { t("โปรแกรมโฆษณาหรือโปรแกรมที่ไม่พึงประสงค์") }
    else if has(&["exploit"]) { t("ใช้ช่องโหว่ของโปรแกรมเพื่อเจาะเครื่อง") }
    else if has(&["downloader", "dropper"]) { t("แอบโหลดมัลแวร์ตัวอื่นมาลง") }
    else if has(&["macro", "doc.", "xls.", "ole2."]) { t("เอกสารที่แอบใส่คำสั่งอันตราย") }
    else if has(&["trojan", "backdoor"]) { t("โทรจัน แฝงมาในไฟล์ที่ดูปกติ") }
    else if has(&["heuristics"]) { t("หน้าตาน่าสงสัย แต่ไม่ตรงกับไวรัสที่รู้จักตัวไหน") }
    else { t("ตรงกับมัลแวร์ในรายชื่อของ ClamAV") }
}

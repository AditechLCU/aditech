//! File names in old ZIP and TAR files carry no character set. Windows in Thailand wrote them in
//! code page 874, which other programs show as "¡ÒÃºéÒ¹". Here the set is worked out from all the
//! names together, and the user can pick another one and see the names change.

use encoding_rs as enc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset { Utf8, Thai, Cp437, Western, Chinese, Taiwan, Japanese, Korean, Russian, RussianDos }

impl Charset {
    pub const ALL: [Charset; 10] = [Charset::Thai, Charset::Utf8, Charset::Cp437, Charset::Western, Charset::Japanese, Charset::Chinese, Charset::Taiwan, Charset::Korean, Charset::Russian, Charset::RussianDos];

    pub fn label(self) -> &'static str {
        match self {
            Charset::Utf8 => "Unicode (UTF-8)",
            Charset::Thai => "ไทย (Windows-874)",
            Charset::Cp437 => "DOS (CP437)",
            Charset::Western => "Western (Windows-1252)",
            Charset::Chinese => "简体中文 (GBK)",
            Charset::Taiwan => "繁體中文 (Big5)",
            Charset::Japanese => "日本語 (Shift-JIS)",
            Charset::Korean => "한국어 (EUC-KR)",
            Charset::Russian => "Русский (Windows-1251)",
            Charset::RussianDos => "Русский (CP866)",
        }
    }

    pub fn decode(self, b: &[u8]) -> String {
        let e = match self {
            Charset::Cp437 => return b.iter().map(|c| if *c < 128 { *c as char } else { CP437[(*c - 128) as usize] }).collect(),
            Charset::Utf8 => enc::UTF_8,
            Charset::Thai => enc::WINDOWS_874,
            Charset::Western => enc::WINDOWS_1252,
            Charset::Chinese => enc::GBK,
            Charset::Taiwan => enc::BIG5,
            Charset::Japanese => enc::SHIFT_JIS,
            Charset::Korean => enc::EUC_KR,
            Charset::Russian => enc::WINDOWS_1251,
            Charset::RussianDos => enc::IBM866,
        };
        e.decode_without_bom_handling(b).0.into_owned()
    }
}

const CP437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

/// Works the character set out from every name that does not say it.
/// `lang` is the language of the program: it settles names that fit more than one.
pub fn guess<'a>(names: impl Iterator<Item = &'a [u8]> + Clone, lang: &str) -> Option<Charset> {
    let odd: Vec<&[u8]> = names.filter(|n| !n.is_ascii()).collect();
    if odd.is_empty() { return None; }
    if odd.iter().all(|n| std::str::from_utf8(n).is_ok()) { return Some(Charset::Utf8); }
    if odd.iter().all(|n| thai_fits(n)) { return Some(Charset::Thai); }
    // single accented letters inside plain words: München, café
    let lone = |n: &[u8]| (0..n.len()).filter(|&i| n[i] >= 0x80).all(|i| {
        let abc = |j: Option<usize>| j.and_then(|j| n.get(j)).is_some_and(|c| c.is_ascii_alphabetic());
        let plain = |j: Option<usize>| j.and_then(|j| n.get(j)).is_none_or(|c| *c < 0x80);
        (abc(i.checked_sub(1)) || abc(Some(i + 1))) && plain(i.checked_sub(1)) && plain(Some(i + 1))
    });
    if odd.iter().all(|n| lone(n)) { return Some(Charset::Cp437); }
    let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    for n in &odd {
        d.feed(n, false);
        d.feed(b"\n", false);
    }
    d.feed(b"", true);
    let tld: Option<&[u8]> = match lang { "th" => Some(b"th"), "zh" => Some(b"cn"), "ja" => Some(b"jp"), "ko" => Some(b"kr"), "vi" => Some(b"vn"), "ru" => Some(b"ru"), _ => None };
    let g = d.guess(tld, chardetng::Utf8Detection::Allow);
    Some(if g == enc::WINDOWS_874 { Charset::Thai }
    else if g == enc::GBK || g == enc::GB18030 { Charset::Chinese }
    else if g == enc::BIG5 { Charset::Taiwan }
    else if g == enc::SHIFT_JIS || g == enc::EUC_JP { Charset::Japanese }
    else if g == enc::EUC_KR { Charset::Korean }
    else if g == enc::WINDOWS_1251 { Charset::Russian }
    else if g == enc::IBM866 { Charset::RussianDos }
    // Western names in ZIP files are in the DOS set
    else { Charset::Cp437 })
}

/// Reads as Thai: every byte is a Thai letter, and vowels and tone marks stand where they can.
fn thai_fits(b: &[u8]) -> bool {
    let (mut prev, mut thai) = (0u8, 0);
    for &c in b {
        if c >= 0x80 {
            if !(0xA1..=0xDA).contains(&c) && !(0xDF..=0xFB).contains(&c) { return false; }
            let cons = |x: u8| (0xA1..=0xCE).contains(&x);
            let above = |x: u8| x == 0xD1 || (0xD4..=0xDA).contains(&x) || x == 0xE7;
            let tone = |x: u8| (0xE8..=0xEE).contains(&x);
            if above(c) && !cons(prev) { return false; }
            if tone(c) && !(cons(prev) || above(prev)) { return false; }
            // sara a, aa, am need something in front
            if matches!(c, 0xD0 | 0xD2 | 0xD3) && !(cons(prev) || tone(prev) || matches!(prev, 0xD2 | 0xD1)) { return false; }
            thai += 1;
        } else if (0xE0..=0xE4).contains(&prev) {
            return false; // a leading vowel with no consonant after it
        }
        prev = c;
    }
    thai >= 2 && !(0xE0..=0xE4).contains(&prev)
}

/// One kind of slash, no leading "./".
pub fn tidy(s: &str) -> String {
    let s = s.replace('\\', "/");
    let mut s = s.as_str();
    while let Some(r) = s.strip_prefix("./") { s = r; }
    s.trim_end_matches('/').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn g(names: &[&str], e: &'static enc::Encoding, lang: &str) -> Option<Charset> {
        let v: Vec<Vec<u8>> = names.iter().map(|n| e.encode(n).0.into_owned()).collect();
        guess(v.iter().map(|x| &x[..]), lang)
    }
    #[test]
    fn names_from_many_countries() {
        let th = ["รายงานการประชุม.docx", "รูปถ่าย/น้ำตก ปี 2566.jpg", "ใบเสนอราคา.pdf", "ที่อยู่ลูกค้า.xlsx", "เล่ม 1.pdf", "ก๋วยเตี๋ยว.txt", "ปฏิทิน.png", "คำสั่งซื้อ.txt"];
        for lang in ["th", "en"] {
            for n in th { assert_eq!(g(&[n], enc::WINDOWS_874, lang), Some(Charset::Thai), "{n}"); }
        }
        assert_eq!(g(&["会议记录.docx", "照片/旅行计划.jpg", "工作报告总结.txt"], enc::GBK, "en"), Some(Charset::Chinese));
        assert_eq!(g(&["会議の資料.docx", "写真/おもいで.jpg"], enc::SHIFT_JIS, "en"), Some(Charset::Japanese));
        assert_eq!(g(&["회의록 자료.docx", "사진/여행.jpg"], enc::EUC_KR, "en"), Some(Charset::Korean));
        assert_eq!(g(&["Документы/Отчёт за год.docx"], enc::IBM866, "en"), Some(Charset::RussianDos));
        assert_eq!(g(&["รายงาน.txt"], enc::UTF_8, "en"), Some(Charset::Utf8));
        assert_eq!(g(&["plain.txt"], enc::UTF_8, "en"), None);
        assert_eq!(guess([b"M\x81nchen.txt".as_slice()].into_iter(), "en").map(|c| c.decode(b"M\x81nchen.txt")), Some("München.txt".into()));
    }
}

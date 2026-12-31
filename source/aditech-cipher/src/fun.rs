//! Fun codes: old ciphers and encodings to play with. None of these are secure.

use base64::Engine as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    Morse,
    Caesar,
    Rot13,
    Atbash,
    Vigenere,
    Base64,
    Binary,
    Hex,
    Upside,
    Keyboard,
    Reverse,
}

pub const ALL: [Code; 11] = [
    Code::Morse,
    Code::Caesar,
    Code::Rot13,
    Code::Atbash,
    Code::Vigenere,
    Code::Base64,
    Code::Binary,
    Code::Hex,
    Code::Upside,
    Code::Keyboard,
    Code::Reverse,
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Need {
    None,
    Shift,
    Key,
}

impl Code {
    /// Thai text key (translated through i18n)
    pub fn name(self) -> &'static str {
        match self {
            Code::Morse => "รหัสมอร์ส",
            Code::Caesar => "รหัสซีซาร์",
            Code::Rot13 => "ROT13",
            Code::Atbash => "Atbash (กลับตัวอักษร)",
            Code::Vigenere => "รหัสวิจเนอร์",
            Code::Base64 => "Base64",
            Code::Binary => "เลขฐานสอง",
            Code::Hex => "เลขฐานสิบหก",
            Code::Upside => "ตัวอักษรกลับหัว",
            Code::Keyboard => "ลืมเปลี่ยนภาษา (ไทย ↔ อังกฤษ)",
            Code::Reverse => "เขียนกลับหลัง",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Code::Morse => "จุดและขีดแบบโทรเลข รองรับทั้งภาษาอังกฤษและมอร์สภาษาไทย",
            Code::Caesar => "เลื่อนตัวอักษรไปตามจำนวนที่กำหนด ใช้ได้ทั้ง A–Z และ ก–ฮ",
            Code::Rot13 => "เลื่อนตัวอักษรอังกฤษ 13 ตำแหน่ง ทำซ้ำอีกครั้งก็ได้ข้อความเดิม",
            Code::Atbash => "สลับตัวแรกกับตัวสุดท้าย A↔Z, ก↔ฮ",
            Code::Vigenere => "ซีซาร์ที่ใช้คำลับเป็นตัวกำหนดการเลื่อน",
            Code::Base64 => "แปลงข้อความเป็นตัวอักษรที่คอมพิวเตอร์ใช้ส่งข้อมูล",
            Code::Binary => "ข้อความเป็น 0 กับ 1",
            Code::Hex => "ข้อความเป็นเลขฐานสิบหก",
            Code::Upside => "พลิกข้อความภาษาอังกฤษให้กลับหัว",
            Code::Keyboard => "แก้ข้อความที่พิมพ์ผิดภาษา เช่น l;ylfu ↔ สวัสดี",
            Code::Reverse => "อ่านจากหลังมาหน้า",
        }
    }
    pub fn need(self) -> Need {
        match self {
            Code::Caesar => Need::Shift,
            Code::Vigenere => Need::Key,
            _ => Need::None,
        }
    }
    /// Codes where encoding twice gives the original back (one button is enough).
    pub fn symmetric(self) -> bool {
        matches!(self, Code::Rot13 | Code::Atbash | Code::Reverse | Code::Keyboard)
    }
}

#[derive(Debug, PartialEq)]
pub enum FunError {
    BadInput,
    NeedKey,
}

pub fn encode(code: Code, s: &str, shift: i32, key: &str, _thai_morse: bool) -> Result<String, FunError> {
    Ok(match code {
        Code::Morse => morse_encode(s),
        Code::Caesar => caesar(s, shift),
        Code::Rot13 => caesar_latin(s, 13),
        Code::Atbash => atbash(s),
        Code::Vigenere => vigenere(s, key, 1)?,
        Code::Base64 => base64::engine::general_purpose::STANDARD.encode(s.as_bytes()),
        Code::Binary => s.as_bytes().iter().map(|b| format!("{b:08b}")).collect::<Vec<_>>().join(" "),
        Code::Hex => s.as_bytes().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
        Code::Upside => upside(s),
        Code::Keyboard => keyboard(s),
        Code::Reverse => s.chars().rev().collect(),
    })
}

pub fn decode(code: Code, s: &str, shift: i32, key: &str, thai_morse: bool) -> Result<String, FunError> {
    Ok(match code {
        Code::Morse => morse_decode(s, thai_morse),
        Code::Caesar => caesar(s, -shift),
        Code::Rot13 => caesar_latin(s, 13),
        Code::Atbash => atbash(s),
        Code::Vigenere => vigenere(s, key, -1)?,
        Code::Base64 => {
            let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
            let e = base64::engine::general_purpose::STANDARD;
            let bytes = e
                .decode(clean.as_bytes())
                .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(clean.trim_end_matches('=')))
                .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(clean.trim_end_matches('=')))
                .map_err(|_| FunError::BadInput)?;
            String::from_utf8(bytes).map_err(|_| FunError::BadInput)?
        }
        Code::Binary => {
            let digits: String = s.chars().filter(|c| *c == '0' || *c == '1').collect();
            if digits.is_empty() || digits.len() % 8 != 0 || s.chars().any(|c| !(c == '0' || c == '1' || c.is_whitespace())) {
                return Err(FunError::BadInput);
            }
            let bytes: Vec<u8> = digits.as_bytes().chunks(8).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap()).collect();
            String::from_utf8(bytes).map_err(|_| FunError::BadInput)?
        }
        Code::Hex => {
            let digits: String = s.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
            let digits = digits.replace("0x", "").replace("0X", "");
            if digits.is_empty() || digits.len() % 2 != 0 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(FunError::BadInput);
            }
            let bytes: Vec<u8> = (0..digits.len()).step_by(2).map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap()).collect();
            String::from_utf8(bytes).map_err(|_| FunError::BadInput)?
        }
        Code::Upside => upside_back(s),
        Code::Keyboard => keyboard(s),
        Code::Reverse => s.chars().rev().collect(),
    })
}

// ------------------------------------------------------------------ alphabets

/// ก–ฮ without ฤ ฦ (they sit between ร and ล in Unicode but are vowels in use).
fn thai_consonants() -> Vec<char> {
    ('\u{0E01}'..='\u{0E2E}').filter(|c| *c != 'ฤ' && *c != 'ฦ').collect()
}

fn shift_in(c: char, alpha: &[char], by: i32) -> Option<char> {
    let i = alpha.iter().position(|x| *x == c)? as i32;
    let n = alpha.len() as i32;
    Some(alpha[((i + by) % n + n) as usize % n as usize])
}

fn caesar_latin(s: &str, by: i32) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                (((c as u8 - b'a') as i32 + by).rem_euclid(26) as u8 + b'a') as char
            } else if c.is_ascii_uppercase() {
                (((c as u8 - b'A') as i32 + by).rem_euclid(26) as u8 + b'A') as char
            } else {
                c
            }
        })
        .collect()
}

fn caesar(s: &str, by: i32) -> String {
    let th = thai_consonants();
    let latin = caesar_latin(s, by);
    latin.chars().map(|c| shift_in(c, &th, by).unwrap_or(c)).collect()
}

fn atbash(s: &str) -> String {
    let th = thai_consonants();
    s.chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                (b'z' - (c as u8 - b'a')) as char
            } else if c.is_ascii_uppercase() {
                (b'Z' - (c as u8 - b'A')) as char
            } else if let Some(i) = th.iter().position(|x| *x == c) {
                th[th.len() - 1 - i]
            } else {
                c
            }
        })
        .collect()
}

fn vigenere(s: &str, key: &str, dir: i32) -> Result<String, FunError> {
    let th = thai_consonants();
    let shifts: Vec<i32> = key
        .chars()
        .filter_map(|c| {
            if c.is_ascii_alphabetic() {
                Some((c.to_ascii_lowercase() as u8 - b'a') as i32)
            } else {
                th.iter().position(|x| *x == c).map(|i| i as i32)
            }
        })
        .collect();
    if shifts.is_empty() {
        return Err(FunError::NeedKey);
    }
    let mut k = 0;
    Ok(s.chars()
        .map(|c| {
            let by = shifts[k % shifts.len()] * dir;
            let out = if c.is_ascii_alphabetic() {
                caesar_latin(&c.to_string(), by).chars().next().unwrap()
            } else if let Some(x) = shift_in(c, &th, by) {
                x
            } else {
                return c;
            };
            k += 1;
            out
        })
        .collect())
}

// ------------------------------------------------------------------ Morse

const MORSE_EN: &[(char, &str)] = &[
    ('A', ".-"), ('B', "-..."), ('C', "-.-."), ('D', "-.."), ('E', "."), ('F', "..-."), ('G', "--."), ('H', "...."),
    ('I', ".."), ('J', ".---"), ('K', "-.-"), ('L', ".-.."), ('M', "--"), ('N', "-."), ('O', "---"), ('P', ".--."),
    ('Q', "--.-"), ('R', ".-."), ('S', "..."), ('T', "-"), ('U', "..-"), ('V', "...-"), ('W', ".--"), ('X', "-..-"),
    ('Y', "-.--"), ('Z', "--.."),
    ('0', "-----"), ('1', ".----"), ('2', "..---"), ('3', "...--"), ('4', "....-"), ('5', "....."), ('6', "-...."),
    ('7', "--..."), ('8', "---.."), ('9', "----."),
    ('.', ".-.-.-"), (',', "--..--"), ('?', "..--.."), ('\'', ".----."), ('!', "-.-.--"), ('/', "-..-."), ('(', "-.--."),
    (')', "-.--.-"), ('&', ".-..."), (':', "---..."), (';', "-.-.-."), ('=', "-...-"), ('+', ".-.-."), ('-', "-....-"),
    ('_', "..--.-"), ('"', ".-..-."), ('$', "...-..-"), ('@', ".--.-."),
];

/// Thai Morse. Letters that share a sound share a code; decoding gives the first (most common) one.
const MORSE_TH: &[(char, &str)] = &[
    ('ก', "--."), ('ข', "-.-."), ('ค', "-.-."), ('ฆ', "-.-."), ('ฃ', "-.-."), ('ฅ', "-.-."), ('ง', "-.--."), ('จ', "-..-."),
    ('ฉ', "----"), ('ช', "-..-"), ('ฌ', "-..-"), ('ซ', "--.."), ('ญ', ".---"), ('ย', "-.--"), ('ด', "-.."), ('ฎ', "-.."),
    ('ต', "-"), ('ฏ', "-"), ('ถ', "-.-.."), ('ฐ', "-.-.."), ('ท', "-..--"), ('ธ', "-..--"), ('ฑ', "-..--"), ('ฒ', "-..--"),
    ('น', "-."), ('ณ', "-."), ('บ', "-..."), ('ป', ".--."), ('ผ', "--.-"), ('ฝ', "-.-.-"), ('พ', ".--.."), ('ภ', ".--.."),
    ('ฟ', "..-."), ('ม', "--"), ('ร', ".-."), ('ล', ".-.."), ('ฬ', ".-.."), ('ว', ".--"), ('ส', "..."), ('ศ', "..."),
    ('ษ', "..."), ('ห', "...."), ('อ', "-...-"), ('ฮ', "--.--"), ('ฤ', ".-.--"),
    ('ะ', ".-..."), ('า', ".-"), ('ิ', "..-.."), ('ี', ".."), ('ึ', "..--."), ('ื', "..--"), ('ุ', "..-.-"), ('ู', "---."),
    ('เ', "."), ('แ', ".-.-"), ('ไ', ".-..-"), ('ใ', ".-..-"), ('โ', "---"), ('ำ', "...-."), ('ั', ".--.-"), ('็', "---.."),
    ('่', "..-"), ('้', "...-"), ('๊', "--..."), ('๋', ".-.-."), ('์', "--..-"), ('ๆ', "-.---"), ('ฯ', "--.-."),
];

/// Thai letters use the Thai table, everything else the international one, so mixed text works.
fn morse_table(c: char) -> Option<&'static str> {
    if let Some((_, m)) = MORSE_TH.iter().find(|(k, _)| *k == c) {
        return Some(m);
    }
    // Thai digits use the same codes as 0–9
    let c = if ('๐'..='๙').contains(&c) { char::from_digit(c as u32 - '๐' as u32, 10).unwrap() } else { c.to_ascii_uppercase() };
    MORSE_EN.iter().find(|(k, _)| *k == c).map(|(_, m)| *m)
}

pub fn has_thai(s: &str) -> bool {
    s.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c))
}

fn morse_encode(s: &str) -> String {
    let mut words = vec![];
    for w in s.split_whitespace() {
        let letters: Vec<String> = w.chars().map(|c| morse_table(c).map(str::to_string).unwrap_or_else(|| format!("[{c}]"))).collect();
        words.push(letters.join(" "));
    }
    words.join(" / ")
}

fn morse_decode(s: &str, thai: bool) -> String {
    // accept the "·" and "−" / "—" that people copy from the web
    let norm: String = s.chars().map(|c| match c {
        '·' | '•' | '∙' => '.',
        '−' | '—' | '–' | '_' => '-',
        c => c,
    }).collect();
    let norm = norm.replace('|', "/");
    let mut out = String::new();
    for (wi, w) in norm.split('/').enumerate() {
        if wi > 0 && !thai {
            out.push(' ');
        } else if wi > 0 {
            out.push(' ');
        }
        for code in w.split_whitespace() {
            if let Some(rest) = code.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                out.push_str(rest);
                continue;
            }
            let found = if thai {
                MORSE_TH.iter().find(|(_, m)| *m == code).map(|(k, _)| *k).or_else(|| MORSE_EN.iter().find(|(k, m)| *m == code && !k.is_ascii_alphabetic()).map(|(k, _)| *k))
            } else {
                MORSE_EN.iter().find(|(_, m)| *m == code).map(|(k, _)| *k)
            };
            out.push(found.unwrap_or('?'));
        }
    }
    out
}

// ------------------------------------------------------------------ upside down

const UPSIDE: &[(char, char)] = &[
    ('a', 'ɐ'), ('b', 'q'), ('c', 'ɔ'), ('d', 'p'), ('e', 'ǝ'), ('f', 'ɟ'), ('g', 'ƃ'), ('h', 'ɥ'), ('i', 'ᴉ'), ('j', 'ɾ'),
    ('k', 'ʞ'), ('l', 'l'), ('m', 'ɯ'), ('n', 'u'), ('o', 'o'), ('p', 'd'), ('q', 'b'), ('r', 'ɹ'), ('s', 's'), ('t', 'ʇ'),
    ('u', 'n'), ('v', 'ʌ'), ('w', 'ʍ'), ('x', 'x'), ('y', 'ʎ'), ('z', 'z'),
    ('A', '∀'), ('B', 'ꓭ'), ('C', 'Ɔ'), ('D', 'ꓷ'), ('E', 'Ǝ'), ('F', 'Ⅎ'), ('G', '⅁'), ('H', 'H'), ('I', 'I'), ('J', 'ſ'),
    ('K', 'ꓘ'), ('L', '˥'), ('M', 'W'), ('N', 'N'), ('O', 'O'), ('P', 'Ԁ'), ('Q', 'Ꝺ'), ('R', 'ꓤ'), ('S', 'S'), ('T', '⊥'),
    ('U', '∩'), ('V', 'Λ'), ('W', 'M'), ('X', 'X'), ('Y', '⅄'), ('Z', 'Z'),
    ('1', 'Ɩ'), ('2', 'ᄅ'), ('3', 'Ɛ'), ('4', 'ㄣ'), ('5', 'ϛ'), ('6', '9'), ('7', 'ㄥ'), ('8', '8'), ('9', '6'), ('0', '0'),
    ('.', '˙'), (',', '\''), ('\'', ','), ('"', '„'), ('?', '¿'), ('!', '¡'), ('(', ')'), (')', '('), ('[', ']'), (']', '['),
    ('{', '}'), ('}', '{'), ('<', '>'), ('>', '<'), ('&', '⅋'), ('_', '‾'),
];

fn upside(s: &str) -> String {
    s.chars().rev().map(|c| UPSIDE.iter().find(|(a, _)| *a == c).map(|(_, b)| *b).unwrap_or(c)).collect()
}

fn upside_back(s: &str) -> String {
    s.chars()
        .rev()
        .map(|c| {
            // prefer the letter whose flip is this character, lowercase first
            UPSIDE.iter().find(|(_, b)| *b == c).map(|(a, _)| *a).unwrap_or(c)
        })
        .collect()
}

// ------------------------------------------------------------------ Thai Kedmanee ↔ US keyboard

const KB_EN: &str = "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?";
const KB_TH: &str = "_ๅ/-ภถุึคตจขชๆไำพะัีรนยบลฃฟหกดเ้่าสวงผปแอิืทมใฝ%+๑๒๓๔ู฿๕๖๗๘๙๐\"ฎฑธํ๊ณฯญฐ,ฅฤฆฏโฌ็๋ษศซ.()ฉฮฺ์?ฒฬฦ";

/// Text typed with the wrong keyboard language: Thai-looking text becomes English keys and the other way round.
fn keyboard(s: &str) -> String {
    let en: Vec<char> = KB_EN.chars().collect();
    let th: Vec<char> = KB_TH.chars().collect();
    debug_assert_eq!(en.len(), th.len());
    let to_en = has_thai(s);
    s.chars()
        .map(|c| {
            if to_en {
                th.iter().position(|x| *x == c).map(|i| en[i]).unwrap_or(c)
            } else {
                en.iter().position(|x| *x == c).map(|i| th[i]).unwrap_or(c)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(code: Code, s: &str) {
        let e = encode(code, s, 3, "ลับKEY", false).unwrap();
        assert_eq!(decode(code, &e, 3, "ลับKEY", false).unwrap(), s, "{code:?} -> {e}");
    }

    #[test]
    fn round_trips() {
        for code in [Code::Caesar, Code::Rot13, Code::Atbash, Code::Vigenere, Code::Base64, Code::Binary, Code::Hex, Code::Reverse] {
            round(code, "Hello สวัสดีครับ 123!");
        }
        round(Code::Upside, "Hello world 123!");
    }

    #[test]
    fn known_values() {
        assert_eq!(encode(Code::Caesar, "abc XYZ", 3, "", false).unwrap(), "def ABC");
        assert_eq!(encode(Code::Caesar, "กขฮ", 1, "", false).unwrap(), "ขฃก");
        assert_eq!(encode(Code::Rot13, "Hello", 0, "", false).unwrap(), "Uryyb");
        assert_eq!(encode(Code::Atbash, "abc", 0, "", false).unwrap(), "zyx");
        assert_eq!(encode(Code::Vigenere, "ATTACKATDAWN", 0, "LEMON", false).unwrap(), "LXFOPVEFRNHR");
        assert_eq!(encode(Code::Morse, "SOS help", 0, "", false).unwrap(), "... --- ... / .... . .-.. .--.");
        assert_eq!(decode(Code::Morse, "... --- ... / .... . .-.. .--.", 0, "", false).unwrap(), "SOS HELP");
        assert_eq!(encode(Code::Hex, "A", 0, "", false).unwrap(), "41");
        assert_eq!(encode(Code::Binary, "A", 0, "", false).unwrap(), "01000001");
        assert_eq!(decode(Code::Binary, "hello", 0, "", false), Err(FunError::BadInput));
        assert_eq!(encode(Code::Vigenere, "x", 0, "123", false), Err(FunError::NeedKey));
    }

    #[test]
    fn thai_morse() {
        let e = encode(Code::Morse, "ตา มา", 0, "", false).unwrap();
        assert_eq!(e, "- .- / -- .-");
        assert_eq!(decode(Code::Morse, &e, 0, "", true).unwrap(), "ตา มา");
        assert_eq!(encode(Code::Morse, "SOS ช่วย", 0, "", false).unwrap(), "... --- ... / -..- ..- .-- -.--");
    }

    #[test]
    fn keyboard_layout() {
        assert_eq!(encode(Code::Keyboard, "l;ylfu", 0, "", false).unwrap(), "สวัสดี");
        assert_eq!(encode(Code::Keyboard, "สวัสดี", 0, "", false).unwrap(), "l;ylfu");
        assert_eq!(KB_EN.chars().count(), KB_TH.chars().count());
    }
}

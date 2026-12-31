//! Settings and job descriptions. Everything here is saved to settings.json.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Btn {
    #[default]
    Left,
    Right,
    Middle,
}

impl Btn {
    pub fn th(self) -> &'static str {
        match self {
            Btn::Left => crate::i18n::t("ซ้าย"),
            Btn::Right => crate::i18n::t("ขวา"),
            Btn::Middle => crate::i18n::t("กลาง"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct KeySpec {
    pub vk: u16,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ActKind {
    #[default]
    Mouse,
    Key,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Simple {
    pub kind: ActKind,
    pub btn: Btn,
    pub double: bool,
    pub key: Option<KeySpec>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub hold_ms: u64,
    pub h: u64,
    pub m: u64,
    pub s: u64,
    pub ms: u64,
    pub jitter_ms: u64,
    pub forever: bool,
    pub times: u64,
    pub fixed: bool,
    pub x: i32,
    pub y: i32,
}

impl Default for Simple {
    fn default() -> Self {
        Simple {
            kind: ActKind::Mouse,
            btn: Btn::Left,
            double: false,
            key: None,
            ctrl: false,
            shift: false,
            alt: false,
            hold_ms: 20,
            h: 0,
            m: 0,
            s: 0,
            ms: 100,
            jitter_ms: 0,
            forever: true,
            times: 100,
            fixed: false,
            x: 0,
            y: 0,
        }
    }
}

impl Simple {
    pub fn interval_ms(&self) -> u64 {
        (self.h * 3600 + self.m * 60 + self.s) * 1000 + self.ms
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub btn: Btn,
    pub double: bool,
    pub delay_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Sequence {
    pub points: Vec<Point>,
    pub forever: bool,
    pub loops: u64,
}

impl Default for Sequence {
    fn default() -> Self {
        Sequence { points: Vec::new(), forever: false, loops: 1 }
    }
}

/// One recorded input event. Button and wheel events carry the cursor position
/// so playback is correct even when mouse movement wasn't recorded.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Ev {
    Move { x: i32, y: i32 },
    Button { btn: Btn, down: bool, x: i32, y: i32 },
    Wheel { delta: i32, horiz: bool, x: i32, y: i32 },
    Key { vk: u16, scan: u16, ext: bool, down: bool },
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Macro {
    /// (milliseconds since the start of recording, event)
    pub events: Vec<(u64, Ev)>,
}

impl Macro {
    pub fn duration_ms(&self) -> u64 {
        self.events.last().map(|e| e.0).unwrap_or(0)
    }
    pub fn clicks(&self) -> usize {
        self.events.iter().filter(|e| matches!(e.1, Ev::Button { down: true, .. })).count()
    }
    pub fn keys(&self) -> usize {
        self.events.iter().filter(|e| matches!(e.1, Ev::Key { down: true, .. })).count()
    }
    /// Drop everything from the last left-button press on: that press is the
    /// click on our own "stop recording" button.
    pub fn trim_stop_click(&mut self) {
        if let Some(i) = self.events.iter().rposition(|e| matches!(e.1, Ev::Button { btn: Btn::Left, down: true, .. })) {
            self.events.truncate(i);
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub simple: Simple,
    pub sequence: Sequence,
    pub mac: Macro,
    pub record_moves: bool,
    pub mac_speed: f32,
    pub mac_forever: bool,
    pub mac_loops: u64,
    /// Virtual-key codes of the global hotkeys (F1..F12 = 0x70..0x7B)
    pub hk_run: u16,
    pub hk_record: u16,
    pub hk_pick: u16,
    pub on_top: bool,
    pub tab: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            simple: Simple::default(),
            sequence: Sequence::default(),
            mac: Macro::default(),
            record_moves: true,
            mac_speed: 1.0,
            mac_forever: false,
            mac_loops: 1,
            hk_run: 0x75,    // F6
            hk_record: 0x76, // F7
            hk_pick: 0x77,   // F8
            on_top: false,
            tab: 0,
        }
    }
}

pub fn fkey_name(vk: u16) -> String {
    if (0x70..=0x87).contains(&vk) {
        format!("F{}", vk - 0x6F)
    } else {
        format!("0x{vk:02X}")
    }
}

fn config_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Aditech").join("Auto Clicker")
}

pub fn load() -> Settings {
    std::fs::read_to_string(config_dir().join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Returns the JSON written, so the caller can skip writes when nothing changed.
pub fn save(s: &Settings, last: &mut String) {
    let Ok(json) = serde_json::to_string_pretty(s) else { return };
    if &json == last {
        return;
    }
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join("settings.json.tmp");
    if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, dir.join("settings.json")).is_ok() {
        *last = json;
    }
}

/// Map an egui key to a Windows virtual-key code and a display name.
pub fn egui_key_to_vk(k: eframe::egui::Key) -> Option<KeySpec> {
    use eframe::egui::Key::*;
    let vk: u16 = match k {
        A => 0x41, B => 0x42, C => 0x43, D => 0x44, E => 0x45, F => 0x46, G => 0x47, H => 0x48, I => 0x49,
        J => 0x4A, K => 0x4B, L => 0x4C, M => 0x4D, N => 0x4E, O => 0x4F, P => 0x50, Q => 0x51, R => 0x52,
        S => 0x53, T => 0x54, U => 0x55, V => 0x56, W => 0x57, X => 0x58, Y => 0x59, Z => 0x5A,
        Num0 => 0x30, Num1 => 0x31, Num2 => 0x32, Num3 => 0x33, Num4 => 0x34,
        Num5 => 0x35, Num6 => 0x36, Num7 => 0x37, Num8 => 0x38, Num9 => 0x39,
        F1 => 0x70, F2 => 0x71, F3 => 0x72, F4 => 0x73, F5 => 0x74, F6 => 0x75, F7 => 0x76, F8 => 0x77,
        F9 => 0x78, F10 => 0x79, F11 => 0x7A, F12 => 0x7B,
        ArrowLeft => 0x25, ArrowUp => 0x26, ArrowRight => 0x27, ArrowDown => 0x28,
        Space => 0x20, Enter => 0x0D, Tab => 0x09, Escape => 0x1B, Backspace => 0x08,
        Insert => 0x2D, Delete => 0x2E, Home => 0x24, End => 0x23, PageUp => 0x21, PageDown => 0x22,
        Minus => 0xBD, Equals | Plus => 0xBB, Comma => 0xBC, Period => 0xBE, Slash => 0xBF,
        Semicolon => 0xBA, OpenBracket => 0xDB, CloseBracket => 0xDD, Backslash => 0xDC,
        Quote => 0xDE, Backtick => 0xC0,
        _ => return None,
    };
    let name = match k {
        Space => "Space".to_string(),
        Enter => "Enter".to_string(),
        Escape => "Esc".to_string(),
        ArrowLeft => "←".to_string(),
        ArrowRight => "→".to_string(),
        ArrowUp => "↑".to_string(),
        ArrowDown => "↓".to_string(),
        other => other.symbol_or_name().to_string(),
    };
    Some(KeySpec { vk, name })
}

/// Readable name for a recorded virtual key.
pub fn vk_name(vk: u16) -> String {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x10 | 0xA0 | 0xA1 => "Shift".into(),
        0x11 | 0xA2 | 0xA3 => "Ctrl".into(),
        0x12 | 0xA4 | 0xA5 => "Alt".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "←".into(),
        0x26 => "↑".into(),
        0x27 => "→".into(),
        0x28 => "↓".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x5B | 0x5C => "Win".into(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        _ => crate::i18n::tf("ปุ่ม 0x{0}", &[format!("{:02X}", vk)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interval_and_trim() {
        let s = Simple { h: 0, m: 1, s: 2, ms: 50, ..Default::default() };
        assert_eq!(s.interval_ms(), 62_050);
        let mut m = Macro {
            events: vec![
                (0, Ev::Key { vk: 0x41, scan: 0x1E, ext: false, down: true }),
                (10, Ev::Button { btn: Btn::Left, down: true, x: 1, y: 1 }),
                (20, Ev::Button { btn: Btn::Left, down: false, x: 1, y: 1 }),
                (900, Ev::Move { x: 5, y: 5 }),
                (950, Ev::Button { btn: Btn::Left, down: true, x: 5, y: 5 }),
            ],
        };
        m.trim_stop_click();
        assert_eq!(m.events.len(), 4);
        assert_eq!(m.clicks(), 1);
        let json = serde_json::to_string(&Settings::default()).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hk_run, 0x75);
        // old/partial files still load
        let partial: Settings = serde_json::from_str(r#"{"on_top":true}"#).unwrap();
        assert!(partial.on_top && partial.simple.ms == 100);
    }
}

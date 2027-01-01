//! Aditech multi-language support (shared by every Aditech app; same file in each).
//!
//! Source text in the code is Thai. `t("…")` returns the text in the current language,
//! `tf("… {0} …", &[a, b])` does the same for text with values in it.
//! Translations live in `i18n_data.rs` (generated from tools/i18n/master.json).
//! The chosen language is shared by all Aditech apps: %APPDATA%\Aditech\language.txt

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use eframe::egui;

#[path = "i18n_data.rs"]
mod data;

/// (code, name shown in the language menu)
pub const LANGS: [(&str, &str); 12] = [
    ("th", "ไทย"),
    ("en", "English"),
    ("zh", "中文（简体）"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("vi", "Tiếng Việt"),
    ("id", "Bahasa Indonesia"),
    ("es", "Español"),
    ("pt", "Português"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("ru", "Русский"),
];

static CUR: AtomicUsize = AtomicUsize::new(0);
static ALL_FONTS: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicUsize = AtomicUsize::new(0);

/// Goes up by one every time the language is changed, so an app can rebuild text it keeps.
pub fn generation() -> usize {
    GENERATION.load(Ordering::Relaxed)
}

pub fn current() -> usize {
    CUR.load(Ordering::Relaxed)
}

pub fn code() -> &'static str {
    LANGS[current()].0
}

/// Text in the current language (falls back to English, then to the Thai source).
pub fn t(s: &'static str) -> &'static str {
    let l = current();
    if l == 0 {
        return s;
    }
    match data::DATA.binary_search_by(|(k, _)| (*k).cmp(s)) {
        Ok(i) => {
            let row = &data::DATA[i].1;
            let v = row[l - 1];
            if !v.is_empty() {
                v
            } else if !row[0].is_empty() {
                row[0]
            } else {
                s
            }
        }
        Err(_) => s,
    }
}

/// Like `t`, then fills {0}, {1}, … with the given values.
pub fn tf<S: AsRef<str>>(s: &'static str, args: &[S]) -> String {
    let tpl = t(s);
    let mut out = String::with_capacity(tpl.len() + 16);
    let mut rest = tpl;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}') {
            Some(j) if j > 0 && after[..j].bytes().all(|b| b.is_ascii_digit()) => {
                let n: usize = after[..j].parse().unwrap_or(usize::MAX);
                if let Some(a) = args.get(n) {
                    out.push_str(a.as_ref());
                }
                rest = &after[j + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn settings_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).or_else(|| {
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config").into_os_string())
    })?;
    Some(std::path::PathBuf::from(base).join("Aditech").join("language.txt"))
}

#[cfg(windows)]
fn system_lang() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Primary language id (low 10 bits of the LANGID)
    let id = unsafe { GetUserDefaultUILanguage() } & 0x3ff;
    match id {
        0x1e => "th",
        0x04 => "zh",
        0x11 => "ja",
        0x12 => "ko",
        0x2a => "vi",
        0x21 => "id",
        0x3e => "id", // Malay reads Indonesian well
        0x0a => "es",
        0x16 => "pt",
        0x0c => "fr",
        0x07 => "de",
        0x19 => "ru",
        0x22 | 0x23 => "ru", // Ukrainian, Belarusian
        _ => "en",
    }
    .into()
}

#[cfg(not(windows))]
fn system_lang() -> String {
    let v = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    v.get(..2).unwrap_or("en").to_lowercase()
}

fn index_of(code: &str) -> Option<usize> {
    LANGS.iter().position(|(c, _)| *c == code.trim())
}

/// Picks the language: ADITECH_LANG env var, then the saved choice, then Windows' display language.
pub fn init() {
    let pick = std::env::var("ADITECH_LANG")
        .ok()
        .and_then(|c| index_of(&c))
        .or_else(|| settings_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|c| index_of(&c)))
        .or_else(|| index_of(&system_lang()))
        .unwrap_or(1);
    CUR.store(pick, Ordering::Relaxed);
}

/// Switches language, remembers it for every Aditech app and reloads fonts.
pub fn set(ctx: &egui::Context, i: usize) {
    if i >= LANGS.len() {
        return;
    }
    CUR.store(i, Ordering::Relaxed);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if let Some(p) = settings_file() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, LANGS[i].0);
    }
    apply_fonts(ctx);
    ctx.request_repaint();
}

fn load(paths: &[(&str, u32)]) -> Option<egui::FontData> {
    for (p, index) in paths {
        if let Ok(bytes) = std::fs::read(p) {
            let mut f = egui::FontData::from_owned(bytes);
            f.index = *index;
            return Some(f);
        }
    }
    None
}

const THAI: &[(&str, u32)] = &[
    ("C:\\Windows\\Fonts\\LeelawUI.ttf", 0),
    ("C:\\Windows\\Fonts\\leelawad.ttf", 0),
    ("C:\\Windows\\Fonts\\tahoma.ttf", 0),
    ("/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansThai-Regular.ttf", 0),
    ("/usr/share/fonts/truetype/tlwg/Loma.ttf", 0),
    ("/System/Library/Fonts/Supplemental/Ayuthaya.ttf", 0),
];
const ZH: &[(&str, u32)] = &[
    ("C:\\Windows\\Fonts\\msyh.ttc", 0),
    ("C:\\Windows\\Fonts\\simsun.ttc", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
];
const JA: &[(&str, u32)] = &[
    ("C:\\Windows\\Fonts\\YuGothM.ttc", 0),
    ("C:\\Windows\\Fonts\\meiryo.ttc", 0),
    ("C:\\Windows\\Fonts\\msgothic.ttc", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
];
const KO: &[(&str, u32)] = &[
    ("C:\\Windows\\Fonts\\malgun.ttf", 0),
    ("C:\\Windows\\Fonts\\gulim.ttc", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 1),
];
const LATIN: &[(&str, u32)] = &[
    // Full Vietnamese / Cyrillic coverage
    ("C:\\Windows\\Fonts\\segoeui.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
];

/// Sets up fonts for the current language. Chinese/Japanese/Korean fonts are big,
/// so they are only loaded when that language is in use or the language menu is opened.
pub fn apply_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut extra: Vec<(&str, &[(&str, u32)])> = vec![("aditech-thai", THAI), ("aditech-latin", LATIN)];
    // The first CJK font decides how shared characters look, so put the current language first.
    let cjk: Vec<(&str, &[(&str, u32)])> = match code() {
        "ja" => vec![("aditech-ja", JA), ("aditech-zh", ZH), ("aditech-ko", KO)],
        "ko" => vec![("aditech-ko", KO), ("aditech-zh", ZH), ("aditech-ja", JA)],
        "zh" => vec![("aditech-zh", ZH), ("aditech-ja", JA), ("aditech-ko", KO)],
        _ if ALL_FONTS.load(Ordering::Relaxed) => vec![("aditech-zh", ZH), ("aditech-ja", JA), ("aditech-ko", KO)],
        _ => vec![],
    };
    extra.extend(cjk);
    for (name, paths) in extra {
        if let Some(f) = load(paths) {
            fonts.font_data.insert(name.to_owned(), f.into());
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.to_owned());
            }
        }
    }
    ctx.set_fonts(fonts);
}

/// The language drop-down and the update button for the app header.
pub fn picker(ui: &mut egui::Ui) {
    picker_with(ui, 40.0);
}

/// `room`: what the rest of the header needs. The update button shows only its sign when it gets tight.
pub fn picker_with(ui: &mut egui::Ui, room: f32) {
    let ctx = ui.ctx().clone();
    let cur = current();
    let mut chosen = None;
    let r = egui::ComboBox::from_id_salt("aditech-language")
        .selected_text(LANGS[cur].1)
        .width(126.0)
        .show_ui(ui, |ui| {
            for (i, (_, name)) in LANGS.iter().enumerate() {
                if ui.selectable_label(i == cur, *name).clicked() {
                    chosen = Some(i);
                }
            }
        });
    // Menu open: make sure every script can be drawn (中文, 日本語, 한국어)
    if r.inner.is_some() && !ALL_FONTS.swap(true, Ordering::Relaxed) {
        apply_fonts(&ctx);
    }
    r.response.on_hover_text("Language / ภาษา");
    if let Some(i) = chosen {
        set(&ctx, i);
    }
    let word = aditech_update::label();
    let wide = ui.painter().layout_no_wrap(word.into(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE).size().x + 30.0;
    if ui.button(if ui.available_width() > wide + room { word } else { "⟳" }).on_hover_text(word).clicked() {
        aditech_update::open();
    }
}

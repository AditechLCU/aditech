//! The update button of Aditech programs.
//!
//! `start` goes first in `main`: it finishes an update that was just made and, once a day, looks for a
//! newer version without a word unless there is one. `open` is the button. Everything else happens in a
//! small window of its own, so it works the same in every program: download, check the SHA-256 against
//! versions.json, put the new files in place (the old ones come back if anything fails) and start again.
//! The only thing sent is the request for versions.json and for the zip itself.

pub mod core;
mod text;
#[cfg(windows)]
mod net;
#[cfg(windows)]
mod win;

#[derive(Clone, Copy, Debug)]
pub struct App {
    /// as in versions.json
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
}
static APP: std::sync::OnceLock<App> = std::sync::OnceLock::new();

/// For programs that promise never to go online by themselves: call before `start`, and only the button looks for new versions.
pub fn only_when_asked() { ASKED.store(true, std::sync::atomic::Ordering::Relaxed); }
pub(crate) static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Call first thing in `main`.
pub fn start(id: &'static str, name: &'static str, version: &'static str) {
    if APP.set(App { id, name, version }).is_err() { return; }
    #[cfg(windows)]
    win::begin();
}

/// The update button was pressed.
pub fn open() {
    #[cfg(windows)]
    win::open(true);
}

/// For programs with a language choice of their own: "th", "en", "zh-CN", ...
pub fn language(code: &str) { text::fix(code); }

/// Text for the button, in the language chosen in Aditech programs.
pub fn label() -> &'static str { text::t(text::BUTTON) }
#[cfg(windows)]
pub(crate) fn app() -> App { *APP.get().unwrap_or(&App { id: "", name: "Aditech", version: "0" }) }

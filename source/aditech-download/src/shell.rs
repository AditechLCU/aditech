//! What Windows does for the program: Explorer, starting with Windows, sleep and shut down.
use std::path::Path;

pub fn show(p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
}

pub fn launch(p: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let w: Vec<u16> = p.encode_utf16().chain([0]).collect();
        // SAFETY: `w` ends with 0; the other pointers may be null
        unsafe { ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), w.as_ptr(), std::ptr::null(), std::ptr::null(), 1); }
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

/// Brings the window to the front, also when it is minimized.
pub fn front() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let w: Vec<u16> = crate::APP_NAME.encode_utf16().chain([0]).collect();
        // SAFETY: `w` ends with 0; a null window is not used
        unsafe {
            let h = FindWindowW(std::ptr::null(), w.as_ptr());
            if !h.is_null() {
                if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
                SetForegroundWindow(h);
            }
        }
    }
}

#[cfg(windows)]
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
pub fn auto() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>(crate::APP_NAME)).is_ok()
}
#[cfg(windows)]
pub fn set_auto(on: bool) {
    let Ok((k, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(RUN) else { return };
    if on { if let Ok(e) = std::env::current_exe() { let _ = k.set_value(crate::APP_NAME, &format!("\"{}\" --min", e.display())); } } else { let _ = k.delete_value(crate::APP_NAME); }
}
#[cfg(not(windows))]
pub fn auto() -> bool { false }
#[cfg(not(windows))]
pub fn set_auto(_: bool) {}

pub fn sleep() {
    #[cfg(windows)]
    // SAFETY: takes no pointers
    unsafe { windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0); }
}
pub fn off() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("shutdown.exe").args(["/s", "/t", "15"]).creation_flags(0x0800_0000).spawn();
    }
}

const FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("background.js", include_bytes!("../extension/background.js")),
    ("popup.html", include_bytes!("../extension/popup.html")),
    ("popup.js", include_bytes!("../extension/popup.js")),
    ("icon-16.png", include_bytes!("../extension/icon-16.png")),
    ("icon-32.png", include_bytes!("../extension/icon-32.png")),
    ("icon-48.png", include_bytes!("../extension/icon-48.png")),
    ("icon-128.png", include_bytes!("../extension/icon-128.png")),
];
macro_rules! locales { ($($l:literal)*) => { &[$(($l, include_bytes!(concat!("../extension/_locales/", $l, "/messages.json")) as &[u8])),*] } }
const WORDS: &[(&str, &[u8])] = locales!("th" "en" "zh_CN" "ja" "ko" "vi" "id" "es" "pt_BR" "fr" "de" "ru");

/// Puts the browser extension in the settings folder, where it stays when the program is moved.
pub fn extension(home: &Path) -> std::io::Result<std::path::PathBuf> {
    let d = home.join("browser-extension");
    std::fs::create_dir_all(&d)?;
    for (n, b) in FILES { std::fs::write(d.join(n), b)?; }
    for (l, b) in WORDS {
        let p = d.join("_locales").join(l);
        std::fs::create_dir_all(&p)?;
        std::fs::write(p.join("messages.json"), b)?;
    }
    Ok(d)
}

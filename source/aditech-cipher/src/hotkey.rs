//! Ctrl+Alt+E / Ctrl+Alt+D in any program, the tray icon, and a few Windows helpers.
//! Everything runs on one background thread with its own Windows message loop.

use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui;
use zeroize::Zeroizing;

pub enum Event {
    Done(&'static str),
    Problem(String),
    /// tray: open the window
    Show,
}

#[derive(Default)]
pub struct Shared {
    pub password: Mutex<Zeroizing<String>>,
    pub events: Mutex<Vec<Event>>,
    pub ctx: OnceLock<egui::Context>,
    pub status: Mutex<HotkeyStatus>,
    #[allow(dead_code)]
    thread_id: Mutex<u32>,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum HotkeyStatus {
    #[default]
    Off,
    On,
    /// another program already uses the keys
    Taken,
}

impl Shared {
    pub fn push(&self, e: Event) {
        self.events.lock().unwrap().push(e);
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }
}

/// What a hotkey does with the selected text.
pub fn transform(encrypt: bool, text: &str, password: &str) -> Result<String, String> {
    if password.is_empty() {
        return Err(crate::i18n::t("ยังไม่ได้ตั้งรหัสผ่านสำหรับคีย์ลัด เปิดหน้า \"คีย์ลัด\" แล้วใส่รหัสผ่านก่อน").to_string());
    }
    if encrypt {
        crate::crypto::encrypt_text(text, password).map_err(|e| e.to_string())
    } else {
        crate::crypto::decrypt_text(text, password).map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const ID_ENC: i32 = 0xAD1;
    const ID_DEC: i32 = 0xAD2;
    const WM_SET_HOTKEYS: u32 = WM_APP + 7;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn main_hwnd() -> HWND {
        let title = wide(crate::APP_NAME);
        unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) }
    }

    pub fn show_window() {
        let h = main_hwnd();
        if !h.is_null() {
            unsafe {
                ShowWindow(h, SW_SHOW);
                ShowWindow(h, SW_RESTORE);
                SetForegroundWindow(h);
            }
        }
    }

    pub fn hide_window() {
        let h = main_hwnd();
        if !h.is_null() {
            unsafe {
                ShowWindow(h, SW_HIDE);
            }
        }
    }

    fn key_down(vk: u16) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    fn send_keys(keys: &[(u16, bool)]) {
        let inputs: Vec<INPUT> = keys
            .iter()
            .map(|&(vk, up)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
            })
            .collect();
        unsafe {
            SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn ctrl_plus(key: u16) {
        send_keys(&[(VK_CONTROL, false), (key, false), (key, true), (VK_CONTROL, true)]);
    }

    fn run_hotkey(shared: &Shared, encrypt: bool) {
        // wait until the person lets go of Ctrl/Alt, or the copy becomes Ctrl+Alt+C
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) && [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, b'E' as u16, b'D' as u16].iter().any(|k| key_down(*k)) {
            std::thread::sleep(Duration::from_millis(15));
        }
        let Ok(mut cb) = arboard::Clipboard::new() else {
            shared.push(Event::Problem(crate::i18n::t("เปิดคลิปบอร์ดไม่ได้ ลองใหม่อีกครั้ง").into()));
            return;
        };
        let old = cb.get_text().ok();
        let _ = cb.clear();
        ctrl_plus(b'C' as u16);
        let mut selected = None;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(800) {
            std::thread::sleep(Duration::from_millis(30));
            if let Ok(t) = cb.get_text() {
                if !t.is_empty() {
                    selected = Some(t);
                    break;
                }
            }
        }
        let restore = |cb: &mut arboard::Clipboard| {
            match &old {
                Some(t) => {
                    let _ = cb.set_text(t.clone());
                }
                None => {
                    let _ = cb.clear();
                }
            };
        };
        let Some(selected) = selected else {
            restore(&mut cb);
            shared.push(Event::Problem(crate::i18n::t("ไม่พบข้อความที่เลือกไว้ ลากคลุมข้อความก่อน แล้วกดคีย์ลัดอีกครั้ง").into()));
            return;
        };
        let password = shared.password.lock().unwrap().clone();
        match transform(encrypt, &selected, &password) {
            Ok(out) => {
                let _ = cb.set_text(out);
                std::thread::sleep(Duration::from_millis(60));
                ctrl_plus(b'V' as u16);
                // give slow programs time to read the clipboard before putting the old content back
                std::thread::sleep(Duration::from_millis(700));
                restore(&mut cb);
                shared.push(Event::Done(if encrypt { "เข้ารหัสข้อความที่เลือกแล้ว" } else { "ถอดรหัสข้อความที่เลือกแล้ว" }));
            }
            Err(e) => {
                restore(&mut cb);
                shared.push(Event::Problem(e));
            }
        }
    }

    fn set_hotkeys(shared: &Shared, on: bool) {
        unsafe {
            UnregisterHotKey(std::ptr::null_mut(), ID_ENC);
            UnregisterHotKey(std::ptr::null_mut(), ID_DEC);
            let status = if !on {
                HotkeyStatus::Off
            } else {
                let m = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                let a = RegisterHotKey(std::ptr::null_mut(), ID_ENC, m, b'E' as u32) != 0;
                let b = RegisterHotKey(std::ptr::null_mut(), ID_DEC, m, b'D' as u32) != 0;
                if a && b {
                    HotkeyStatus::On
                } else {
                    UnregisterHotKey(std::ptr::null_mut(), ID_ENC);
                    UnregisterHotKey(std::ptr::null_mut(), ID_DEC);
                    HotkeyStatus::Taken
                }
            };
            *shared.status.lock().unwrap() = status;
        }
        if let Some(c) = shared.ctx.get() {
            c.request_repaint();
        }
    }

    pub fn start(shared: Arc<Shared>, icon_png: &'static [u8]) {
        std::thread::Builder::new()
            .name("tray-hotkeys".into())
            .spawn(move || {
                unsafe {
                    *shared.thread_id.lock().unwrap() = GetCurrentThreadId();
                }
                // the tray icon lives as long as this thread's message loop
                let _tray = make_tray(&shared, icon_png);
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                loop {
                    let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                    if r <= 0 {
                        break;
                    }
                    if msg.message == WM_HOTKEY {
                        run_hotkey(&shared, msg.wParam as i32 == ID_ENC);
                    } else if msg.message == WM_SET_HOTKEYS {
                        set_hotkeys(&shared, msg.wParam != 0);
                    } else {
                        unsafe {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
            })
            .ok();
    }

    pub fn request_hotkeys(shared: &Shared, on: bool) {
        // the thread may still be starting
        for _ in 0..50 {
            let id = *shared.thread_id.lock().unwrap();
            if id != 0 {
                unsafe {
                    PostThreadMessageW(id, WM_SET_HOTKEYS, on as usize, 0);
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn make_tray(shared: &Arc<Shared>, icon_png: &[u8]) -> Option<tray_icon::TrayIcon> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        use tray_icon::{MouseButton, TrayIconBuilder, TrayIconEvent};
        let img = image::load_from_memory(icon_png).ok()?.resize(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
        let icon = tray_icon::Icon::from_rgba(img.to_vec(), img.width(), img.height()).ok()?;
        let open = MenuItem::new(crate::i18n::t("เปิด Aditech Cipher"), true, None);
        let quit = MenuItem::new(crate::i18n::t("ออกจากโปรแกรม"), true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit]);
        let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
        let s = shared.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if e.id == open_id {
                show_window();
                s.push(Event::Show);
            } else if e.id == quit_id {
                s.password.lock().unwrap().clear();
                std::process::exit(0);
            }
        })));
        let s = shared.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. } | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e {
                show_window();
                s.push(Event::Show);
            }
        }));
        TrayIconBuilder::new()
            .with_tooltip(format!("{} — Ctrl+Alt+E / Ctrl+Alt+D", crate::APP_NAME))
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .build()
            .ok()
    }

    /// Sends files to the Recycle Bin so a mistake can still be undone.
    pub fn recycle(path: &std::path::Path) -> bool {
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        let mut from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
        from.push(0);
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            hwnd: std::ptr::null_mut(),
            wFunc: FO_DELETE as _,
            pFrom: from.as_ptr(),
            pTo: std::ptr::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as _,
            fAnyOperationsAborted: 0,
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: std::ptr::null(),
        };
        unsafe { SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0 }
    }
}

#[cfg(windows)]
pub use win::{hide_window, recycle, request_hotkeys, show_window, start};

#[cfg(not(windows))]
mod other {
    use super::*;
    pub fn start(_shared: Arc<Shared>, _icon: &'static [u8]) {}
    pub fn request_hotkeys(shared: &Shared, on: bool) {
        // not available off Windows; keep the switch honest
        *shared.status.lock().unwrap() = if on { HotkeyStatus::Taken } else { HotkeyStatus::Off };
    }
    pub fn show_window() {}
    pub fn hide_window() {}
    pub fn recycle(path: &std::path::Path) -> bool {
        if path.is_dir() {
            std::fs::remove_dir_all(path).is_ok()
        } else {
            std::fs::remove_file(path).is_ok()
        }
    }
}

#[cfg(not(windows))]
pub use other::{hide_window, recycle, request_hotkeys, show_window, start};

//! Everything that touches Windows input: sending clicks and keys, global
//! hotkeys and the low-level hooks used for macro recording.
//! On other systems these are harmless stubs, so the UI can be built and
//! screenshotted on Linux.

use crate::model::{Btn, Macro};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HotEv {
    Run,
    Record,
    Pick,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
pub use stub::*;

#[cfg(windows)]
mod win {
    use super::*;
    use crate::model::Ev;
    use std::sync::Mutex;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    // ------------------------------------------------------------ sending input

    fn send(inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        unsafe {
            SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn mouse_input(flags: u32, data: u32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    fn key_input(vk: u16, scan: u16, ext: bool, down: bool) -> INPUT {
        // Send the scan code as well: many games read scan codes (DirectInput / raw input)
        // and ignore virtual-key-only input.
        let mut flags = if scan != 0 { KEYEVENTF_SCANCODE } else { 0 };
        if ext {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    fn btn_flags(b: Btn, down: bool) -> u32 {
        match (b, down) {
            (Btn::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (Btn::Left, false) => MOUSEEVENTF_LEFTUP,
            (Btn::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (Btn::Right, false) => MOUSEEVENTF_RIGHTUP,
            (Btn::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (Btn::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        }
    }

    pub fn cursor_pos() -> (i32, i32) {
        let mut p = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    pub fn move_to(x: i32, y: i32) {
        unsafe {
            SetCursorPos(x, y);
        }
    }

    pub fn button(b: Btn, down: bool) {
        send(&[mouse_input(btn_flags(b, down), 0)]);
    }

    pub fn wheel(delta: i32, horiz: bool) {
        send(&[mouse_input(if horiz { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL }, delta as u32)]);
    }

    /// scan code + extended flag for a virtual key
    pub fn scan_of(vk: u16) -> (u16, bool) {
        let v = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
        let ext = (v & 0xFF00) == 0xE000
            || matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x6F | 0xA3 | 0xA5);
        ((v & 0xFF) as u16, ext)
    }

    pub fn key(vk: u16, scan: u16, ext: bool, down: bool) {
        send(&[key_input(vk, scan, ext, down)]);
    }

    pub fn is_admin() -> bool {
        unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
    }

    pub fn relaunch_as_admin() -> bool {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let Ok(exe) = std::env::current_exe() else { return false };
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
        let h = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
        h as isize > 32
    }

    pub struct HiRes;
    impl HiRes {
        /// Ask Windows for 1 ms timer resolution while a job runs (default is ~15 ms).
        pub fn new() -> Self {
            unsafe {
                windows_sys::Win32::Media::timeBeginPeriod(1);
            }
            HiRes
        }
    }
    impl Drop for HiRes {
        fn drop(&mut self) {
            unsafe {
                windows_sys::Win32::Media::timeEndPeriod(1);
            }
        }
    }

    // ------------------------------------------------------------ global hotkeys

    pub struct Hotkeys {
        tid: u32,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    /// Registers the three hotkeys on a background thread. Returns the keys that
    /// could not be registered (another program already uses them).
    pub fn start_hotkeys(keys: [(HotEv, u16); 3], tx: Sender<HotEv>, wake: Wake) -> (Hotkeys, Vec<u16>) {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<(u32, Vec<u16>)>();
        let handle = std::thread::spawn(move || unsafe {
            let mut msg: MSG = std::mem::zeroed();
            // make sure this thread has a message queue before anyone posts to it
            PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            let mut failed = Vec::new();
            for (i, (_, vk)) in keys.iter().enumerate() {
                if RegisterHotKey(std::ptr::null_mut(), i as i32 + 1, MOD_NOREPEAT, *vk as u32) == 0 {
                    failed.push(*vk);
                }
            }
            let _ = ready_tx.send((GetCurrentThreadId(), failed));
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    let id = msg.wParam as usize;
                    if (1..=3).contains(&id) {
                        let _ = tx.send(keys[id - 1].0);
                        wake();
                    }
                }
            }
            for i in 1..=3 {
                UnregisterHotKey(std::ptr::null_mut(), i);
            }
        });
        let (tid, failed) = ready_rx.recv().unwrap_or((0, vec![]));
        (Hotkeys { tid, handle: Some(handle) }, failed)
    }

    impl Drop for Hotkeys {
        fn drop(&mut self) {
            unsafe {
                PostThreadMessageW(self.tid, WM_QUIT, 0, 0);
            }
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    // ------------------------------------------------------------ recording

    struct RecState {
        start: Instant,
        events: Vec<(u64, Ev)>,
        moves: bool,
        ignore_vk: Vec<u16>,
        last_move_ms: u64,
    }

    static REC: Mutex<Option<RecState>> = Mutex::new(None);

    unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = &*(l as *const MSLLHOOKSTRUCT);
            // skip input we (or another tool) injected
            if info.flags & LLMHF_INJECTED == 0 {
                if let Ok(mut g) = REC.lock() {
                    if let Some(r) = g.as_mut() {
                        let t = r.start.elapsed().as_millis() as u64;
                        let (x, y) = (info.pt.x, info.pt.y);
                        let ev = match w as u32 {
                            WM_MOUSEMOVE => {
                                // keep ~100 samples per second: smooth enough, small files
                                if r.moves && t >= r.last_move_ms + 10 {
                                    r.last_move_ms = t;
                                    Some(Ev::Move { x, y })
                                } else {
                                    None
                                }
                            }
                            WM_LBUTTONDOWN => Some(Ev::Button { btn: Btn::Left, down: true, x, y }),
                            WM_LBUTTONUP => Some(Ev::Button { btn: Btn::Left, down: false, x, y }),
                            WM_RBUTTONDOWN => Some(Ev::Button { btn: Btn::Right, down: true, x, y }),
                            WM_RBUTTONUP => Some(Ev::Button { btn: Btn::Right, down: false, x, y }),
                            WM_MBUTTONDOWN => Some(Ev::Button { btn: Btn::Middle, down: true, x, y }),
                            WM_MBUTTONUP => Some(Ev::Button { btn: Btn::Middle, down: false, x, y }),
                            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                                let delta = ((info.mouseData >> 16) & 0xFFFF) as u16 as i16 as i32;
                                Some(Ev::Wheel { delta, horiz: w as u32 == WM_MOUSEHWHEEL, x, y })
                            }
                            _ => None,
                        };
                        if let Some(ev) = ev {
                            r.events.push((t, ev));
                        }
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }

    unsafe extern "system" fn key_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = &*(l as *const KBDLLHOOKSTRUCT);
            if info.flags & LLKHF_INJECTED == 0 {
                if let Ok(mut g) = REC.lock() {
                    if let Some(r) = g.as_mut() {
                        let vk = info.vkCode as u16;
                        if !r.ignore_vk.contains(&vk) {
                            let down = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                            let ext = info.flags & LLKHF_EXTENDED != 0;
                            let t = r.start.elapsed().as_millis() as u64;
                            r.events.push((t, Ev::Key { vk, scan: info.scanCode as u16, ext, down }));
                        }
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }

    pub struct Recorder {
        tid: u32,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    /// Start recording. `ignore` are the hotkeys, so pressing them isn't recorded.
    pub fn start_recording(moves: bool, ignore: Vec<u16>) -> Result<Recorder, String> {
        *REC.lock().unwrap() = Some(RecState { start: Instant::now(), events: Vec::new(), moves, ignore_vk: ignore, last_move_ms: 0 });
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
        let handle = std::thread::spawn(move || unsafe {
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            let hmod = GetModuleHandleW(std::ptr::null());
            let hm = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0);
            let hk = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), hmod, 0);
            if hm.is_null() || hk.is_null() {
                if !hm.is_null() {
                    UnhookWindowsHookEx(hm);
                }
                if !hk.is_null() {
                    UnhookWindowsHookEx(hk);
                }
                let _ = ready_tx.send(Err(crate::i18n::t("Windows ไม่อนุญาตให้ดักเมาส์/คีย์บอร์ด").into()));
                return;
            }
            let _ = ready_tx.send(Ok(GetCurrentThreadId()));
            // low-level hooks are called on this thread while it pumps messages
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hm);
            UnhookWindowsHookEx(hk);
        });
        match ready_rx.recv() {
            Ok(Ok(tid)) => Ok(Recorder { tid, handle: Some(handle) }),
            Ok(Err(e)) => {
                *REC.lock().unwrap() = None;
                Err(e)
            }
            Err(_) => {
                *REC.lock().unwrap() = None;
                Err(crate::i18n::t("เริ่มอัดไม่ได้").into())
            }
        }
    }

    /// (number of events so far, seconds since start)
    pub fn recording_progress() -> (usize, f32) {
        REC.lock().ok().and_then(|g| g.as_ref().map(|r| (r.events.len(), r.start.elapsed().as_secs_f32()))).unwrap_or((0, 0.0))
    }

    impl Recorder {
        pub fn stop(mut self) -> Macro {
            unsafe {
                PostThreadMessageW(self.tid, WM_QUIT, 0, 0);
            }
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            let st = REC.lock().unwrap().take();
            Macro { events: st.map(|s| s.events).unwrap_or_default() }
        }
    }
}

#[cfg(not(windows))]
mod stub {
    use super::*;

    pub fn cursor_pos() -> (i32, i32) {
        (812, 455)
    }
    pub fn move_to(_x: i32, _y: i32) {}
    pub fn button(_b: Btn, _down: bool) {}
    pub fn wheel(_delta: i32, _horiz: bool) {}
    pub fn key(_vk: u16, _scan: u16, _ext: bool, _down: bool) {}
    pub fn is_admin() -> bool {
        false
    }
    pub fn relaunch_as_admin() -> bool {
        false
    }
    pub struct HiRes;
    impl HiRes {
        pub fn new() -> Self {
            HiRes
        }
    }
    pub struct Hotkeys;
    pub fn start_hotkeys(_keys: [(HotEv, u16); 3], _tx: Sender<HotEv>, _wake: Wake) -> (Hotkeys, Vec<u16>) {
        (Hotkeys, vec![])
    }
    pub struct Recorder(std::time::Instant);
    pub fn start_recording(_moves: bool, _ignore: Vec<u16>) -> Result<Recorder, String> {
        Ok(Recorder(std::time::Instant::now()))
    }
    pub fn recording_progress() -> (usize, f32) {
        (0, 0.0)
    }
    impl Recorder {
        pub fn stop(self) -> Macro {
            Macro::default()
        }
    }
}

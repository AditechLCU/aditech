//! A tiny program with the update button, to try the whole way: `demo.exe` opens a window, `demo.exe ask` presses the button.
#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() {
    aditech_update::start("demo", "Aditech Demo", option_env!("DEMO_VERSION").unwrap_or("2026.1.1"));
    let v = option_env!("DEMO_VERSION").unwrap_or("2026.1.1");
    std::fs::write(std::env::current_exe().unwrap().with_file_name(format!("ran-{v}.txt")), "").unwrap();
    if std::env::args().nth(1).as_deref() == Some("ask") { aditech_update::open(); }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let t: Vec<u16> = format!("Demo {v}\0").encode_utf16().collect();
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), t.as_ptr(), MB_OK);
    }
}

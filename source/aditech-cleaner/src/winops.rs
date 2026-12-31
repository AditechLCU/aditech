//! Windows-specific operations. Each has a harmless stub on other systems.
use std::path::Path;

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Run a Windows tool without flashing a console window; returns success.
#[cfg(windows)]
fn run_hidden(exe: &str, args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output()
}

/// (free, total) bytes of the drive holding `path`
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let (mut free, mut total, mut _tf) = (0u64, 0u64, 0u64);
        if GetDiskFreeSpaceExW(wide(&path.to_string_lossy()).as_ptr(), &mut free, &mut total, &mut _tf) != 0 {
            return Some((free, total));
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        if cfg!(feature = "demo") {
            Some((38_400_000_000, 255_000_000_000))
        } else {
            None
        }
    }
}

pub fn system_drive() -> std::path::PathBuf {
    std::env::var("SystemDrive").map(|d| std::path::PathBuf::from(format!("{d}\\"))).unwrap_or_else(|_| std::path::PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" }))
}

/// (bytes, items) in all recycle bins
pub fn recycle_bin_size() -> Option<(u64, u64)> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
        let mut info: SHQUERYRBINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        if SHQueryRecycleBinW(std::ptr::null(), &mut info) == 0 {
            return Some((info.i64Size as u64, info.i64NumItems as u64));
        }
        None
    }
    #[cfg(not(windows))]
    None
}

pub fn empty_recycle_bin() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
        let r = SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
        r == 0 || r == -2147418113 // S_OK or E_UNEXPECTED (already empty)
    }
    #[cfg(not(windows))]
    false
}

/// Clear every event log. Returns (cleared, failed).
pub fn clear_event_logs(progress: &dyn Fn(usize, usize)) -> (usize, usize) {
    #[cfg(windows)]
    {
        let Ok(out) = run_hidden("wevtutil.exe", &["el"]) else { return (0, 0) };
        let names: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        let (mut ok, mut bad) = (0, 0);
        for (i, n) in names.iter().enumerate() {
            progress(i, names.len());
            match run_hidden("wevtutil.exe", &["cl", n]) {
                Ok(o) if o.status.success() => ok += 1,
                _ => bad += 1,
            }
        }
        (ok, bad)
    }
    #[cfg(not(windows))]
    {
        let _ = progress;
        (0, 0)
    }
}

/// DISM component store cleanup. Ok(()) or the error text.
pub fn dism_cleanup(reset_base: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut args = vec!["/Online", "/Cleanup-Image", "/StartComponentCleanup"];
        if reset_base {
            args.push("/ResetBase");
        }
        args.push("/Quiet");
        match run_hidden("dism.exe", &args) {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(crate::i18n::tf("DISM ทำไม่สำเร็จ (รหัส {0})", &[(o.status.code().unwrap_or(-1)).to_string()])),
            Err(e) => Err(e.to_string()),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = reset_base;
        Err(crate::i18n::t("ใช้ได้เฉพาะบน Windows").into())
    }
}

/// Remove Windows.old / $Windows.~BT / $Windows.~WS through Windows' own Disk Cleanup
/// handlers (they know how to take ownership safely).
pub fn clean_previous_windows() -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Registry::*;
        const BASE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches";
        const FLAG: &str = "StateFlags0777";
        let handlers = ["Previous Installations", "Temporary Setup Files", "Windows Upgrade Log Files", "Windows ESD installation files", "Setup Log Files"];
        let set = |h: &str, v: Option<u32>| {
            let mut key: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(&format!(r"{BASE}\{h}")).as_ptr(), 0, KEY_SET_VALUE | KEY_WOW64_64KEY, &mut key) != 0 {
                return false;
            }
            let ok = match v {
                Some(v) => RegSetValueExW(key, wide(FLAG).as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4) == 0,
                None => RegDeleteValueW(key, wide(FLAG).as_ptr()) == 0,
            };
            RegCloseKey(key);
            ok
        };
        let any = handlers.iter().map(|h| set(h, Some(2))).fold(false, |a, b| a | b);
        if !any {
            return Err(crate::i18n::t("ไม่พบตัวล้างของ Windows").into());
        }
        let r = run_hidden("cleanmgr.exe", &["/sagerun:777"]);
        for h in handlers {
            set(h, None); // leave Disk Cleanup settings as they were
        }
        match r {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    #[cfg(not(windows))]
    Err(crate::i18n::t("ใช้ได้เฉพาะบน Windows").into())
}

/// Lower-case names of running programs. Empty if the system does not tell: this only feeds the
/// "close this program first" hint, files in use are skipped either way.
pub fn running_processes() -> Vec<String> {
    let Ok(mut sys) = sysinfo::System::new() else { return vec![] };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().map(|p| p.name().to_string_lossy().to_lowercase()).collect()
}

/// Move files to the Recycle Bin (recoverable). Returns true on success.
pub fn to_recycle_bin(paths: &[std::path::PathBuf]) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        if paths.is_empty() {
            return true;
        }
        // double-null-terminated list
        let mut from: Vec<u16> = Vec::new();
        for p in paths {
            from.extend(p.to_string_lossy().encode_utf16());
            from.push(0);
        }
        from.push(0);
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
        SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0
    }
    #[cfg(not(windows))]
    {
        let _ = paths;
        false
    }
}

/// Open File Explorer with the file selected.
pub fn show_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

pub fn open_folder(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0
    }
    #[cfg(not(windows))]
    {
        cfg!(feature = "demo")
    }
}

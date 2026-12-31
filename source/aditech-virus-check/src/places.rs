//! Drives, start-up programs and running programs, the right-click menu, and the repair of USB sticks
//! on which a virus hid the folders.

use crate::check::{self, Find};
use std::path::{Path, PathBuf};

pub struct Drive { pub root: PathBuf, pub label: String, pub usb: bool }

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> { use std::os::windows::ffi::OsStrExt; p.as_os_str().encode_wide().chain([0]).collect() }

#[cfg(windows)]
pub fn drives() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut v = vec![];
    // SAFETY: every string ends with 0 and every buffer is given with its size
    unsafe {
        let m = GetLogicalDrives();
        for i in 0..26u8 {
            if m & (1 << i) == 0 { continue; }
            let root = PathBuf::from(format!("{}:\\", (b'A' + i) as char));
            let w = wide(&root);
            let t = GetDriveTypeW(w.as_ptr());
            // 2 = removable, 3 = built in
            if t != 2 && t != 3 { continue; }
            let mut b = [0u16; 64];
            if GetVolumeInformationW(w.as_ptr(), b.as_mut_ptr(), b.len() as u32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) == 0 { continue; }
            v.push(Drive { root, label: String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]), usb: t == 2 });
        }
    }
    v
}
#[cfg(not(windows))]
pub fn drives() -> Vec<Drive> {
    // for trying the program on Linux
    std::env::var_os("ADITECH_TEST_USB").map(|p| Drive { root: p.into(), label: "KINGSTON".into(), usb: true }).into_iter().collect()
}

pub fn on_usb(p: &Path) -> bool { drives().iter().any(|d| d.usb && p.starts_with(&d.root)) }

/// Where viruses usually arrive and settle.
pub fn usual() -> Vec<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    let mut v: Vec<PathBuf> = vec![home.join("Downloads"), home.join("Desktop"), std::env::temp_dir()];
    #[cfg(windows)]
    {
        use winreg::{enums::*, RegKey};
        for (k, n) in [(HKEY_CURRENT_USER, "Desktop"), (HKEY_CURRENT_USER, "{374DE290-123F-4565-9164-39C4925E467B}"), (HKEY_CURRENT_USER, "Startup")] {
            // the user may have moved Desktop and Downloads (OneDrive, another drive)
            if let Ok(p) = RegKey::predef(k).open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders").and_then(|k| k.get_value::<String, _>(n)) { v.push(PathBuf::from(expand(&p))); }
        }
        if let Some(p) = std::env::var_os("ProgramData") { v.push(PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup")); }
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for sub in ["Software\\Microsoft\\Windows\\CurrentVersion\\Run", "Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce", "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run"] {
                let Ok(k) = RegKey::predef(root).open_subkey(sub) else { continue };
                for (n, _) in k.enum_values().flatten() { if let Ok(c) = k.get_value::<String, _>(&n) { v.extend(files_in(&expand(&c))); } }
            }
        }
        v.extend(running());
    }
    v.retain(|p| p.exists());
    v.sort();
    v.dedup();
    // a place inside another one is looked at once
    let all = v.clone();
    v.retain(|p| !all.iter().any(|q| q != p && q.is_dir() && p.starts_with(q)));
    v
}

#[cfg(windows)]
fn expand(s: &str) -> String {
    let (mut o, mut r) = (String::new(), s);
    while let Some(i) = r.find('%') {
        let Some(j) = r[i + 1..].find('%') else { break };
        o.push_str(&r[..i]);
        let n = &r[i + 1..i + 1 + j];
        match std::env::var(n) { Ok(v) => o.push_str(&v), Err(_) => { o.push('%'); o.push_str(n); o.push('%'); } }
        r = &r[i + j + 2..];
    }
    o + r
}

/// The files a command line names: the program, and a script or DLL it is given.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn files_in(c: &str) -> Vec<PathBuf> {
    let mut v = vec![];
    let c = c.trim();
    let mut parts: Vec<String> = vec![];
    let (mut cur, mut q) = (String::new(), false);
    for ch in c.chars() { match ch { '"' => { q = !q; } ' ' | ',' if !q => { if !cur.is_empty() { parts.push(std::mem::take(&mut cur)); } } ch => cur.push(ch) } }
    if !cur.is_empty() { parts.push(cur); }
    for p in &parts { let p = PathBuf::from(p); if p.is_absolute() && p.is_file() { v.push(p); } }
    // C:\Program Files\X\x.exe without quotes
    if v.is_empty() && !c.starts_with('"') { for (i, _) in c.match_indices(' ').chain([(c.len(), "")]) { let p = PathBuf::from(&c[..i]); if p.is_absolute() && p.is_file() { v.push(p); break; } } }
    v
}

#[cfg(windows)]
fn running() -> Vec<PathBuf> {
    use windows_sys::Win32::{Foundation::*, System::{Diagnostics::ToolHelp::*, Threading::*}};
    let mut v = vec![];
    // SAFETY: the structure carries its size, the buffer its length, and every handle is closed
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if s == INVALID_HANDLE_VALUE { return v; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(s, &mut e);
        while more != 0 {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
            if !h.is_null() {
                let (mut b, mut n) = (vec![0u16; 4096], 4096u32);
                if QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) != 0 { v.push(PathBuf::from(String::from_utf16_lossy(&b[..n as usize]))); }
                CloseHandle(h);
            }
            more = Process32NextW(s, &mut e);
        }
        CloseHandle(s);
    }
    v
}

/// What is wrong in the top folder of a stick.
#[derive(Default, Debug, Clone)]
pub struct Stick { pub hidden: Vec<PathBuf>, pub fakes: Vec<(PathBuf, Find)> }

fn is_hidden(p: &Path) -> bool {
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 6 != 0) }
    #[cfg(not(windows))]
    { p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) }
}

pub fn look_at_stick(root: &Path) -> Stick {
    let mut s = Stick::default();
    let all: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // hidden by Windows or macOS themselves
    let own = ["system volume information", "$recycle.bin", "recycler", "desktop.ini", "thumbs.db", "found.000", ".trashes", ".fseventsd", ".spotlight-v100", ".ds_store", "indexervolumeguid", "wpsettings.dat"];
    for p in &all {
        let n = name(p);
        if own.contains(&n.as_str()) || n.starts_with("._") { continue; }
        if p.is_file() {
            let twin = p.extension().is_some_and(|e| ["exe", "lnk", "scr", "vbs", "com"].contains(&e.to_string_lossy().to_lowercase().as_str())) && all.iter().any(|q| q.is_dir() && is_hidden(q) && !own.contains(&name(q).as_str()) && Some(name(q)) == p.file_stem().map(|s| s.to_string_lossy().to_lowercase()));
            match check::odd(p, true) { Some(f) => { s.fakes.push((p.clone(), f)); continue; } None if twin => { s.fakes.push((p.clone(), Find::DoubleName)); continue; } None => {} }
        }
        if is_hidden(p) { s.hidden.push(p.clone()); }
    }
    s
}

/// Shows the hidden files and folders again. Returns those that would not.
pub fn unhide(v: &[PathBuf]) -> Vec<PathBuf> {
    v.iter().filter(|p| {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Storage::FileSystem::*;
            let w = wide(p);
            // SAFETY: `w` ends with 0
            unsafe { let a = GetFileAttributesW(w.as_ptr()); if a != INVALID_FILE_ATTRIBUTES { SetFileAttributesW(w.as_ptr(), match a & !(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) { 0 => FILE_ATTRIBUTE_NORMAL, x => x }); } }
        }
        is_hidden(p)
    }).cloned().collect()
}

#[cfg(windows)]
pub mod menu {
    use crate::i18n::t;
    use std::io;
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    const NAME: &str = "AditechVirusCheck";
    fn classes() -> io::Result<RegKey> { Ok(RegKey::predef(HKEY_CURRENT_USER).create_subkey("Software\\Classes")?.0) }
    fn exe() -> io::Result<String> { Ok(std::env::current_exe()?.to_string_lossy().into_owned()) }
    pub fn installed() -> Option<String> {
        let c: String = classes().ok()?.open_subkey(format!("*\\shell\\{NAME}\\command")).ok()?.get_value("").ok()?;
        Some(c.trim_start_matches('"').split('"').next()?.to_string())
    }
    pub fn add() -> io::Result<()> {
        let (c, exe) = (classes()?, exe()?);
        for w in ["*", "Directory", "Drive"] {
            let (k, _) = c.create_subkey(format!("{w}\\shell\\{NAME}"))?;
            k.set_value("MUIVerb", &t("ตรวจไวรัสด้วย Aditech"))?;
            k.set_value("Icon", &format!("\"{exe}\",0"))?;
            // a drive is given as "E:\", whose last \ would swallow the quote
            k.create_subkey("command")?.0.set_value("", &if w == "Drive" { format!("\"{exe}\" --scan %1") } else { format!("\"{exe}\" --scan \"%1\"") })?;
        }
        Ok(())
    }
    pub fn remove() -> io::Result<()> { let c = classes()?; for w in ["*", "Directory", "Drive"] { let _ = c.delete_subkey_all(format!("{w}\\shell\\{NAME}")); } Ok(()) }
    pub fn follow() { if let (Some(old), Ok(now)) = (installed(), exe()) { if !old.eq_ignore_ascii_case(&now) && !std::path::Path::new(&old).exists() { let _ = add(); } } }
}
#[cfg(not(windows))]
pub mod menu {
    pub fn installed() -> Option<String> { None }
    pub fn add() -> std::io::Result<()> { Err(std::io::ErrorKind::Unsupported.into()) }
    pub fn remove() -> std::io::Result<()> { Ok(()) }
    pub fn follow() {}
}

pub fn show(p: &Path) {
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn(); }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
}
pub fn web(u: &str) {
    #[cfg(windows)]
    {
        let w: Vec<u16> = u.encode_utf16().chain([0]).collect();
        // SAFETY: `w` ends with 0; the other pointers may be null
        unsafe { windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), w.as_ptr(), std::ptr::null(), std::ptr::null(), 1); }
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(u).spawn();
}
pub fn front() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let w: Vec<u16> = crate::APP_NAME.encode_utf16().chain([0]).collect();
        // SAFETY: `w` ends with 0; a null window is not used
        unsafe { let h = FindWindowW(std::ptr::null(), w.as_ptr()); if !h.is_null() { if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); } SetForegroundWindow(h); } }
    }
}

/// One program at a time (the engine needs about 1 GB). The first holds a lock; others leave their files in the inbox.
pub fn alone(home: &Path, ask: &[PathBuf]) -> Option<std::fs::File> {
    let _ = std::fs::create_dir_all(home.join("inbox"));
    let f = std::fs::File::options().create(true).truncate(false).write(true).open(home.join("lock")).ok()?;
    for _ in 0..3 {
        if f.try_lock().is_ok() { return Some(f); }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let n = home.join("inbox").join(format!("{}-{}", std::process::id(), chrono::Utc::now().timestamp_millis()));
    if std::fs::write(n.with_extension("new"), serde_json::to_vec(ask).unwrap_or_default()).is_ok() { let _ = std::fs::rename(n.with_extension("new"), n.with_extension("txt")); }
    None
}
pub fn inbox(home: &Path) -> Option<Vec<PathBuf>> {
    let mut v = vec![];
    let mut any = false;
    for e in std::fs::read_dir(home.join("inbox")).ok()?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "txt")) {
        any = true;
        if let Some(mut p) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok()) { v.append(&mut p); }
        let _ = std::fs::remove_file(e.path());
    }
    any.then_some(v)
}

//! The right-click menu of Windows Explorer. Everything is written under the user's own key, so no
//! administrator is needed, and `remove` takes all of it out again.

use std::path::{Path, PathBuf};

pub const EXTS: &[&str] = &["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "cab", "iso", "001"];

#[cfg(windows)]
mod reg {
    use super::EXTS;
    use crate::i18n::t;
    use std::io;
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    const NAME: &str = "AditechArchiver";
    const PROG: &str = "Aditech.Archive";

    fn classes() -> io::Result<RegKey> {
        Ok(RegKey::predef(HKEY_CURRENT_USER).create_subkey("Software\\Classes")?.0)
    }
    fn exe() -> io::Result<String> {
        Ok(std::env::current_exe()?.to_string_lossy().into_owned())
    }

    /// The program path in the menu, if there is one.
    pub fn installed() -> Option<String> {
        let c: String = classes().ok()?.open_subkey(format!("*\\shell\\{NAME}\\command")).ok()?.get_value("").ok()?;
        Some(c.trim_start_matches('"').split('"').next()?.to_string())
    }

    fn verb(root: &RegKey, path: &str, text: &str, exe: &str, args: &str) -> io::Result<()> {
        let (k, _) = root.create_subkey(path)?;
        k.set_value("MUIVerb", &text)?;
        k.set_value("Icon", &format!("\"{exe}\",0"))?;
        k.create_subkey("command")?.0.set_value("", &format!("\"{exe}\" {args}\"%1\""))
    }

    pub fn add() -> io::Result<()> {
        let (c, exe) = (classes()?, exe()?);
        for what in ["*", "Directory"] {
            verb(&c, &format!("{what}\\shell\\{NAME}"), t("บีบไฟล์ด้วย Aditech…"), &exe, "--pack ")?;
        }
        for e in EXTS {
            let base = format!("SystemFileAssociations\\.{e}\\shell");
            verb(&c, &format!("{base}\\{NAME}1"), t("แตกไฟล์ที่นี่ (Aditech)"), &exe, "--here ")?;
            verb(&c, &format!("{base}\\{NAME}2"), t("เปิดดูด้วย Aditech Archiver"), &exe, "")?;
            // offer the program in "Open with" and in the default apps of Windows
            c.create_subkey(format!(".{e}\\OpenWithProgids"))?.0.set_value(PROG, &"")?;
        }
        let (p, _) = c.create_subkey(PROG)?;
        p.set_value("", &"Archive")?;
        p.create_subkey("DefaultIcon")?.0.set_value("", &format!("\"{exe}\",0"))?;
        p.create_subkey("shell\\open\\command")?.0.set_value("", &format!("\"{exe}\" \"%1\""))?;
        let u = RegKey::predef(HKEY_CURRENT_USER);
        let (cap, _) = u.create_subkey("Software\\Aditech\\Archiver\\Capabilities")?;
        cap.set_value("ApplicationName", &"Aditech Archiver")?;
        cap.set_value("ApplicationDescription", &"Aditech Archiver")?;
        let (fa, _) = cap.create_subkey("FileAssociations")?;
        for e in EXTS { fa.set_value(format!(".{e}"), &PROG)?; }
        u.create_subkey("Software\\RegisteredApplications")?.0.set_value("Aditech Archiver", &"Software\\Aditech\\Archiver\\Capabilities")?;
        changed();
        Ok(())
    }

    pub fn remove() -> io::Result<()> {
        let c = classes()?;
        for what in ["*", "Directory"] { let _ = c.delete_subkey_all(format!("{what}\\shell\\{NAME}")); }
        for e in EXTS {
            for n in 1..=2 { let _ = c.delete_subkey_all(format!("SystemFileAssociations\\.{e}\\shell\\{NAME}{n}")); }
            if let Ok(k) = c.open_subkey_with_flags(format!(".{e}\\OpenWithProgids"), winreg::enums::KEY_WRITE) { let _ = k.delete_value(PROG); }
        }
        let _ = c.delete_subkey_all(PROG);
        let u = RegKey::predef(HKEY_CURRENT_USER);
        let _ = u.delete_subkey_all("Software\\Aditech\\Archiver");
        if let Ok(k) = u.open_subkey_with_flags("Software\\RegisteredApplications", winreg::enums::KEY_WRITE) { let _ = k.delete_value("Aditech Archiver"); }
        changed();
        Ok(())
    }

    fn changed() {
        use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
        // SAFETY: this event takes no pointers
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as _, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) }
    }

    /// The program folder was moved: point the menu at the new place.
    pub fn follow() {
        if let (Some(old), Ok(now)) = (installed(), exe()) {
            if !old.eq_ignore_ascii_case(&now) && !std::path::Path::new(&old).exists() { let _ = add(); }
        }
    }
}
#[cfg(not(windows))]
mod reg {
    pub fn installed() -> Option<String> { None }
    pub fn add() -> std::io::Result<()> { Err(std::io::ErrorKind::Unsupported.into()) }
    pub fn remove() -> std::io::Result<()> { Ok(()) }
    pub fn follow() {}
}
pub use reg::{add, follow, installed, remove};

/// Shows a file or folder in Explorer.
pub fn show(p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
}

/// Opens a file with its usual program, a folder in Explorer, or a settings page.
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

/// Explorer starts the program once per selected file. The first one collects what the others got;
/// the others end. None = this one can end.
pub fn gather(verb: &str, files: Vec<PathBuf>) -> Option<Vec<PathBuf>> {
    use std::io::Write;
    use std::time::{Duration, SystemTime};
    let dir = std::env::temp_dir().join("Aditech Archiver").join(format!("pick-{verb}"));
    let _ = std::fs::create_dir_all(&dir);
    let lock = dir.join("lock");
    let age = |p: &Path| p.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).unwrap_or_default();
    // left by a program that was stopped
    if lock.exists() && age(&lock) > Duration::from_secs(10) { let _ = std::fs::remove_dir_all(&dir); let _ = std::fs::create_dir_all(&dir); }
    let me = dir.join(format!("{}.txt", std::process::id()));
    let text: String = files.iter().map(|f| format!("{}\n", f.display())).collect();
    if std::fs::write(&me, text).is_err() { return Some(files); }
    match std::fs::File::options().write(true).create_new(true).open(&lock) {
        Ok(mut f) => { let _ = f.write_all(b"1"); }
        Err(_) => return None,
    }
    let count = || std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
    let (mut n, mut quiet) = (count(), 0);
    while quiet < 4 {
        std::thread::sleep(Duration::from_millis(120));
        let m = count();
        if m == n { quiet += 1 } else { quiet = 0; n = m; }
    }
    let mut all: Vec<PathBuf> = std::fs::read_dir(&dir).ok()?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "txt")).filter_map(|e| std::fs::read_to_string(e.path()).ok()).flat_map(|t| t.lines().map(PathBuf::from).collect::<Vec<_>>()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    all.sort();
    all.dedup();
    Some(if all.is_empty() { files } else { all })
}

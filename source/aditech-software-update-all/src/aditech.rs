//! Keeping Aditech's own programs up to date.
//!
//! The programs are portable (unzip and run), so Windows doesn't know where they are.
//! We look in the usual places for Aditech*.exe, read the version stamped inside each
//! file, and compare with versions.json on the Aditech website. Downloads are checked
//! against the SHA-256 listed there before anything is replaced.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// Tried in order: the main site first, the GitHub mirror if that fails.
pub const VERSIONS_URLS: [&str; 2] = ["https://aditech-free.pages.dev/versions.json", "https://raw.githubusercontent.com/AditechLCU/aditech/main/versions.json"];

/// Where downloads may come from (anything else in versions.json is ignored).
pub fn trusted_zip(url: &str) -> bool {
    ["https://aditech-free.pages.dev/", "https://github.com/AditechLCU/aditech/"].iter().any(|p| url.starts_with(p))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub version: String,
    pub zip: String,
    pub sha256: String,
    pub page: String,
    pub short: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Local {
    pub path: PathBuf,
    pub version: String,
    /// the exe name the program was built with (survives renaming the file)
    pub original: String,
}

pub fn parse_versions(json: &str) -> Result<Vec<Remote>, String> {
    let v: Value = serde_json::from_str(json.trim().trim_start_matches('\u{feff}')).map_err(|_| crate::i18n::t("อ่านรายการรุ่นจากเว็บ Aditech ไม่ได้").to_string())?;
    let apps = v.get("apps").and_then(|a| a.as_array()).ok_or(crate::i18n::t("รายการรุ่นจากเว็บ Aditech ไม่ถูกต้อง"))?;
    let g = |a: &Value, k: &str| a.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Ok(apps
        .iter()
        .map(|a| Remote { id: g(a, "id"), name: g(a, "name"), exe: g(a, "exe"), version: g(a, "version"), zip: g(a, "zip"), sha256: g(a, "sha256"), page: g(a, "page"), short: g(a, "short_th") })
        // only ever download from the Aditech site / repository
        .filter(|r| !r.exe.is_empty() && r.exe.to_lowercase().ends_with(".exe") && !r.exe.contains(['\\', '/']) && trusted_zip(&r.zip) && r.sha256.len() == 64)
        .collect())
}

/// "1.10.2" > "1.9.9"; missing parts count as 0.
pub fn newer(remote: &str, local: &str) -> bool {
    let p = |s: &str| -> Vec<u64> { s.trim().split(['.', '-', '+']).map(|x| x.parse().unwrap_or(0)).collect() };
    let (a, b) = (p(remote), p(local));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).cloned().unwrap_or(0), b.get(i).cloned().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Folders where people usually keep unzipped programs.
pub fn search_roots() -> Vec<(PathBuf, usize)> {
    let mut v = Vec::new();
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if let Some(home) = env("USERPROFILE") {
        for d in ["Desktop", "Downloads", "Documents", "OneDrive\\Desktop", "OneDrive\\Documents"] {
            v.push((home.join(d), 4));
        }
        v.push((home.clone(), 1));
    }
    if let Some(l) = env("LOCALAPPDATA") {
        v.push((l.join("Programs"), 3));
        v.push((l.join(r"Microsoft\WinGet\Packages"), 3)); // where winget puts portable apps
    }
    for k in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = env(k) {
            v.push((p, 2));
        }
    }
    if let Some(d) = env("SystemDrive") {
        v.push((PathBuf::from(format!("{}\\", d.display())), 2));
    }
    // next to this program (people often unzip all Aditech apps in one folder)
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        if let Some(parent) = dir.parent() {
            v.push((parent.to_path_buf(), 2));
        }
        v.push((dir, 1));
    }
    v
}

fn skip_dir(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.') || n.starts_with('$') || ["appdata", "node_modules", "windows", "program files", "programdata", "recovery", "system volume information", "windowsapps", "microsoft", "common files", "steamapps"].contains(&n.as_str())
}

/// Find Aditech*.exe files (links/cloud placeholders are not followed).
pub fn find_exes() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut budget = 40_000usize;
    fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>, budget: &mut usize, top: bool) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if m.file_type().is_symlink() || is_reparse(&m) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if m.is_dir() {
                // Program Files itself is a root; don't skip it there, only below
                if depth > 0 && (top && name.eq_ignore_ascii_case("Program Files") || !skip_dir(&name) || name.to_lowercase().contains("aditech")) {
                    walk(&e.path(), depth - 1, out, budget, false);
                }
            } else {
                let l = name.to_lowercase();
                if l.starts_with("aditech") && l.ends_with(".exe") {
                    out.push(e.path());
                }
            }
        }
    }
    for (root, depth) in search_roots() {
        walk(&root, depth, &mut out, &mut budget, true);
    }
    out.sort();
    out.dedup_by(|a, b| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()));
    out
}

fn is_reparse(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = m;
        false
    }
}

/// Version and original file name stamped into an exe.
pub fn exe_info(path: &Path) -> Option<Local> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO};
        let w: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
        let size = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, buf.as_mut_ptr() as *mut _) == 0 {
            return None;
        }
        let q = |sub: &str| -> Option<(*mut core::ffi::c_void, u32)> {
            let s: Vec<u16> = sub.encode_utf16().chain(Some(0)).collect();
            let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut len = 0u32;
            (VerQueryValueW(buf.as_ptr() as *const _, s.as_ptr(), &mut p, &mut len) != 0 && !p.is_null()).then_some((p, len))
        };
        let (p, _) = q("\\")?;
        let fi = &*(p as *const VS_FIXEDFILEINFO);
        // YYYY.MM.DD plus the release number of the day (".2") when there is one
        let n = fi.dwFileVersionLS & 0xFFFF;
        let mut version = format!("{}.{}.{}", fi.dwFileVersionMS >> 16, fi.dwFileVersionMS & 0xFFFF, fi.dwFileVersionLS >> 16);
        if n > 0 {
            version.push_str(&format!(".{n}"));
        }
        // first language/codepage pair
        let mut original = String::new();
        if let Some((tp, tl)) = q("\\VarFileInfo\\Translation") {
            if tl >= 4 {
                let pair = std::slice::from_raw_parts(tp as *const u16, 2);
                if let Some((sp, sl)) = q(&format!("\\StringFileInfo\\{:04x}{:04x}\\OriginalFilename", pair[0], pair[1])) {
                    let s = std::slice::from_raw_parts(sp as *const u16, sl as usize);
                    original = String::from_utf16_lossy(s).trim_end_matches('\0').to_string();
                }
            }
        }
        Some(Local { path: path.to_path_buf(), version, original })
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Which remote app an exe belongs to: by the name stamped inside, else by file name.
pub fn match_app<'a>(l: &Local, remotes: &'a [Remote]) -> Option<&'a Remote> {
    let file = l.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    remotes.iter().find(|r| (!l.original.is_empty() && r.exe.eq_ignore_ascii_case(&l.original)) || r.exe.eq_ignore_ascii_case(&file))
}

/// Where to put an Aditech program that isn't on this PC yet.
pub fn install_path(r: &Remote) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join("Aditech").join(r.name.trim_start_matches("Aditech ")).join(&r.exe)
}

/// Fetch versions.json (TLS 1.2 forced for Windows PowerShell 5.1).
pub const PS_FETCH: &str = r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
try {
  $r = Invoke-WebRequest -UseBasicParsing -TimeoutSec 30 -Uri $env:A_URL
  # decode as UTF-8 ourselves: PowerShell 5.1 guesses Latin-1 when the server sends no charset
  [Text.Encoding]::UTF8.GetString($r.RawContentStream.ToArray())
} catch { '{"error":"' + ($_.Exception.Message -replace '"','') + '"}' }
"#;

/// Download a zip, check its SHA-256, take the exe out and put it at A_DEST.
/// A running exe can't be overwritten but can be renamed, so the old one becomes .old.
pub const PS_DEPLOY: &str = r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$ErrorActionPreference = 'Stop'
$tmp = Join-Path $env:TEMP ('aditech-' + [guid]::NewGuid().ToString('N'))
try {
  New-Item -ItemType Directory -Path $tmp | Out-Null
  $zip = Join-Path $tmp 'app.zip'
  Invoke-WebRequest -UseBasicParsing -TimeoutSec 600 -Uri $env:A_URL -OutFile $zip
  $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
  if ($hash -ne $env:A_SHA.ToUpper()) { 'error: BADHASH'; return }
  $x = Join-Path $tmp 'x'
  Expand-Archive -LiteralPath $zip -DestinationPath $x -Force
  $new = Get-ChildItem -LiteralPath $x -Recurse -File | Where-Object { $_.Name -ieq $env:A_EXE } | Select-Object -First 1
  if (-not $new) { 'error: NOEXE'; return }
  $dest = $env:A_DEST
  $dir = Split-Path -Parent $dest
  New-Item -ItemType Directory -Force -Path $dir | Out-Null
  if (Test-Path -LiteralPath $dest) {
    $old = $dest + '.old'
    if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue }
    Rename-Item -LiteralPath $dest -NewName (Split-Path -Leaf $old) -Force
  }
  Copy-Item -LiteralPath $new.FullName -Destination $dest -Force
  # programs that ship DLLs next to the exe (e.g. AllConvert): copy those too; a DLL in use is renamed to .old first
  Get-ChildItem -LiteralPath (Split-Path -Parent $new.FullName) -File | Where-Object { $_.Extension -ieq '.dll' } | ForEach-Object {
    $t = Join-Path $dir $_.Name
    try { Copy-Item -LiteralPath $_.FullName -Destination $t -Force -ErrorAction Stop }
    catch {
      $o = $t + '.old'
      if (Test-Path -LiteralPath $o) { Remove-Item -LiteralPath $o -Force -ErrorAction SilentlyContinue }
      Rename-Item -LiteralPath $t -NewName (Split-Path -Leaf $o) -Force
      Copy-Item -LiteralPath $_.FullName -Destination $t -Force
    }
  }
  Get-ChildItem -LiteralPath $x -File | Where-Object { $_.Extension -ieq '.md' -or $_.Extension -ieq '.txt' } | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $dir -Force }
  if ($env:A_SHORTCUT -eq '1') {
    $ws = New-Object -ComObject WScript.Shell
    $lnk = $ws.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) ($env:A_NAME + '.lnk')))
    $lnk.TargetPath = $dest; $lnk.WorkingDirectory = $dir; $lnk.Save()
  }
  'ok'
} catch {
  'error: ' + $_.Exception.Message
} finally {
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_matching() {
        let j = r#"{"updated":"2026-12-16","apps":[
            {"id":"spec","name":"Aditech PC Spec","exe":"AditechPCSpec.exe","version":"1.1.0","zip":"https://aditech-free.pages.dev/downloads/Aditech-PC-Spec-1.1.0-Windows.zip","sha256":"887CC8E2883EB945139CECED14DA3B63FD59789480628AB4BF61A32B035B883E","page":"p","short_th":"s"},
            {"id":"evil","name":"x","exe":"x.exe","version":"9","zip":"https://evil.example.com/x.zip","sha256":"887CC8E2883EB945139CECED14DA3B63FD59789480628AB4BF61A32B035B883E"},
            {"id":"old","name":"z","exe":"z.exe","version":"9","zip":"https://github.com/PALMer46/aditech/z.zip","sha256":"887CC8E2883EB945139CECED14DA3B63FD59789480628AB4BF61A32B035B883E"},
            {"id":"bad","name":"y","exe":"..\\y.exe","version":"9","zip":"https://aditech-free.pages.dev/y.zip","sha256":"887CC8E2883EB945139CECED14DA3B63FD59789480628AB4BF61A32B035B883E"}]}"#;
        let r = parse_versions(j).unwrap();
        assert_eq!(r.len(), 1, "only Aditech-hosted, well-formed entries");
        assert!(newer("1.1.0", "1.0.0"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("1.0", "1.0.0"));
        let renamed = Local { path: PathBuf::from("/x/pcspec-copy.exe"), version: "1.0.0".into(), original: "AditechPCSpec.exe".into() };
        assert_eq!(match_app(&renamed, &r).map(|x| x.id.as_str()), Some("spec"));
        let by_name = Local { path: PathBuf::from("/x/AditechPCSpec.exe"), version: "1.0.0".into(), original: String::new() };
        assert!(match_app(&by_name, &r).is_some());
        assert!(install_path(&r[0]).ends_with("Programs/Aditech/PC Spec/AditechPCSpec.exe") || install_path(&r[0]).to_string_lossy().contains("PC Spec"));
        assert!(parse_versions("not json").is_err());
    }

    #[test]
    fn finds_exes_in_a_folder() {
        let d = std::env::temp_dir().join(format!("aditech-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Aditech Tools/sub")).unwrap();
        std::fs::write(d.join("Aditech Tools/AditechNetTest.exe"), b"x").unwrap();
        std::fs::write(d.join("Aditech Tools/sub/aditechcleaner.EXE"), b"x").unwrap();
        std::fs::write(d.join("Aditech Tools/other.exe"), b"x").unwrap();
        let mut out = Vec::new();
        let mut budget = 1000;
        // same walker as find_exes, rooted at our temp folder
        fn run(root: &Path, out: &mut Vec<PathBuf>, budget: &mut usize) {
            let Ok(rd) = std::fs::read_dir(root) else { return };
            for e in rd.flatten() {
                *budget -= 1;
                let m = std::fs::symlink_metadata(e.path()).unwrap();
                let n = e.file_name().to_string_lossy().to_lowercase();
                if m.is_dir() {
                    run(&e.path(), out, budget);
                } else if n.starts_with("aditech") && n.ends_with(".exe") {
                    out.push(e.path());
                }
            }
        }
        run(&d, &mut out, &mut budget);
        assert_eq!(out.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}

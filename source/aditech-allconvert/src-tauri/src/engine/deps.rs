//! Finds the external engines (FFmpeg, 7-Zip, Tesseract, LibreOffice, ImageMagick) and their versions.
//! Search order: path set in Settings -> the app's own engines folder -> PATH -> usual install folders.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub id: String,
    pub name: String,
    pub found: bool,
    pub path: String,
    pub version: String,
    /// where it was found: "settings" | "bundled" | "path" | "system" | ""
    pub source: String,
    pub homepage: String,
    pub license: String,
    /// which tool groups need it
    pub used_by: Vec<String>,
}

pub struct EngineDef {
    pub id: &'static str,
    pub name: &'static str,
    pub exe: &'static str,
    pub version_args: &'static [&'static str],
    pub homepage: &'static str,
    pub license: &'static str,
    pub used_by: &'static [&'static str],
    /// folders (Windows) where installers usually put the program; `*` matches one folder level
    pub windows_dirs: &'static [&'static str],
}

pub const ENGINES: &[EngineDef] = &[
    EngineDef { id: "ffmpeg", name: "FFmpeg", exe: "ffmpeg", version_args: &["-hide_banner", "-version"], homepage: "https://ffmpeg.org/download.html", license: "LGPL / GPL", used_by: &["audio", "video"], windows_dirs: &[r"C:\ffmpeg\bin", r"C:\Program Files\ffmpeg\bin"] },
    EngineDef { id: "ffprobe", name: "FFprobe", exe: "ffprobe", version_args: &["-hide_banner", "-version"], homepage: "https://ffmpeg.org/download.html", license: "LGPL / GPL", used_by: &["audio", "video"], windows_dirs: &[r"C:\ffmpeg\bin", r"C:\Program Files\ffmpeg\bin"] },
    EngineDef { id: "tesseract", name: "Tesseract OCR", exe: "tesseract", version_args: &["--version"], homepage: "https://github.com/UB-Mannheim/tesseract/wiki", license: "Apache-2.0", used_by: &["document"], windows_dirs: &[r"C:\Program Files\Tesseract-OCR", r"C:\Program Files (x86)\Tesseract-OCR"] },
    EngineDef { id: "libreoffice", name: "LibreOffice", exe: "soffice", version_args: &["--version"], homepage: "https://www.libreoffice.org/download/download-libreoffice/", license: "MPL-2.0", used_by: &["document"], windows_dirs: &[r"C:\Program Files\LibreOffice\program", r"C:\Program Files (x86)\LibreOffice\program"] },
    EngineDef { id: "imagemagick", name: "ImageMagick", exe: "magick", version_args: &["-version"], homepage: "https://imagemagick.org/script/download.php#windows", license: "ImageMagick License", used_by: &["image"], windows_dirs: &[r"C:\Program Files\ImageMagick-*"] },
    EngineDef { id: "blender", name: "Blender", exe: "blender", version_args: &["--version"], homepage: "https://www.blender.org/download/", license: "GPL", used_by: &["3d"], windows_dirs: &[r"C:\Program Files\Blender Foundation\Blender*"] },
];

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// Expands one `*` folder level (e.g. `C:\Program Files\ImageMagick-*`), newest name last.
fn expand(pattern: &str) -> Vec<PathBuf> {
    let p = Path::new(pattern);
    let Some(name) = p.file_name().and_then(|n| n.to_str()) else { return vec![] };
    if !name.contains('*') {
        return vec![p.to_path_buf()];
    }
    let prefix = name.split('*').next().unwrap_or("");
    let Some(parent) = p.parent() else { return vec![] };
    let mut v: Vec<PathBuf> = std::fs::read_dir(parent)
        .map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(prefix)).map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Looks for `name` up to `depth` folders below `dir`.
fn find_exe(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let p = dir.join(name);
    if p.is_file() {
        return Some(p);
    }
    if depth == 0 {
        return None;
    }
    std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).find_map(|e| find_exe(&e.path(), name, depth - 1))
}

/// Runs `exe args`, returns the first useful line of output; gives up after `timeout`.
pub fn run_version(exe: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(120).collect())
}

/// Keeps console windows of helper programs from flashing up on Windows.
pub fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Where the engine's program is, without running it (fast; used before every job).
pub fn find_path(def: &EngineDef, override_path: Option<&str>, bundled_root: &Path) -> Option<(PathBuf, &'static str)> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(p) = override_path.filter(|p| !p.trim().is_empty()) {
        let p = PathBuf::from(p.trim());
        // a folder is fine too: look for the exe inside
        let p = if p.is_dir() { p.join(exe_name(def.exe)) } else { p };
        candidates.push((p, "settings"));
    }
    for sub in [def.id, ""] {
        let d = if sub.is_empty() { bundled_root.to_path_buf() } else { bundled_root.join(sub) };
        candidates.push((d.join(exe_name(def.exe)), "bundled"));
        candidates.push((d.join("bin").join(exe_name(def.exe)), "bundled"));
    }
    if let Ok(p) = which::which(def.exe) {
        candidates.push((p, "path"));
    }
    if cfg!(windows) {
        // installed with winget (Download button): a link in WinGet\Links, or the package folder
        if let Some(local) = dirs::data_local_dir() {
            let wg = local.join("Microsoft").join("WinGet");
            candidates.push((wg.join("Links").join(exe_name(def.exe)), "system"));
            if let Some(id) = crate::engine::install::winget_id(def.id) {
                if let Ok(rd) = std::fs::read_dir(wg.join("Packages")) {
                    for e in rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{id}_"))) {
                        if let Some(p) = find_exe(&e.path(), &exe_name(def.exe), 4) {
                            candidates.push((p, "system"));
                        }
                    }
                }
            }
        }
        for pat in def.windows_dirs {
            for d in expand(pat).into_iter().rev() {
                candidates.push((d.join(exe_name(def.exe)), "system"));
            }
        }
    }
    candidates.into_iter().find(|(p, _)| p.is_file())
}

pub fn def(id: &str) -> Option<&'static EngineDef> {
    ENGINES.iter().find(|d| d.id == id)
}

/// Looks for one engine and asks it for its version. `override_path` comes from Settings.
pub fn locate(def: &EngineDef, override_path: Option<&str>, bundled_root: &Path) -> EngineStatus {
    match find_path(def, override_path, bundled_root) {
        Some((p, source)) => {
            let version = run_version(&p, def.version_args, Duration::from_secs(8)).unwrap_or_default();
            status(def, true, p.display().to_string(), version, source)
        }
        None => status(def, false, String::new(), String::new(), ""),
    }
}

fn status(def: &EngineDef, found: bool, path: String, version: String, source: &str) -> EngineStatus {
    EngineStatus {
        id: def.id.into(),
        name: def.name.into(),
        found,
        path,
        version,
        source: source.into(),
        homepage: def.homepage.into(),
        license: def.license.into(),
        used_by: def.used_by.iter().map(|s| s.to_string()).collect(),
    }
}

pub fn locate_all(overrides: &dyn Fn(&str) -> Option<String>, bundled_root: &Path) -> Vec<EngineStatus> {
    // probe in parallel: LibreOffice can take a few seconds to answer
    std::thread::scope(|s| {
        let hs: Vec<_> = ENGINES
            .iter()
            .map(|d| {
                let o = overrides(d.id);
                s.spawn(move || locate(d, o.as_deref(), bundled_root))
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("probe")).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_engine_is_reported_not_faked() {
        let def = EngineDef { id: "nope", name: "Nope", exe: "definitely-not-installed-xyz", version_args: &["--version"], homepage: "", license: "", used_by: &[], windows_dirs: &[] };
        let d = tempfile::tempdir().unwrap();
        let s = locate(&def, None, d.path());
        assert!(!s.found);
        assert!(s.path.is_empty() && s.version.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn finds_bundled_engine_and_reads_version() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("fake").join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("fake-engine-xyz");
        std::fs::write(&exe, "#!/bin/sh\necho 'fake-engine version 9.1'\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let def = EngineDef { id: "fake", name: "Fake", exe: "fake-engine-xyz", version_args: &["--version"], homepage: "", license: "", used_by: &[], windows_dirs: &[] };
        let s = locate(&def, None, d.path());
        assert!(s.found, "{s:?}");
        assert_eq!(s.source, "bundled");
        assert_eq!(s.version, "fake-engine version 9.1");
        // explicit setting wins
        let s2 = locate(&def, Some(dir.to_str().unwrap()), Path::new("/nonexistent"));
        assert_eq!(s2.source, "settings");
    }

    #[test]
    fn version_probe_times_out() {
        if cfg!(unix) && Path::new("/bin/sleep").exists() {
            let t = Instant::now();
            assert!(run_version(Path::new("/bin/sleep"), &["5"], Duration::from_millis(200)).is_none());
            assert!(t.elapsed() < Duration::from_secs(2));
        }
    }
}

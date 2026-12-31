//! The file-deleting engine. Small on purpose, with several independent safety nets:
//!
//! 1. Only folders we name in items.rs are ever touched, and a guard refuses shallow
//!    or important folders (drive roots, C:\Windows, the user profile, System32 …)
//!    even if a mistake slipped into the list.
//! 2. Symbolic links and junctions are never followed or deleted through, so a link
//!    inside Temp can't lead us into another folder.
//! 3. The folder we were pointed at is never removed itself, only what's inside.
//! 4. Files in use are skipped (Windows refuses), never forced.
//! 5. Optional age and name filters (e.g. Temp files older than 1 day only).

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// only files last modified at least this long ago
    pub min_age_hours: u64,
    /// only these extensions (lower case, no dot); empty = any
    pub exts: Vec<&'static str>,
    /// only names starting with this (case-insensitive)
    pub prefix: Option<&'static str>,
    /// only these exact file names, directly in the root (no recursion)
    pub names: Vec<&'static str>,
    /// go into sub-folders
    pub recursive: bool,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub root: PathBuf,
    pub filter: Filter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub files: u64,
    pub bytes: u64,
    /// files that matched but couldn't be deleted (in use / no permission)
    pub skipped: u64,
}

impl std::ops::AddAssign for Stats {
    fn add_assign(&mut self, o: Stats) {
        self.files += o.files;
        self.bytes += o.bytes;
        self.skipped += o.skipped;
    }
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Folders that must never be emptied, whatever the item list says.
fn protected() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for k in ["SystemRoot", "windir", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)", "PUBLIC", "HOME"] {
        if let Some(p) = std::env::var_os(k) {
            let p = PathBuf::from(p);
            v.push(p.join("System32"));
            v.push(p.join("Desktop"));
            v.push(p.join("Documents"));
            v.push(p.join("Downloads"));
            v.push(p.join("Pictures"));
            v.push(p.join("Videos"));
            v.push(p.join("Music"));
            v.push(p);
        }
    }
    v
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Is it acceptable to empty this folder?
pub fn guard_ok(t: &Target) -> bool {
    let root = &t.root;
    if root.as_os_str().is_empty() || !root.is_absolute() {
        return false;
    }
    if root.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return false;
    }
    // exact-name deletes in a single folder (e.g. C:\Windows\MEMORY.DMP) are fine anywhere
    if !t.filter.names.is_empty() && !t.filter.recursive {
        return true;
    }
    let depth = root.components().filter(|c| matches!(c, Component::Normal(_))).count();
    if depth < 2 {
        return false; // C:\ or C:\Windows
    }
    let r = norm(root);
    !protected().iter().any(|p| norm(p) == r)
}

fn matches(f: &Filter, name: &str, meta: &std::fs::Metadata, now: SystemTime) -> bool {
    let lower = name.to_lowercase();
    if !f.names.is_empty() && !f.names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return false;
    }
    if let Some(p) = f.prefix {
        if !lower.starts_with(&p.to_lowercase()) {
            return false;
        }
    }
    if !f.exts.is_empty() {
        let ext = lower.rsplit_once('.').map(|x| x.1).unwrap_or("");
        if !f.exts.contains(&ext) {
            return false;
        }
    }
    if f.min_age_hours > 0 {
        let modified = meta.modified().unwrap_or(now);
        if now.duration_since(modified).unwrap_or(Duration::ZERO) < Duration::from_secs(f.min_age_hours * 3600) {
            return false;
        }
    }
    true
}

fn remove_file(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(_) => {
            // read-only files (common in Temp) need the flag cleared first
            if let Ok(meta) = std::fs::metadata(path) {
                let mut perm = meta.permissions();
                if perm.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    if std::fs::set_permissions(path, perm).is_ok() {
                        return std::fs::remove_file(path).is_ok();
                    }
                }
            }
            false
        }
    }
}

/// Measure (delete = false) or delete (delete = true) the matching files.
pub fn run(t: &Target, delete: bool, stop: &AtomicBool) -> Stats {
    let mut st = Stats::default();
    if !guard_ok(t) {
        return st;
    }
    // the root itself must be a real folder, not a link
    match std::fs::symlink_metadata(&t.root) {
        Ok(m) if m.is_dir() && !is_link(&m) => {}
        _ => return st,
    }
    walk(&t.root, &t.filter, delete, stop, &mut st, 0, SystemTime::now());
    st
}

fn walk(dir: &Path, f: &Filter, delete: bool, stop: &AtomicBool, st: &mut Stats, depth: usize, now: SystemTime) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let path = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if is_link(&meta) {
            continue; // never follow or delete through links / junctions
        }
        if meta.is_dir() {
            if f.recursive && f.names.is_empty() && depth < 64 {
                walk(&path, f, delete, stop, st, depth + 1, now);
                if delete {
                    let _ = std::fs::remove_dir(&path); // only succeeds when empty
                }
            }
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if !matches(f, &name, &meta, now) {
            continue;
        }
        if delete {
            if remove_file(&path) {
                st.files += 1;
                st.bytes += meta.len();
            } else {
                st.skipped += 1;
            }
        } else {
            st.files += 1;
            st.bytes += meta.len();
        }
    }
}

/// Total size of a folder (for "how big is it" displays), links not followed.
pub fn dir_size(root: &Path, stop: &AtomicBool) -> u64 {
    fn go(d: &Path, stop: &AtomicBool, depth: usize) -> u64 {
        let Ok(rd) = std::fs::read_dir(d) else { return 0 };
        let mut n = 0;
        for e in rd.flatten() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if is_link(&m) {
                continue;
            }
            if m.is_dir() {
                if depth < 64 {
                    n += go(&e.path(), stop, depth + 1);
                }
            } else {
                n += m.len();
            }
        }
        n
    }
    go(root, stop, 0)
}

/// Largest files under `root` (links not followed, folders named in `skip_dirs` skipped).
pub fn largest_files(root: &Path, min_bytes: u64, skip_dirs: &[&str], limit: usize, stop: &AtomicBool) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    fn go(d: &Path, min: u64, skip: &[&str], out: &mut Vec<(PathBuf, u64, SystemTime)>, stop: &AtomicBool, depth: usize) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            if is_link(&m) {
                continue;
            }
            if m.is_dir() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if depth < 40 && !skip.iter().any(|s| s.eq_ignore_ascii_case(&name)) && !name.starts_with('.') {
                    go(&p, min, skip, out, stop, depth + 1);
                }
            } else if m.len() >= min {
                out.push((p, m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    go(root, min_bytes, skip_dirs, &mut out, stop, 0);
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out.truncate(limit);
    out
}

pub fn fmt_bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1_073_741_824.0)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1_048_576.0)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1024.0)
    } else if b > 0.0 {
        format!("{b:.0} B")
    } else {
        "0".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("aditech-clean-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn deletes_contents_but_not_root_and_skips_links() {
        let root = tmp("a");
        let keep = tmp("keep"); // outside folder reachable only through a link
        fs::write(keep.join("precious.txt"), b"do not delete").unwrap();
        fs::create_dir_all(root.join("sub/deeper")).unwrap();
        fs::write(root.join("x.tmp"), vec![0u8; 1000]).unwrap();
        fs::write(root.join("sub/y.log"), vec![0u8; 500]).unwrap();
        fs::write(root.join("sub/deeper/z.bin"), vec![0u8; 250]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&keep, root.join("link-to-keep")).unwrap();
        let stop = AtomicBool::new(false);
        let t = Target { root: root.clone(), filter: Filter { recursive: true, ..Default::default() } };
        let scan = run(&t, false, &stop);
        assert_eq!((scan.files, scan.bytes), (3, 1750));
        let del = run(&t, true, &stop);
        assert_eq!((del.files, del.bytes, del.skipped), (3, 1750, 0));
        assert!(root.exists(), "root must stay");
        assert!(!root.join("sub").exists(), "empty sub-folders removed");
        assert!(keep.join("precious.txt").exists(), "never follow links");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&keep);
    }

    #[test]
    fn filters_work() {
        let root = tmp("b");
        fs::write(root.join("a.log"), b"1").unwrap();
        fs::write(root.join("b.txt"), b"22").unwrap();
        fs::write(root.join("thumbcache_32.db"), b"333").unwrap();
        fs::write(root.join("iconcache_32.db"), b"4444").unwrap();
        let stop = AtomicBool::new(false);
        let logs = Target { root: root.clone(), filter: Filter { exts: vec!["log"], ..Default::default() } };
        assert_eq!(run(&logs, false, &stop).bytes, 1);
        let thumbs = Target { root: root.clone(), filter: Filter { prefix: Some("thumbcache_"), ..Default::default() } };
        assert_eq!(run(&thumbs, false, &stop).bytes, 3);
        let named = Target { root: root.clone(), filter: Filter { names: vec!["B.TXT"], ..Default::default() } };
        assert_eq!(run(&named, false, &stop).bytes, 2);
        // everything is newer than 1 hour -> age filter matches nothing
        let old = Target { root: root.clone(), filter: Filter { min_age_hours: 1, ..Default::default() } };
        assert_eq!(run(&old, false, &stop).files, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn guard_refuses_dangerous_roots() {
        let any = Filter { recursive: true, ..Default::default() };
        for p in ["/", "/home", "relative/path", "/tmp/../etc"] {
            assert!(!guard_ok(&Target { root: PathBuf::from(p), filter: any.clone() }), "{p}");
        }
        if let Some(h) = std::env::var_os("HOME") {
            assert!(!guard_ok(&Target { root: PathBuf::from(h), filter: any.clone() }));
        }
        assert!(guard_ok(&Target { root: std::env::temp_dir().join("x"), filter: any.clone() }));
        // exact-name delete in a shallow folder is allowed (MEMORY.DMP case)
        assert!(guard_ok(&Target { root: PathBuf::from("/windows"), filter: Filter { names: vec!["MEMORY.DMP"], ..Default::default() } }));
        assert_eq!(fmt_bytes(1_610_612_736), "1.50 GB");
    }
}

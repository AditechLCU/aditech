//! The parts that need no Windows: reading versions.json and the zip, and changing files.
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

/// Another address can be built in to try updates without the real website.
pub const LIST: &str = match option_env!("ADITECH_UPDATE_URL") { Some(u) => u, None => "https://aditech-free.pages.dev/versions.json" };
const HOSTS: [&str; 2] = ["https://aditech-free.pages.dev/", "https://github.com/AditechLCU/aditech/"];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct New { pub version: String, pub zip: String, pub sha256: String, pub exe: String, pub page: String }

/// The entry of one program; only addresses of the Aditech website and repository count.
pub fn find(json: &str, id: &str) -> Option<New> {
    let v: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let a = v.get("apps")?.as_array()?.iter().find(|a| a["id"] == id)?;
    let g = |k: &str| a[k].as_str().unwrap_or("").to_string();
    let n = New { version: g("version"), zip: g("zip"), sha256: g("sha256").to_lowercase(), exe: g("exe"), page: g("page") };
    let test = option_env!("ADITECH_UPDATE_URL").and_then(|u| u.rsplit_once('/')).is_some_and(|b| n.zip.starts_with(b.0));
    let ok = (test || HOSTS.iter().any(|h| n.zip.starts_with(h))) && n.sha256.len() == 64 && n.exe.to_lowercase().ends_with(".exe") && !n.exe.contains(['/', '\\']);
    (ok && !n.version.is_empty()).then_some(n)
}

/// "2026.12.31.2" > "2026.12.31"; parts are numbers, a missing one is 0.
pub fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| { let mut v: Vec<u64> = s.trim().split('.').map(|x| x.parse().unwrap_or(0)).collect(); v.resize(6, 0); v };
    p(a) > p(b)
}

struct Entry { name: String, packed: bool, len: u64, size: u64, at: u64, crc: u32 }
fn bad(s: &str) -> std::io::Error { std::io::Error::new(std::io::ErrorKind::InvalidData, s) }
fn le(b: &[u8], i: usize, n: usize) -> u64 { b[i..i + n].iter().rev().fold(0, |a, x| a << 8 | *x as u64) }

fn entries(f: &mut fs::File) -> std::io::Result<Vec<Entry>> {
    let end = f.seek(SeekFrom::End(0))?;
    let tail = end.min(66_000);
    f.seek(SeekFrom::Start(end - tail))?;
    let mut b = vec![0; tail as usize];
    f.read_exact(&mut b)?;
    let e = (0..b.len().saturating_sub(21)).rev().find(|i| b[*i..].starts_with(b"PK\x05\x06")).ok_or_else(|| bad("zip"))?;
    let (n, len, at) = (le(&b, e + 10, 2), le(&b, e + 12, 4), le(&b, e + 16, 4));
    if at + len > end { return Err(bad("zip")); }
    f.seek(SeekFrom::Start(at))?;
    let mut c = vec![0; len as usize];
    f.read_exact(&mut c)?;
    let (mut i, mut out) = (0, vec![]);
    for _ in 0..n {
        if c.len() < i + 46 || !c[i..].starts_with(b"PK\x01\x02") { return Err(bad("zip")); }
        let (nl, xl, cl) = (le(&c, i + 28, 2) as usize, le(&c, i + 30, 2) as usize, le(&c, i + 32, 2) as usize);
        let name = String::from_utf8(c.get(i + 46..i + 46 + nl).ok_or_else(|| bad("zip"))?.to_vec()).map_err(|_| bad("zip name"))?.replace('\\', "/");
        out.push(Entry { name, packed: le(&c, i + 10, 2) == 8, crc: le(&c, i + 16, 4) as u32, len: le(&c, i + 20, 4), size: le(&c, i + 24, 4), at: le(&c, i + 42, 4) });
        i += 46 + nl + xl + cl;
    }
    Ok(out)
}
fn unpack(f: &mut fs::File, e: &Entry) -> std::io::Result<Vec<u8>> {
    let mut h = [0; 30];
    f.seek(SeekFrom::Start(e.at))?;
    f.read_exact(&mut h)?;
    f.seek(SeekFrom::Current((le(&h, 26, 2) + le(&h, 28, 2)) as i64))?;
    let mut b = vec![0; e.len as usize];
    f.read_exact(&mut b)?;
    if e.packed { b = miniz_oxide::inflate::decompress_to_vec_with_limit(&b, e.size as usize).map_err(|_| bad("zip data"))?; }
    if b.len() as u64 != e.size || crc(&b) != e.crc { return Err(bad("zip data")); }
    Ok(b)
}
fn crc(b: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })));
    !b.iter().fold(!0, |c, x| t[(c as u8 ^ x) as usize] ^ (c >> 8))
}

pub const OLD: &str = "aditech-old";
const FRESH: &str = "aditech-new";
fn with(p: &Path, end: &str) -> PathBuf { let mut s = p.as_os_str().to_owned(); s.push("."); s.push(end); s.into() }

/// Puts the files of the package next to the running program. The program's own file keeps the name the user
/// gave it. If the exe was taken out of its folder, only the exe and its libraries are written, so nothing
/// is strewn over the desktop. Returns the old files, which can go once the program has ended.
pub fn put(zip: &Path, exe_in_zip: &str, exe: &Path) -> std::io::Result<Vec<PathBuf>> {
    let dir = exe.parent().ok_or_else(|| bad("folder"))?;
    let mut f = fs::File::open(zip)?;
    let all = entries(&mut f)?;
    let whole = fs::read(dir.join("README.md")).is_ok_and(|b| String::from_utf8_lossy(&b).contains("Aditech"));
    let mut todo = vec![];
    for e in &all {
        if e.name.ends_with('/') { continue; }
        let rel = Path::new(&e.name);
        if e.name.contains(':') || !rel.components().all(|c| matches!(c, Component::Normal(_))) { return Err(bad("zip name")); }
        if e.name.eq_ignore_ascii_case(exe_in_zip) { todo.push((e, exe.to_path_buf())); }
        else if whole || e.name.to_lowercase().ends_with(".dll") { todo.push((e, dir.join(rel))); }
    }
    if !todo.iter().any(|t| t.1 == exe) { return Err(bad("no program in the package")); }
    // write everything first, then change names, so a full disk or a broken package changes nothing
    let mut fresh = vec![];
    let wrote = (|| {
        for (e, to) in &todo {
            let b = unpack(&mut f, e)?;
            if to != exe && fs::read(to).is_ok_and(|x| x == b) { continue; }
            if let Some(p) = to.parent() { fs::create_dir_all(p)?; }
            let n = with(to, FRESH);
            fresh.push((n.clone(), to.clone()));
            fs::write(&n, b)?;
        }
        Ok::<_, std::io::Error>(())
    })();
    let mut moved: Vec<(PathBuf, Option<PathBuf>)> = vec![];
    let done = wrote.and_then(|_| {
        for (n, to) in &fresh {
            let old = if to.exists() { let o = free(to); fs::rename(to, &o)?; Some(o) } else { None };
            moved.push((to.clone(), old));
            fs::rename(n, to)?;
        }
        Ok(())
    });
    if let Err(e) = done {
        for (n, _) in &fresh { let _ = fs::remove_file(n); }
        for (to, old) in moved.iter().rev() {
            let _ = fs::remove_file(to);
            if let Some(o) = old { let _ = fs::rename(o, to); }
        }
        return Err(e);
    }
    Ok(moved.into_iter().filter_map(|m| m.1).collect())
}
/// A name for the old file; one from an earlier update may still be in use.
fn free(p: &Path) -> PathBuf {
    let first = with(p, OLD);
    if !first.exists() || fs::remove_file(&first).is_ok() { return first; }
    (2..).map(|i| with(p, &format!("{i}.{OLD}"))).find(|x| !x.exists()).unwrap()
}

/// `key=value` lines shared by all Aditech programs.
pub struct Notes(pub PathBuf);
impl Notes {
    pub fn get(&self, k: &str) -> Option<String> { fs::read_to_string(&self.0).ok()?.lines().find_map(|l| Some(l.strip_prefix(k)?.strip_prefix('=')?.to_string())) }
    pub fn set(&self, k: &str, v: &str) {
        let mut s: String = fs::read_to_string(&self.0).unwrap_or_default().lines().filter(|l| !l.strip_prefix(k).is_some_and(|r| r.starts_with('='))).map(|l| format!("{l}\n")).collect();
        s += &format!("{k}={v}\n");
        if let Some(p) = self.0.parent() { let _ = fs::create_dir_all(p); }
        let _ = fs::write(&self.0, s);
    }
}
/// Deletes what is left of earlier updates and returns what could not go yet.
pub fn sweep(list: &str) -> String { list.split('|').filter(|p| p.ends_with(OLD) && Path::new(p).exists() && fs::remove_file(p).is_err()).collect::<Vec<_>>().join("|") }

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    fn pack(d: &Path, files: &[(&str, &str)]) -> PathBuf {
        let s = d.join("src"); let _ = fs::remove_dir_all(&s); fs::create_dir_all(&s).unwrap();
        for (n, b) in files { let p = s.join(n); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, b.repeat(50)).unwrap(); }
        let z = d.join("p.zip"); let _ = fs::remove_file(&z);
        assert!(Command::new("zip").args(["-qr", z.to_str().unwrap(), "."]).current_dir(&s).status().unwrap().success());
        z
    }
    fn room(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("aditech-update-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(d.join("app")).unwrap(); d }
    #[test]
    fn versions() {
        assert!(newer("2026.12.31.2", "2026.12.31") && newer("2027.1.1", "2026.12.31") && !newer("2026.12.31", "2026.12.31") && !newer("2026.9.9", "2026.10.1"));
        let j = |zip: &str| format!(r#"{{"apps":[{{"id":"x","version":"1.2","zip":"{zip}","sha256":"{}","exe":"A.exe","page":"p"}}]}}"#, "A".repeat(64));
        assert_eq!(find(&j("https://aditech-free.pages.dev/downloads/a.zip"), "x").unwrap().version, "1.2");
        assert!(find(&j("https://aditech-free.pages.dev.evil.com/a.zip"), "x").is_none() && find(&j("http://aditech-free.pages.dev/a.zip"), "x").is_none());
        assert!(find(&j("https://aditech-free.pages.dev/a.zip"), "y").is_none() && find("<html>", "x").is_none());
    }
    #[test]
    fn whole_folder() {
        let d = room("whole"); let a = d.join("app");
        for (n, b) in [("ชื่อใหม่.exe", "old"), ("README.md", "Aditech old"), ("mine.txt", "mine"), ("x.dll", "old")] { fs::write(a.join(n), b).unwrap(); }
        let z = pack(&d, &[("A.exe", "new"), ("README.md", "Aditech new"), ("x.dll", "new"), ("fonts/ก.ttf", "f")]);
        let old = put(&z, "A.exe", &a.join("ชื่อใหม่.exe")).unwrap();
        assert_eq!(fs::read_to_string(a.join("ชื่อใหม่.exe")).unwrap(), "new".repeat(50));
        assert!(!a.join("A.exe").exists() && a.join("fonts/ก.ttf").exists() && fs::read_to_string(a.join("mine.txt")).unwrap() == "mine");
        assert_eq!(old.len(), 3);
        assert_eq!(sweep(&old.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("|")), "");
        assert_eq!(fs::read_dir(&a).unwrap().count(), 5);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn exe_alone_on_the_desktop() {
        let d = room("alone"); let a = d.join("app");
        fs::write(a.join("A.exe"), "old").unwrap(); fs::write(a.join("README.md"), "someone else's").unwrap();
        put(&pack(&d, &[("A.exe", "new"), ("README.md", "Aditech"), ("fonts/f.ttf", "f")]), "A.exe", &a.join("A.exe")).unwrap();
        assert!(!a.join("fonts").exists() && fs::read_to_string(a.join("README.md")).unwrap() == "someone else's");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn nothing_changes_when_it_fails() {
        let d = room("fail"); let a = d.join("app");
        for (n, b) in [("A.exe", "old"), ("README.md", "Aditech old")] { fs::write(a.join(n), b).unwrap(); }
        // a folder where a file has to go: the last step cannot be done
        let z = pack(&d, &[("A.exe", "new"), ("README.md", "Aditech new"), ("z.dll", "new")]);
        fs::create_dir(a.join(format!("z.dll.{FRESH}"))).unwrap();
        assert!(put(&z, "A.exe", &a.join("A.exe")).is_err());
        assert_eq!((fs::read_to_string(a.join("A.exe")).unwrap(), fs::read_to_string(a.join("README.md")).unwrap()), ("old".into(), "Aditech old".into()));
        fs::remove_dir(a.join(format!("z.dll.{FRESH}"))).unwrap();
        assert_eq!(fs::read_dir(&a).unwrap().count(), 2);
        let mut b = fs::read(&z).unwrap(); let n = b.windows(5).position(|x| x == b"A.exe").unwrap() + 5 + le(&b, b.windows(5).position(|x| x == b"A.exe").unwrap() - 2, 2) as usize; b[n + 3] ^= 255; fs::write(&z, b).unwrap();
        assert!(put(&z, "A.exe", &a.join("A.exe")).is_err() && fs::read_to_string(a.join("A.exe")).unwrap() == "old");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn notes() {
        let d = room("notes"); let n = Notes(d.join("a/update.txt"));
        n.set("auto", "off"); n.set("last.x", "1"); n.set("auto", "on"); n.set("last.xy", "2");
        assert_eq!((n.get("auto").as_deref(), n.get("last.x").as_deref(), n.get("last")), (Some("on"), Some("1"), None));
        fs::remove_dir_all(d).unwrap();
    }
}

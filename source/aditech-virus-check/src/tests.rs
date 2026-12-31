use crate::{check::*, engine::{self, *}, keep, places};
use std::path::Path;

#[test]
fn words() {
    assert_eq!(progress("Time:    0.1s, ETA:    2.2s [=>      ]    1.35MiB/22.36MiB"), Some((1415577, 23446159)));
    assert_eq!(verdict("Z:\\a b: c\\x.com: Win.Test.EICAR_HDB-1 FOUND"), Ok(Some("Win.Test.EICAR_HDB-1".into())));
    assert_eq!(verdict("/x/ไฟล์.txt: OK"), Ok(None));
    assert_eq!(verdict("/x: File path check failure: No such file or directory. ERROR"), Err("No such file or directory.".into()));
    assert_eq!(head("ClamAV-VDB:30 Dec 2026 06-25 +0000:28226:355841:90:").unwrap().1, 28226);
}
#[test]
fn odd_files() {
    assert!(double_name("ใบเสร็จ.pdf.exe") && double_name("a.JPG   .scr") && !double_name("setup.exe") && !double_name("งาน.pdf.lnk"));
    let d = tempfile::tempdir().unwrap();
    let put = |n: &str, b: &[u8]| { let p = d.path().join(n); std::fs::write(&p, b).unwrap(); p };
    assert_eq!(odd(&put("a.jpg", b"MZ\x90\0"), false), Some(Find::HiddenProgram));
    assert_eq!(odd(&put("b.jpg", b"\xff\xd8"), true), None);
    let mut l = vec![0u8; 80]; l[0] = 0x4c;
    l.extend("C:\\Windows\\System32\\CMD.exe /c start x".encode_utf16().flat_map(u16::to_le_bytes));
    let p = put("งาน.lnk", &l);
    assert_eq!(odd(&p, true), Some(Find::ScriptLink));
    assert_eq!(odd(&p, false), None);
    assert_eq!(odd(&put("autorun.inf", b"[autorun]\r\nopen=x.exe\r\n"), true), Some(Find::AutoRun));
    assert_eq!(odd(&put("autorun.inf", b"[autorun]\r\nicon=x.ico\r\nlabel=USB\r\n"), true), None);
}
#[test]
fn quarantine() {
    let (d, h) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = d.path().join("ไวรัส.exe");
    let b: Vec<u8> = (0..700_001u32).map(|x| (x * 7) as u8).collect();
    std::fs::write(&p, &b).unwrap();
    let k = keep::put(h.path(), &p, "X").unwrap();
    assert!(!p.exists() && keep::list(h.path()).len() == 1);
    let stored = std::fs::read(h.path().join("quarantine").join(format!("{}.kept", k.id))).unwrap();
    assert!(stored.len() == b.len() && stored[..64] != b[..64]);
    std::fs::write(&p, b"another").unwrap();
    let q = keep::back(h.path(), &k).unwrap();
    assert!(q != p && std::fs::read(&q).unwrap() == b && std::fs::read(&p).unwrap() == b"another" && keep::list(h.path()).is_empty());
    // a damaged store is not handed back as if it were good
    let k = keep::put(h.path(), &q, "X").unwrap();
    let s = h.path().join("quarantine").join(format!("{}.kept", k.id));
    let mut c = std::fs::read(&s).unwrap(); c[5] ^= 1; std::fs::write(&s, c).unwrap();
    assert!(keep::back(h.path(), &k).is_err() && !q.exists() && s.exists());
}
#[test]
fn stick() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join(".งาน")).unwrap();
    std::fs::create_dir(d.path().join("System Volume Information")).unwrap();
    std::fs::write(d.path().join("autorun.inf"), "[autorun]\nshell\\open\\command=x.exe").unwrap();
    std::fs::write(d.path().join("ok.txt"), "x").unwrap();
    let s = places::look_at_stick(d.path());
    assert_eq!((s.hidden.len(), s.fakes.len()), (1, 1), "{s:?}");
}
#[test]
fn one_at_a_time() {
    let d = tempfile::tempdir().unwrap();
    let a = places::alone(d.path(), &[]).unwrap();
    assert!(places::alone(d.path(), &["/tmp".into()]).is_none());
    assert_eq!(places::inbox(d.path()), Some(vec!["/tmp".into()]));
    assert_eq!(places::inbox(d.path()), None);
    drop(a);
    assert!(places::alone(d.path(), &[]).is_some());
}
/// The real engine with the real list; run by hand.
#[test]
#[ignore]
fn real() {
    let h = tempfile::tempdir().unwrap();
    std::fs::create_dir(h.path().join("list")).unwrap();
    for e in std::fs::read_dir("/tmp/clam/eng/fc").unwrap().flatten() { std::fs::copy(e.path(), h.path().join("list").join(e.file_name())).unwrap(); }
    std::fs::write(h.path().join("list/planted.ign2"), "Clamav.Test.File-6\n").unwrap();
    let w = Way::default();
    let mut d = Daemon::start(h.path(), &w).unwrap();
    assert!(d.alive() && !h.path().join("list/planted.ign2").exists());
    let f = tempfile::tempdir().unwrap();
    for e in std::fs::read_dir("/usr/share/clamav-testfiles").unwrap().flatten() { std::fs::copy(e.path(), f.path().join(format!("ไฟล์ {}", e.file_name().to_string_lossy()))).unwrap(); }
    for i in 0..300 { std::fs::write(f.path().join(format!("ok{i}.txt")), format!("hello {i}")).unwrap(); }
    std::fs::write(f.path().join("empty"), "").unwrap();
    let go = |k: &mut Known, fine: &std::collections::HashSet<String>| run(d.port, gather(&[f.path().into()], Path::new("/none"), &w), false, k, fine, &w, &mut || Err(Fail::Memory));
    let mut k = Known::default();
    let r = go(&mut k, &Default::default());
    assert_eq!((r.files, r.hits.iter().filter(|h| h.what.sure()).count(), r.unread.len(), r.again), (345, 44, 0, 0), "{r:?}");
    let r2 = go(&mut k, &Default::default());
    assert_eq!((r2.hits.len(), r2.again), (r.hits.len(), 301));
    let fine = [engine::sha_of(&r.hits[0].path).unwrap()].into();
    assert!(go(&mut k, &fine).hits.len() < r.hits.len());
    // a file that changed is looked at again
    std::fs::copy("/usr/share/clamav-testfiles/clam.exe", f.path().join("ok7.txt")).unwrap();
    assert!(go(&mut k, &Default::default()).hits.iter().any(|h| h.path.ends_with("ok7.txt")));
    // the engine ends halfway: the rest is looked at by a new one, or the user is told how many are left
    for back in [true, false] {
        for i in 0..4000 { std::fs::write(f.path().join(format!("more{i}.txt")), format!("{back} {i}")).unwrap(); }
        let (w2, mut spare) = (Way::default(), Daemon::start(h.path(), &w).unwrap());
        let r = std::thread::scope(|s| {
            let port = spare.port;
            s.spawn(|| { while w2.done.load(std::sync::atomic::Ordering::Relaxed) < 900 { std::thread::sleep(std::time::Duration::from_millis(2)); } spare.end(); });
            run(port, gather(&[f.path().into()], Path::new("/none"), &w), false, &mut Known::default(), &Default::default(), &w2, &mut || if back { Ok(d.port) } else { Err(Fail::Memory) })
        });
        println!("{} files, {} hits, unread {}, cut {:?}", r.files, r.hits.len(), r.unread.len(), r.cut);
        let left = r.cut.as_ref().map_or(0, |c| c.0 as u64);
        assert_eq!((r.files + left, r.unread.len(), left == 0), (4345, 0, back));
        if back { assert_eq!(r.hits.iter().filter(|h| h.what.sure()).count(), 45); }
    }
    let pid = d.port; drop(d);
    assert!(engine::scan(pid, &f.path().join("ok1.txt"), &w.stop).is_err());
    println!("{:?}", engine::list_info(h.path()));
}
/// Fetches the engine from its official release; run by hand.
#[test]
#[ignore]
fn fetched() {
    let h = tempfile::tempdir().unwrap();
    engine::install(h.path(), &Way::default()).unwrap();
    assert!(engine::genuine(h.path()));
    std::fs::write(h.path().join("engine/clamd.exe"), "changed").unwrap();
    assert!(!engine::genuine(h.path()));
    engine::install(h.path(), &Way::default()).unwrap();
    assert!(engine::genuine(h.path()));
}

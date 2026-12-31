use crate::core::*;
#[test]
fn links() {
    assert_eq!(addresses("see https://a.b/c.zip and\nhttps://a.b/c.zip <https://x.y/z.pdf> nothing file.txt").len(), 2);
    let v = addresses("https://a.b/p[08-11].rar");
    assert_eq!(v.len(), 4);
    assert_eq!(v[0].as_str(), "https://a.b/p08.rar");
    assert_eq!(v[3].as_str(), "https://a.b/p11.rar");
    assert!(address("javascript:alert(1)").is_none() && address("file:///etc/passwd").is_none());
}
#[test]
fn names() {
    assert!(double_name("ใบเสร็จ.pdf.exe") && double_name("a.JPG   .scr") && !double_name("setup.exe") && !double_name("a.v1.exe") && !double_name("x.pdf"));
    assert_eq!(kind("a.MP4"), "Video");
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("a.pdf");
    std::fs::write(&f, b"MZ\x90").unwrap();
    assert_eq!(look(&f), Some(Warn::HiddenProgram));
    std::fs::write(&f, b"%PDF").unwrap();
    assert_eq!(look(&f), None);
}
#[test]
fn hours() {
    assert!(within(120, 60, 420) && !within(430, 60, 420));
    assert!(within(10, 1380, 300) && within(1400, 1380, 300) && !within(600, 1380, 300));
}

mod transfers {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst}, Arc};
    use std::time::{Duration, Instant};
    use url::Url;

    pub struct Server { pub port: u16, pub data: Arc<Vec<u8>>, pub hits: Arc<AtomicUsize>, pub dead: Arc<AtomicBool>, pub cookies: Arc<std::sync::Mutex<Vec<String>>> }

    /// /name            sends ranges, 2 MB/s for each connection
    /// /drop/name       cuts every connection after 300 KB
    /// /key/name        403 once `dead` is set
    /// /plain/name      no ranges
    pub fn server(data: Vec<u8>) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let s = Server { port: l.local_addr().unwrap().port(), data: Arc::new(data), hits: Default::default(), dead: Default::default(), cookies: Default::default() };
        let (d, h, dead, ck) = (s.data.clone(), s.hits.clone(), s.dead.clone(), s.cookies.clone());
        std::thread::spawn(move || for c in l.incoming().flatten() { let (d, h, dead, ck) = (d.clone(), h.clone(), dead.clone(), ck.clone()); std::thread::spawn(move || one(c, &d, &h, &dead, &ck)); });
        s
    }
    fn one(mut c: TcpStream, d: &[u8], hits: &AtomicUsize, dead: &AtomicBool, ck: &std::sync::Mutex<Vec<String>>) {
        let mut b = vec![]; let mut k = [0u8; 4096];
        while !b.windows(4).any(|w| w == b"\r\n\r\n") { let Ok(n) = c.read(&mut k) else { return }; if n == 0 { return; } b.extend_from_slice(&k[..n]); }
        hits.fetch_add(1, SeqCst);
        let h = String::from_utf8_lossy(&b).to_string();
        let path = h.split(' ').nth(1).unwrap_or("").to_string();
        if let Some(l) = h.lines().find(|l| l.to_ascii_lowercase().starts_with("cookie:")) { ck.lock().unwrap().push(l.into()); }
        if path.starts_with("/key/") && dead.load(SeqCst) { let _ = c.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); return; }
        if path.starts_with("/page") { let p = "<html><a href=\"/a.zip\">a</a><a href='b.pdf'>b</a><a href=\"/about\">x</a></html>"; let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{p}", p.len()); return; }
        let r = h.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_string)).filter(|_| !path.starts_with("/plain/"));
        let n = d.len();
        let (a, z) = match &r { Some(r) => { let (x, y) = r.split_once('-').unwrap(); if x.is_empty() { (n - y.trim().parse::<usize>().unwrap().min(n), n) } else { (x.parse().unwrap(), y.trim().parse::<usize>().map(|y| (y + 1).min(n)).unwrap_or(n)) } }, None => (0, n) };
        let head = if r.is_some() { format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{}/{n}\r\n", z - 1) } else { "HTTP/1.1 200 OK\r\n".into() };
        let ar = if path.starts_with("/plain/") { "" } else { "Accept-Ranges: bytes\r\n" };
        if write!(c, "{head}{ar}ETag: \"v1\"\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", z - a).is_err() { return; }
        let mut sent = 0;
        for p in d[a..z].chunks(32 * 1024) {
            if path.starts_with("/drop/") && sent > 300_000 { return; }
            if c.write_all(p).is_err() { return; }
            sent += p.len();
            std::thread::sleep(Duration::from_millis(16));
        }
    }
    pub fn noise(n: usize) -> Vec<u8> { let mut x = 12345u64; (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect() }
    fn core(d: &std::path::Path) -> Core {
        let mut c = Core::open(d.join("home"));
        c.set.folder = d.join("out"); c.set.system_proxy = false; c.apply();
        c
    }
    fn until(c: &mut Core, secs: u64, f: impl Fn(&Core) -> bool) {
        let e = Instant::now() + Duration::from_secs(secs);
        while !f(c) { assert!(Instant::now() < e, "too slow: {:?}", c.tasks); c.tick(); std::thread::sleep(Duration::from_millis(50)); }
    }
    fn put(c: &mut Core, s: &Server, p: &str) -> Id { let u = Url::parse(&format!("http://127.0.0.1:{}{p}", s.port)).unwrap(); let d = c.set.folder.clone(); c.add(u, String::new(), d, &New { cookie: Some("a=1".into()), ..New::default() }) }
    fn is(c: &Core, id: Id, x: Status) -> bool { c.get(id).unwrap().status == x }

    #[test]
    fn whole_life() {
        let t = tempfile::tempdir().unwrap();
        let s = server(noise(24_000_000));
        let mut c = core(t.path());
        // many connections, paused, the program closed and opened again, then to the end
        let id = put(&mut c, &s, "/%E0%B9%84%E0%B8%9F%E0%B8%A5%E0%B9%8C.bin");
        until(&mut c, 20, |c| c.get(id).unwrap().got > 5_000_000);
        assert!(c.live[&id].shot.connections.len() > 1);
        c.pause(id);
        until(&mut c, 10, |c| is(c, id, Status::Paused));
        let had = c.get(id).unwrap().got;
        c.resume(id);
        until(&mut c, 10, |c| c.get(id).unwrap().got > had + 1_000_000);
        c.close();
        assert!(!std::fs::read_to_string(t.path().join("home/downloads.json")).unwrap().contains("a=1"), "cookies stay off the disk");
        drop(c);
        let mut c = core(t.path());
        assert!(c.get(id).unwrap().got >= had);
        until(&mut c, 40, |c| is(c, id, Status::Done));
        let f = c.get(id).unwrap().file.clone().unwrap();
        assert_eq!(f.file_name().unwrap().to_str().unwrap(), "ไฟล์.bin");
        assert!(std::fs::read(&f).unwrap() == *s.data);
        assert!(s.cookies.lock().unwrap().iter().any(|c| c.contains("a=1")));
        // the same name again does not overwrite
        let b = put(&mut c, &s, "/%E0%B9%84%E0%B8%9F%E0%B8%A5%E0%B9%8C.bin");
        until(&mut c, 40, |c| is(c, b, Status::Done));
        assert_ne!(c.get(b).unwrap().file, Some(f.clone()));
        c.remove(id, false); assert!(f.exists());
        // nothing is left beside the files
        assert_eq!(std::fs::read_dir(t.path().join("out")).unwrap().count(), 2);
    }
    #[test]
    fn broken_lines_and_no_ranges() {
        let t = tempfile::tempdir().unwrap();
        let s = server(noise(4_000_000));
        let mut c = core(t.path());
        let (a, b) = (put(&mut c, &s, "/drop/a.bin"), put(&mut c, &s, "/plain/b.bin"));
        until(&mut c, 120, |c| is(c, a, Status::Done) && is(c, b, Status::Done));
        for i in [a, b] { assert!(std::fs::read(c.get(i).unwrap().file.clone().unwrap()).unwrap() == *s.data); }
    }
    #[test]
    fn a_fresh_link_goes_on() {
        let t = tempfile::tempdir().unwrap();
        let s = server(noise(20_000_000));
        let mut c = core(t.path());
        let id = put(&mut c, &s, "/key/a.bin");
        until(&mut c, 20, |c| c.get(id).unwrap().got > 4_000_000);
        c.pause(id);
        until(&mut c, 10, |c| is(c, id, Status::Paused));
        s.dead.store(true, SeqCst);
        c.resume(id);
        until(&mut c, 60, |c| is(c, id, Status::Failed(Why::NewLink)));
        let had = c.get(id).unwrap().got;
        assert!(had > 4_000_000);
        // the browser offers the same file under a new address
        let n = New { url: format!("http://127.0.0.1:{}/a.bin?k=2", s.port), name: "a.bin".into(), size: Some(20_000_000), ..New::default() };
        assert_eq!(c.waits_for(&n), Some(id));
        c.new_link(id, address(&n.url).unwrap(), Some(&n));
        c.tick();
        until(&mut c, 40, |c| is(c, id, Status::Done));
        assert!(std::fs::read(c.get(id).unwrap().file.clone().unwrap()).unwrap() == *s.data);
    }
    #[test]
    fn queue_limit_remove() {
        let t = tempfile::tempdir().unwrap();
        let s = server(noise(6_000_000));
        let mut c = core(t.path());
        c.set.at_once = 1; c.set.limit_on = true; c.set.limit = 1000; c.apply();
        let (a, b) = (put(&mut c, &s, "/a.bin"), put(&mut c, &s, "/b.bin"));
        let e = Instant::now();
        while e.elapsed() < Duration::from_secs(4) { c.tick(); assert!(c.live.len() <= 1); std::thread::sleep(Duration::from_millis(50)); }
        let got = c.get(a).unwrap().got;
        assert!(got > 1_500_000 && got < 6_000_000, "{got}");
        assert!(is(&c, b, Status::Waiting));
        c.remove(a, true);
        c.set.limit_on = false; c.apply();
        until(&mut c, 20, |c| c.tasks.len() == 1 && is(c, b, Status::Done));
        assert_eq!(std::fs::read_dir(t.path().join("out")).unwrap().count(), 1);
        // outside the hours nothing runs
        use chrono::Timelike;
        let n = chrono::Local::now(); let m = (n.hour() * 60 + n.minute()) as u16;
        c.set.plan = true; c.set.from = (m + 120) % 1440; c.set.to = (m + 180) % 1440;
        let d = put(&mut c, &s, "/d.bin");
        for _ in 0..10 { c.tick(); }
        assert!(is(&c, d, Status::Waiting) && c.live.is_empty());
    }
    #[test]
    fn a_wrong_hash_is_told() {
        let t = tempfile::tempdir().unwrap();
        let s = server(noise(300_000));
        let mut c = core(t.path());
        let id = put(&mut c, &s, "/a.bin");
        c.get_mut(id).unwrap().hash = Some("0".repeat(64));
        until(&mut c, 20, |c| is(c, id, Status::Failed(Why::Checksum)));
        c.get_mut(id).unwrap().hash = None;
        c.again(id);
        until(&mut c, 20, |c| is(c, id, Status::Done));
    }
    #[test]
    fn some_files_of_a_zip() {
        let Ok(z) = std::fs::read("/tmp/dlz/big.zip") else { eprintln!("no test zip"); return };
        let all = z.len();
        let t = tempfile::tempdir().unwrap();
        let s = server(z);
        let mut c = core(t.path());
        let u = Url::parse(&format!("http://127.0.0.1:{}/big.zip", s.port)).unwrap();
        let o = c.options();
        let l = c.rt.block_on(mdm_engine::remotezip::list(&u, &Core::headers(None, None), &o, None)).unwrap();
        assert!(l.entries.iter().any(|e| e.name.ends_with("เล็ก.txt")), "{:?}", l.entries.iter().map(|e| &e.name).collect::<Vec<_>>());
        let id = put(&mut c, &s, "/big.zip");
        c.get_mut(id).unwrap().pick = l.entries.iter().filter(|e| e.name.ends_with(".txt")).map(|e| e.name.clone()).collect();
        until(&mut c, 20, |c| is(c, id, Status::Done));
        let f = c.get(id).unwrap().file.clone().unwrap();
        assert_eq!(std::fs::read_to_string(f.join("d/เล็ก.txt")).unwrap(), "สวัสดี\n");
        assert!(c.get(id).unwrap().got < all as u64 / 10);
        let (_, v) = c.rt.block_on(mdm_engine::page_links(Url::parse(&format!("http://127.0.0.1:{}/page", s.port)).unwrap(), Core::headers(None, None), &o)).unwrap();
        assert_eq!(v.iter().filter(|u| !kind(u.path()).is_empty()).count(), 2);
    }
}

#[test]
fn the_door() {
    use std::io::{Read, Write};
    let d = tempfile::tempdir().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let l = crate::bridge::listen(d.path(), "secret", false).unwrap();
    let port = l.local_addr().unwrap().port();
    crate::bridge::serve(l, "secret".into(), tx, || {});
    let ask = |head: &str, path: &str, body: &str| {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST {path} HTTP/1.1\r\nHost: x\r\n{head}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut a = String::new(); s.read_to_string(&mut a).unwrap(); a
    };
    let add = "[{\"url\":\"https://a.b/c.zip\",\"size\":5}]";
    for bad in ["", "Origin: https://evil.example\r\n", "Origin: chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n", "X-Aditech-Token: wrong\r\n"] { assert!(ask(bad, "/add", add).starts_with("HTTP/1.1 403"), "{bad}"); }
    assert!(rx.try_recv().is_err());
    let us = format!("Origin: chrome-extension://{}\r\n", crate::bridge::EXTENSION.trim());
    assert!(ask(&us, "/add", add).starts_with("HTTP/1.1 200"));
    assert!(matches!(rx.recv().unwrap(), crate::bridge::Call::Add(v) if v[0].size == Some(5)));
    assert!(ask(&us, "/show", "[]").starts_with("HTTP/1.1 404"));
    assert!(crate::bridge::hand_over(d.path(), &["https://a.b/x.iso".into()]));
    assert!(matches!(rx.recv().unwrap(), crate::bridge::Call::Show(v) if v.len() == 1));
}

/// Needs the internet: a real HTTPS server.
#[test]
#[ignore]
fn https() {
    let t = tempfile::tempdir().unwrap();
    let mut c = Core::open(t.path().join("h"));
    c.set.folder = t.path().into();
    let d = c.set.folder.clone();
    let id = c.add(address("https://static.crates.io/crates/windows-sys/windows-sys-0.59.0.crate").unwrap(), String::new(), d, &New::default());
    let e = std::time::Instant::now();
    while c.get(id).unwrap().status != Status::Done { assert!(e.elapsed().as_secs() < 40, "{:?}", c.get(id)); c.tick(); std::thread::sleep(std::time::Duration::from_millis(100)); }
    println!("{:?} {:?}", c.get(id).unwrap().file, c.get(id).unwrap().size);
}

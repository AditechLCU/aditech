//! The whole chain against a small HTTP server that answers like GitHub.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use ecu_db::db::{git_blob_sha, Query};
use ecu_db::discover::{self, Options, Report};
use ecu_db::github::GitHub;
use ecu_db::parsers::Registry;
use ecu_db::*;

#[derive(Default)]
struct Repo {
    commit: String,
    files: HashMap<String, Vec<u8>>,
    /// answer for every API request instead of the normal one
    fail: Option<(u16, &'static str)>,
    /// contents served for a path, whatever the listing says
    tampered: HashMap<String, Vec<u8>>,
    log: Vec<String>,
}

struct Server {
    url: String,
    repo: Arc<Mutex<Repo>>,
}

fn serve() -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let repo = Arc::new(Mutex::new(Repo::default()));
    let r2 = repo.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let repo = r2.clone();
            std::thread::spawn(move || {
                let mut rd = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                rd.read_line(&mut line).unwrap();
                let mut etag = String::new();
                loop {
                    let mut h = String::new();
                    if rd.read_line(&mut h).unwrap_or(0) < 3 {
                        break;
                    }
                    if let Some(v) = h.to_lowercase().strip_prefix("if-none-match:") {
                        etag = v.trim().to_string();
                    }
                }
                let path = line.split(' ').nth(1).unwrap_or("").to_string();
                let mut g = repo.lock().unwrap();
                g.log.push(path.clone());
                let (code, head, body) = answer(&g, &path, &etag);
                let mut s = s;
                let _ = write!(s, "HTTP/1.1 {code} X\r\nConnection: close\r\nContent-Length: {}\r\n{head}\r\n", body.len());
                let _ = s.write_all(&body);
            });
        }
    });
    Server { url, repo }
}

fn answer(g: &Repo, path: &str, etag: &str) -> (u16, String, Vec<u8>) {
    let json = |v: serde_json::Value| v.to_string().into_bytes();
    if let Some(p) = path.strip_prefix("/raw/o/r/") {
        let p = p.split_once('/').unwrap().1.replace("%20", " ");
        return match g.tampered.get(&p).or_else(|| g.files.get(&p)) {
            Some(b) => (200, String::new(), b.clone()),
            None => (404, String::new(), vec![]),
        };
    }
    if let Some((code, head)) = g.fail {
        return (code, head.into(), b"{}".to_vec());
    }
    let tag = format!("\"{}\"", g.commit);
    if path.starts_with("/api/repos/o/r/commits?") {
        return (200, String::new(), json(serde_json::json!([
            {"sha": g.commit, "commit": {"committer": {"date": "2026-02-01T00:00:00Z"}, "author": {"name": "Ann"}, "message": "Fix axis"}},
            {"sha": "c0", "commit": {"committer": {"date": "2025-01-01T00:00:00Z"}, "author": {"name": "Bob"}, "message": "First"}}])));
    }
    if path == "/api/repos/o/r/commits/HEAD" {
        if etag == tag {
            return (304, String::new(), vec![]);
        }
        return (200, format!("ETag: {tag}\r\n"), json(serde_json::json!({"sha": g.commit, "commit": {"committer": {"date": "2026-01-01T00:00:00Z"}}})));
    }
    if path == "/api/repos/o/r" {
        return (200, String::new(), json(serde_json::json!({"default_branch": "main", "description": "Test", "owner": {"login": "o"}})));
    }
    if path.starts_with("/api/repos/o/r/git/trees/") {
        let t: Vec<_> = g.files.iter().map(|(p, b)| serde_json::json!({"path": p, "type": "blob", "mode": "100644", "sha": git_blob_sha(b), "size": b.len()})).collect();
        return (200, String::new(), json(serde_json::json!({"truncated": false, "tree": t})));
    }
    (404, String::new(), vec![])
}

struct World {
    server: Server,
    dir: tempfile::TempDir,
    db: Db,
    reg: Registry,
    src: i64,
    rt: tokio::runtime::Runtime,
}

const XDF: &str = "<XDFFORMAT version=\"1.60\"><XDFHEADER><deftitle>TITLE</deftitle><author>Ann</author></XDFHEADER></XDFFORMAT>";

fn rom(n: u8) -> Vec<u8> {
    (0..2048u32).map(|i| (i as u8).wrapping_mul(7) ^ n).collect()
}

impl World {
    fn new(files: &[(&str, &[u8])]) -> World {
        let server = serve();
        {
            let mut g = server.repo.lock().unwrap();
            g.commit = "c1".into();
            g.files = files.iter().map(|(p, b)| (p.to_string(), b.to_vec())).collect();
        }
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let src = db.add_github("https://github.com/o/r", false).unwrap();
        World { server, dir, db, reg: Registry::builtin(), src, rt: tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap() }
    }
    fn gh(&self) -> GitHub {
        GitHub::with_urls("o/r", &format!("{}/api", self.server.url), &format!("{}/raw", self.server.url)).unwrap()
    }
    fn sync(&self) -> Result<Report> {
        self.rt.block_on(discover::sync(&self.db, self.src, &self.gh(), &self.reg, Options::default(), &AtomicBool::new(false), |_| {}))
    }
    fn get(&self, id: i64) -> Result<()> {
        self.rt.block_on(discover::download(&self.db, id, &self.gh()))
    }
    fn find(&self, text: &str) -> db::Hit {
        let (v, n) = self.db.search(&Query { text: text.into(), ..Default::default() }).unwrap();
        assert_eq!(n, 1, "{text}: {v:?}");
        v[0].clone()
    }
    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.server.repo.lock().unwrap().log)
    }
}

#[test]
fn discovery_versions_and_offline_use() {
    let w = World::new(&[
        ("README.md", b"# Tool"),
        ("bins/stock/CBR1000RR/2012-2013/38770-MGP-A01.bin", &rom(1)),
        ("Audi/map a.xdf", XDF.replace("TITLE", "Audi 0261207436").as_bytes()),
        ("old.xdf", XDF.as_bytes()),
        ("pom.xml", b"<project/>"),
    ]);
    let r = w.sync().unwrap();
    assert_eq!((r.new, r.updated, r.failed), (3, 0, 0));
    // firmware is listed, never fetched
    let log = w.log();
    assert!(!log.iter().any(|l| l.ends_with(".bin")), "{log:?}");

    // numbers are found with or without separators, in their own field
    let q = |q: Query| w.db.search(&q).unwrap().1;
    assert_eq!(q(Query { hardware: "38770mgp a01".into(), ..Default::default() }), 1);
    assert_eq!(q(Query { software: "38770".into(), ..Default::default() }), 0);
    assert_eq!(q(Query { make: "honda".into(), model: "CBR".into(), class: Some(Class::Stock), ..Default::default() }), 1);
    assert_eq!(q(Query { hardware: "0261207436".into(), format: "xdf".into(), ..Default::default() }), 1);
    assert_eq!(q(Query { text: "100%".into(), ..Default::default() }), 0);

    // nothing changed: one conditional request
    assert!(w.sync().unwrap().unchanged);
    assert_eq!(w.log(), ["/api/repos/o/r/commits/HEAD"]);

    // one file changed, one removed
    let id = w.find("audi").id;
    {
        let mut g = w.server.repo.lock().unwrap();
        g.commit = "c2".into();
        g.files.insert("Audi/map a.xdf".into(), XDF.replace("TITLE", "Audi new").into_bytes());
        g.files.remove("old.xdf");
    }
    let r = w.sync().unwrap();
    assert_eq!((r.new, r.updated, r.same, r.removed), (0, 1, 1, 1));
    assert_eq!(w.log().iter().filter(|l| l.contains("xdf")).count(), 1, "only the changed file is read");
    let v = w.db.versions(id).unwrap();
    assert_eq!(v.iter().map(|v| v.commit.as_str()).collect::<Vec<_>>(), ["c2", "c1"]);
    assert_ne!(v[0].git_sha, v[1].git_sha);
    assert_eq!(w.rt.block_on(discover::history(&w.db, id, &w.gh())).unwrap(), 2);
    let v = w.db.versions(id).unwrap();
    assert_eq!((v.len(), v[0].message.as_str(), v[0].git_sha.is_empty()), (3, "Fix axis", false));

    // limits and missing repositories are told apart, and the index stays
    for (code, head, status) in [(403, "x-ratelimit-remaining: 0\r\nretry-after: 60\r\n", "rate_limited"), (404, "", "not_found"), (403, "", "error")] {
        w.server.repo.lock().unwrap().fail = Some((code, head));
        assert!(w.sync().is_err());
        let s = w.db.source(w.src).unwrap();
        assert_eq!((s.status.as_str(), s.count), (status, 2));
    }
    let gone = GitHub::with_urls("o/r", "http://127.0.0.1:9/api", "http://127.0.0.1:9/raw").unwrap();
    let e = w.rt.block_on(discover::sync(&w.db, w.src, &gone, &w.reg, Options::default(), &AtomicBool::new(false), |_| {})).unwrap_err();
    assert!(matches!(e, Error::Offline(_)), "{e:?}");
    assert_eq!(w.db.source(w.src).unwrap().status, "offline");
    // a new program start without a network
    let again = Db::open(w.dir.path()).unwrap();
    assert_eq!(again.search(&Query::default()).unwrap().1, 2);
}

#[test]
fn an_interrupted_check_continues() {
    let files: Vec<(String, Vec<u8>)> = (0..30).map(|i| (format!("f{i}.xdf"), XDF.replace("TITLE", &format!("T{i}")).into_bytes())).collect();
    let w = World::new(&files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect::<Vec<_>>());
    let stop = AtomicBool::new(false);
    let r = w.rt.block_on(discover::sync(&w.db, w.src, &w.gh(), &w.reg, Options::default(), &stop, |_| stop.store(true, std::sync::atomic::Ordering::Relaxed)));
    assert!(r.is_err());
    assert_eq!(w.db.source(w.src).unwrap().status, "partial");
    let have = w.db.search(&Query::default()).unwrap().1;
    assert!(have >= 9 && have < 30, "{have}");
    let r = w.sync().unwrap();
    assert_eq!((r.new + have, r.same), (30, have));
    assert_eq!(w.db.source(w.src).unwrap().status, "ok");
}

#[test]
fn license_gate_decides_every_download() {
    let w = World::new(&[
        ("LICENSE", b"MIT License\n\nPermission is hereby granted, free of charge, to any person"),
        ("README.md", b"Reads ECUs."),
        ("a_original.bin", &rom(1)),
        ("maps.xdf", XDF.as_bytes()),
        ("nc.xdf", XDF.replace("</author>", "</author><description>Not for resale. All maps are free.</description>").as_bytes()),
    ]);
    w.sync().unwrap();
    let (fw, def, nc) = (w.find("a_original").id, w.find("maps.xdf").id, w.find("nc.xdf").id);
    w.log();

    // OEM firmware in an MIT repository: refused without a request, and noted
    assert!(matches!(w.get(fw), Err(Error::LicenseRefused(LicenseState::PermissionRequired))));
    assert!(w.db.accept_license(fw).is_err(), "accepting terms is not permission");
    assert!(w.log().is_empty());
    assert_eq!(w.db.events(fw).unwrap()[0].1, "download refused");

    // the definition needs a look at the source's license first
    assert!(matches!(w.get(def), Err(Error::NeedsAcceptance(LicenseState::SourceLicenseRequired))));
    w.db.accept_license(def).unwrap();
    w.get(def).unwrap();
    assert!(w.db.get(def).unwrap().hit.stored);
    assert_eq!(w.db.load(def).unwrap(), XDF.as_bytes());
    assert_eq!(w.db.get(nc).unwrap().license.state, LicenseState::NonCommercialOnly);
    w.db.accept_license(nc).unwrap();
    w.get(nc).unwrap();

    // the user has written permission for the firmware
    assert!(w.db.set_license(fw, LicenseState::RedistributionAllowed, "", "ok").is_err(), "evidence is required");
    w.db.set_license(fw, LicenseState::PersonalUseOnly, "", "e-mail from the maker, 2026-12-01").unwrap();
    w.db.accept_license(fw).unwrap();
    // someone replaced the file at the source
    w.server.repo.lock().unwrap().tampered.insert("a_original.bin".into(), rom(9));
    assert!(matches!(w.get(fw), Err(Error::IntegrityMismatch)));
    assert!(!w.db.get(fw).unwrap().hit.stored);
    w.server.repo.lock().unwrap().tampered.clear();
    w.get(fw).unwrap();
    // a later check of the source keeps the user's decision
    w.server.repo.lock().unwrap().commit = "c2".into();
    w.rt.block_on(discover::sync(&w.db, w.src, &w.gh(), &w.reg, Options { force: true, ..Default::default() }, &AtomicBool::new(false), |_| {})).unwrap();
    let d = w.db.get(fw).unwrap();
    assert!(d.license_by_user && d.hit.stored);
    assert_eq!((d.license.state, d.license_detected), (LicenseState::PersonalUseOnly, LicenseState::PermissionRequired));

    // passing on: only what the license permits
    let out = w.dir.path().join("p.zip");
    let r = w.db.export_pack(&[fw, def, nc], false, &out).unwrap();
    assert_eq!((r.included, r.refused.len()), (0, 3));
    assert!(!out.exists());
    let r = w.db.export_pack(&[fw, def, nc], true, &out).unwrap();
    assert_eq!((r.included, r.refused.len()), (1, 2));
    let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let a = std::io::read_to_string(z.by_name("ATTRIBUTION.json").unwrap()).unwrap();
    assert!(a.contains("Not for resale") && a.contains("https://github.com/o/r"));
}

#[test]
fn new_terms_need_a_new_acceptance() {
    let w = World::new(&[("README.md", b"All maps are released under the MIT license."), ("m.xdf", XDF.as_bytes())]);
    w.sync().unwrap();
    let id = w.find("m.xdf").id;
    w.get(id).unwrap();
    {
        let mut g = w.server.repo.lock().unwrap();
        g.commit = "c2".into();
        g.files.insert("README.md".into(), b"These maps are for personal use only.".to_vec());
        g.files.insert("m.xdf".into(), XDF.replace("TITLE", "v2").into_bytes());
    }
    w.sync().unwrap();
    let d = w.db.get(id).unwrap();
    assert_eq!((d.license.state, d.hit.stored), (LicenseState::PersonalUseOnly, false));
    assert!(matches!(w.get(id), Err(Error::NeedsAcceptance(_))));
    assert!(w.db.events(id).unwrap().iter().any(|e| e.1 == "license changed at source"));
}

#[test]
fn local_files_duplicates_and_integrity() {
    let w = World::new(&[("x/38770-MGP-A01_original.bin", &rom(1)), ("y/copy_of_it.bin", &rom(1)), ("z.bin", &rom(2))]);
    // the source index knows the contents of its images (as the bundled index does)
    let data = rom(1);
    w.sync().unwrap();
    assert_eq!(w.db.stats().unwrap().duplicate_groups, 1);
    let (dups, n) = w.db.search(&Query { duplicates: true, ..Default::default() }).unwrap();
    assert_eq!(n, 2, "{dups:?}");

    let files = tempfile::tempdir().unwrap();
    let bin = files.path().join("my read.bin");
    std::fs::write(&bin, &data).unwrap();
    let (id, c) = w.db.import(&bin, &w.reg).unwrap();
    assert_eq!(c, db::Change::New);
    assert_eq!(w.db.import(&bin, &w.reg).unwrap(), (id, db::Change::Same));
    assert_eq!(w.db.duplicates_of(id).unwrap().len(), 2);
    // the same memory as Intel HEX is a duplicate too, and takes over what is known
    let hex = files.path().join("my read.hex");
    std::fs::write(&hex, ecu_core::Image::from_bin(data.clone()).to_format(ecu_core::Format::IntelHex)).unwrap();
    let (h, _) = w.db.import(&hex, &w.reg).unwrap();
    assert!(w.db.duplicates_of(h).unwrap().iter().any(|d| d.id == id));
    // a user's own file is never passed on by default
    let d = w.db.get(id).unwrap();
    assert_eq!(d.license.state, LicenseState::Unknown);
    assert_eq!(w.db.export_pack(&[id], true, &files.path().join("o.zip")).unwrap().refused.len(), 1);
    std::fs::write(files.path().join("n.txt"), "hello").unwrap();
    assert!(w.db.import(&files.path().join("n.txt"), &w.reg).is_err());

    assert_eq!(w.db.verify().unwrap().ok, 2);
    std::fs::write(w.dir.path().join("files").join(&d.sha256), b"damaged").unwrap();
    let v = w.db.verify().unwrap();
    assert_eq!((v.ok, v.damaged), (1, vec!["my read.bin".to_string()]));
    assert!(matches!(w.db.load(id), Err(Error::IntegrityMismatch)));
    w.db.import(&bin, &w.reg).unwrap(); // repairs the store
    assert_eq!(w.db.load(id).unwrap(), data);
    w.db.delete_stored(id).unwrap();
    assert!(w.db.get(id).is_err());
    assert!(!w.dir.path().join("files").join(&d.sha256).exists());
    assert_eq!(w.db.verify().unwrap().ok, 1);
}

#[test]
fn bundled_index() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let n = seed::install(&db).unwrap();
    assert!(n > 2000, "{n}");
    assert_eq!(seed::install(&db).unwrap(), 0, "only once");
    let s = db.sources().unwrap();
    assert_eq!(s.len(), 11);
    assert!(s.iter().all(|s| (s.status == "seed") == (s.count > 0)));
    let st = db.stats().unwrap();
    assert_eq!(st.stored, 0, "no file contents are shipped");
    // no OEM image and nothing without a statement may be downloaded
    let (fw, total) = db.search(&Query { category: Some(Category::Firmware), limit: 5000, ..Default::default() }).unwrap();
    assert!(total > 200 && fw.iter().all(|h| h.license == LicenseState::PermissionRequired));
    let hit = |q: Query| db.search(&q).unwrap().1;
    assert!(hit(Query { hardware: "38770-MGP-A01".into(), ..Default::default() }) >= 1);
    assert!(hit(Query { ecu_id: "1B14400305".into(), ..Default::default() }) >= 2);
    assert!(hit(Query { make: "Subaru".into(), model: "Forester".into(), format: "ecuflash".into(), ..Default::default() }) > 50);
}

use super::extract::*;
use super::write::*;
use super::*;
use std::collections::HashSet;
use std::io::Write;

fn tree(d: &Path) -> PathBuf {
    let r = d.join("งานของฉัน");
    std::fs::create_dir_all(r.join("sub/ว่าง")).unwrap();
    std::fs::write(r.join("a.txt"), "hello ".repeat(20_000)).unwrap();
    std::fs::write(r.join("sub/รูป น้ำตก.jpg"), noise(300_000)).unwrap();
    std::fs::write(r.join("sub/empty.txt"), "").unwrap();
    std::fs::write(r.join("sub/prog.exe"), (0..100_000u32).flat_map(|i| [0xE8, i as u8, 0, 0, 0]).collect::<Vec<_>>()).unwrap();
    for i in 0..50 { std::fs::write(r.join(format!("sub/n{i}.txt")), format!("file {i}\n").repeat(i * 10)).unwrap(); }
    r
}
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 24) as u8 }).collect()
}
fn all(d: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut v = vec![];
    let mut t = vec![d.to_path_buf()];
    while let Some(x) = t.pop() {
        for e in std::fs::read_dir(&x).unwrap().flatten() {
            let p = e.path();
            let n = p.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() { v.push((n, None)); t.push(p); } else { v.push((n, Some(std::fs::read(p).unwrap()))); }
        }
    }
    v.sort();
    v
}
fn plan(src: &Path, to: &Path, format: Format, level: Level, password: &str, split: Split) -> Plan {
    Plan { inputs: vec![src.to_path_buf()], to: to.to_path_buf(), format, level, password: password.into(), hide_names: true, split }
}
fn unpack(p: &Path, d: &Path, pw: &str) -> Res<Report> {
    let c = Ctx::default();
    let (a, pw) = find_password(p, &[pw.to_string()], "th", &c)?;
    let f = folder_for(&a, d, Into_::OwnFolder);
    extract(&a, &Job { folder: &f, password: &pw, pick: None, existing: Existing::KeepBoth }, &c)
}

#[test]
fn everything_made_can_be_opened_again() {
    let d = tempfile::tempdir().unwrap();
    let src = tree(d.path());
    for f in Format::ALL {
        for (level, pw, split) in [(Level::Fast, "", Split::No), (Level::Best, "", Split::Parts(100_000)), (Level::Normal, "ลับ s3", Split::No), (Level::Store, "x", Split::Parts(70_000))] {
            if !pw.is_empty() && !f.locks() { continue; }
            let o = d.path().join(format!("o-{}-{level:?}", f.ext()));
            std::fs::create_dir(&o).unwrap();
            let c = Ctx::default();
            let m = create(&plan(&src, &o.join("ชุด"), f, level, pw, split), &c).unwrap_or_else(|e| panic!("{f:?} {level:?}: {e:?}"));
            assert_eq!(m.files.len() > 1, split != Split::No, "{f:?} {level:?}");
            assert_eq!(m.count, 54);
            assert_eq!(std::fs::read_dir(&o).unwrap().count(), m.files.len(), "nothing left over");
            if !pw.is_empty() { assert_eq!(unpack(&m.files[0], &o, "wrong").unwrap_err(), Fail::Password, "{f:?}"); }
            // any part may be opened
            let r = unpack(m.files.last().unwrap(), &o, pw).unwrap_or_else(|e| panic!("{f:?} {level:?}: {e:?}"));
            assert!(r.bad.is_empty() && r.skipped.is_empty(), "{f:?} {r:?}");
            assert_eq!(all(&r.folder.join("งานของฉัน")), all(&src), "{f:?} {level:?}");
            let t = r.folder.join("งานของฉัน/a.txt").metadata().unwrap().modified().unwrap().duration_since(src.join("a.txt").metadata().unwrap().modified().unwrap());
            assert!(t.map_or_else(|e| e.duration(), |x| x).as_secs() <= 2, "{f:?} keeps the time");
        }
    }
}

#[test]
fn separate_zips_open_by_themselves() {
    let d = tempfile::tempdir().unwrap();
    let src = tree(d.path());
    let c = Ctx::default();
    for pw in ["", "ลับ"] {
    let m = create(&plan(&src, &d.path().join("ส่ง"), Format::Zip, Level::Normal, pw, Split::Separate(310_000)), &c).unwrap();
    assert!(m.files.len() >= 2, "{m:?}");
    let o = d.path().join(format!("back{pw}"));
    std::fs::create_dir(&o).unwrap();
    for f in &m.files {
        assert!(f.metadata().unwrap().len() <= 310_000);
        let a = open(f, "", "th", &c).unwrap();
        let r = extract(&a, &Job { folder: &o, password: pw, pick: None, existing: Existing::Skip }, &c).unwrap();
        assert!(r.bad.is_empty() && r.skipped.is_empty());
    }
    assert_eq!(all(&o.join("งานของฉัน")), all(&src));
    }
    // the picture alone is over 100 KB and cannot get smaller
    match create(&plan(&src, &d.path().join("เล็ก"), Format::Zip, Level::Normal, "", Split::Separate(100_000)), &c) { Err(Fail::TooBigForPart(v)) => assert_eq!(v, ["งานของฉัน/sub/รูป น้ำตก.jpg"]), x => panic!("{x:?}") }
    assert!(!std::fs::read_dir(d.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("adt-new")));
}

fn zip_with(p: &Path, files: &[(&[u8], &[u8])]) {
    // written by hand: the zip crate only writes UTF-8 names
    let (mut o, mut cd) = (Vec::new(), Vec::new());
    for (n, c) in files {
        let at = o.len() as u32;
        let crc = crc32fast::hash(c);
        let mut h = vec![];
        h.extend(20u16.to_le_bytes()); h.extend([0; 4]); h.extend(0u16.to_le_bytes()); h.extend(0x5000u16.to_le_bytes().iter().rev().map(|_| 0x21u8)); h.extend(crc.to_le_bytes());
        h.extend((c.len() as u32).to_le_bytes()); h.extend((c.len() as u32).to_le_bytes()); h.extend((n.len() as u16).to_le_bytes()); h.extend([0; 2]);
        o.extend(b"PK\x03\x04"); o.extend(&h); o.extend(*n); o.extend(*c);
        cd.extend(b"PK\x01\x02"); cd.extend(20u16.to_le_bytes()); cd.extend(&h); cd.extend([0; 10]); cd.extend(at.to_le_bytes()); cd.extend(*n);
    }
    let at = o.len() as u32;
    o.extend(&cd);
    o.extend(b"PK\x05\x06"); o.extend([0; 4]); o.extend((files.len() as u16).to_le_bytes()); o.extend((files.len() as u16).to_le_bytes()); o.extend((cd.len() as u32).to_le_bytes()); o.extend(at.to_le_bytes()); o.extend([0; 2]);
    std::fs::write(p, o).unwrap();
}

#[test]
fn thai_names_from_old_windows() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("เก่า.zip");
    let th = |s: &str| encoding_rs::WINDOWS_874.encode(s).0.into_owned();
    zip_with(&p, &[(&th("รายงาน/สรุปยอดขาย ปี 2549.xls"), b"one"), (&th("รายงาน/ที่ดิน.doc"), b"two")]);
    let c = Ctx::default();
    let mut a = open(&p, "", "en", &c).unwrap();
    assert_eq!(a.charset, Some(names::Charset::Thai));
    assert_eq!(a.entries[0].name, "รายงาน/สรุปยอดขาย ปี 2549.xls");
    a.set_charset(names::Charset::Western);
    assert_ne!(a.entries[0].name, "รายงาน/สรุปยอดขาย ปี 2549.xls");
    a.set_charset(names::Charset::Thai);
    let f = folder_for(&a, d.path(), Into_::Smart);
    assert_eq!(f, d.path());
    let r = extract(&a, &Job { folder: &f, password: "", pick: None, existing: Existing::KeepBoth }, &c).unwrap();
    assert_eq!(std::fs::read(d.path().join("รายงาน/ที่ดิน.doc")).unwrap(), b"two");
    assert_eq!(r.show, Some(d.path().join("รายงาน")));
    // once more: the folder is there now, so nothing is mixed into it
    assert_eq!(folder_for(&a, d.path(), Into_::Smart), d.path().join("เก่า"));
}

#[test]
fn a_hostile_archive_stays_in_its_folder() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("evil.zip");
    zip_with(&p, &[(b"../../out.txt", b"x"), (b"/abs.txt", b"x"), (b"ok.txt", b"1"), (b"OK.txt", b"2"), (b"con.txt", b"3"), (b"a\\..\\..\\up.txt", b"x")]);
    let r = unpack(&p, d.path(), "").unwrap();
    assert_eq!(r.skipped.iter().filter(|s| s.1 == Skipped::Escapes).count(), 3, "{r:?}");
    let names: Vec<String> = all(&r.folder).into_iter().map(|x| x.0).collect();
    assert_eq!(names, ["OK (2).txt", "_con.txt", "ok.txt"]);
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
}

#[test]
fn existing_files() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("z.zip");
    zip_with(&p, &[(b"a.txt", b"new")]);
    let o = d.path().join("o");
    std::fs::create_dir(&o).unwrap();
    std::fs::write(o.join("a.txt"), "old").unwrap();
    let c = Ctx::default();
    let a = open(&p, "", "", &c).unwrap();
    let go = |e| extract(&a, &Job { folder: &o, password: "", pick: None, existing: e }, &c).unwrap();
    assert_eq!(go(Existing::Skip).files, 0);
    assert_eq!(std::fs::read(o.join("a.txt")).unwrap(), b"old");
    go(Existing::KeepBoth);
    assert_eq!(std::fs::read(o.join("a (2).txt")).unwrap(), b"new");
    go(Existing::Overwrite);
    assert_eq!(std::fs::read(o.join("a.txt")).unwrap(), b"new");
    assert_eq!(std::fs::read_dir(&o).unwrap().count(), 2);
}

#[test]
fn picks_and_cancel() {
    let d = tempfile::tempdir().unwrap();
    let src = tree(d.path());
    let c = Ctx::default();
    for f in [Format::Zip, Format::SevenZ, Format::TarZst] {
        let m = create(&plan(&src, &d.path().join("p"), f, Level::Fast, "", Split::No), &c).unwrap();
        let a = open(&m.files[0], "", "", &c).unwrap();
        let i = a.entries.iter().position(|e| e.name.ends_with("n7.txt")).unwrap();
        let o = d.path().join(format!("pick{}", f.ext()));
        let r = extract(&a, &Job { folder: &o, password: "", pick: Some(&HashSet::from([i])), existing: Existing::KeepBoth }, &c).unwrap();
        assert_eq!(r.files, 1);
        assert_eq!(std::fs::read(o.join("งานของฉัน/sub/n7.txt")).unwrap(), std::fs::read(src.join("sub/n7.txt")).unwrap());
        let stop = Ctx::default();
        stop.cancel.store(true, Ordering::Relaxed);
        let n = std::fs::read_dir(d.path()).unwrap().count();
        assert_eq!(create(&plan(&src, &d.path().join("q"), f, Level::Fast, "", Split::Parts(65536)), &stop).unwrap_err(), Fail::Cancelled);
        assert_eq!(extract(&a, &Job { folder: &d.path().join("none"), password: "", pick: None, existing: Existing::KeepBoth }, &stop).unwrap_err(), Fail::Cancelled);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), n, "{f:?} leaves nothing behind");
    }
}

#[test]
fn broken_zips_give_back_what_is_whole() {
    let d = tempfile::tempdir().unwrap();
    let src = tree(d.path());
    let c = Ctx::default();
    let m = create(&plan(&src, &d.path().join("b"), Format::Zip, Level::Normal, "", Split::No), &c).unwrap();
    let good = std::fs::read(&m.files[0]).unwrap();
    // cut off: no list of contents
    let cut = d.path().join("cut.zip");
    std::fs::write(&cut, &good[..good.len() * 2 / 3]).unwrap();
    assert!(open(&cut, "", "", &c).is_err());
    let s = repair::salvage(&cut, "th", &c).unwrap();
    assert!(s.good > 0 && s.lost.len() <= 1, "{s:?}");
    let a = open(&s.file, "", "", &c).unwrap();
    assert!(test(&a, "", &c).unwrap().bad.is_empty());
    // one broken place in the picture
    let mut bad = good.clone();
    let at = bad.windows(4).position(|w| w == [0, 0, 0x4D, 0x79]).unwrap_or(bad.len() / 2);
    bad[at + 5000] ^= 0xFF;
    let hole = d.path().join("hole.zip");
    std::fs::write(&hole, &bad).unwrap();
    let a = open(&hole, "", "", &c).unwrap();
    let t = test(&a, "", &c).unwrap();
    assert_eq!(t.bad.len(), 1, "{t:?}");
    let s = repair::salvage(&hole, "th", &c).unwrap();
    assert_eq!((s.good, s.lost.len()), (53, 1), "{s:?}");
}

#[test]
fn single_streams_and_endings() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("notes.txt.gz");
    let mut g = flate2::write::GzEncoder::new(File::create(&p).unwrap(), flate2::Compression::fast());
    g.write_all(b"text").unwrap();
    g.finish().unwrap();
    let r = unpack(&p, d.path(), "").unwrap();
    assert_eq!(std::fs::read(r.folder.join("notes.txt")).unwrap(), b"text");
    // .xz made of two streams
    let p = d.path().join("two.xz");
    let mut b = vec![];
    for t in ["one ", "two"] { let mut x = liblzma::write::XzEncoder::new(vec![], 6); x.write_all(t.as_bytes()).unwrap(); b.extend(x.finish().unwrap()); }
    std::fs::write(&p, b).unwrap();
    let r = unpack(&p, d.path(), "").unwrap();
    assert_eq!(std::fs::read(r.folder.join("two")).unwrap(), b"one two");
    for (n, s) in [("a.tar.gz", "a"), ("งาน v1.2.zip", "งาน v1.2"), ("x.7z.001", "x"), ("m.part01.rar", "m"), ("m.part.zip", "m.part"), ("plain", "plain")] { assert_eq!(stem_of(Path::new(n)), s); }
    std::fs::write(d.path().join("no.zip"), "just text, not an archive").unwrap();
    assert!(matches!(open(&d.path().join("no.zip"), "", "", &Ctx::default()), Err(Fail::Unsupported(_))));
    std::fs::write(d.path().join("v.7z.003"), "x").unwrap();
    assert_eq!(open(&d.path().join("v.7z.003"), "", "", &Ctx::default()).err(), Some(Fail::MissingPart("v.7z.001".into())));
}

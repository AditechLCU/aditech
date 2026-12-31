//! Builds `seed/index.json.gz` from git checkouts:
//! `cargo run --release -p ecu-db --example build_seed -- <out.gz> owner/repo=<dir> …`
use std::sync::atomic::AtomicBool;

use ecu_db::{checkout::Checkout, discover, parsers::Registry, seed, Db};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("output file");
    let dir = std::env::temp_dir().join(format!("ecudb-seed-{}", std::process::id()));
    let db = Db::open(&dir).unwrap();
    let reg = Registry::builtin();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for a in args {
        let (name, path) = a.split_once('=').expect("owner/repo=dir");
        let id = db.add_github(name, true).unwrap();
        let opt = discover::Options { force: true, read_firmware: true };
        let r = rt.block_on(discover::sync(&db, id, &Checkout { dir: path.into() }, &reg, opt, &AtomicBool::new(false), |_| {}));
        println!("{name}: {r:?}");
    }
    println!("{:#?}", db.stats().unwrap());
    let z = seed::export(&db).unwrap();
    println!("{} bytes, database in {}", z.len(), dir.display());
    std::fs::write(out, z).unwrap();
}

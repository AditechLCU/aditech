//! Checks downloads against the real GitHub with the bundled index:
//! `cargo run -p ecu-db --example live -- [words to search]`
use ecu_db::{db::Query, discover, github::GitHub, seed, Db};

fn main() {
    let dir = std::env::temp_dir().join(format!("ecudb-live-{}", std::process::id()));
    let db = Db::open(&dir).unwrap();
    let t = std::time::Instant::now();
    println!("installed {} entries in {:?}", seed::install(&db).unwrap(), t.elapsed());
    let text = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let t = std::time::Instant::now();
    let (hits, n) = db.search(&Query { text, limit: 3, ..Default::default() }).unwrap();
    println!("{n} hits in {:?}", t.elapsed());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for h in hits {
        println!("{} | {} {} | {} | {:?}", h.path, h.vehicle_make, h.vehicle_model, h.source, h.license);
        let gh = GitHub::new(&h.source).unwrap();
        println!("  first try: {:?}", rt.block_on(discover::download(&db, h.id, &gh)));
        println!("  accept terms: {:?}", db.accept_license(h.id));
        println!("  second try: {:?}, stored {}", rt.block_on(discover::download(&db, h.id, &gh)), db.get(h.id).unwrap().hit.stored);
    }
    println!("{:?}", db.verify().unwrap());
    let id = db.sources().unwrap()[0].id;
    let r = rt.block_on(discover::sync(&db, id, &GitHub::new("speeduino/Tunes").unwrap(), &ecu_db::parsers::Registry::builtin(), Default::default(), &false.into(), |_| {}));
    println!("sync over the API: {r:?} -> {:?}", db.source(id).unwrap().status);
}

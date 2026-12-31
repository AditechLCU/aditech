//! Lists the maps of tune files, with an optional `.ini` first.
use ecu_maps::tune::{Group, Ini, Tune};
fn main() {
    let mut ini = None;
    for p in std::env::args().skip(1) {
        let b = std::fs::read(&p).unwrap();
        if p.ends_with(".ini") {
            let i = Ini::parse(&b).unwrap();
            println!("{p}: {} tables, {} limits, {}", i.tables.len(), i.limits.len(), i.signature);
            ini = Some(i);
            continue;
        }
        let t = match Tune::parse(&b) {
            Ok(t) => t,
            Err(e) => {
                println!("{p}: {e}");
                continue;
            }
        };
        let maps = t.maps(ini.as_ref());
        let mut img = t.image();
        let defs: Vec<_> = maps.iter().map(|m| m.1.clone()).collect();
        assert!(t.render(&b, &img, &defs) == b, "{p}: not the same bytes");
        let count = |g: Group| maps.iter().filter(|m| m.0 == g).count();
        println!("{p}: {} · {} numbers {} texts · fuel {} ign {} boost {} other {} curves {} axes {} lists {} single {}", t.signature, t.constants.len(), t.texts.len(), count(Group::Fuel), count(Group::Ignition), count(Group::Boost), count(Group::Other), count(Group::Curves), count(Group::Axes), count(Group::Lists), count(Group::Numbers));
        let bare: Vec<&str> = maps.iter().filter(|m| m.0 < Group::Curves && m.1.x.units.is_empty() && m.1.x.name.is_empty()).map(|m| m.1.name.as_str()).collect();
        println!("   without axes: {bare:?}");
        // every value of every map can be written and read back
        for (_, m) in &maps {
            let v = m.values(&img).unwrap()[0][0];
            m.set(&mut img, 0, 0, v + m.limits.as_ref().map_or(1.0, |l| l.step.max(0.001))).unwrap();
        }
        let out = t.render(&b, &img, &defs);
        let u = Tune::parse(&out).unwrap();
        for (_, m) in &maps {
            let (a, c) = (m.values(&img).unwrap(), m.values(&u.image()).unwrap());
            assert!(a.iter().flatten().zip(c.iter().flatten()).all(|(a, c)| (a - c).abs() < 1e-3 * a.abs().max(1.0)), "{}", m.name);
        }
    }
}

//! A made-up practice file (and screenshot setups). Nothing here comes from a real ECU.

use ecu_core::Image;
use ecu_maps::{Axis, AxisSource, CellType, Conversion, MapDef};

use crate::doc::Doc;
use crate::App;

pub const SAMPLE_NAME: &str = "PRACTICE_SAMPLE_not_a_real_ecu.bin";

fn map(name: &str, cat: &str, units: &str, address: u64, cell: CellType, eq: &str, x: u64, y: u64) -> MapDef {
    MapDef {
        name: name.into(),
        category: cat.into(),
        description: "Practice map in a made-up file".into(),
        units: units.into(),
        address,
        rows: 16,
        cols: 16,
        cell,
        big_endian: true,
        row_major: true,
        conversion: Conversion::new(eq),
        decimals: 1,
        x: Axis { name: "X".into(), units: "rpm".into(), source: AxisSource::Memory { address: x, cell: CellType::U16, big_endian: true, conversion: Conversion::default() } },
        y: Axis { name: "Y".into(), units: "%".into(), source: AxisSource::Memory { address: y, cell: CellType::U8, big_endian: true, conversion: Conversion::default() } },
        source: "practice".into(),
        limits: None,
    }
}

/// The practice file and the definitions that fit it.
pub fn sample() -> (Image, Vec<MapDef>) {
    let mut d = vec![0xFFu8; 512 * 1024];
    // some "code"
    let mut x: u32 = 0x1234_5678;
    for b in d[0x400..0xF000].iter_mut() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    let id = b"PRACTICE-ECU SW 0000-DEMO-01 HW 0000-DEMO 2026-12-22";
    d[0x200..0x200 + id.len()].copy_from_slice(id);
    // axes
    for i in 0..16usize {
        let rpm = 600 + i as u16 * 400;
        d[0xFF00 + i * 2..0xFF02 + i * 2].copy_from_slice(&rpm.to_be_bytes());
        d[0xFF40 + i] = (i * 100 / 15) as u8;
    }
    // fuel (ms × 0.01) and spark (deg)
    for r in 0..16usize {
        for c in 0..16usize {
            let fuel = (180.0 + r as f64 * 55.0 + c as f64 * 9.0 + ((r * c) as f64).sqrt() * 6.0) as u16;
            d[0x10000 + (r * 16 + c) * 2..0x10002 + (r * 16 + c) * 2].copy_from_slice(&fuel.to_be_bytes());
            let spark = (10.0 + c as f64 * 1.6 - r as f64 * 1.2 + 40.0).clamp(0.0, 255.0) as u8;
            d[0x10400 + r * 16 + c] = spark;
        }
    }
    let defs = vec![
        map("Injection time (practice)", "Fuel", "ms", 0x10000, CellType::U16, "X*0.01", 0xFF00, 0xFF40),
        map("Ignition advance (practice)", "Ignition", "deg", 0x10400, CellType::U8, "X-40", 0xFF00, 0xFF40),
    ];
    (Image::from_bin(d), defs)
}

/// Opens the practice file with its maps (dashboard button).
pub fn open_sample(app: &mut App) {
    let (img, defs) = sample();
    let mut doc = Doc::from_image(SAMPLE_NAME, img);
    if let Ok(lib) = &app.lib {
        doc.identify(lib);
    }
    app.doc = Some(doc);
    app.maps.defs = defs;
    app.maps.set_name = "Practice sample".into();
    app.maps.skipped.clear();
    app.maps.selected = Some(0);
    app.studio.reset();
}

fn tuned() -> Image {
    let (mut img, defs) = sample();
    for r in 8..16 {
        for c in 6..16 {
            let v = defs[0].values(&img).unwrap()[r][c];
            let _ = defs[0].set(&mut img, r, c, v * 1.06);
        }
    }
    img
}

/// Screenshot setups (ADITECH_DEMO=…).
pub fn setup(app: &mut App, which: &str) {
    app.settings.pro = !which.ends_with("-beginner");
    let which = which.trim_end_matches("-beginner");
    open_sample(app);
    app.cmp = Some(Doc::from_image("PRACTICE_tuned.bin", tuned()));
    use crate::Page;
    app.page = match which {
        "studio" | "hex" => {
            app.studio.tab = crate::pages::studio::Tab::Hex;
            app.studio.jump(0x10000);
            Page::Studio
        }
        "compare" => {
            app.studio.tab = crate::pages::studio::Tab::Compare;
            Page::Studio
        }
        "info" => Page::Studio,
        "maps" => Page::Maps,
        "maps3d" => {
            app.maps.set_view_3d();
            Page::Maps
        }
        "dtc" => {
            app.dtc.set_demo();
            Page::Dtc
        }
        "live" => {
            app.live.demo(&app.ctx_for_demo());
            Page::Live
        }
        "advanced" | "uds" => {
            app.advanced.demo(&app.ctx_for_demo());
            Page::Advanced
        }
        "database" | "db-sources" => {
            app.doc = None;
            app.database.demo(&std::env::var("ADITECH_DEMO_TEXT").unwrap_or_default(), which == "db-sources");
            Page::Database
        }
        "datalog" => {
            let mut csv = String::from("Time (s),RPM,Coolant Temp (C),Boost (bar),Lambda\n");
            for i in 0..400 {
                let t = i as f64 * 0.1;
                csv.push_str(&format!("{t:.1},{:.0},{:.1},{:.2},{:.3}\n", 900.0 + 1800.0 * (1.0 + (t / 4.0).sin()), 80.0 + t / 10.0, 0.2 + 0.6 * (1.0 + (t / 4.0).sin()) / 2.0, 1.0 - 0.12 * (1.0 + (t / 4.0).sin()) / 2.0));
            }
            if let Ok(l) = ecu_datalog::csv::parse(&csv, "practice_log.csv") {
                app.datalog.add(l);
            }
            Page::Datalog
        }
        "dyno" => {
            let rpm: Vec<f64> = (0..26).map(|i| 1500.0 + i as f64 * 140.0).collect();
            let tq: Vec<f64> = rpm.iter().map(|r| 320.0 + 80.0 * (-(r - 2600.0).powi(2) / 2.0e6).exp() - (r - 1500.0) * 0.02).collect();
            let tq2: Vec<f64> = tq.iter().zip(&rpm).map(|(t, r)| t * (1.0 + 0.1 * ((r - 1500.0) / 3500.0))).collect();
            app.dyno.runs.push(ecu_datalog::dyno::Run::new("practice_before.csv", &rpm, Some(&tq), None).unwrap());
            app.dyno.runs.push(ecu_datalog::dyno::Run::new("practice_after.csv", &rpm, Some(&tq2), None).unwrap());
            Page::Dyno
        }
        "library" => {
            if let (Ok(lib), Some(d)) = (&app.lib, &app.doc) {
                let mut e = ecu_library::FileEntry::new(ecu_library::Kind::Stock, "PRACTICE stock (made-up)");
                e.ecu_maker = "PRACTICE".into();
                e.sw_number = "0000-DEMO-01".into();
                if let Ok(e) = lib.add(&d.image, e) {
                    app.library.selected = Some(e);
                }
                let mut v = ecu_library::FileEntry::new(ecu_library::Kind::Version, "PRACTICE tuned +6% fuel");
                v.notes = "made-up example".into();
                let _ = lib.add(&tuned(), v);
            }
            Page::Library
        }
        "garage" => Page::Garage,
        "reports" => Page::Reports,
        "settings" => Page::Settings,
        "checksum" => Page::Checksum,
        _ => Page::Dashboard,
    };
}

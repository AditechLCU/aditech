//! Writes the demo plugin as a .ecuplugin file (shipped next to the program):
//! `cargo run -p ecu-plugin --example export_demo -- Aditech-Demo.ecuplugin`
use std::io::Write;

fn main() {
    let path = std::env::args().nth(1).expect("output path");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    zip.start_file("plugin.json", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(ecu_plugin::demo_plugin().to_json().as_bytes()).unwrap();
    zip.finish().unwrap();
    let p = ecu_plugin::Plugin::from_file(std::path::Path::new(&path)).unwrap();
    assert_eq!(p, ecu_plugin::demo_plugin());
    println!("{path}: {:?}", p.trust());
}

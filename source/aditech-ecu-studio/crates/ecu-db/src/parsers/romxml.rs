//! RomRaider and ECUFlash XML definitions. One file can describe hundreds of ROMs.

use std::collections::BTreeSet;

use super::{child_text, license_lines, xml, FormatParser, Input};
use crate::model::*;
use crate::{Error, Result};

pub struct RomRaider;
pub struct EcuFlash;
/// RomRaider logger definitions: which live values each ECU can report.
pub struct Logger;

impl FormatParser for Logger {
    fn id(&self) -> &str {
        "romlogger"
    }
    fn name(&self) -> &str {
        "RomRaider Logger XML"
    }
    fn category(&self) -> Category {
        Category::LogDefinition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["xml"]
    }
    fn detect(&self, i: &Input) -> bool {
        let h = &i.text()[..];
        // the older form has <ecus> as its root
        h.contains("<parameter") && (h.contains("<logger") && h.contains("<protocol") || h.contains("<ecus>"))
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let doc = xml(i.text())?;
        let mut m = Meta::default();
        let count = |tag: &str| doc.descendants().filter(|n| n.tag_name().name() == tag).count();
        for (k, tag) in [("parameters", "parameter"), ("switches", "switch"), ("ecu_parameters", "ecuparam")] {
            m.fact(k, count(tag));
        }
        for e in doc.descendants().filter(|n| n.tag_name().name() == "ecu") {
            for id in e.attribute("id").unwrap_or("").split(',') {
                m.ident(IdentKind::EcuId, id, "");
            }
        }
        m.fact("protocols", doc.descendants().filter(|n| n.tag_name().name() == "protocol").filter_map(|n| n.attribute("id")).collect::<Vec<_>>().join(", "));
        let notes: String = doc.root().children().filter(|n| n.is_comment()).filter_map(|n| n.text()).collect::<Vec<_>>().join("\n");
        m.license_text = license_lines(&notes);
        Ok(m)
    }
}

fn is_rom_xml(i: &Input) -> (bool, bool) {
    // a long comment may come first, so look past the first 4 KB
    let t = i.text();
    let mut at = t.len().min(65536);
    while !t.is_char_boundary(at) {
        at -= 1;
    }
    let h = t[..at].to_ascii_lowercase();
    (h.contains("<roms"), h.contains("<rom>") || h.contains("<rom "))
}

impl FormatParser for RomRaider {
    fn id(&self) -> &str {
        "romraider"
    }
    fn name(&self) -> &str {
        "RomRaider XML"
    }
    fn category(&self) -> Category {
        Category::Definition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["xml"]
    }
    fn detect(&self, i: &Input) -> bool {
        is_rom_xml(i).0
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        roms(i)
    }
}

impl FormatParser for EcuFlash {
    fn id(&self) -> &str {
        "ecuflash"
    }
    fn name(&self) -> &str {
        "ECUFlash XML"
    }
    fn category(&self) -> Category {
        Category::Definition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["xml"]
    }
    fn detect(&self, i: &Input) -> bool {
        let (many, one) = is_rom_xml(i);
        one && !many
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        roms(i)
    }
}

fn join(set: &BTreeSet<String>, max: usize) -> String {
    let mut s = set.iter().take(max).cloned().collect::<Vec<_>>().join(", ");
    if set.len() > max {
        s.push_str(", …");
    }
    s
}

fn roms(i: &Input) -> Result<Meta> {
    let doc = xml(i.text())?;
    let mut m = Meta::default();
    let (mut makes, mut models, mut years, mut cpus, mut bases) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), 0usize);
    let (mut count, mut tables) = (0usize, 0usize);
    for rom in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "rom") {
        count += 1;
        tables += rom.children().filter(|c| c.tag_name().name() == "table").count();
        let Some(id) = rom.children().find(|c| c.tag_name().name() == "romid") else { continue };
        let f = |k: &str| child_text(id, k).to_string();
        let xmlid = f("xmlid");
        // a base only holds what several ROMs share
        if xmlid.to_uppercase().contains("BASE") {
            bases += 1;
            if m.title.is_empty() {
                m.title = xmlid;
            }
            continue;
        }
        let label = [f("make"), f("model"), f("submodel"), f("year"), f("market"), f("transmission")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        m.ident(IdentKind::Calibration, &xmlid, &label);
        let cal = f("internalidstring");
        if norm(&cal) != norm(&xmlid) {
            m.ident(IdentKind::Calibration, &cal, &label);
        }
        m.ident(IdentKind::EcuId, &f("ecuid"), &label);
        for (set, k) in [(&mut makes, "make"), (&mut years, "year"), (&mut cpus, "memmodel")] {
            let v = f(k);
            if !v.is_empty() {
                set.insert(v);
            }
        }
        let model = format!("{} {}", f("model"), f("submodel")).trim().to_string();
        if !model.is_empty() {
            models.insert(model);
        }
    }
    if count == 0 {
        return Err(Error::Parse("no <rom> in this file".into()));
    }
    m.vehicle_make = join(&makes, 4);
    m.vehicle_model = join(&models, 6);
    m.years = join(&years, 12);
    let single = m.first(IdentKind::Calibration).to_string();
    if count - bases == 1 {
        m.title = format!("{single} {}", m.idents[0].label).trim().to_string();
    } else if count > bases {
        m.title = String::new();
    }
    m.fact("roms", count - bases);
    m.fact("tables", tables);
    m.fact("cpu", join(&cpus, 6));
    let notes: String = doc.root().children().filter(|n| n.is_comment()).filter_map(|n| n.text()).collect::<Vec<_>>().join("\n");
    m.license_text = license_lines(&notes);
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_roms() {
        let x = "<?xml version=\"1.0\"?><!DOCTYPE roms SYSTEM \"x.dtd\"><roms><rom><romid><xmlid>16BITBASE</xmlid><make>Subaru</make></romid><table name=\"a\"/></rom>
<rom base=\"16BITBASE\"><romid><xmlid>A4SG900C</xmlid><internalidstring>A4SG900C</internalidstring><ecuid>1B14400305</ecuid><year>02</year><market>USDM</market><make>Subaru</make><model>Impreza</model><submodel>WRX</submodel></romid></rom>
<rom><romid><xmlid>A2WC510N</xmlid><ecuid>2F12785206</ecuid><make>Subaru</make><model>Legacy</model></romid></rom></roms>";
        let i = Input::new("ecu_defs.xml", x.as_bytes());
        assert!(RomRaider.detect(&i) && !EcuFlash.detect(&i));
        let m = RomRaider.parse(&i).unwrap();
        assert_eq!(m.facts["roms"], "2");
        assert_eq!(m.vehicle_make, "Subaru");
        assert_eq!(m.vehicle_model, "Impreza WRX, Legacy");
        let e: Vec<_> = m.idents.iter().filter(|i| i.kind == IdentKind::EcuId).collect();
        assert_eq!(e[0].value, "1B14400305");
        assert_eq!(e[0].label, "Subaru Impreza WRX 02 USDM");
        assert!(!m.idents.iter().any(|i| i.value.contains("BASE")));
    }

    #[test]
    fn single_rom_is_ecuflash() {
        let x = "<rom><romid><xmlid>A2UG000J</xmlid><make>Subaru</make><model>Impreza</model><submodel>STi</submodel></romid><include>32BITBASE</include></rom>";
        let i = Input::new("A2UG000J.xml", x.as_bytes());
        assert!(EcuFlash.detect(&i) && !RomRaider.detect(&i));
        assert_eq!(EcuFlash.parse(&i).unwrap().title, "A2UG000J Subaru Impreza STi");
        assert!(!EcuFlash.detect(&Input::new("pom.xml", b"<project><rom-tool/></project>")));
    }
}

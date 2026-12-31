//! TunerStudio tunes (MSQ) and firmware definitions (INI): Speeduino, rusEFI, FOME, MegaSquirt.

use super::{license_lines, xml, FormatParser, Input};
use crate::model::*;
use crate::Result;

pub struct Msq;
pub struct TsIni;

/// Open-source and aftermarket ECUs name themselves in the signature.
fn maker(signature: &str) -> &'static str {
    let s = signature.to_lowercase();
    if s.contains("speeduino") {
        "Speeduino"
    } else if s.contains("fome") {
        "FOME"
    } else if s.contains("rusefi") {
        "rusEFI"
    } else if s.starts_with("ms") || s.contains("megasquirt") {
        "MegaSquirt"
    } else {
        ""
    }
}

impl FormatParser for Msq {
    fn id(&self) -> &str {
        "msq"
    }
    fn name(&self) -> &str {
        "TunerStudio MSQ"
    }
    fn category(&self) -> Category {
        Category::Calibration
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["msq"]
    }
    fn detect(&self, i: &Input) -> bool {
        i.head().contains("<msq")
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let doc = xml(i.text())?;
        let mut m = Meta::default();
        let find = |n: &str| doc.descendants().find(|c| c.tag_name().name() == n);
        if let Some(v) = find("versionInfo") {
            let sig = v.attribute("signature").unwrap_or("");
            m.fact("signature", sig);
            m.fact("firmware", v.attribute("firmwareInfo").unwrap_or(""));
            m.fact("pages", v.attribute("nPages").unwrap_or(""));
            m.ecu_maker = maker(sig).into();
            m.ident(IdentKind::Software, sig, "firmware signature");
        }
        if let Some(b) = find("bibliography") {
            // the "author" attribute is the program that wrote the file, not a person
            m.fact("written_by", b.attribute("author").unwrap_or(""));
            m.fact("written", b.attribute("writeDate").unwrap_or(""));
            let c = b.attribute("tuneComment").unwrap_or("");
            m.description = clip(&regex::Regex::new("<[^>]*>").unwrap().replace_all(c, " "), 240);
            m.license_text = license_lines(c);
        }
        m.fact("constants", doc.descendants().filter(|c| c.tag_name().name() == "constant").count());
        Ok(m)
    }
}

impl FormatParser for TsIni {
    fn id(&self) -> &str {
        "ini"
    }
    fn name(&self) -> &str {
        "TunerStudio INI"
    }
    fn category(&self) -> Category {
        Category::Definition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["ini"]
    }
    fn detect(&self, i: &Input) -> bool {
        let t = i.text();
        t.contains("[MegaTune]") || t.contains("[TunerStudio]")
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let mut m = Meta::default();
        let mut tables = 0;
        let mut section = String::new();
        for l in i.text().lines() {
            let l = l.split(';').next().unwrap_or("").trim();
            if l.starts_with('[') {
                section = l.trim_matches(['[', ']']).to_string();
            } else if let Some((k, v)) = l.split_once('=') {
                let v = v.trim().trim_matches('"');
                match k.trim() {
                    "signature" if m.ecu_maker.is_empty() => {
                        m.fact("signature", v);
                        m.ecu_maker = maker(v).into();
                        m.ident(IdentKind::Software, v, "firmware signature");
                    }
                    "table" if section == "TableEditor" => tables += 1,
                    _ => {}
                }
            }
        }
        m.fact("tables", tables);
        m.title = m.facts.get("signature").cloned().unwrap_or_default();
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeduino_tune() {
        let x = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><msq xmlns=\"http://www.msefi.com/:msq\"><bibliography author=\"TunerStudio MS Lite! 3.1.08\" tuneComment=\"&lt;html&gt;Base tune&lt;/html&gt;\" writeDate=\"Thu Apr 18\"/><versionInfo fileFormat=\"5.0\" firmwareInfo=\"Speeduino+202202\" nPages=\"15\" signature=\"speeduino 202305\"/><page><constant name=\"a\">1</constant></page></msq>";
        let m = Msq.parse(&Input::new("a.msq", x.as_bytes())).unwrap();
        assert_eq!(m.ecu_maker, "Speeduino");
        assert_eq!(m.first(IdentKind::Software), "speeduino 202305");
        assert_eq!(m.description, "Base tune");
        assert!(m.author.is_empty());
        assert_eq!(m.facts["constants"], "1");
    }

    #[test]
    fn ini_signature() {
        let i = Input::new("rusefi.ini", b"[MegaTune]\nsignature = \"rusEFI master.2024.01.01.proteus.123\" ; x\n[TableEditor]\n table = veTableTbl, x, \"VE\", 1\n");
        assert!(TsIni.detect(&i));
        assert!(!TsIni.detect(&Input::new("setup.ini", b"[General]\na=1")));
        let m = TsIni.parse(&i).unwrap();
        assert_eq!((m.ecu_maker.as_str(), m.facts["tables"].as_str()), ("rusEFI", "1"));
    }
}

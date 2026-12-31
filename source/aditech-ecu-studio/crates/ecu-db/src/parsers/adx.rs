//! TunerPro ADX (live data definitions).

use super::{child_text, license_lines, xml, FormatParser, Input};
use crate::model::*;
use crate::Result;

pub struct Adx;

impl FormatParser for Adx {
    fn id(&self) -> &str {
        "adx"
    }
    fn name(&self) -> &str {
        "TunerPro ADX"
    }
    fn category(&self) -> Category {
        Category::LogDefinition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["adx"]
    }
    fn detect(&self, i: &Input) -> bool {
        i.head().to_uppercase().contains("<ADXFORMAT")
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let doc = xml(i.text())?;
        let root = doc.root_element();
        let mut m = Meta::default();
        m.fact("format_version", root.attribute("version").unwrap_or(""));
        if let Some(h) = root.children().find(|c| c.tag_name().name() == "ADXHEADER") {
            let desc = child_text(h, "desc");
            m.title = clip(child_text(h, "deftitle"), 160);
            if m.title.is_empty() {
                m.title = clip(desc.lines().next().unwrap_or(""), 120);
            }
            m.author = clip(child_text(h, "author"), 120);
            m.file_version = clip(child_text(h, "userversion"), 40);
            m.description = clip(desc, 240);
            m.license_text = license_lines(desc);
            m.fact("baud", child_text(h, "baud"));
        }
        for (k, tag) in [("values", "ADXVALUE"), ("bitmasks", "ADXBITMASK"), ("commands", "ADXSENDCOMMAND"), ("listen_packets", "ADXLISTENCOMMAND")] {
            let n = root.children().filter(|c| c.tag_name().name() == tag).count();
            if n > 0 {
                m.fact(k, n);
            }
        }
        Ok(m)
    }
}

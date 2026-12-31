//! TunerPro XDF.

use super::{child_text, license_lines, loose_tag, xml, FormatParser, Input};
use crate::model::*;
use crate::Result;

pub struct Xdf;

/// Start of an XDF that its author locked with TunerPro. It is listed as locked; this
/// program does not try to open it.
const LOCKED: &[u8] = &[0x05, 0x22, 0x97, 0x00];

impl FormatParser for Xdf {
    fn id(&self) -> &str {
        "xdf"
    }
    fn name(&self) -> &str {
        "TunerPro XDF"
    }
    fn category(&self) -> Category {
        Category::Definition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["xdf"]
    }
    fn detect(&self, i: &Input) -> bool {
        // old binary XDF files start with "XDF"; both kinds are TunerPro definitions
        i.head().to_uppercase().contains("<XDFFORMAT") || i.data.starts_with(b"XDF") || i.data.starts_with(LOCKED)
    }

    fn parse(&self, i: &Input) -> Result<Meta> {
        let mut m = Meta::default();
        if i.data.starts_with(b"XDF") {
            return text_xdf(i.text());
        }
        if i.data.starts_with(LOCKED) {
            m.fact("locked", "yes");
            return Ok(m);
        }
        let text = i.text();
        let desc;
        match xml(text) {
            Ok(doc) => {
                let root = doc.root_element();
                m.fact("format_version", root.attribute("version").unwrap_or(""));
                if let Some(h) = root.children().find(|c| c.tag_name().name().eq_ignore_ascii_case("XDFHEADER")) {
                    m.title = clip(child_text(h, "deftitle"), 160);
                    m.author = clip(child_text(h, "author"), 120);
                    m.file_version = clip(child_text(h, "fileversion"), 40);
                    desc = child_text(h, "description").to_string();
                    if let Some(r) = h.children().find(|c| c.tag_name().name().eq_ignore_ascii_case("REGION")) {
                        m.fact("region_size", r.attribute("size").unwrap_or(""));
                    }
                } else {
                    desc = String::new();
                }
                let count = |tag: &str| root.children().filter(|c| c.tag_name().name().eq_ignore_ascii_case(tag)).count();
                for (k, tag) in [("tables", "XDFTABLE"), ("constants", "XDFCONSTANT"), ("flags", "XDFFLAG"), ("patches", "XDFPATCH"), ("checksums", "XDFCHECKSUM")] {
                    let n = count(tag);
                    if n > 0 {
                        m.fact(k, n);
                    }
                }
                if let Ok(f) = ecu_maps::xdf::parse(text, "") {
                    m.fact("usable_maps", f.maps.len());
                }
            }
            Err(e) => {
                // still useful: title and author are near the top
                m.title = clip(&loose_tag(text, "deftitle"), 160);
                m.author = clip(&loose_tag(text, "author"), 120);
                m.file_version = clip(&loose_tag(text, "fileversion"), 40);
                desc = loose_tag(text, "description");
                m.fact("xml_error", e);
            }
        }
        m.license_text = license_lines(&desc);
        m.description = clip(&desc, 240);
        Ok(m)
    }
}

/// The older text format: `XDF`, version, then `%%HEADER%%` with numbered fields.
fn text_xdf(text: &str) -> Result<Meta> {
    let mut m = Meta::default();
    m.fact("format_version", text.lines().nth(1).unwrap_or(""));
    let mut section = "";
    let (mut tables, mut constants) = (0, 0);
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with("%%") {
            section = l;
            match l {
                "%%TABLE%%" => tables += 1,
                "%%CONSTANT%%" => constants += 1,
                _ => {}
            }
        } else if section == "%%HEADER%%" {
            let value = || l.split_once('=').map(|(_, v)| v.trim().trim_matches('"').to_string()).unwrap_or_default();
            match l.split_whitespace().nth(1).unwrap_or("").split('=').next().unwrap_or("") {
                "DefTitle" => m.title = clip(&value(), 160),
                "Desc" => m.description = clip(&value(), 240),
                "Author" => m.author = clip(&value(), 120),
                "FileVers" => m.file_version = clip(&value(), 40),
                _ => {}
            }
        }
    }
    m.fact("tables", tables);
    m.fact("constants", constants);
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_counts() {
        let x = r#"<!-- Written 05/11/2018 -->
<XDFFORMAT version="1.60"><XDFHEADER><fileversion>1.2</fileversion><deftitle>CBR1000RR 2012 US</deftitle>
<description>Fuel &amp; spark
For personal use only.</description><author>Someone</author><REGION type="0xFFFFFFFF" size="0x40000"/></XDFHEADER>
<XDFTABLE uniqueid="0x1"><title>A</title></XDFTABLE><XDFTABLE uniqueid="0x2"><title>B</title></XDFTABLE><XDFPATCH/></XDFFORMAT>"#;
        let i = Input::new("a.xdf", x.as_bytes());
        assert!(Xdf.detect(&i));
        let m = Xdf.parse(&i).unwrap();
        assert_eq!((m.title.as_str(), m.author.as_str(), m.file_version.as_str()), ("CBR1000RR 2012 US", "Someone", "1.2"));
        assert_eq!(m.facts["tables"], "2");
        assert_eq!(m.facts["patches"], "1");
        assert!(m.license_text.contains("personal use"));
    }

    #[test]
    fn locked_file_is_listed_but_not_opened() {
        let i = Input::new("a.xdf", b"\x05\x22\x97\x00\x00secret");
        assert!(Xdf.detect(&i));
        assert_eq!(Xdf.parse(&i).unwrap().facts["locked"], "yes");
    }

    #[test]
    fn damaged_file_keeps_its_title() {
        let x = b"<XDFFORMAT version=\"1.60\"><XDFHEADER><deftitle>B\xe9ta &amp; co</deftitle><XDFTABLE>";
        let m = Xdf.parse(&Input::new("a.xdf", x)).unwrap();
        assert_eq!(m.title, "Béta & co");
        assert!(m.facts.contains_key("xml_error"));
    }
}

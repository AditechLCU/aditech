//! ECU-maker knowledge as data: patterns that turn a path or a text into numbers and names.
//!
//! The built-in rules and user plugins use one JSON form. A plugin holds only patterns
//! (run by the `regex` crate, whose run time is linear), so an untrusted plugin cannot run code.
//!
//! ```json
//! {
//!   "format": "aditech-ecudb-plugin", "version": 1, "name": "My maker",
//!   "rules": [
//!     { "on": "path",    "regex": "(?i)/acme_x1/", "set": { "ecu_maker": "Acme", "ecu_family": "X1" } },
//!     { "on": "strings", "regex": "\\b(AC\\d{6})\\b", "ident": "hw", "set": { "ecu_maker": "Acme" } }
//!   ],
//!   "formats": [
//!     { "id": "acme", "name": "Acme map list", "category": "definition", "extensions": ["aml"],
//!       "signature": "^ACME-MAPLIST", "fields": { "title": "(?m)^title=(.*)$" }, "idents": { "sw": "(?m)^sw=(\\S+)" } }
//!   ]
//! }
//! ```

use std::collections::BTreeMap;

use regex::{Regex, RegexBuilder};
use serde::Deserialize;

use crate::model::*;
use crate::parsers::plugin::TextFormat;
use crate::parsers::Input;
use crate::{Error, Result};

const FORMAT_TAG: &str = "aditech-ecudb-plugin";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum On {
    /// The path at the source, with a leading "/".
    Path,
    /// Printable text inside a memory image.
    Strings,
    /// Title, description and idents that a parser found.
    Meta,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleDef {
    pub on: On,
    pub regex: String,
    /// Field -> value; `$1`… are the groups of the pattern.
    #[serde(default)]
    pub set: BTreeMap<String, String>,
    /// Group 1 is a number of this kind (ecu_id, hw, sw, cal).
    #[serde(default)]
    pub ident: Option<IdentKind>,
    #[serde(default)]
    pub class: Option<Class>,
    /// Use every match instead of the first.
    #[serde(default)]
    pub all: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormatDef {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub extensions: Vec<String>,
    pub signature: String,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    #[serde(default)]
    pub idents: BTreeMap<IdentKind, String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Plugin {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub rules: Vec<RuleDef>,
    #[serde(default)]
    pub formats: Vec<FormatDef>,
}

struct Rule {
    def: RuleDef,
    re: Regex,
}

#[derive(Default)]
pub struct Rules {
    rules: Vec<Rule>,
}

fn compile(re: &str) -> Result<Regex> {
    RegexBuilder::new(re).size_limit(1 << 20).build().map_err(|e| Error::Other(format!("pattern \"{re}\": {e}")))
}

impl Plugin {
    pub fn from_json(s: &str) -> Result<Plugin> {
        let p: Plugin = serde_json::from_str(s)?;
        if p.format != FORMAT_TAG || p.version != 1 {
            return Err(Error::Other(format!("format must be \"{FORMAT_TAG}\", version 1")));
        }
        Ok(p)
    }

    pub fn compile(&self) -> Result<(Vec<TextFormat>, Rules)> {
        let mut rules = Rules::default();
        for d in &self.rules {
            let re = compile(&d.regex)?;
            if d.ident.is_some() && re.captures_len() < 2 {
                return Err(Error::Other(format!("pattern \"{}\" needs a group for the number", d.regex)));
            }
            rules.rules.push(Rule { re, def: d.clone() });
        }
        let mut formats = vec![];
        for f in &self.formats {
            if f.category == Category::Firmware {
                return Err(Error::Other(format!("format \"{}\": firmware images cannot be text formats", f.id)));
            }
            formats.push(TextFormat {
                id: f.id.to_lowercase(),
                name: f.name.clone(),
                category: f.category,
                extensions: f.extensions.iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect(),
                signature: compile(&f.signature)?,
                fields: f.fields.iter().map(|(k, v)| Ok((k.clone(), compile(v)?))).collect::<Result<_>>()?,
                idents: f.idents.iter().map(|(k, v)| Ok((*k, compile(v)?))).collect::<Result<_>>()?,
            });
        }
        Ok((formats, rules))
    }
}

/// Printable runs in a memory image, one per line (at most 256 KB of text).
fn printable(data: &[u8]) -> String {
    let img = ecu_core::Image::parse(data).ok();
    let d = img.as_ref().map(|i| i.data.as_slice()).unwrap_or(data);
    let mut out = String::new();
    for run in d.split(|b| !(0x20..0x7F).contains(b)) {
        // code and tables make many short random runs
        if run.len() >= 7 {
            out.push_str(std::str::from_utf8(run).unwrap_or(""));
            out.push('\n');
            if out.len() > 256 << 10 {
                break;
            }
        }
    }
    out
}

impl Rules {
    pub fn builtin() -> Rules {
        let p = Plugin::from_json(include_str!("../rules/builtin.json")).expect("built-in rules");
        p.compile().expect("built-in patterns").1
    }

    /// Rules of plugins come first, so they can be more specific than the built-in ones.
    pub fn add(&mut self, mut r: Rules) {
        r.rules.append(&mut self.rules);
        self.rules = r.rules;
    }

    /// Fills what the parser did not know. The first rule that knows a field wins.
    pub fn apply(&self, path: &str, input: Option<&Input>, m: &mut Meta) {
        let path = format!("/{path}");
        let firmware = input.is_some_and(|i| i.data.len() >= 512 && !i.head().trim_start().starts_with('<'));
        let strings = if firmware && self.rules.iter().any(|r| r.def.on == On::Strings) { input.map(|i| printable(i.data)).unwrap_or_default() } else { String::new() };
        let found = format!("{}\n{}\n{}", m.title, m.description, m.facts.get("signature").cloned().unwrap_or_default());
        for r in &self.rules {
            let text = match r.def.on {
                On::Path => &path,
                On::Strings => &strings,
                On::Meta => &found,
            };
            for c in r.re.captures_iter(text).take(if r.def.all { 50 } else { 1 }) {
                for (k, v) in &r.def.set {
                    let mut s = String::new();
                    c.expand(v, &mut s);
                    m.set(k, &s);
                }
                if let (Some(k), Some(v)) = (r.def.ident, c.get(1)) {
                    m.ident(k, v.as_str(), "");
                }
                if let (Some(cl), None) = (r.def.class, m.class) {
                    m.class = Some(cl);
                    m.class_basis = format!("name says \"{}\"", c.get(0).unwrap().as_str().trim_matches(['/', '_', ' ', '-']));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::{Candidate, Registry};

    #[test]
    fn numbers_from_real_paths() {
        let r = Registry::builtin();
        let h = r.from_path("bins/stock/CBR1000RR/2006-2007/38770-MEL-A21.bin", "bin").meta;
        assert_eq!((h.vehicle_make.as_str(), h.vehicle_model.as_str(), h.years.as_str(), h.ecu_maker.as_str()), ("Honda", "CBR1000RR", "2006-2007", "Keihin"));
        assert_eq!((h.first(IdentKind::Hardware), h.class), ("38770-MEL-A21", Some(Class::Stock)));
        let b = r.from_path("B58gen2/00005D5532BE07/00005D5532BE07_MapSwitchBase.bin", "bin").meta;
        assert_eq!((b.vehicle_make.as_str(), b.ecu_family.as_str(), b.first(IdentKind::Software), b.class), ("BMW", "MG1CS201", "00005D5532BE07", Some(Class::Modified)));
        let b = r.from_path("s58/00005C640A8C05/00005C640A8C05_original.bin", "bin").meta;
        assert_eq!(b.class, Some(Class::Stock));
        let a = r.from_path("Alfa_Romeo/Bosch_Motronic/GTV_2.0_V6_TURBO_0261203869_1267358696.xdf", "xdf").meta;
        assert_eq!((a.vehicle_make.as_str(), a.first(IdentKind::Hardware), a.first(IdentKind::Software)), ("Alfa Romeo", "0261203869", "1267358696"));
        let c = r.from_path("Unmodified BIN Dumps - Partials/MSS54HP Bins/211323001801J449 (Japan 6MT).bin", "bin").meta;
        assert_eq!((c.first(IdentKind::Software), c.ecu_family.as_str(), c.class), ("211323001801J449", "MSS54HP", Some(Class::Stock)));
        // a name without a hint stays unknown
        assert_eq!(r.from_path("foo/bar.bin", "bin").meta.class, None);
    }

    #[test]
    fn numbers_inside_an_image() {
        let mut d = vec![0xA5u8; 1024];
        d[100..133].copy_from_slice(b"\x000261207436  1037367333 8E0909518");
        let n = Registry::builtin().analyse(&Input::new("x.bin", &d)).unwrap();
        assert_eq!((n.meta.first(IdentKind::Hardware), n.meta.first(IdentKind::Software), n.meta.ecu_maker.as_str()), ("0261207436", "1037367333", "Bosch"));
    }

    #[test]
    fn software_projects_are_not_ecu_files() {
        let r = Registry::builtin();
        for p in [".idea/misc.xml", "firmware/ext/atwinc1500/winc1500_19.7.7.bin", "hardware/x.xml", "README.md", "java_console/ui/src/test/x/current.msq"] {
            assert_eq!(r.candidate(p), None, "{p}");
        }
        assert_eq!(r.candidate("BMW/M50NV_PnP.msq"), Some(Candidate::Read));
        assert_eq!(r.candidate("a/b_original.bin"), Some(Candidate::Firmware("bin".into())));
    }

    #[test]
    fn plugin_adds_a_maker_and_a_format() {
        let j = r#"{"format":"aditech-ecudb-plugin","version":1,"name":"Acme",
          "rules":[{"on":"path","regex":"(?i)/acme_(x\\d)/","set":{"ecu_maker":"Acme","ecu_family":"$1"}},{"on":"strings","regex":"\\b(AC\\d{6})\\b","ident":"hw"}],
          "formats":[{"id":"aml","name":"Acme map list","category":"definition","extensions":["aml"],"signature":"^ACME-MAPLIST","fields":{"title":"(?m)^title=(.*)$"},"idents":{"sw":"(?m)^sw=(\\S+)"}}]}"#;
        let mut r = Registry::builtin();
        assert_eq!(r.candidate("acme_x1/a.aml"), None);
        r.add_plugin(Plugin::from_json(j).unwrap()).unwrap();
        assert_eq!(r.candidate("acme_x1/a.aml"), Some(Candidate::Read));
        let n = r.analyse(&Input::new("acme_x1/a.aml", b"ACME-MAPLIST\ntitle=Test\nsw=77A\n")).unwrap();
        assert_eq!((n.format.as_str(), n.meta.title.as_str(), n.meta.ecu_family.as_str(), n.meta.first(IdentKind::Software)), ("aml", "Test", "x1", "77A"));
        // the same plugin twice, a bad pattern and a wrong tag are refused
        assert!(r.add_plugin(Plugin::from_json(j).unwrap()).is_err());
        assert!(Plugin::from_json(&j.replace("^ACME-MAPLIST", "(")).unwrap().compile().is_err());
        assert!(Plugin::from_json(&j.replace("ecudb-plugin", "x")).is_err());
    }
}

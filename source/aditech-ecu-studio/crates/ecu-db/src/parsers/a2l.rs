//! ASAM MCD-2 MC (A2L / ASAP2). Reads the module description and lists the objects.

use super::{license_lines, FormatParser, Input};
use crate::model::*;
use crate::{Error, Result};

pub struct A2l;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Word(String),
    Text(String),
}

impl Token {
    fn s(&self) -> &str {
        match self {
            Token::Word(s) | Token::Text(s) => s,
        }
    }
}

/// Splits A2L text into words and quoted strings, without comments.
pub fn tokens(t: &str) -> Vec<Token> {
    let b: Vec<char> = t.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let next = b.get(i + 1).copied().unwrap_or(' ');
        if b[i].is_whitespace() {
            i += 1;
        } else if b[i] == '/' && next == '*' {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else if b[i] == '/' && next == '/' {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if b[i] == '"' {
            let mut s = String::new();
            i += 1;
            while i < b.len() {
                match b[i] {
                    '\\' if i + 1 < b.len() => {
                        s.push(b[i + 1]);
                        i += 2;
                    }
                    '"' if b.get(i + 1) == Some(&'"') => {
                        s.push('"');
                        i += 2;
                    }
                    '"' => break,
                    c => {
                        s.push(c);
                        i += 1;
                    }
                }
            }
            i += 1;
            out.push(Token::Text(s));
        } else {
            let a = i;
            while i < b.len() && !b[i].is_whitespace() && b[i] != '"' {
                i += 1;
            }
            out.push(Token::Word(b[a..i].iter().collect()));
        }
    }
    out
}

/// A calibration object: what a map view needs first.
#[derive(Clone, Debug, PartialEq)]
pub struct Characteristic {
    pub name: String,
    pub description: String,
    /// VALUE, CURVE, MAP, ASCII, VAL_BLK, CUBOID
    pub kind: String,
    pub address: u64,
}

fn number(s: &str) -> Option<u64> {
    s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).map(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_else(|| s.parse().ok())
}

/// Every CHARACTERISTIC in the file.
pub fn characteristics(text: &str) -> Vec<Characteristic> {
    let t = tokens(text);
    t.windows(6)
        .filter(|w| w[0] == Token::Word("/begin".into()) && w[1] == Token::Word("CHARACTERISTIC".into()))
        .filter_map(|w| Some(Characteristic { name: w[2].s().into(), description: w[3].s().into(), kind: w[4].s().into(), address: number(w[5].s())? }))
        .collect()
}

impl FormatParser for A2l {
    fn id(&self) -> &str {
        "a2l"
    }
    fn name(&self) -> &str {
        "ASAM A2L"
    }
    fn category(&self) -> Category {
        Category::Definition
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["a2l"]
    }
    fn detect(&self, i: &Input) -> bool {
        let t = i.text();
        let mut at = t.len().min(65536);
        while !t.is_char_boundary(at) {
            at -= 1;
        }
        let h = &t[..at];
        // exports of single modules leave out the version and the PROJECT around it
        h.contains("ASAP2_VERSION") || h.split("/begin").skip(1).any(|b| matches!(b.split_whitespace().next(), Some("PROJECT" | "MODULE")))
    }

    fn parse(&self, i: &Input) -> Result<Meta> {
        let t = tokens(i.text());
        let mut m = Meta::default();
        let mut stack: Vec<&str> = vec![];
        let mut counts = std::collections::BTreeMap::new();
        let mut modules = vec![];
        for (n, k) in t.iter().enumerate() {
            let Token::Word(w) = k else { continue };
            let arg = |d: usize| t.get(n + d).map(Token::s).unwrap_or("");
            match w.as_str() {
                "/begin" => {
                    let kind = arg(1);
                    stack.push(kind);
                    match kind {
                        "PROJECT" => {
                            m.title = clip(if arg(3).is_empty() { arg(2) } else { arg(3) }, 160);
                            m.fact("project", arg(2));
                        }
                        "MODULE" => {
                            modules.push(arg(2).to_string());
                            if m.title.is_empty() {
                                m.title = clip(if arg(3).is_empty() { arg(2) } else { arg(3) }, 160);
                            }
                        }
                        "CHARACTERISTIC" => *counts.entry("characteristics").or_insert(0) += 1,
                        "MEASUREMENT" => *counts.entry("measurements").or_insert(0) += 1,
                        "AXIS_PTS" => *counts.entry("axes").or_insert(0) += 1,
                        _ => {}
                    }
                }
                "/end" => {
                    if stack.pop() != Some(arg(1)) {
                        return Err(Error::Parse(format!("/end {} does not match its /begin", arg(1))));
                    }
                }
                "ASAP2_VERSION" => m.fact("format_version", format!("{}.{}", arg(1), arg(2))),
                _ if stack.last() == Some(&"HEADER") => match w.as_str() {
                    "VERSION" => m.file_version = clip(arg(1), 40),
                    "PROJECT_NO" => m.fact("project_no", arg(1)),
                    _ => {}
                },
                _ if stack.last() == Some(&"MOD_PAR") => match w.as_str() {
                    "SUPPLIER" => m.ecu_maker = clip(arg(1), 60),
                    "CUSTOMER" => m.vehicle_make = clip(arg(1), 60),
                    "CUSTOMER_NO" => m.fact("customer_no", arg(1)),
                    "ECU" => m.ecu_family = clip(arg(1), 60),
                    "CPU_TYPE" => m.fact("cpu", arg(1)),
                    "EPK" => m.ident(IdentKind::Software, arg(1), "EPK"),
                    "VERSION" => m.fact("module_version", arg(1)),
                    _ => {}
                },
                _ => {}
            }
        }
        if modules.is_empty() {
            return Err(Error::Parse("no MODULE in this A2L file".into()));
        }
        m.fact("modules", modules.join(", "));
        for (k, v) in counts {
            m.fact(k, v);
        }
        // comments before the project often hold a copyright notice
        m.license_text = license_lines(i.text().split("/begin").next().unwrap_or(""));
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"/* Copyright Example. All rights reserved. */
ASAP2_VERSION 1 60
/begin PROJECT Demo "Demo \"engine\" project"
  /begin HEADER "head" VERSION "V1.2" PROJECT_NO P42 /end HEADER
  /begin MODULE DIM "module"
    /begin MOD_PAR "par" EPK "SW1037381234" SUPPLIER "Bosch" CUSTOMER "Example Motors" ECU "ME7.5" CPU_TYPE "C167" /end MOD_PAR
    // a comment with /begin inside
    /begin CHARACTERISTIC KFZW "ignition /begin map" MAP 0x81234 Kwfzw 0 ident 0 100 /end CHARACTERISTIC
    /begin CHARACTERISTIC NMAX "limit" VALUE 4096 K 0 ident 0 9000 /end CHARACTERISTIC
    /begin MEASUREMENT nmot "rpm" UWORD ident 0 0 0 9000 /end MEASUREMENT
  /end MODULE
/end PROJECT"#;

    #[test]
    fn module_data() {
        let m = A2l.parse(&Input::new("a.a2l", SAMPLE.as_bytes())).unwrap();
        assert_eq!(m.title, "Demo \"engine\" project");
        assert_eq!((m.ecu_maker.as_str(), m.ecu_family.as_str(), m.vehicle_make.as_str()), ("Bosch", "ME7.5", "Example Motors"));
        assert_eq!(m.first(IdentKind::Software), "SW1037381234");
        assert_eq!((m.facts["characteristics"].as_str(), m.facts["measurements"].as_str()), ("2", "1"));
        assert!(m.license_text.contains("All rights reserved"));
        let c = characteristics(SAMPLE);
        assert_eq!(c[0], Characteristic { name: "KFZW".into(), description: "ignition /begin map".into(), kind: "MAP".into(), address: 0x81234 });
        assert_eq!(c[1].address, 4096);
    }

    #[test]
    fn module_without_a_project() {
        // the form of a real export: Latin-1 comments, no version, no PROJECT
        let i = Input::new("a.A2L", b"/* via ROX2ASAP V0.32\xE1 */\r\n/begin MODULE\t52_V508.A2L\t\"52_V508.A2L\"\r\n/begin CHARACTERISTIC K1 /* Name */ \"\" VALUE 0x100 R 0 C 0 1 /end CHARACTERISTIC\r\n/end MODULE");
        assert!(A2l.detect(&i));
        let m = A2l.parse(&i).unwrap();
        assert_eq!((m.title.as_str(), m.facts["characteristics"].as_str()), ("52_V508.A2L", "1"));
        assert!(!A2l.detect(&Input::new("a.a2l", b"/begin notes about a MODULE")));
    }

    #[test]
    fn damaged_is_an_error() {
        assert!(A2l.parse(&Input::new("a.a2l", b"/begin PROJECT a \"\" /begin MODULE m \"\" /end PROJECT")).is_err());
        assert!(A2l.parse(&Input::new("a.a2l", b"ASAP2_VERSION 1 60 /* open")).is_err());
    }
}

//! JSON and CSV datasets, and the index file of the Speeduino tune collection.

use std::collections::HashMap;

use super::{FormatParser, Input};
use crate::model::*;
use crate::{Error, Result};

pub struct Json;
pub struct Csv;

/// Words that show that a table or object is about an engine or an ECU.
const TOPIC: [&str; 14] = ["rpm", "ecu", "lambda", "afr", "ignition", "throttle", "boost", "coolant", "injector", "calibration", "vehicle", "torque", "knock", "tps"];

fn topics<'a>(names: impl Iterator<Item = &'a str>) -> usize {
    let mut found = std::collections::BTreeSet::new();
    for n in names {
        let n = n.to_lowercase();
        for w in n.split(|c: char| !c.is_alphanumeric()) {
            if let Some(t) = TOPIC.iter().find(|t| **t == w) {
                found.insert(*t);
            }
        }
    }
    found.len()
}

fn keys<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a str>, depth: usize) {
    if depth == 0 || out.len() > 500 {
        return;
    }
    match v {
        serde_json::Value::Object(o) => {
            for (k, x) in o {
                out.push(k);
                keys(x, out, depth - 1);
            }
        }
        serde_json::Value::Array(a) => a.iter().take(5).for_each(|x| keys(x, out, depth - 1)),
        _ => {}
    }
}

impl FormatParser for Json {
    fn id(&self) -> &str {
        "json"
    }
    fn name(&self) -> &str {
        "JSON"
    }
    fn category(&self) -> Category {
        Category::Dataset
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["json"]
    }
    fn detect(&self, i: &Input) -> bool {
        if i.data.len() > 32 << 20 || i.ext() != "json" {
            return false;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(i.text()) else { return false };
        let mut k = vec![];
        keys(&v, &mut k, 4);
        topics(k.into_iter()) >= 2
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let v: serde_json::Value = serde_json::from_str(i.text())?;
        let mut m = Meta::default();
        let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        m.title = clip(&[get("title"), get("name")].into_iter().find(|s| !s.is_empty()).unwrap_or_default(), 160);
        m.description = clip(&get("description"), 240);
        m.author = clip(&get("author"), 120);
        m.license_text = [get("license"), get("licence")].into_iter().find(|s| !s.is_empty()).map(|l| format!("Data licensed under {l}")).unwrap_or_default();
        m.fact("records", v.as_array().map(|a| a.len().to_string()).unwrap_or_default());
        Ok(m)
    }
}

impl FormatParser for Csv {
    fn id(&self) -> &str {
        "csv"
    }
    fn name(&self) -> &str {
        "CSV"
    }
    fn category(&self) -> Category {
        Category::Dataset
    }
    fn extensions(&self) -> Vec<&str> {
        vec!["csv"]
    }
    fn detect(&self, i: &Input) -> bool {
        i.ext() == "csv" && header(i.text()).is_some_and(|h| topics(h.iter().map(|s| s.as_str())) >= 1 && h.len() >= 2)
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let h = header(i.text()).ok_or_else(|| Error::Parse("no column names".into()))?;
        let mut m = Meta::default();
        m.fact("columns", h.len());
        m.fact("rows", i.text().lines().filter(|l| !l.trim().is_empty()).count().saturating_sub(1));
        m.description = clip(&h.join(", "), 240);
        Ok(m)
    }
}

fn header(text: &str) -> Option<Vec<String>> {
    let l = text.lines().find(|l| !l.trim().is_empty() && !l.starts_with('#'))?;
    let sep = [',', ';', '\t'].into_iter().max_by_key(|c| l.matches(*c).count())?;
    let v: Vec<String> = l.split(sep).map(|s| s.trim().trim_matches('"').to_string()).collect();
    (v.iter().filter(|s| s.chars().any(|c| c.is_alphabetic())).count() * 2 > v.len()).then_some(v)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into()
}

/// Reads an `index.json` that describes other files (Speeduino/Tunes): path -> metadata.
pub fn tune_index(text: &str) -> HashMap<String, Meta> {
    let mut out = HashMap::new();
    let Ok(serde_json::Value::Array(a)) = serde_json::from_str(text) else { return out };
    for e in a {
        let g = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let (make, file) = (g("make"), percent_decode(&g("filename")));
        if file.is_empty() || make.is_empty() {
            continue;
        }
        let mut m = Meta { title: clip(&g("displayName"), 160), description: clip(&g("description"), 240), author: clip(&g("provider"), 120), ..Default::default() };
        if make != "Generic" {
            m.vehicle_make = make.clone();
            m.vehicle_model = clip(&g("displayName"), 80);
        }
        m.fact("board", g("board"));
        m.fact("firmware_version", e.get("firmware").map(|v| v.to_string()).unwrap_or_default());
        m.class = match g("type").to_lowercase().as_str() {
            "stock" => Some(Class::Stock),
            "modified" => Some(Class::Modified),
            _ => None,
        };
        if m.class.is_some() {
            m.class_basis = format!("index.json: type = {}", g("type"));
        }
        out.insert(format!("{make}/{file}"), m);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index() {
        let i = tune_index(r#"[{"id":"2","displayName":"Miata / MX5 89-95 PNP","make":"Mazda","firmware":202108,"provider":"Speeduino","type":"Stock","board":"NA6 PNP","description":"d","filename":"NA6%20PNP%20base%20tune.msq"}]"#);
        let m = &i["Mazda/NA6 PNP base tune.msq"];
        assert_eq!((m.class, m.author.as_str()), (Some(Class::Stock), "Speeduino"));
        assert_eq!(m.facts["firmware_version"], "202108");
        assert!(tune_index("{}").is_empty());
    }

    #[test]
    fn only_engine_data_is_taken() {
        assert!(Csv.detect(&Input::new("log.csv", b"Time,RPM,Lambda\n0,900,1.0\n")));
        assert!(!Csv.detect(&Input::new("bom.csv", b"Part,Qty\nR1,4\n")));
        assert!(!Csv.detect(&Input::new("n.csv", b"1,2,3\n4,5,6\n")));
        assert!(Json.detect(&Input::new("t.json", br#"[{"rpm":900,"afr":14.7}]"#)));
        assert!(!Json.detect(&Input::new("package.json", br#"{"name":"x","version":"1"}"#)));
        let m = Json.parse(&Input::new("t.json", br#"{"name":"Set","license":"CC0-1.0","data":[{"rpm":1,"afr":2}]}"#)).unwrap();
        assert!(m.license_text.contains("CC0"));
    }
}

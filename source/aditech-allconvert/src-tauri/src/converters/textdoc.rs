//! Text-based document formats converted in Rust (no engine needed):
//! CSV <-> JSON, JSON <-> XML, Markdown -> HTML, HTML -> TXT, TXT -> HTML, EPUB -> TXT / HTML.

use crate::converters::image::{output_path, write_atomic};
use crate::engine::jobs::{JobCtx, TaskOutput};
use serde_json::{Map, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

pub fn targets_for(ext: &str) -> &'static [&'static str] {
    match ext {
        "csv" | "tsv" => &["json"],
        "json" => &["csv", "xml"],
        "xml" => &["json"],
        "md" | "markdown" => &["html", "txt"],
        "html" | "htm" => &["txt", "md"],
        "txt" => &["html", "md"],
        "epub" => &["txt", "html"],
        _ => &[],
    }
}

const MAX_TEXT: u64 = 512 * 1024 * 1024;

fn read_text(p: &Path) -> Result<String, String> {
    let m = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if m.len() > MAX_TEXT {
        return Err("file is too large for a text conversion".into());
    }
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&b);
    Ok(match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        // UTF-16 with BOM, else Windows-1252-ish fallback
        Err(_) if b.starts_with(&[0xFF, 0xFE]) => String::from_utf16_lossy(&b[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect::<Vec<_>>()),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    })
}

pub fn csv_to_json(s: &str, delim: u8) -> Result<String, String> {
    let mut r = csv::ReaderBuilder::new().delimiter(delim).flexible(true).from_reader(s.as_bytes());
    let headers: Vec<String> = r.headers().map_err(|e| e.to_string())?.iter().map(|h| h.to_string()).collect();
    let mut rows = Vec::new();
    for rec in r.records() {
        let rec = rec.map_err(|e| e.to_string())?;
        let mut m = Map::new();
        for (i, v) in rec.iter().enumerate() {
            let k = headers.get(i).cloned().unwrap_or_else(|| format!("column{}", i + 1));
            m.insert(k, typed(v));
        }
        rows.push(Value::Object(m));
    }
    serde_json::to_string_pretty(&Value::Array(rows)).map_err(|e| e.to_string())
}

/// "12" -> number, "true" -> bool, "" -> null, else string.
fn typed(v: &str) -> Value {
    let t = v.trim();
    if t.is_empty() {
        return Value::Null;
    }
    if t == "true" || t == "false" {
        return Value::Bool(t == "true");
    }
    // keep leading zeros / long ids as text
    if !(t.len() > 1 && t.starts_with('0') && !t.starts_with("0.")) && t.len() < 16 {
        if let Ok(i) = t.parse::<i64>() {
            return Value::from(i);
        }
        if let Ok(f) = t.parse::<f64>() {
            if f.is_finite() {
                return Value::from(f);
            }
        }
    }
    Value::String(v.to_string())
}

pub fn json_to_csv(s: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(s).map_err(|e| format!("invalid JSON: {e}"))?;
    let rows: Vec<Value> = match v {
        Value::Array(a) => a,
        Value::Object(ref o) => {
            // {"items": [...]} -> the first array inside
            match o.values().find(|x| x.is_array()) {
                Some(Value::Array(a)) => a.clone(),
                _ => vec![v.clone()],
            }
        }
        other => vec![other],
    };
    let mut keys: Vec<String> = Vec::new();
    let flat: Vec<Map<String, Value>> = rows
        .iter()
        .map(|r| {
            let mut m = Map::new();
            flatten("", r, &mut m);
            for k in m.keys() {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
            m
        })
        .collect();
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(&keys).map_err(|e| e.to_string())?;
    for m in flat {
        w.write_record(keys.iter().map(|k| match m.get(k) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(x) => x.to_string(),
        }))
        .map_err(|e| e.to_string())?;
    }
    String::from_utf8(w.into_inner().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// {"a":{"b":1}} -> "a.b" = 1 ; arrays of scalars stay JSON text.
fn flatten(prefix: &str, v: &Value, out: &mut Map<String, Value>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten(&key, x, out);
            }
        }
        other => {
            out.insert(if prefix.is_empty() { "value".into() } else { prefix.into() }, other.clone());
        }
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml_name(k: &str) -> String {
    let mut n: String = k.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' || c == '.' { c } else { '_' }).collect();
    if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
        n.insert(0, '_');
    }
    n
}

pub fn json_to_xml(s: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(s).map_err(|e| format!("invalid JSON: {e}"))?;
    fn emit(name: &str, v: &Value, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth);
        match v {
            Value::Array(a) => {
                for x in a {
                    emit(name, x, depth, out);
                }
            }
            Value::Object(o) => {
                out.push_str(&format!("{pad}<{name}>\n"));
                for (k, x) in o {
                    emit(&xml_name(k), x, depth + 1, out);
                }
                out.push_str(&format!("{pad}</{name}>\n"));
            }
            Value::Null => out.push_str(&format!("{pad}<{name}/>\n")),
            Value::String(t) => out.push_str(&format!("{pad}<{name}>{}</{name}>\n", xml_escape(t))),
            other => out.push_str(&format!("{pad}<{name}>{other}</{name}>\n")),
        }
    }
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    match &v {
        Value::Array(_) => {
            out.push_str("<root>\n");
            emit("item", &v, 1, &mut out);
            out.push_str("</root>\n");
        }
        _ => emit("root", &v, 0, &mut out),
    }
    Ok(out)
}

pub fn xml_to_json(s: &str) -> Result<String, String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(s);
    // stack of (name, object, text)
    let mut stack: Vec<(String, Map<String, Value>, String)> = vec![("#root".into(), Map::new(), String::new())];
    let insert = |m: &mut Map<String, Value>, k: String, v: Value| match m.get_mut(&k) {
        Some(Value::Array(a)) => a.push(v),
        Some(old) => {
            let prev = old.take();
            *old = Value::Array(vec![prev, v]);
        }
        None => {
            m.insert(k, v);
        }
    };
    loop {
        match reader.read_event().map_err(|e| format!("invalid XML: {e}"))? {
            Event::Start(e) => {
                let mut m = Map::new();
                for a in e.attributes().flatten() {
                    m.insert(format!("@{}", AsRef::<str>::as_ref(&a.key)), Value::String(a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default()));
                }
                stack.push((AsRef::<str>::as_ref(&e.name()).to_string(), m, String::new()));
                if stack.len() > 256 {
                    return Err("XML is nested too deeply".into());
                }
            }
            Event::Empty(e) => {
                let mut m = Map::new();
                for a in e.attributes().flatten() {
                    m.insert(format!("@{}", AsRef::<str>::as_ref(&a.key)), Value::String(a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default()));
                }
                let name = AsRef::<str>::as_ref(&e.name()).to_string();
                let v = if m.is_empty() { Value::Null } else { Value::Object(m) };
                insert(&mut stack.last_mut().unwrap().1, name, v);
            }
            Event::Text(t) => {
                let txt = t.xml10_content().to_string();
                stack.last_mut().unwrap().2.push_str(&txt);
            }
            Event::CData(t) => stack.last_mut().unwrap().2.push_str(&t.into_inner()),
            Event::GeneralRef(r) => {
                let name = r.into_inner().to_string();
                let ch = match name.as_str() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                };
                stack.last_mut().unwrap().2.push_str(ch);
            }
            Event::End(_) => {
                let (name, m, text) = stack.pop().ok_or("invalid XML")?;
                let text = text.trim().to_string();
                let v = if m.is_empty() {
                    if text.is_empty() { Value::Null } else { typed(&text) }
                } else {
                    let mut m = m;
                    if !text.trim().is_empty() {
                        m.insert("#text".into(), Value::String(text));
                    }
                    Value::Object(m)
                };
                insert(&mut stack.last_mut().ok_or("invalid XML")?.1, name, v);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let root = stack.pop().map(|s| Value::Object(s.1)).unwrap_or(Value::Null);
    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

pub fn md_to_html(s: &str, title: &str) -> String {
    use pulldown_cmark::{html, Options, Parser};
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(s, Options::all()));
    page(title, &body)
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>{}</title>\n<style>body{{font-family:'Segoe UI','Leelawadee UI',sans-serif;max-width:820px;margin:40px auto;padding:0 20px;line-height:1.6;color:#222}}pre,code{{background:#f4f4f6;border-radius:4px}}pre{{padding:12px;overflow:auto}}table{{border-collapse:collapse}}td,th{{border:1px solid #ccc;padding:4px 8px}}img{{max-width:100%}}</style></head><body>\n{}\n</body></html>\n",
        xml_escape(title),
        body
    )
}

/// Drops tags, scripts and styles; keeps paragraph breaks; decodes common entities.
pub fn html_to_text(h: &str) -> String {
    let mut out = String::with_capacity(h.len() / 2);
    let lower = h.to_ascii_lowercase();
    let b = h.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            let rest = &lower[i..];
            for skip in ["script", "style", "head"] {
                if rest.starts_with(&format!("<{skip}")) {
                    if let Some(end) = rest.find(&format!("</{skip}>")) {
                        i += end + skip.len() + 3;
                        break;
                    }
                }
            }
            if i >= b.len() || b[i] != b'<' {
                continue;
            }
            let end = lower[i..].find('>').map(|e| i + e + 1).unwrap_or(b.len());
            let tag = &lower[i..end];
            if ["<br", "<p", "</p", "<div", "</div", "<li", "<h1", "<h2", "<h3", "<h4", "<tr", "</tr", "</h"].iter().any(|t| tag.starts_with(t)) {
                out.push('\n');
            }
            if tag.starts_with("<li") {
                out.push_str("• ");
            }
            i = end;
        } else {
            let next = h[i..].find('<').map(|n| i + n).unwrap_or(b.len());
            out.push_str(&h[i..next]);
            i = next;
        }
    }
    let out = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    // collapse blank runs
    let mut clean = String::new();
    let mut blank = 0;
    for line in out.lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        clean.push_str(&l);
        clean.push('\n');
    }
    clean.trim().to_string() + "\n"
}

pub fn html_to_md(h: &str) -> String {
    // light conversion: headings, bold, italics, links, lists; everything else as text
    let mut s = h.to_string();
    for (n, hashes) in [(1, "#"), (2, "##"), (3, "###"), (4, "####")] {
        s = s.replace(&format!("<h{n}>"), &format!("\n{hashes} ")).replace(&format!("</h{n}>"), "\n");
    }
    s = s.replace("<strong>", "**").replace("</strong>", "**").replace("<b>", "**").replace("</b>", "**").replace("<em>", "*").replace("</em>", "*").replace("<i>", "*").replace("</i>", "*");
    html_to_text(&s).replace("• ", "- ")
}

pub fn txt_to_html(t: &str, title: &str) -> String {
    let body: String = t.split("\n\n").map(|p| format!("<p>{}</p>\n", xml_escape(p).replace('\n', "<br>"))).collect();
    page(title, &body)
}

/// Reads an EPUB in reading order (spine) and returns its chapters' XHTML.
pub fn epub_chapters(p: &Path) -> Result<Vec<String>, String> {
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("not a valid EPUB: {e}"))?;
    let read = |z: &mut zip::ZipArchive<std::fs::File>, name: &str| -> Result<String, String> {
        let mut e = z.by_name(name).map_err(|_| format!("EPUB is missing {name}"))?;
        if e.size() > 64 * 1024 * 1024 {
            return Err("EPUB chapter is too large".into());
        }
        let mut s = String::new();
        e.read_to_string(&mut s).map_err(|e| e.to_string())?;
        Ok(s)
    };
    let container = read(&mut z, "META-INF/container.xml")?;
    let opf_path = container.split("full-path=\"").nth(1).and_then(|s| s.split('"').next()).ok_or("EPUB has no content file")?.to_string();
    let opf = read(&mut z, &opf_path)?;
    let base = opf_path.rsplit_once('/').map(|(b, _)| format!("{b}/")).unwrap_or_default();
    // manifest id -> href
    let mut manifest = std::collections::HashMap::new();
    for item in opf.split("<item ").skip(1) {
        let attr = |n: &str| item.split(&format!("{n}=\"")).nth(1).and_then(|s| s.split('"').next()).map(String::from);
        if let (Some(id), Some(href)) = (attr("id"), attr("href")) {
            manifest.insert(id, href);
        }
    }
    let mut out = Vec::new();
    for item in opf.split("<itemref ").skip(1) {
        if let Some(id) = item.split("idref=\"").nth(1).and_then(|s| s.split('"').next()) {
            if let Some(href) = manifest.get(id) {
                let path = format!("{base}{}", href.split('#').next().unwrap_or(href));
                if let Ok(x) = read(&mut z, &path) {
                    out.push(x);
                }
            }
        }
    }
    if out.is_empty() {
        return Err("EPUB has no readable chapters".into());
    }
    Ok(out)
}

pub fn convert(src: &Path, to: &str) -> Result<Vec<u8>, String> {
    let det = crate::security::detect(src).map_err(|e| e.to_string())?;
    let ext = if det.real_ext == "epub" || det.name_ext.is_empty() { det.real_ext.clone() } else { det.name_ext.clone() };
    let title = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let out = match (ext.as_str(), to) {
        ("csv", "json") => csv_to_json(&read_text(src)?, b',')?,
        ("tsv", "json") => csv_to_json(&read_text(src)?, b'\t')?,
        ("json", "csv") => json_to_csv(&read_text(src)?)?,
        ("json", "xml") => json_to_xml(&read_text(src)?)?,
        ("xml", "json") => xml_to_json(&read_text(src)?)?,
        ("md" | "markdown", "html") => md_to_html(&read_text(src)?, &title),
        ("md" | "markdown", "txt") => html_to_text(&md_to_html(&read_text(src)?, &title)),
        ("html" | "htm", "txt") => html_to_text(&read_text(src)?),
        ("html" | "htm", "md") => html_to_md(&read_text(src)?),
        ("txt", "html") => txt_to_html(&read_text(src)?, &title),
        ("txt", "md") => read_text(src)?,
        ("epub", "txt") => epub_chapters(src)?.iter().map(|c| html_to_text(c)).collect::<Vec<_>>().join("\n\n"),
        ("epub", "html") => {
            let body: String = epub_chapters(src)?
                .iter()
                .map(|c| {
                    let lower = c.to_ascii_lowercase();
                    let s = lower.find("<body").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
                    let e = lower.rfind("</body>").unwrap_or(c.len());
                    format!("<section>{}</section>\n", &c[s..e.max(s)])
                })
                .collect();
            page(&title, &body)
        }
        (a, b) => return Err(format!("cannot convert {} to {}", a.to_uppercase(), b.to_uppercase())),
    };
    Ok(out.into_bytes())
}

pub fn task(src: PathBuf, to: String, output_dir: String, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        ctx.progress(0.2, "converting");
        let data = convert(&src, &to)?;
        let dest = output_path(&src, &output_dir, &default_dir, &to, "")?;
        write_atomic(&dest, &data)?;
        Ok(TaskOutput { output: dest.display().to_string(), bytes_out: data.len() as u64, result: serde_json::json!({ "files": [dest.display().to_string()] }) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_json_round_trip() {
        let j = csv_to_json("name,age,id,ok\nสมชาย,30,0012,true\n\"Smith, J\",,7,false\n", b',').unwrap();
        let v: Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v[0]["name"], "สมชาย");
        assert_eq!(v[0]["age"], 30);
        assert_eq!(v[0]["id"], "0012");
        assert_eq!(v[1]["name"], "Smith, J");
        assert!(v[1]["age"].is_null());
        let c = json_to_csv(&j).unwrap();
        assert!(c.starts_with("name,age,id,ok\n"));
        assert!(c.contains("\"Smith, J\",,7,false"));
    }

    #[test]
    fn json_csv_flattens_nested() {
        let c = json_to_csv(r#"{"items":[{"a":1,"b":{"c":"x"}},{"a":2,"d":[1,2]}]}"#).unwrap();
        assert!(c.starts_with("a,b.c,d\n1,x,\n2,,\"[1,2]\""), "{c}");
    }

    #[test]
    fn json_xml_round_trip() {
        let x = json_to_xml(r#"{"book":{"title":"A & B","tags":["x","y"],"n":3}}"#).unwrap();
        assert!(x.contains("<title>A &amp; B</title>"));
        assert_eq!(x.matches("<tags>").count(), 2);
        let j: Value = serde_json::from_str(&xml_to_json(&x).unwrap()).unwrap();
        assert_eq!(j["root"]["book"]["title"], "A & B");
        assert_eq!(j["root"]["book"]["tags"], serde_json::json!(["x", "y"]));
        assert_eq!(j["root"]["book"]["n"], 3);
        let a: Value = serde_json::from_str(&xml_to_json(r#"<a id="5"><b>hi</b><c/></a>"#).unwrap()).unwrap();
        assert_eq!(a["a"]["@id"], "5");
        assert!(xml_to_json("<a><b></a>").is_err());
    }

    #[test]
    fn markdown_and_html() {
        let h = md_to_html("# Title\n\n**bold** and [link](http://x)\n\n- one\n- two\n", "t");
        assert!(h.contains("<h1>Title</h1>") && h.contains("<strong>bold</strong>") && h.contains("<li>one</li>"));
        let t = html_to_text(&h);
        assert!(t.contains("Title") && t.contains("• one") && !t.contains("<"));
        assert!(!html_to_text("<script>alert(1)</script><p>ok</p>").contains("alert"));
        assert!(txt_to_html("a < b\n\nc", "t").contains("<p>a &lt; b</p>"));
    }

    #[test]
    fn epub_reading_order() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("b.epub");
        let f = std::fs::File::create(&p).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("mimetype", o).unwrap();
        std::io::Write::write_all(&mut z, b"application/epub+zip").unwrap();
        z.start_file("META-INF/container.xml", o).unwrap();
        std::io::Write::write_all(&mut z, br#"<container><rootfiles><rootfile full-path="OEBPS/c.opf"/></rootfiles></container>"#).unwrap();
        z.start_file("OEBPS/c.opf", o).unwrap();
        std::io::Write::write_all(&mut z, br#"<package><manifest><item id="b" href="two.xhtml"/><item id="a" href="one.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#).unwrap();
        z.start_file("OEBPS/one.xhtml", o).unwrap();
        std::io::Write::write_all(&mut z, b"<html><body><p>First</p></body></html>").unwrap();
        z.start_file("OEBPS/two.xhtml", o).unwrap();
        std::io::Write::write_all(&mut z, b"<html><body><p>Second</p></body></html>").unwrap();
        z.finish().unwrap();
        let t = String::from_utf8(convert(&p, "txt").unwrap()).unwrap();
        assert!(t.find("First").unwrap() < t.find("Second").unwrap());
    }
}

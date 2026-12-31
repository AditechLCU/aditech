//! File format parsers.
//!
//! Each format implements [`FormatParser`] and is listed in [`Registry::builtin`]. Formats that
//! are plain text can also be added at run time by a JSON plugin (see [`crate::rules::Plugin`]).

use std::borrow::Cow;

use crate::db::NewResource;
use crate::model::*;
use crate::rules::{Plugin, Rules};
use crate::Result;

pub mod a2l;
pub mod adx;
pub mod data;
pub mod image;
pub mod msq;
pub mod plugin;
pub mod romxml;
pub mod xdf;

/// The file being looked at.
pub struct Input<'a> {
    pub path: &'a str,
    pub data: &'a [u8],
    text: std::cell::OnceCell<Cow<'a, str>>,
}

impl<'a> Input<'a> {
    pub fn new(path: &'a str, data: &'a [u8]) -> Self {
        Input { path, data, text: Default::default() }
    }

    pub fn ext(&self) -> String {
        ext(self.path)
    }

    /// The contents as text: UTF-8, or Latin-1 when it is not valid UTF-8.
    pub fn text(&self) -> &str {
        self.text.get_or_init(|| {
            let d = self.data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(self.data);
            match std::str::from_utf8(d) {
                Ok(s) => Cow::Borrowed(s),
                Err(_) => Cow::Owned(d.iter().map(|b| *b as char).collect()),
            }
        })
    }

    /// The start of the file, for signatures.
    pub fn head(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.data[..self.data.len().min(4096)])
    }
}

pub fn ext(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

pub trait FormatParser: Send + Sync {
    /// Short id kept in the database ("xdf").
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn category(&self) -> Category;
    fn extensions(&self) -> Vec<&str>;
    /// Looks at the contents; the extension alone is not proof.
    fn detect(&self, input: &Input) -> bool;
    fn parse(&self, input: &Input) -> Result<Meta>;
}

/// What discovery should do with a path.
#[derive(Clone, Debug, PartialEq)]
pub enum Candidate {
    /// An ECU memory image: indexed by name only, its contents are not fetched.
    Firmware(String),
    /// Read it to find out what it is.
    Read,
}

pub struct Registry {
    parsers: Vec<Box<dyn FormatParser>>,
    rules: Rules,
    /// Plugin files that could not be used: (file, reason).
    pub problems: Vec<(String, String)>,
    pub plugins: Vec<String>,
}

impl Registry {
    pub fn builtin() -> Registry {
        Registry {
            parsers: vec![
                Box::new(xdf::Xdf),
                Box::new(romxml::RomRaider),
                Box::new(romxml::EcuFlash),
                Box::new(romxml::Logger),
                Box::new(adx::Adx),
                Box::new(msq::Msq),
                Box::new(msq::TsIni),
                Box::new(a2l::A2l),
                Box::new(data::Json),
                Box::new(data::Csv),
                Box::new(image::Hex),
                Box::new(image::Srec),
                Box::new(image::Ori),
                Box::new(image::Bin),
            ],
            rules: Rules::builtin(),
            problems: vec![],
            plugins: vec![],
        }
    }

    /// Built-in formats plus every `*.json` plugin in `dir`.
    pub fn with_plugins(dir: &std::path::Path) -> Registry {
        let mut r = Registry::builtin();
        let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))).collect();
        files.sort();
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let loaded = std::fs::read_to_string(&f).map_err(crate::Error::from).and_then(|s| Plugin::from_json(&s));
            match loaded.and_then(|p| r.add_plugin(p)) {
                Ok(n) => r.plugins.push(n),
                Err(e) => r.problems.push((name, e.to_string())),
            }
        }
        r
    }

    pub fn add_plugin(&mut self, p: Plugin) -> Result<String> {
        let (formats, rules) = p.compile()?;
        if let Some(f) = formats.iter().find(|f| self.parsers.iter().any(|p| p.id() == f.id())) {
            return Err(crate::Error::Other(format!("format \"{}\" exists already", f.id())));
        }
        // before the built-in ones, which accept generic files
        for f in formats.into_iter().rev() {
            self.parsers.insert(0, Box::new(f));
        }
        self.rules.add(rules);
        Ok(p.name)
    }

    pub fn formats(&self) -> Vec<(String, String)> {
        self.parsers.iter().map(|p| (p.id().to_string(), p.name().to_string())).collect()
    }

    /// Is this path worth indexing?
    pub fn candidate(&self, path: &str) -> Option<Candidate> {
        let low = format!("/{}", path.to_lowercase());
        // program code, build files and tests of software projects are not ECU resources
        const SKIP: [&str; 16] = ["/.git", "/.idea/", "/.vscode/", "/node_modules/", "/android/", "/hardware/", "/ext/", "/lib/", "/libs/", "/res/", "/test/", "/tests/", "/unit_tests/", "/src/main/", "/doxygen", "/package"];
        if SKIP.iter().any(|s| low.contains(s)) {
            return None;
        }
        let e = ext(path);
        let p = self.parsers.iter().find(|p| p.extensions().contains(&e.as_str()))?;
        Some(if p.category() == Category::Firmware { Candidate::Firmware(p.id().to_string()) } else { Candidate::Read })
    }

    /// A listing entry whose contents were not read.
    pub fn from_path(&self, path: &str, format: &str) -> NewResource {
        let mut meta = Meta::default();
        self.rules.apply(path, None, &mut meta);
        NewResource { path: path.into(), format: format.into(), category: Some(Category::Firmware), meta, parsed: "path".into(), ..Default::default() }
    }

    /// Reads a file. `None` means that it is not an ECU resource.
    pub fn analyse(&self, input: &Input) -> Option<NewResource> {
        let e = input.ext();
        // a parser that lists the extension goes first, then any whose signature fits
        let by_ext = self.parsers.iter().filter(|p| p.extensions().contains(&e.as_str()));
        let other = self.parsers.iter().filter(|p| !p.extensions().contains(&e.as_str()) && p.category() != Category::Firmware);
        let p = by_ext.chain(other).find(|p| p.detect(input))?;
        let (mut meta, error) = match p.parse(input) {
            Ok(m) => (m, String::new()),
            Err(e) => (Meta::default(), e.to_string()),
        };
        self.rules.apply(input.path, Some(input), &mut meta);
        let data_sha256 = if p.category() == Category::Firmware {
            ecu_core::Image::parse(input.data).map(|i| ecu_core::hash::sha256(&i.data)).unwrap_or_default()
        } else {
            String::new()
        };
        Some(NewResource {
            path: input.path.into(),
            format: p.id().into(),
            category: Some(p.category()),
            size: input.data.len() as u64,
            sha256: ecu_core::hash::sha256(input.data),
            data_sha256,
            meta,
            parsed: "content".into(),
            parse_error: error,
            ..Default::default()
        })
    }
}

// ---- XML helpers -------------------------------------------------------------------------

pub(crate) fn xml(text: &str) -> Result<roxmltree::Document<'_>> {
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(text, opt).map_err(|e| crate::Error::Parse(e.to_string()))
}

pub(crate) fn child_text<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
    n.children().find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case(name)).and_then(|c| c.text()).unwrap_or("").trim()
}

/// The text between `<tag>` and `</tag>` in a file whose XML is damaged.
pub(crate) fn loose_tag(text: &str, tag: &str) -> String {
    let low = text.to_ascii_lowercase();
    let Some(a) = low.find(&format!("<{tag}>")).map(|a| a + tag.len() + 2) else { return String::new() };
    low[a..].find("</").map(|b| text[a..a + b].trim().replace("&amp;", "&").replace("&apos;", "'").replace("&quot;", "\"")).unwrap_or_default()
}

/// The license-like lines of a comment or description.
pub(crate) fn license_lines(text: &str) -> String {
    text.split(['\n', '\r'])
        .filter(|l| {
            let l = l.to_lowercase();
            ["license", "licence", "redistribut", "personal use", "commercial", "resale", "copyright", "all rights reserved", "may not be"].iter().any(|w| l.contains(w))
        })
        .map(|l| clip(l, 300))
        .collect::<Vec<_>>()
        .join("\n\n")
}

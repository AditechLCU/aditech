//! A text format described by a JSON plugin: a signature and patterns, no code.

use regex::Regex;

use super::{FormatParser, Input};
use crate::model::*;
use crate::Result;

pub struct TextFormat {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub extensions: Vec<String>,
    pub signature: Regex,
    pub fields: Vec<(String, Regex)>,
    pub idents: Vec<(IdentKind, Regex)>,
}

impl FormatParser for TextFormat {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn category(&self) -> Category {
        self.category
    }
    fn extensions(&self) -> Vec<&str> {
        self.extensions.iter().map(|s| s.as_str()).collect()
    }
    fn detect(&self, i: &Input) -> bool {
        self.signature.is_match(&i.head())
    }
    fn parse(&self, i: &Input) -> Result<Meta> {
        let mut m = Meta::default();
        for (field, re) in &self.fields {
            if let Some(v) = re.captures(i.text()).and_then(|c| c.get(1)) {
                m.set(field, &clip(v.as_str(), 240));
            }
        }
        for (kind, re) in &self.idents {
            for c in re.captures_iter(i.text()).take(2000) {
                if let Some(v) = c.get(1) {
                    m.ident(*kind, v.as_str(), "");
                }
            }
        }
        Ok(m)
    }
}

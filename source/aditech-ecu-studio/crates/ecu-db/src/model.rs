//! Shared data types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

macro_rules! text_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),+ $(,)? } default $d:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name { $($(#[$vm])* #[serde(rename = $s)] $v),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            pub fn id(self) -> &'static str { match self { $($name::$v => $s),+ } }
            pub fn from_id(s: &str) -> $name { match s { $($s => $name::$v,)+ _ => $name::$d } }
        }
    };
}
pub(crate) use text_enum;

text_enum!(
    /// What kind of thing a resource is. Decides the default license handling.
    Category {
        /// A memory image of an ECU (normally the manufacturer's copyrighted software).
        Firmware = "firmware",
        /// Describes where the maps are (XDF, RomRaider/ECUFlash XML, A2L).
        Definition = "definition",
        /// Settings for an ECU (MSQ).
        Calibration = "calibration",
        /// Describes live data (ADX).
        LogDefinition = "log_definition",
        /// JSON / CSV data.
        Dataset = "dataset",
    } default Dataset
);

text_enum!(
    /// Factory file or changed file. `Unknown` unless there is a reason to say more.
    Class { Stock = "stock", Modified = "modified", Unknown = "unknown", NotApplicable = "n/a" } default Unknown
);

text_enum!(
    IdentKind { EcuId = "ecu_id", Hardware = "hw", Software = "sw", Calibration = "cal" } default EcuId
);

/// One identification number found in (or about) a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ident {
    pub kind: IdentKind,
    pub value: String,
    /// What it belongs to, e.g. "Subaru Impreza STi 07 USDM" in a file with many ROMs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// Metadata read from a file, its path or a manifest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file_version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vehicle_make: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vehicle_model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub years: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ecu_maker: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ecu_family: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<Class>,
    /// Why `class` was chosen, in plain words.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub class_basis: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub idents: Vec<Ident>,
    /// Format-specific facts (number of tables, CPU, signature…).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub facts: BTreeMap<String, String>,
    /// License wording found inside the file itself.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license_text: String,
}

impl Meta {
    pub fn fact(&mut self, k: &str, v: impl ToString) {
        let v = v.to_string();
        if !v.trim().is_empty() {
            self.facts.insert(k.into(), v.trim().into());
        }
    }

    pub fn ident(&mut self, kind: IdentKind, value: &str, label: &str) {
        let value = value.trim();
        if value.is_empty() || value.len() > 80 {
            return;
        }
        let n = norm(value);
        if !n.is_empty() && !self.idents.iter().any(|i| i.kind == kind && norm(&i.value) == n && i.label == label) {
            self.idents.push(Ident { kind, value: value.into(), label: label.trim().into() });
        }
    }

    pub fn first(&self, kind: IdentKind) -> &str {
        self.idents.iter().find(|i| i.kind == kind).map(|i| i.value.as_str()).unwrap_or("")
    }

    /// Fills empty fields from `other`; what is already known wins.
    pub fn fill(&mut self, other: Meta) {
        for (a, b) in [
            (&mut self.title, other.title),
            (&mut self.description, other.description),
            (&mut self.author, other.author),
            (&mut self.file_version, other.file_version),
            (&mut self.vehicle_make, other.vehicle_make),
            (&mut self.vehicle_model, other.vehicle_model),
            (&mut self.years, other.years),
            (&mut self.ecu_maker, other.ecu_maker),
            (&mut self.ecu_family, other.ecu_family),
            (&mut self.license_text, other.license_text),
        ] {
            if a.is_empty() {
                *a = b;
            }
        }
        if self.class.is_none() {
            self.class = other.class;
            self.class_basis = other.class_basis;
        }
        for i in other.idents {
            self.ident(i.kind, &i.value, &i.label);
        }
        for (k, v) in other.facts {
            self.facts.entry(k).or_insert(v);
        }
    }
}

/// Upper-case letters and digits only, so "38770-MGP-A01" and "38770mgpa01" are the same number.
pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_uppercase()).collect()
}

/// Shortens text on a character boundary.
pub fn clip(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { s.chars().take(max - 1).chain(['…']).collect() }
}

impl Meta {
    /// Names of the fields that rules and plugins may set.
    pub const FIELDS: [&'static str; 9] = ["title", "description", "author", "file_version", "vehicle_make", "vehicle_model", "years", "ecu_maker", "ecu_family"];

    /// Sets a field by name if it is still empty. Other names become facts.
    pub fn set(&mut self, field: &str, value: &str) {
        let f = match field {
            "title" => &mut self.title,
            "description" => &mut self.description,
            "author" => &mut self.author,
            "file_version" => &mut self.file_version,
            "vehicle_make" => &mut self.vehicle_make,
            "vehicle_model" => &mut self.vehicle_model,
            "years" => &mut self.years,
            "ecu_maker" => &mut self.ecu_maker,
            "ecu_family" => &mut self.ecu_family,
            _ => return self.fact(field, value),
        };
        if f.is_empty() {
            *f = value.trim().to_string();
        }
    }
}

//! License records and what they permit.
//!
//! The decision is made per file from evidence, and the evidence is stored with it.
//! When nothing is known the answer is [`State::Unknown`], which permits nothing.

use serde::{Deserialize, Serialize};

use crate::model::{clip, text_enum, Category};

text_enum!(
    State {
        /// An explicit license covers this file and permits passing it on.
        RedistributionAllowed = "allowed",
        NonCommercialOnly = "noncommercial",
        PersonalUseOnly = "personal",
        /// The source has a license, or points to one, but it is not established that
        /// it covers this file. The user must read it there.
        SourceLicenseRequired = "source_license",
        /// Someone else owns the rights (typically the ECU manufacturer).
        PermissionRequired = "permission",
        Unknown = "unknown",
        /// The source forbids it.
        Restricted = "restricted",
    } default Unknown
);

text_enum!(
    /// What the state is based on.
    Basis {
        /// ECU firmware: the manufacturer's copyright, whatever the repository says.
        OemFirmware = "oem_firmware",
        /// The source states a license for these files.
        Statement = "statement",
        /// The file itself states a license.
        InFile = "in_file",
        /// A content license (Creative Commons) for the whole repository.
        ContentLicense = "content_license",
        /// The repository has a software license; its reach is not established.
        SoftwareLicense = "software_license",
        /// The source says files keep the licenses of where they came from.
        ThirdParty = "third_party",
        None = "none",
        /// Set by the user, with their evidence.
        User = "user",
        /// The user's own file.
        Local = "local",
    } default None
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Allowed,
    /// Allowed after the user accepts the terms (recorded).
    AfterAcceptance,
    Refused,
}

impl State {
    /// May the app fetch the file from its source for this user?
    pub fn download(self) -> Gate {
        match self {
            State::RedistributionAllowed => Gate::Allowed,
            State::NonCommercialOnly | State::PersonalUseOnly | State::SourceLicenseRequired => Gate::AfterAcceptance,
            State::PermissionRequired | State::Unknown | State::Restricted => Gate::Refused,
        }
    }

    /// May the app put the file in a pack for other people?
    pub fn redistribute(self) -> Gate {
        match self {
            State::RedistributionAllowed => Gate::Allowed,
            State::NonCommercialOnly => Gate::AfterAcceptance,
            _ => Gate::Refused,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub state: State,
    /// SPDX id, when a license was recognised.
    pub spdx: String,
    pub basis: Basis,
    /// The words or file the decision rests on.
    pub evidence: String,
}

/// A license whose text or name was recognised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub spdx: &'static str,
    pub state: State,
    /// Written for content (texts, data) rather than software.
    pub content: bool,
}

const fn k(spdx: &'static str, state: State, content: bool) -> Known {
    Known { spdx, state, content }
}

const ALLOWED: State = State::RedistributionAllowed;
const NC: State = State::NonCommercialOnly;

/// Recognises a license from its full text, a sentence, or an SPDX id.
pub fn detect(text: &str) -> Option<Known> {
    let t = text.to_lowercase().replace(['\r', '\n', '\t', '_'], " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let has = |s: &str| t.contains(s);
    // Creative Commons first: the texts also mention "license" and "software".
    let cc = has("creative commons") || has("cc by") || has("cc-by") || has("creativecommons.org/licenses");
    if cc {
        let nc = has("noncommercial") || has("non-commercial") || has("by-nc") || has("by nc");
        let nd = has("noderiv") || has("no-deriv") || has("-nd");
        let sa = has("sharealike") || has("share-alike") || has("-sa");
        return Some(match (nc, nd, sa) {
            (true, true, _) => k("CC-BY-NC-ND-4.0", NC, true),
            // the plain BY-NC text mentions ShareAlike nowhere
            (true, false, true) => k("CC-BY-NC-SA-4.0", NC, true),
            (true, false, false) => k("CC-BY-NC-4.0", NC, true),
            (false, true, _) => k("CC-BY-ND-4.0", ALLOWED, true),
            (false, false, true) => k("CC-BY-SA-4.0", ALLOWED, true),
            (false, false, false) if has("cc0") || has("public domain dedication") => k("CC0-1.0", ALLOWED, true),
            _ => k("CC-BY-4.0", ALLOWED, true),
        });
    }
    if has("cc0") {
        return Some(k("CC0-1.0", ALLOWED, true));
    }
    // The full GPL text mentions the Affero and Lesser licenses further down, so the name
    // that comes first decides (some projects put their own terms before it).
    let at = |s: &str| t.find(s).unwrap_or(usize::MAX);
    let gpl = at("gnu general public license");
    if gpl < at("affero general public") && gpl < at("lesser general public") {
        let next: String = t[gpl..].chars().take(60).collect();
        return Some(k(if next.contains("version 3") { "GPL-3.0" } else { "GPL-2.0" }, ALLOWED, false));
    }
    if has("affero general public license") || has("agpl") {
        return Some(k("AGPL-3.0", ALLOWED, false));
    }
    if has("lesser general public license") || has("lgpl") {
        return Some(k(if has("version 3") || has("-3") { "LGPL-3.0" } else { "LGPL-2.1" }, ALLOWED, false));
    }
    if has("gnu general public license") || has("gpl") || has("gnu version") {
        return Some(k(if has("version 3") || has("gplv3") || has("gpl-3") || has("gpl 3") { "GPL-3.0" } else { "GPL-2.0" }, ALLOWED, false));
    }
    if has("mozilla public license") || has("mpl-2") {
        return Some(k("MPL-2.0", ALLOWED, false));
    }
    if has("apache license") || has("apache-2") {
        return Some(k("Apache-2.0", ALLOWED, false));
    }
    if has("permission is hereby granted, free of charge") || has("mit license") || t == "mit" {
        return Some(k("MIT", ALLOWED, false));
    }
    if has("redistribution and use in source and binary forms") || has("bsd license") || t.starts_with("bsd-") {
        return Some(k(if has("neither the name") || has("bsd-3") { "BSD-3-Clause" } else { "BSD-2-Clause" }, ALLOWED, false));
    }
    if has("this is free and unencumbered software") || has("unlicense") {
        return Some(k("Unlicense", ALLOWED, false));
    }
    None
}

/// What a source says about licenses, read once per sync.
#[derive(Clone, Debug, Default)]
pub struct SourceTerms {
    /// Recognised repository license and the file it came from.
    pub repo: Option<(Known, String)>,
    /// (state, spdx, sentence) stated for the data files themselves.
    pub statement: Option<(State, String, String)>,
    /// Sentence saying the files keep their original licenses.
    pub third_party: Option<String>,
}

/// Splits prose into sentences without breaking on "4.0" or "e.g.".
fn sentences(text: &str) -> Vec<String> {
    let mut out = vec![];
    for para in text.replace('\r', "").split("\n\n") {
        let mut cur = String::new();
        let words: Vec<&str> = para.split_whitespace().collect();
        for (i, w) in words.iter().enumerate() {
            cur.push_str(w);
            cur.push(' ');
            let end = w.ends_with(['.', '!', '?']) && words.get(i + 1).is_none_or(|n| n.starts_with(|c: char| c.is_uppercase()));
            if end {
                out.push(std::mem::take(&mut cur).trim().to_string());
            }
        }
        if !cur.trim().is_empty() {
            out.push(cur.trim().to_string());
        }
    }
    out
}

/// Looks for wording that restricts use or gives a license to data files.
fn statement(text: &str, about_this_file: bool) -> Option<(State, String, String)> {
    let mut found: Option<(State, String, String)> = None;
    for s in sentences(text) {
        let l = s.to_lowercase();
        let has = |w: &str| l.contains(w);
        let data = about_this_file
            || ["tune", "definition", "calibration", "xdf", "maps", "map file", "msq", "a2l"].iter().any(|w| has(w));
        let code = ["source code", "software", "source file", "firmware is", "this program"].iter().any(|w| has(w));
        let mut set = |state: State, spdx: &str| {
            // the strictest statement wins
            if found.as_ref().is_none_or(|f| strictness(state) > strictness(f.0)) {
                found = Some((state, spdx.to_string(), clip(&s, 300)));
            }
        };
        if !data {
            continue;
        }
        if has("do not redistribute") || has("not be redistributed") || has("redistribution is prohibited") || has("no redistribution") || has("may not be shared") || has("all rights reserved") {
            set(State::Restricted, "");
        } else if has("personal use only") || has("for personal use") || has("private use only") {
            set(State::PersonalUseOnly, "");
        } else if has("non-commercial use only") || has("noncommercial use only") || has("not for commercial") || has("not for resale") || has("may not be sold") {
            set(State::NonCommercialOnly, "");
        } else if !code && ["released under", "licensed under", "available under", "distributed under", "covered by"].iter().any(|w| has(w)) {
            if let Some(kn) = detect(&s) {
                set(kn.state, kn.spdx);
            }
        }
    }
    found
}

fn strictness(s: State) -> u8 {
    match s {
        State::RedistributionAllowed => 0,
        State::NonCommercialOnly => 1,
        State::PersonalUseOnly => 2,
        State::SourceLicenseRequired => 3,
        State::PermissionRequired | State::Unknown => 4,
        State::Restricted => 5,
    }
}

impl SourceTerms {
    pub fn read(license: Option<(&str, &str)>, readme: Option<&str>) -> SourceTerms {
        let mut t = SourceTerms::default();
        if let Some((path, text)) = license {
            t.repo = detect(text).map(|k| (k, path.to_string()));
        }
        if let Some(r) = readme {
            t.statement = statement(r, false);
            t.third_party = sentences(r).into_iter().find(|s| {
                let l = s.to_lowercase();
                (l.contains("retain") || l.contains("keep") || l.contains("subject to")) && l.contains("original license")
            }).map(|s| clip(&s, 300));
        }
        t
    }

    /// The license record for one file.
    pub fn decide(&self, category: Category, in_file: &str) -> Record {
        let rec = |state, spdx: &str, basis, evidence: &str| Record { state, spdx: spdx.into(), basis, evidence: evidence.into() };
        if category == Category::Firmware {
            // A repository cannot license the ECU manufacturer's software. Only the
            // stricter answer is taken from it.
            if let Some((State::Restricted, spdx, s)) = &self.statement {
                return rec(State::Restricted, spdx, Basis::Statement, s);
            }
            return rec(State::PermissionRequired, "", Basis::OemFirmware, "ECU firmware image: the rights belong to the ECU or vehicle manufacturer");
        }
        if let Some((state, spdx, s)) = statement(in_file, true) {
            return rec(state, &spdx, Basis::InFile, &s);
        }
        if let Some((state, spdx, s)) = &self.statement {
            return rec(*state, spdx, Basis::Statement, s);
        }
        if let Some(s) = &self.third_party {
            return rec(State::SourceLicenseRequired, "", Basis::ThirdParty, s);
        }
        match &self.repo {
            Some((k, path)) if k.content => rec(k.state, k.spdx, Basis::ContentLicense, path),
            Some((k, path)) => rec(State::SourceLicenseRequired, k.spdx, Basis::SoftwareLicense, path),
            None => rec(State::Unknown, "", Basis::None, "no license statement was found at the source"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPL: &str = "GNU GENERAL PUBLIC LICENSE\n Version 3, 29 June 2007";
    const NC_TEXT: &str = "Attribution-NonCommercial 4.0 International\n\nCreative Commons Corporation is not a law firm. Creative Commons gives no warranties regarding its licenses.";

    #[test]
    fn recognises_licenses() {
        for (text, spdx) in [
            (GPL, "GPL-3.0"),
            ("GNU GENERAL PUBLIC LICENSE\nVersion 2, June 1991", "GPL-2.0"),
            (&format!("{GPL}\n{} 13. Use with the GNU Affero General Public License. \n use the GNU Lesser General Public License instead", "x ".repeat(300)), "GPL-3.0"),
            (&format!("Example software is distributed under the terms of GNU version 3 license with additional terms: 1 off-road only {} {GPL} text GNU Affero General Public License", "x ".repeat(200)), "GPL-3.0"),
            ("GNU AFFERO GENERAL PUBLIC LICENSE Version 3", "AGPL-3.0"),
            (NC_TEXT, "CC-BY-NC-4.0"),
            ("Permission is hereby granted, free of charge, to any person", "MIT"),
            ("MIT", "MIT"),
            ("CC0-1.0", "CC0-1.0"),
            ("Licensed under CC BY-SA 4.0", "CC-BY-SA-4.0"),
        ] {
            assert_eq!(detect(text).unwrap().spdx, spdx, "{text}");
        }
        assert!(detect("Please ask me before using these files").is_none());
    }

    #[test]
    fn software_license_does_not_cover_firmware_or_definitions() {
        let t = SourceTerms::read(Some(("LICENSE", GPL)), Some("# Tool\nReads ECUs."));
        let fw = t.decide(Category::Firmware, "");
        assert_eq!((fw.state, fw.basis), (State::PermissionRequired, Basis::OemFirmware));
        let def = t.decide(Category::Definition, "");
        assert_eq!((def.state, def.basis), (State::SourceLicenseRequired, Basis::SoftwareLicense));
        assert_eq!(def.spdx, "GPL-3.0");
    }

    #[test]
    fn not_even_a_permissive_statement_frees_oem_firmware() {
        let t = SourceTerms::read(None, Some("All tunes and definitions are released under CC0."));
        assert_eq!(t.decide(Category::Calibration, "").state, State::RedistributionAllowed);
        assert_eq!(t.decide(Category::Firmware, "").state, State::PermissionRequired);
    }

    #[test]
    fn explicit_statement_about_tunes() {
        let readme = "## Contribute\n\nPlease note that all tunes submitted are released under the [Creative Commons CC BY-NC 4.0 license](https://creativecommons.org/licenses/by-nc/4.0/). \n\nMore text.";
        let t = SourceTerms::read(Some(("LICENSE", NC_TEXT)), Some(readme));
        let r = t.decide(Category::Calibration, "");
        assert_eq!((r.state, r.spdx.as_str(), r.basis), (State::NonCommercialOnly, "CC-BY-NC-4.0", Basis::Statement));
        assert!(r.evidence.contains("all tunes submitted"));
    }

    #[test]
    fn third_party_and_unknown() {
        let t = SourceTerms::read(None, Some("Individual definition files retain their original licenses from their respective sources."));
        assert_eq!(t.decide(Category::Definition, "").state, State::SourceLicenseRequired);
        let t = SourceTerms::read(None, Some("# BMW XDFs"));
        let r = t.decide(Category::Definition, "");
        assert_eq!(r.state, State::Unknown);
        assert_eq!(r.state.download(), Gate::Refused);
        assert_eq!(r.state.redistribute(), Gate::Refused);
        // a software sentence is not a statement about data
        let t = SourceTerms::read(None, Some("rusEFI software and its tune tools are distributed under the terms of GNU version 3 license"));
        assert_eq!(t.decide(Category::Calibration, "").state, State::Unknown);
    }

    #[test]
    fn wording_in_the_file_wins_over_the_repository() {
        let t = SourceTerms::read(None, Some("All definitions are released under the MIT license."));
        let r = t.decide(Category::Definition, "For personal use only. Not for resale.");
        assert_eq!((r.state, r.basis), (State::PersonalUseOnly, Basis::InFile));
    }

    #[test]
    fn only_clear_states_can_be_passed_on() {
        let ok: Vec<_> = State::ALL.iter().filter(|s| s.redistribute() != Gate::Refused).collect();
        assert_eq!(ok, [&State::RedistributionAllowed, &State::NonCommercialOnly]);
        assert_eq!(State::ALL.len(), 7);
        for s in State::ALL {
            assert_eq!(State::from_id(s.id()), *s);
        }
        assert_eq!(State::from_id("garbage"), State::Unknown);
    }
}

//! The index that ships with the program: metadata only (names, numbers, hashes, license
//! records), no file contents. It makes search work before the first connection.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use crate::db::{NewResource, Query};
use crate::license::Record;
use crate::{Category, Db, Meta, Result};

/// The repositories to look in at first. The user can add and switch off sources.
pub const SOURCES: [&str; 11] = [
    "speeduino/Tunes",
    "sostisoft/ecu-definitions",
    "roccofz1/HondaECU",
    "Merp/SubaruDefs",
    "RomRaider/RomRaider",
    "FOME-Tech/fome-fw",
    "rusefi/rusefi",
    "dmacpro91/BMW-XDFs",
    "zarboz/BMW-XDFs",
    "EcuTune/MSS54-XDFs",
    // the same project as the one above, which cannot be reached
    "saildot4k/MSS54-XDFs",
];

const BUNDLED: &[u8] = include_bytes!("../seed/index.json.gz");

#[derive(Serialize, Deserialize)]
struct SeedFile {
    p: String,
    f: String,
    c: Category,
    n: u64,
    g: String,
    h: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    d: String,
    m: Meta,
    l: Record,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    e: String,
}

#[derive(Serialize, Deserialize)]
struct SeedSource {
    name: String,
    branch: String,
    description: String,
    license_spdx: String,
    license_path: String,
    terms: String,
    head: String,
    head_date: String,
    files: Vec<SeedFile>,
}

#[derive(Serialize, Deserialize)]
struct Seed {
    date: String,
    sources: Vec<SeedSource>,
}

/// Writes the index of every checked source to a compressed file.
pub fn export(db: &Db) -> Result<Vec<u8>> {
    let mut seed = Seed { date: db.now(), sources: vec![] };
    for s in db.sources()?.into_iter().filter(|s| s.kind == "github" && !s.head.is_empty()) {
        let (hits, _) = db.search(&Query { source_id: Some(s.id), limit: 1_000_000, ..Default::default() })?;
        let mut files = vec![];
        for h in hits {
            let d = db.get(h.id)?;
            files.push(SeedFile { p: h.path, f: h.format, c: h.category, n: h.size, g: d.git_sha, h: d.sha256, d: d.data_sha256, m: d.meta, l: d.license, e: d.parse_error });
        }
        files.sort_by(|a, b| a.p.cmp(&b.p));
        seed.sources.push(SeedSource { name: s.name, branch: s.branch, description: s.description, license_spdx: s.license_spdx, license_path: s.license_path, terms: s.terms, head: s.head, head_date: s.head_date, files });
    }
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::best());
    z.write_all(&serde_json::to_vec(&seed)?)?;
    Ok(z.finish()?)
}

/// Adds the built-in sources and, for those never checked, their bundled index.
pub fn install(db: &Db) -> Result<usize> {
    install_from(db, BUNDLED)
}

pub fn install_from(db: &Db, packed: &[u8]) -> Result<usize> {
    for s in SOURCES {
        db.add_github(s, true)?;
    }
    let fresh: Vec<_> = db.sources()?.into_iter().filter(|s| s.builtin && s.status == "never").collect();
    if fresh.is_empty() {
        return Ok(0);
    }
    let mut text = String::new();
    flate2::read::GzDecoder::new(packed).read_to_string(&mut text)?;
    let seed: Seed = serde_json::from_str(&text)?;
    db.atomic(|db| {
        let mut n = 0;
        for s in seed.sources {
            let Some(src) = fresh.iter().find(|f| f.name == s.name) else { continue };
            for f in s.files {
                let r = NewResource {
                    path: f.p,
                    format: f.f,
                    category: Some(f.c),
                    size: f.n,
                    git_sha: f.g,
                    sha256: f.h,
                    data_sha256: f.d,
                    meta: f.m,
                    parsed: "content".into(),
                    parse_error: f.e,
                    commit: s.head.clone(),
                    commit_date: s.head_date.clone(),
                };
                db.put(src.id, &r, &f.l)?;
                n += 1;
            }
            let mut src = src.clone();
            (src.branch, src.description, src.license_spdx, src.license_path, src.terms, src.head, src.head_date) = (s.branch, s.description, s.license_spdx, s.license_path, s.terms, s.head, s.head_date);
            src.status = "seed".into();
            src.status_detail = seed.date.clone();
            db.save_source(&src)?;
        }
        Ok(n)
    })
}

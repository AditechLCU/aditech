//! Finds resources at a source and records them.
//!
//! The engine only needs a [`Backend`]: GitHub over HTTP ([`crate::github`]) or a local git
//! checkout ([`crate::checkout`]). ECU firmware is indexed by name; its contents are not
//! fetched. Definitions and tunes are read in memory to extract metadata and then dropped:
//! nothing is stored until the license gate lets the user download it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt;

use crate::db::{git_blob_sha, Change, NewResource, Version};
use crate::license::SourceTerms;
use crate::parsers::{data::tune_index, Candidate, Input, Registry};
use crate::{Db, Error, Result};

#[derive(Clone, Debug, Default)]
pub struct Head {
    pub branch: String,
    pub commit: String,
    pub date: String,
    pub description: String,
    pub owner: String,
    /// Tag for asking "has anything changed" next time.
    pub etag: String,
}

#[derive(Clone, Debug)]
pub struct TreeFile {
    pub path: String,
    pub git_sha: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub files: Vec<TreeFile>,
    /// The server left files out because there are too many.
    pub truncated: bool,
}

#[allow(async_fn_in_trait)]
pub trait Backend {
    /// The newest state, or `None` when `etag`/`known` is still current.
    async fn head(&self, etag: &str, known: &str) -> Result<Option<Head>>;
    async fn tree(&self, commit: &str) -> Result<Tree>;
    async fn read(&self, commit: &str, path: &str) -> Result<Vec<u8>>;
    async fn history(&self, commit: &str, path: &str) -> Result<Vec<Version>>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Look again even if the source has not changed.
    pub force: bool,
    /// Also read firmware images (only for a checkout on this computer).
    pub read_firmware: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub unchanged: bool,
    pub new: usize,
    pub updated: usize,
    pub same: usize,
    pub removed: usize,
    /// Files that could not be read this time; they are tried again next time.
    pub failed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub source: String,
    pub done: usize,
    pub total: usize,
}

/// Definitions with hundreds of ROMs are about 8 MB.
const MAX_READ: u64 = 24 << 20;
const PARALLEL: usize = 8;

fn root_file<'a>(t: &'a Tree, names: &[&str]) -> Option<&'a TreeFile> {
    t.files.iter().filter(|f| !f.path.contains('/')).find(|f| {
        let l = f.path.to_lowercase();
        names.iter().any(|n| l == *n || l.starts_with(&format!("{n}.")))
    })
}

/// Status word for the source list.
pub fn status_of(e: &Error) -> &'static str {
    match e {
        Error::Offline(_) => "offline",
        Error::NotFound => "not_found",
        Error::RateLimited(_) => "rate_limited",
        _ => "error",
    }
}

/// Checks one source. On any error the entries found earlier stay usable, and the reason is
/// stored with the source.
pub async fn sync<B: Backend>(db: &Db, source: i64, b: &B, reg: &Registry, opt: Options, cancel: &AtomicBool, mut progress: impl FnMut(Progress)) -> Result<Report> {
    match run(db, source, b, reg, opt, cancel, &mut progress).await {
        Ok(r) => Ok(r),
        Err(e) => {
            // "partial" must stay, or the next check would take the list for complete
            let partial = db.source(source)?.status == "partial";
            db.source_status(source, if partial { "partial" } else { status_of(&e) }, &e.to_string())?;
            Err(e)
        }
    }
}

async fn run<B: Backend>(db: &Db, source: i64, b: &B, reg: &Registry, opt: Options, cancel: &AtomicBool, progress: &mut impl FnMut(Progress)) -> Result<Report> {
    let mut src = db.source(source)?;
    let mut rep = Report::default();
    // an incomplete last run must be repeated even if the source is the same
    let resume = !opt.force && matches!(src.status.as_str(), "ok" | "seed" | "offline" | "rate_limited") && !src.head.is_empty();
    let (etag, known_head) = if resume { (src.etag.clone(), src.head.clone()) } else { Default::default() };
    let Some(head) = b.head(&etag, &known_head).await? else {
        db.source_status(source, "ok", "")?;
        rep.unchanged = true;
        return Ok(rep);
    };
    let tree = b.tree(&head.commit).await?;

    // what the source says about licenses
    let license = root_file(&tree, &["license", "licence", "copying", "license-data"]);
    let readme = root_file(&tree, &["readme"]);
    let read_text = async |f: Option<&TreeFile>| -> Result<Option<String>> {
        match f {
            Some(f) => Ok(Some(String::from_utf8_lossy(&b.read(&head.commit, &f.path).await?).into_owned())),
            None => Ok(None),
        }
    };
    let license_text = read_text(license).await?;
    let readme_text = read_text(readme).await?;
    let terms = SourceTerms::read(license.zip(license_text.as_ref()).map(|(f, t)| (f.path.as_str(), t.as_str())), readme_text.as_deref());

    let mut index = Default::default();
    if let Some(f) = tree.files.iter().find(|f| f.path == "index.json") {
        index = tune_index(&String::from_utf8_lossy(&b.read(&head.commit, &f.path).await?));
    }

    let known = db.known(source)?;
    let mut present = HashSet::new();
    let mut names: Vec<(NewResource, bool)> = vec![];
    let mut read = vec![];
    for f in &tree.files {
        let Some(c) = reg.candidate(&f.path) else { continue };
        if f.path == "index.json" && !index.is_empty() {
            continue;
        }
        let same = known.get(&f.path).is_some_and(|k| k.0 == f.git_sha && !f.git_sha.is_empty());
        match c {
            Candidate::Firmware(format) if !opt.read_firmware => {
                present.insert(f.path.clone());
                if same && !opt.force {
                    names.push((NewResource { path: f.path.clone(), ..Default::default() }, true));
                } else if !(same && known[&f.path].1 == "content") {
                    let mut n = reg.from_path(&f.path, &format);
                    n.size = f.size;
                    n.git_sha = f.git_sha.clone();
                    names.push((n, false));
                } else {
                    names.push((NewResource { path: f.path.clone(), ..Default::default() }, true));
                }
            }
            _ if same && known[&f.path].1 == "content" && !opt.force => {
                present.insert(f.path.clone());
                names.push((NewResource { path: f.path.clone(), ..Default::default() }, true));
            }
            _ if f.size > MAX_READ => {}
            _ => read.push(f),
        }
    }
    let put = |mut n: NewResource, rep: &mut Report| -> Result<()> {
        if let Some(m) = index.get(&n.path) {
            let own = std::mem::replace(&mut n.meta, m.clone());
            n.meta.fill(own);
        }
        n.commit = head.commit.clone();
        n.commit_date = head.date.clone();
        let lic = terms.decide(n.category.unwrap_or(crate::Category::Dataset), &n.meta.license_text);
        match db.put(source, &n, &lic)?.1 {
            Change::New => rep.new += 1,
            Change::Updated => rep.updated += 1,
            Change::Same => rep.same += 1,
        }
        Ok(())
    };
    db.atomic(|db| {
        for (n, only_seen) in names {
            if only_seen {
                db.seen(source, &n.path, &head.commit)?;
                rep.same += 1;
            } else {
                put(n, &mut rep)?;
            }
        }
        Ok(())
    })?;

    let total = read.len();
    let mut done = 0;
    let commit = head.commit.as_str();
    let mut stream = futures::stream::iter(read.into_iter().map(|f| async move { (f, b.read(commit, &f.path).await) })).buffer_unordered(PARALLEL);
    let mut stop: Option<Error> = None;
    while let Some((f, r)) = stream.next().await {
        done += 1;
        if done % 10 == 0 || done == total {
            progress(Progress { source: src.name.clone(), done, total });
        }
        if cancel.load(Ordering::Relaxed) {
            stop = Some(Error::Other("stopped by the user".into()));
            break;
        }
        match r {
            Ok(data) => {
                // the listing and the contents must be the same file
                if !f.git_sha.is_empty() && git_blob_sha(&data) != f.git_sha {
                    rep.failed += 1;
                    present.insert(f.path.clone());
                    continue;
                }
                if let Some(mut n) = reg.analyse(&Input::new(&f.path, &data)) {
                    present.insert(f.path.clone());
                    n.git_sha = f.git_sha.clone();
                    put(n, &mut rep)?;
                }
            }
            Err(e @ (Error::Offline(_) | Error::RateLimited(_))) => {
                stop = Some(e);
                break;
            }
            Err(_) => {
                rep.failed += 1;
                present.insert(f.path.clone());
            }
        }
    }
    drop(stream);
    src.branch = head.branch;
    if !head.description.is_empty() {
        src.description = head.description;
    }
    if !head.owner.is_empty() {
        src.owner = head.owner;
    }
    src.license_spdx = terms.repo.as_ref().map(|r| r.0.spdx.to_string()).unwrap_or_default();
    src.license_path = license.map(|f| f.path.clone()).unwrap_or_default();
    src.terms = terms.statement.map(|s| s.2).or(terms.third_party).unwrap_or_default();
    src.head = head.commit.clone();
    src.head_date = head.date;
    src.etag = head.etag;
    src.checked = db.now();
    (src.status, src.status_detail) = match &stop {
        Some(e) => ("partial".into(), e.to_string()),
        None if rep.failed > 0 => ("partial".into(), format!("{} files could not be read", rep.failed)),
        None if tree.truncated => ("partial".into(), "GitHub shortened the file list of this large repository".into()),
        None => ("ok".into(), String::new()),
    };
    db.save_source(&src)?;
    if let Some(e) = stop {
        return Err(e);
    }
    if !tree.truncated {
        rep.removed = db.mark_removed(source, &present)?;
    }
    Ok(rep)
}

/// Fetches one file for the user, if its license record permits it, and checks that it is the
/// indexed file.
pub async fn download<B: Backend>(db: &Db, id: i64, b: &B) -> Result<()> {
    let d = db.may_download(id)?;
    let data = b.read(&d.commit, &d.hit.path).await?;
    db.accept_download(id, &data)
}

/// Loads the change history of one file from its source.
pub async fn history<B: Backend>(db: &Db, id: i64, b: &B) -> Result<usize> {
    let d = db.get(id)?;
    let v = b.history(&d.commit, &d.hit.path).await?;
    db.add_versions(id, &v)?;
    Ok(v.len())
}

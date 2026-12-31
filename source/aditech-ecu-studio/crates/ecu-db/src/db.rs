//! SQLite storage: sources, resources, license records, versions, stored files, events.

use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Row, ToSql};
use sha1::Digest;

use crate::license::{Basis, Gate, Record, State};
use crate::model::*;
use crate::parsers::{Input, Registry};
use crate::{Error, Result};

/// Each entry upgrades the database by one version (`PRAGMA user_version`).
const MIGRATIONS: &[&str] = &["
CREATE TABLE sources(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, url TEXT NOT NULL UNIQUE,
  branch TEXT NOT NULL DEFAULT '', description TEXT NOT NULL DEFAULT '', owner TEXT NOT NULL DEFAULT '',
  license_spdx TEXT NOT NULL DEFAULT '', license_path TEXT NOT NULL DEFAULT '', terms TEXT NOT NULL DEFAULT '',
  enabled INTEGER NOT NULL DEFAULT 1, builtin INTEGER NOT NULL DEFAULT 0,
  head TEXT NOT NULL DEFAULT '', head_date TEXT NOT NULL DEFAULT '', etag TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'never', status_detail TEXT NOT NULL DEFAULT '', checked TEXT NOT NULL DEFAULT '');
CREATE TABLE resources(
  id INTEGER PRIMARY KEY, source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  path TEXT NOT NULL, name TEXT NOT NULL, format TEXT NOT NULL, category TEXT NOT NULL, size INTEGER NOT NULL DEFAULT 0,
  git_sha TEXT NOT NULL DEFAULT '', sha256 TEXT NOT NULL DEFAULT '', data_sha256 TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL DEFAULT '', description TEXT NOT NULL DEFAULT '', author TEXT NOT NULL DEFAULT '',
  vehicle_make TEXT NOT NULL DEFAULT '', vehicle_model TEXT NOT NULL DEFAULT '', years TEXT NOT NULL DEFAULT '',
  ecu_maker TEXT NOT NULL DEFAULT '', ecu_family TEXT NOT NULL DEFAULT '',
  class TEXT NOT NULL DEFAULT 'unknown', class_basis TEXT NOT NULL DEFAULT '',
  meta TEXT NOT NULL DEFAULT '{}', parsed TEXT NOT NULL DEFAULT 'path', parse_error TEXT NOT NULL DEFAULT '',
  search TEXT NOT NULL DEFAULT '', commit_sha TEXT NOT NULL DEFAULT '',
  first_seen TEXT NOT NULL, last_seen TEXT NOT NULL, removed INTEGER NOT NULL DEFAULT 0,
  UNIQUE(source_id, path));
CREATE INDEX resources_git ON resources(git_sha);
CREATE INDEX resources_sha ON resources(sha256);
CREATE INDEX resources_data ON resources(data_sha256);
CREATE INDEX resources_make ON resources(vehicle_make);
CREATE TABLE idents(resource_id INTEGER NOT NULL REFERENCES resources(id) ON DELETE CASCADE, kind TEXT NOT NULL, value TEXT NOT NULL, norm TEXT NOT NULL, label TEXT NOT NULL DEFAULT '');
CREATE INDEX idents_res ON idents(resource_id);
CREATE INDEX idents_norm ON idents(kind, norm);
CREATE TABLE licenses(
  resource_id INTEGER PRIMARY KEY REFERENCES resources(id) ON DELETE CASCADE,
  state TEXT NOT NULL DEFAULT 'unknown', spdx TEXT NOT NULL DEFAULT '', basis TEXT NOT NULL DEFAULT 'none', evidence TEXT NOT NULL DEFAULT '',
  by_user INTEGER NOT NULL DEFAULT 0, detected_state TEXT NOT NULL DEFAULT 'unknown', accepted TEXT NOT NULL DEFAULT '', updated TEXT NOT NULL);
CREATE INDEX licenses_state ON licenses(state);
-- no resource can exist without a license record
CREATE TRIGGER resource_license AFTER INSERT ON resources BEGIN
  INSERT INTO licenses(resource_id, updated) VALUES (new.id, new.first_seen);
END;
CREATE TABLE versions(id INTEGER PRIMARY KEY, resource_id INTEGER NOT NULL REFERENCES resources(id) ON DELETE CASCADE,
  commit_sha TEXT NOT NULL, date TEXT NOT NULL DEFAULT '', author TEXT NOT NULL DEFAULT '', message TEXT NOT NULL DEFAULT '',
  git_sha TEXT NOT NULL DEFAULT '', sha256 TEXT NOT NULL DEFAULT '', size INTEGER NOT NULL DEFAULT 0, seen TEXT NOT NULL, UNIQUE(resource_id, commit_sha));
CREATE TABLE events(id INTEGER PRIMARY KEY, resource_id INTEGER, time TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
CREATE INDEX events_res ON events(resource_id);
CREATE TABLE blobs(sha256 TEXT PRIMARY KEY, size INTEGER NOT NULL, file TEXT NOT NULL, added TEXT NOT NULL, verified TEXT NOT NULL DEFAULT '', ok INTEGER NOT NULL DEFAULT 1);
"];

pub const LOCAL_URL: &str = "local:";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub id: i64,
    /// "github" or "local"
    pub kind: String,
    /// "owner/repo"
    pub name: String,
    pub url: String,
    pub branch: String,
    pub description: String,
    pub owner: String,
    pub license_spdx: String,
    pub license_path: String,
    /// The sentence about data files, if the source has one.
    pub terms: String,
    pub enabled: bool,
    pub builtin: bool,
    pub head: String,
    pub head_date: String,
    pub etag: String,
    /// never, ok, seed, partial, offline, not_found, rate_limited, error
    pub status: String,
    pub status_detail: String,
    pub checked: String,
    /// Number of resources still present (filled by [`Db::sources`]).
    pub count: i64,
}

/// A resource as found by discovery or import.
#[derive(Clone, Debug, Default)]
pub struct NewResource {
    pub path: String,
    pub format: String,
    pub category: Option<Category>,
    pub size: u64,
    pub git_sha: String,
    pub sha256: String,
    pub data_sha256: String,
    pub meta: Meta,
    /// "content" when the file was read, "path" when only its name was used
    pub parsed: String,
    pub parse_error: String,
    pub commit: String,
    pub commit_date: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    New,
    Updated,
    Same,
}

/// One line of a search result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub format: String,
    pub category: Category,
    pub size: u64,
    pub title: String,
    pub vehicle_make: String,
    pub vehicle_model: String,
    pub ecu_maker: String,
    pub ecu_family: String,
    pub class: Class,
    pub license: State,
    pub source: String,
    pub stored: bool,
    pub removed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// All words must occur somewhere (name, path, title, make, model, numbers…).
    pub text: String,
    pub make: String,
    pub model: String,
    pub ecu_id: String,
    pub hardware: String,
    pub software: String,
    pub format: String,
    pub license: Option<State>,
    pub class: Option<Class>,
    pub category: Option<Category>,
    pub source_id: Option<i64>,
    pub duplicates: bool,
    pub stored: bool,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Clone, Debug)]
pub struct Detail {
    pub hit: Hit,
    pub source: Source,
    pub meta: Meta,
    pub class_basis: String,
    pub git_sha: String,
    pub sha256: String,
    pub data_sha256: String,
    pub parsed: String,
    pub parse_error: String,
    pub commit: String,
    pub first_seen: String,
    pub last_seen: String,
    pub license: Record,
    pub license_by_user: bool,
    /// What discovery would say, when the user has set the state.
    pub license_detected: State,
    pub license_accepted: String,
    pub ident_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub commit: String,
    pub date: String,
    pub author: String,
    pub message: String,
    pub git_sha: String,
    pub sha256: String,
    pub size: u64,
    pub seen: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub resources: i64,
    pub stored: i64,
    pub stored_bytes: i64,
    pub duplicate_groups: i64,
    pub by_license: Vec<(State, i64)>,
    pub by_format: Vec<(String, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Verify {
    pub ok: usize,
    pub damaged: Vec<String>,
    pub missing: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exported {
    pub included: usize,
    pub refused: Vec<(String, State)>,
    pub not_stored: Vec<String>,
}

pub struct Db {
    con: Connection,
    dir: PathBuf,
}

/// Git's own hash of a file, so that a file can be compared with a repository listing.
pub fn git_blob_sha(data: &[u8]) -> String {
    let mut h = sha1::Sha1::new();
    h.update(format!("blob {}\0", data.len()).as_bytes());
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn like(s: &str) -> String {
    format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

const HIT: &str = "r.id, r.name, r.path, r.format, r.category, r.size, r.title, r.vehicle_make, r.vehicle_model, r.ecu_maker, r.ecu_family, r.class, l.state, s.name, (r.sha256 <> '' AND EXISTS(SELECT 1 FROM blobs b WHERE b.sha256 = r.sha256)), r.removed";
const FROM: &str = "FROM resources r JOIN licenses l ON l.resource_id = r.id JOIN sources s ON s.id = r.source_id";
/// Same bytes (git hash or SHA-256) or same memory contents (a HEX and a BIN of one image).
const DUP: &str = "EXISTS(SELECT 1 FROM resources d WHERE d.id <> r.id AND d.removed = 0 AND r.git_sha <> '' AND d.git_sha = r.git_sha)
  OR EXISTS(SELECT 1 FROM resources d WHERE d.id <> r.id AND d.removed = 0 AND r.sha256 <> '' AND d.sha256 = r.sha256)
  OR EXISTS(SELECT 1 FROM resources d WHERE d.id <> r.id AND d.removed = 0 AND r.data_sha256 <> '' AND d.data_sha256 = r.data_sha256)";

fn hit(r: &Row) -> rusqlite::Result<Hit> {
    let s = |i: usize| r.get::<_, String>(i);
    Ok(Hit {
        id: r.get(0)?,
        name: s(1)?,
        path: s(2)?,
        format: s(3)?,
        category: Category::from_id(&s(4)?),
        size: r.get::<_, i64>(5)? as u64,
        title: s(6)?,
        vehicle_make: s(7)?,
        vehicle_model: s(8)?,
        ecu_maker: s(9)?,
        ecu_family: s(10)?,
        class: Class::from_id(&s(11)?),
        license: State::from_id(&s(12)?),
        source: s(13)?,
        stored: r.get(14)?,
        removed: r.get(15)?,
    })
}

const SRC: &str = "id, kind, name, url, branch, description, owner, license_spdx, license_path, terms, enabled, builtin, head, head_date, etag, status, status_detail, checked, (SELECT count(*) FROM resources r WHERE r.source_id = sources.id AND r.removed = 0)";

fn source(r: &Row) -> rusqlite::Result<Source> {
    Ok(Source {
        id: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        url: r.get(3)?,
        branch: r.get(4)?,
        description: r.get(5)?,
        owner: r.get(6)?,
        license_spdx: r.get(7)?,
        license_path: r.get(8)?,
        terms: r.get(9)?,
        enabled: r.get(10)?,
        builtin: r.get(11)?,
        head: r.get(12)?,
        head_date: r.get(13)?,
        etag: r.get(14)?,
        status: r.get(15)?,
        status_detail: r.get(16)?,
        checked: r.get(17)?,
        count: r.get(18)?,
    })
}

impl Db {
    /// Opens (or creates) `ecudb.sqlite` and the file store in `dir`.
    pub fn open(dir: &Path) -> Result<Db> {
        std::fs::create_dir_all(dir.join("files"))?;
        let con = Connection::open(dir.join("ecudb.sqlite"))?;
        // the discovery thread writes while the window reads
        con.busy_timeout(std::time::Duration::from_secs(20))?;
        con.pragma_update(None, "journal_mode", "WAL")?;
        con.pragma_update(None, "foreign_keys", "ON")?;
        let mut db = Db { con, dir: dir.to_path_buf() };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> Result<()> {
        let tx = self.con.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let have: usize = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        if have > MIGRATIONS.len() {
            return Err(Error::Other("this database was made by a newer version of the program".into()));
        }
        for (i, m) in MIGRATIONS.iter().enumerate().skip(have) {
            tx.execute_batch(m)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn now(&self) -> String {
        self.con.query_row("SELECT strftime('%Y-%m-%d %H:%M UTC','now')", [], |r| r.get(0)).unwrap_or_default()
    }

    /// Runs `f` in one transaction (everything or nothing).
    pub fn atomic<T>(&self, f: impl FnOnce(&Db) -> Result<T>) -> Result<T> {
        self.con.execute_batch("SAVEPOINT s")?;
        match f(self) {
            Ok(v) => {
                self.con.execute_batch("RELEASE s")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.con.execute_batch("ROLLBACK TO s; RELEASE s");
                Err(e)
            }
        }
    }

    pub fn event(&self, resource: Option<i64>, action: &str, detail: &str) -> Result<()> {
        self.con.execute("INSERT INTO events(resource_id, time, action, detail) VALUES (?1,?2,?3,?4)", params![resource, self.now(), action, detail])?;
        Ok(())
    }

    /// (time, action, detail), newest first.
    pub fn events(&self, resource: i64) -> Result<Vec<(String, String, String)>> {
        let mut s = self.con.prepare("SELECT time, action, detail FROM events WHERE resource_id=?1 ORDER BY id DESC LIMIT 100")?;
        let v = s.query_map([resource], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    // ------------------------------------------------------------------ sources

    pub fn sources(&self) -> Result<Vec<Source>> {
        let mut s = self.con.prepare(&format!("SELECT {SRC} FROM sources ORDER BY kind, builtin DESC, id"))?;
        let v = s.query_map([], source)?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn source(&self, id: i64) -> Result<Source> {
        Ok(self.con.query_row(&format!("SELECT {SRC} FROM sources WHERE id=?1"), [id], source)?)
    }

    /// Adds a GitHub repository given as a URL or "owner/repo". Returns the existing one if known.
    pub fn add_github(&self, text: &str, builtin: bool) -> Result<i64> {
        let name = crate::github::repo_name(text).ok_or_else(|| Error::Other(format!("not a GitHub repository address: {text}")))?;
        let url = format!("https://github.com/{name}");
        if let Some(id) = self.con.query_row("SELECT id FROM sources WHERE url=?1 COLLATE NOCASE", [&url], |r| r.get(0)).optional()? {
            return Ok(id);
        }
        let owner = name.split('/').next().unwrap_or("");
        self.con.execute("INSERT INTO sources(kind, name, url, owner, builtin) VALUES ('github',?1,?2,?3,?4)", params![name, url, owner, builtin])?;
        Ok(self.con.last_insert_rowid())
    }

    /// The source for files the user adds from this computer.
    pub fn local_source(&self) -> Result<i64> {
        self.con.execute("INSERT OR IGNORE INTO sources(kind, name, url, status) VALUES ('local','local',?1,'ok')", [LOCAL_URL])?;
        Ok(self.con.query_row("SELECT id FROM sources WHERE url=?1", [LOCAL_URL], |r| r.get(0))?)
    }

    pub fn save_source(&self, s: &Source) -> Result<()> {
        self.con.execute(
            "UPDATE sources SET branch=?1, description=?2, owner=?3, license_spdx=?4, license_path=?5, terms=?6, enabled=?7, head=?8, head_date=?9, etag=?10, status=?11, status_detail=?12, checked=?13 WHERE id=?14",
            params![s.branch, s.description, s.owner, s.license_spdx, s.license_path, s.terms, s.enabled, s.head, s.head_date, s.etag, s.status, s.status_detail, s.checked, s.id],
        )?;
        Ok(())
    }

    /// Records the result of a check. What was found earlier stays.
    pub fn source_status(&self, id: i64, status: &str, detail: &str) -> Result<()> {
        self.con.execute("UPDATE sources SET status=?1, status_detail=?2, checked=?3 WHERE id=?4", params![status, detail, self.now(), id])?;
        Ok(())
    }

    pub fn enable_source(&self, id: i64, on: bool) -> Result<()> {
        self.con.execute("UPDATE sources SET enabled=?1 WHERE id=?2", params![on, id])?;
        Ok(())
    }

    /// Removes a source the user added, with its index entries. Stored files that nothing
    /// else uses are deleted too.
    pub fn remove_source(&self, id: i64) -> Result<()> {
        self.con.execute("DELETE FROM sources WHERE id=?1 AND builtin=0 AND kind='github'", [id])?;
        self.clean_blobs()
    }

    // ------------------------------------------------------------------ resources

    /// (git hash, parsed) of a known path, to skip files that did not change.
    pub fn known(&self, source: i64) -> Result<std::collections::HashMap<String, (String, String)>> {
        let mut s = self.con.prepare("SELECT path, git_sha, parsed FROM resources WHERE source_id=?1")?;
        let v = s.query_map([source], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Marks a path as still present without changing what is known about it.
    pub fn seen(&self, source: i64, path: &str, commit: &str) -> Result<()> {
        self.con.execute("UPDATE resources SET last_seen=?1, commit_sha=?2, removed=0 WHERE source_id=?3 AND path=?4", params![self.now(), commit, source, path])?;
        Ok(())
    }

    /// Paths that are no longer at the source are kept and marked.
    pub fn mark_removed(&self, source: i64, present: &std::collections::HashSet<String>) -> Result<usize> {
        let mut n = 0;
        for path in self.known(source)?.keys().filter(|p| !present.contains(*p)) {
            n += self.con.execute("UPDATE resources SET removed=1 WHERE source_id=?1 AND path=?2 AND removed=0", params![source, path])?;
        }
        Ok(n)
    }

    /// Adds or updates a resource, its numbers, its license record and its version list.
    pub fn put(&self, source: i64, r: &NewResource, lic: &Record) -> Result<(i64, Change)> {
        self.atomic(|db| db.put_inner(source, r, lic))
    }

    fn put_inner(&self, source: i64, r: &NewResource, lic: &Record) -> Result<(i64, Change)> {
        let now = self.now();
        let name = r.path.rsplit('/').next().unwrap_or(&r.path).to_string();
        let m = &r.meta;
        let cat = r.category.unwrap_or(Category::Dataset);
        // only an image or a tune can be stock or modified
        let (class, class_basis) = if matches!(cat, Category::Firmware | Category::Calibration) { (m.class.unwrap_or(Class::Unknown), m.class_basis.as_str()) } else { (Class::NotApplicable, "") };
        let old: Option<(i64, String, String)> =
            self.con.query_row("SELECT id, git_sha, sha256 FROM resources WHERE source_id=?1 AND path=?2", params![source, r.path], |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?))).optional()?;
        let same_file = old.as_ref().is_some_and(|o| o.1 == r.git_sha && !r.git_sha.is_empty());
        // a listing without contents must not erase a hash that is still right
        let sha256 = if r.sha256.is_empty() && same_file { old.as_ref().unwrap().2.clone() } else { r.sha256.clone() };
        let mut search = [&r.path, &m.title, &m.description, &m.author, &m.vehicle_make, &m.vehicle_model, &m.years, &m.ecu_maker, &m.ecu_family].map(|s| s.to_lowercase()).join("\n");
        for i in &m.idents {
            search.push('\n');
            search.push_str(&i.value.to_lowercase());
            let n = norm(&i.value).to_lowercase();
            if n != i.value.to_lowercase() {
                search.push('\n');
                search.push_str(&n);
            }
            search.push(' ');
            search.push_str(&i.label.to_lowercase());
        }
        let id = match &old {
            Some(o) => o.0,
            None => {
                self.con.execute("INSERT INTO resources(source_id, path, name, format, category, first_seen, last_seen) VALUES (?1,?2,?3,?4,?5,?6,?6)", params![source, r.path, name, r.format, cat.id(), now])?;
                self.con.last_insert_rowid()
            }
        };
        self.con.execute(
            "UPDATE resources SET name=?1, format=?2, category=?3, size=?4, git_sha=?5, sha256=?6, data_sha256=CASE WHEN ?7='' AND ?25 THEN data_sha256 ELSE ?7 END, title=?8, description=?9, author=?10, vehicle_make=?11, vehicle_model=?12, years=?13,
             ecu_maker=?14, ecu_family=?15, class=?16, class_basis=?17, meta=?18, parsed=?19, parse_error=?20, search=?21, commit_sha=?22, last_seen=?23, removed=0 WHERE id=?24",
            params![name, r.format, cat.id(), r.size as i64, r.git_sha, sha256, r.data_sha256, m.title, m.description, m.author, m.vehicle_make, m.vehicle_model, m.years, m.ecu_maker, m.ecu_family, class.id(), class_basis, serde_json::to_string(m)?, r.parsed, r.parse_error, search, r.commit, now, id, same_file],
        )?;
        self.con.execute("DELETE FROM idents WHERE resource_id=?1", [id])?;
        {
            let mut ins = self.con.prepare_cached("INSERT INTO idents(resource_id, kind, value, norm, label) VALUES (?1,?2,?3,?4,?5)")?;
            for i in &m.idents {
                ins.execute(params![id, i.kind.id(), i.value, norm(&i.value), i.label])?;
            }
        }
        self.detected_license(id, lic)?;
        if !same_file {
            self.con.execute(
                "INSERT OR IGNORE INTO versions(resource_id, commit_sha, date, git_sha, sha256, size, seen) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![id, r.commit, r.commit_date, r.git_sha, sha256, r.size as i64, now],
            )?;
        }
        Ok((id, if old.is_none() { Change::New } else if same_file { Change::Same } else { Change::Updated }))
    }

    pub fn search(&self, q: &Query) -> Result<(Vec<Hit>, usize)> {
        let mut w: Vec<String> = vec!["(r.removed = 0 OR EXISTS(SELECT 1 FROM blobs b WHERE b.sha256 = r.sha256))".into()];
        let mut p: Vec<Box<dyn ToSql>> = vec![];
        let mut arg = |v: Box<dyn ToSql>| {
            p.push(v);
            p.len()
        };
        for word in q.text.split_whitespace() {
            let a = arg(Box::new(like(&word.to_lowercase())));
            w.push(format!("r.search LIKE ?{a} ESCAPE '\\'"));
        }
        for (col, v) in [("vehicle_make", &q.make), ("vehicle_model", &q.model)] {
            for word in v.split_whitespace() {
                // a file with many ROMs has its cars in the ident labels
                let a = arg(Box::new(like(word)));
                w.push(format!("(r.{col} LIKE ?{a} ESCAPE '\\' OR EXISTS(SELECT 1 FROM idents i WHERE i.resource_id = r.id AND i.label LIKE ?{a} ESCAPE '\\'))"));
            }
        }
        for (kinds, v) in [("'ecu_id','cal'", &q.ecu_id), ("'hw'", &q.hardware), ("'sw','cal'", &q.software)] {
            let n = norm(v);
            if !n.is_empty() {
                let a = arg(Box::new(like(&n)));
                w.push(format!("EXISTS(SELECT 1 FROM idents i WHERE i.resource_id = r.id AND i.kind IN ({kinds}) AND i.norm LIKE ?{a} ESCAPE '\\')"));
            }
        }
        if !q.format.is_empty() {
            let a = arg(Box::new(q.format.clone()));
            w.push(format!("r.format = ?{a}"));
        }
        if let Some(l) = q.license {
            let a = arg(Box::new(l.id()));
            w.push(format!("l.state = ?{a}"));
        }
        if let Some(c) = q.class {
            let a = arg(Box::new(c.id()));
            w.push(format!("r.class = ?{a}"));
        }
        if let Some(c) = q.category {
            let a = arg(Box::new(c.id()));
            w.push(format!("r.category = ?{a}"));
        }
        if let Some(s) = q.source_id {
            let a = arg(Box::new(s));
            w.push(format!("r.source_id = ?{a}"));
        }
        if q.duplicates {
            w.push(format!("({DUP})"));
        }
        if q.stored {
            w.push("EXISTS(SELECT 1 FROM blobs b WHERE b.sha256 = r.sha256)".into());
        }
        let w = w.join(" AND ");
        let refs: Vec<&dyn ToSql> = p.iter().map(|b| b.as_ref()).collect();
        let total: i64 = self.con.query_row(&format!("SELECT count(*) {FROM} WHERE {w}"), &refs[..], |r| r.get(0))?;
        let order = if q.duplicates { "r.git_sha, r.id" } else { "r.vehicle_make = '', r.vehicle_make, r.vehicle_model, r.name, r.id" };
        let limit = if q.limit == 0 { 200 } else { q.limit };
        let mut s = self.con.prepare(&format!("SELECT {HIT} {FROM} WHERE {w} ORDER BY {order} LIMIT {limit} OFFSET {}", q.offset))?;
        let v = s.query_map(&refs[..], hit)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((v, total as usize))
    }

    pub fn get(&self, id: i64) -> Result<Detail> {
        let h = self.con.query_row(&format!("SELECT {HIT} {FROM} WHERE r.id=?1"), [id], hit)?;
        let mut d = self.con.query_row(
            "SELECT r.source_id, r.meta, r.class_basis, r.git_sha, r.sha256, r.data_sha256, r.parsed, r.parse_error, r.commit_sha, r.first_seen, r.last_seen, l.state, l.spdx, l.basis, l.evidence, l.by_user, l.detected_state, l.accepted
             FROM resources r JOIN licenses l ON l.resource_id=r.id WHERE r.id=?1",
            [id],
            |r| {
                let s = |i: usize| r.get::<_, String>(i);
                Ok(Detail {
                    hit: h,
                    source: Source { id: r.get(0)?, ..Default::default() },
                    meta: serde_json::from_str(&s(1)?).unwrap_or_default(),
                    class_basis: s(2)?,
                    git_sha: s(3)?,
                    sha256: s(4)?,
                    data_sha256: s(5)?,
                    parsed: s(6)?,
                    parse_error: s(7)?,
                    commit: s(8)?,
                    first_seen: s(9)?,
                    last_seen: s(10)?,
                    license: Record { state: State::from_id(&s(11)?), spdx: s(12)?, basis: Basis::from_id(&s(13)?), evidence: s(14)? },
                    license_by_user: r.get(15)?,
                    license_detected: State::from_id(&s(16)?),
                    license_accepted: s(17)?,
                    ident_count: 0,
                })
            },
        )?;
        d.source = self.source(d.source.id)?;
        d.ident_count = d.meta.idents.len();
        Ok(d)
    }

    /// Other resources with the same contents.
    pub fn duplicates_of(&self, id: i64) -> Result<Vec<Hit>> {
        let mut s = self.con.prepare(&format!(
            "SELECT {HIT} {FROM}, (SELECT git_sha g, sha256 h, data_sha256 d FROM resources WHERE id=?1) me
             WHERE r.id <> ?1 AND r.removed = 0 AND ((me.g <> '' AND r.git_sha = me.g) OR (me.h <> '' AND r.sha256 = me.h) OR (me.d <> '' AND r.data_sha256 = me.d)) ORDER BY r.id"
        ))?;
        let v = s.query_map([id], hit)?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Known resources whose memory contents are exactly these (works offline).
    pub fn matching(&self, data_sha256: &str) -> Result<Vec<Hit>> {
        let mut s = self.con.prepare(&format!("SELECT {HIT} {FROM} WHERE r.data_sha256 = ?1 AND ?1 <> '' ORDER BY r.class = 'stock' DESC, r.id"))?;
        let v = s.query_map([data_sha256], hit)?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn versions(&self, id: i64) -> Result<Vec<Version>> {
        let mut s = self.con.prepare("SELECT commit_sha, date, author, message, git_sha, sha256, size, seen FROM versions WHERE resource_id=?1 ORDER BY date DESC, id DESC")?;
        let v = s
            .query_map([id], |r| Ok(Version { commit: r.get(0)?, date: r.get(1)?, author: r.get(2)?, message: r.get(3)?, git_sha: r.get(4)?, sha256: r.get(5)?, size: r.get::<_, i64>(6)? as u64, seen: r.get(7)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Adds versions read from the source's own history; known ones get the missing details.
    pub fn add_versions(&self, id: i64, list: &[Version]) -> Result<()> {
        self.atomic(|db| {
            for v in list {
                db.con.execute(
                    "INSERT INTO versions(resource_id, commit_sha, date, author, message, seen) VALUES (?1,?2,?3,?4,?5,?6)
                     ON CONFLICT(resource_id, commit_sha) DO UPDATE SET date=excluded.date, author=excluded.author, message=excluded.message",
                    params![id, v.commit, v.date, v.author, v.message, db.now()],
                )?;
            }
            Ok(())
        })
    }

    pub fn stats(&self) -> Result<Stats> {
        let one = |sql: &str| self.con.query_row(sql, [], |r| r.get::<_, i64>(0));
        let pairs = |sql: &str| -> Result<Vec<(String, i64)>> {
            let mut s = self.con.prepare(sql)?;
            let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            Ok(v)
        };
        Ok(Stats {
            resources: one("SELECT count(*) FROM resources WHERE removed=0")?,
            stored: one("SELECT count(*) FROM blobs")?,
            stored_bytes: one("SELECT coalesce(sum(size),0) FROM blobs")?,
            duplicate_groups: one("SELECT count(*) FROM (SELECT 1 FROM resources WHERE removed=0 AND git_sha<>'' GROUP BY git_sha HAVING count(*)>1)")?,
            by_license: pairs("SELECT l.state, count(*) FROM licenses l JOIN resources r ON r.id=l.resource_id WHERE r.removed=0 GROUP BY 1 ORDER BY 2 DESC")?.into_iter().map(|(s, n)| (State::from_id(&s), n)).collect(),
            by_format: pairs("SELECT format, count(*) FROM resources WHERE removed=0 GROUP BY 1 ORDER BY 2 DESC")?,
        })
    }

    pub fn makes(&self) -> Result<Vec<String>> {
        let mut s = self.con.prepare("SELECT DISTINCT vehicle_make FROM resources WHERE vehicle_make<>'' AND removed=0 ORDER BY 1")?;
        let v = s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    // ------------------------------------------------------------------ licenses

    /// Stores what discovery decided. A state set by the user is kept.
    fn detected_license(&self, id: i64, l: &Record) -> Result<()> {
        let (by_user, was): (bool, String) = self.con.query_row("SELECT by_user, detected_state FROM licenses WHERE resource_id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if by_user {
            self.con.execute("UPDATE licenses SET detected_state=?1 WHERE resource_id=?2", params![l.state.id(), id])?;
        } else {
            // new terms need a new acceptance
            self.con.execute(
                "UPDATE licenses SET accepted=CASE WHEN state=?1 AND spdx=?2 AND evidence=?4 THEN accepted ELSE '' END, state=?1, spdx=?2, basis=?3, evidence=?4, detected_state=?1, updated=?5 WHERE resource_id=?6",
                params![l.state.id(), l.spdx, l.basis.id(), l.evidence, self.now(), id],
            )?;
        }
        if was != l.state.id() && was != State::Unknown.id() {
            self.event(Some(id), "license changed at source", &format!("{was} -> {}", l.state.id()))?;
        }
        Ok(())
    }

    /// The user states the license, with the evidence for it (who gave permission, where it says so).
    pub fn set_license(&self, id: i64, state: State, spdx: &str, evidence: &str) -> Result<()> {
        let evidence = evidence.trim();
        let old = self.get(id)?.license.state;
        if state.download() != Gate::Refused && evidence.chars().count() < 10 {
            return Err(Error::Other("evidence is required: who gave the permission, or where the license is stated".into()));
        }
        self.atomic(|db| {
            db.con.execute(
                "UPDATE licenses SET state=?1, spdx=?2, basis='user', evidence=?3, by_user=1, accepted='', updated=?4 WHERE resource_id=?5",
                params![state.id(), spdx.trim(), evidence, db.now(), id],
            )?;
            db.event(Some(id), "license set by user", &format!("{} -> {}: {evidence}", old.id(), state.id()))
        })
    }

    /// Goes back to what discovery found.
    pub fn reset_license(&self, id: i64, detected: &Record) -> Result<()> {
        self.con.execute("UPDATE licenses SET by_user=0 WHERE resource_id=?1", [id])?;
        self.detected_license(id, detected)?;
        self.event(Some(id), "license reset", detected.state.id())
    }

    /// Records that the user read and accepted the terms of this file.
    pub fn accept_license(&self, id: i64) -> Result<()> {
        let l = self.get(id)?.license;
        if l.state.download() == Gate::Refused {
            return Err(Error::LicenseRefused(l.state));
        }
        self.con.execute("UPDATE licenses SET accepted=?1 WHERE resource_id=?2", params![self.now(), id])?;
        self.event(Some(id), "license accepted", &format!("{} {}", l.state.id(), l.spdx))
    }

    /// The single check before any download. Refusals are recorded.
    pub fn may_download(&self, id: i64) -> Result<Detail> {
        let d = self.get(id)?;
        match d.license.state.download() {
            Gate::Allowed => Ok(d),
            Gate::AfterAcceptance if !d.license_accepted.is_empty() => Ok(d),
            Gate::AfterAcceptance => Err(Error::NeedsAcceptance(d.license.state)),
            Gate::Refused => {
                self.event(Some(id), "download refused", d.license.state.id())?;
                Err(Error::LicenseRefused(d.license.state))
            }
        }
    }

    // ------------------------------------------------------------------ stored files

    fn blob_file(&self, sha: &str) -> PathBuf {
        self.dir.join("files").join(sha)
    }

    /// Stores contents once, by SHA-256.
    pub fn store(&self, data: &[u8]) -> Result<String> {
        let sha = ecu_core::hash::sha256(data);
        let p = self.blob_file(&sha);
        let good = std::fs::read(&p).is_ok_and(|b| ecu_core::hash::sha256(&b) == sha);
        if !good {
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, data)?;
            std::fs::rename(&tmp, &p)?;
        }
        self.con.execute(
            "INSERT INTO blobs(sha256, size, file, added, verified) VALUES (?1,?2,?1,?3,?3) ON CONFLICT(sha256) DO UPDATE SET verified=excluded.verified, ok=1",
            params![sha, data.len() as i64, self.now()],
        )?;
        Ok(sha)
    }

    /// Reads a stored file and checks it against its SHA-256.
    pub fn load(&self, id: i64) -> Result<Vec<u8>> {
        let sha: String = self.con.query_row("SELECT sha256 FROM resources WHERE id=?1", [id], |r| r.get(0))?;
        if sha.is_empty() {
            return Err(Error::Other("the file is not stored on this computer".into()));
        }
        let data = std::fs::read(self.blob_file(&sha))?;
        if ecu_core::hash::sha256(&data) != sha {
            self.con.execute("UPDATE blobs SET ok=0 WHERE sha256=?1", [&sha])?;
            return Err(Error::IntegrityMismatch);
        }
        Ok(data)
    }

    /// Takes in downloaded bytes: they must be the indexed file.
    pub fn accept_download(&self, id: i64, data: &[u8]) -> Result<()> {
        let d = self.may_download(id)?;
        if data.starts_with(b"version https://git-lfs.github.com") {
            return Err(Error::Other("the source keeps this file in Git LFS, which is not supported".into()));
        }
        if !d.git_sha.is_empty() && git_blob_sha(data) != d.git_sha || !d.sha256.is_empty() && ecu_core::hash::sha256(data) != d.sha256 {
            self.event(Some(id), "download rejected", "contents do not match the index")?;
            return Err(Error::IntegrityMismatch);
        }
        let sha = self.store(data)?;
        self.con.execute("UPDATE resources SET sha256=?1 WHERE id=?2", params![sha, id])?;
        self.con.execute("UPDATE versions SET sha256=?1 WHERE resource_id=?2 AND commit_sha=?3", params![sha, id, d.commit])?;
        self.event(Some(id), "downloaded", &format!("{} {} sha256 {sha}", d.license.state.id(), d.license.spdx))
    }

    /// Adds a file of the user's own. Its license is unknown until they say otherwise, so it
    /// is never put in a pack for others.
    pub fn import(&self, path: &Path, reg: &Registry) -> Result<(i64, Change)> {
        let data = std::fs::read(path)?;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let source = self.local_source()?;
        let git = git_blob_sha(&data);
        let input = Input::new(&name, &data);
        let Some(mut r) = reg.analyse(&input) else {
            return Err(Error::Parse("not a supported ECU file".into()));
        };
        if let Some(d) = self.con.query_row("SELECT id FROM resources WHERE source_id=?1 AND git_sha=?2", params![source, git], |q| q.get::<_, i64>(0)).optional()? {
            self.store(&data)?;
            return Ok((d, Change::Same));
        }
        // two different files with one name are both kept
        r.path = name.clone();
        let mut n = 2;
        while self.con.query_row("SELECT 1 FROM resources WHERE source_id=?1 AND path=?2", params![source, r.path], |_| Ok(())).optional()?.is_some() {
            r.path = format!("({n}) {name}");
            n += 1;
        }
        if !r.data_sha256.is_empty() && r.meta.class.is_none_or(|c| c == Class::Unknown) {
            if let Some(m) = self.matching(&r.data_sha256)?.into_iter().find(|m| matches!(m.class, Class::Stock | Class::Modified)) {
                r.meta.class = Some(m.class);
                r.meta.class_basis = format!("same contents as {} in {}", m.path, m.source);
                let known = self.get(m.id)?.meta;
                r.meta.fill(Meta { class: None, ..known });
            }
        }
        r.git_sha = git;
        r.commit = "import".into();
        r.commit_date = self.now();
        let lic = Record { state: State::Unknown, spdx: String::new(), basis: Basis::Local, evidence: "added from this computer".into() };
        self.store(&data)?;
        self.put(source, &r, &lic)
    }

    /// Removes the stored copy (GitHub) or the whole entry (local files).
    pub fn delete_stored(&self, id: i64) -> Result<()> {
        let d = self.get(id)?;
        if d.source.kind == "local" {
            self.con.execute("DELETE FROM resources WHERE id=?1", [id])?;
            self.event(None, "local entry deleted", &d.hit.name)?;
            self.clean_blobs()
        } else {
            // another entry may share the bytes, and the index keeps its hash
            self.con.execute("DELETE FROM blobs WHERE sha256=?1 AND NOT EXISTS(SELECT 1 FROM resources r JOIN sources s ON s.id=r.source_id WHERE r.sha256=?1 AND s.kind='local')", [&d.sha256])?;
            self.event(Some(id), "stored copy deleted", "")?;
            self.clean_blobs()
        }
    }

    /// Deletes files on disk that the index no longer needs.
    fn clean_blobs(&self) -> Result<()> {
        self.con.execute("DELETE FROM blobs WHERE NOT EXISTS(SELECT 1 FROM resources r WHERE r.sha256=blobs.sha256)", [])?;
        for e in std::fs::read_dir(self.dir.join("files"))?.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            // only names this program makes
            if n.len() == 64 && n.bytes().all(|b| b.is_ascii_hexdigit()) && self.con.query_row("SELECT 1 FROM blobs WHERE sha256=?1", [&n], |_| Ok(())).optional()?.is_none() {
                let _ = std::fs::remove_file(e.path());
            }
        }
        Ok(())
    }

    /// Hashes every stored file again.
    pub fn verify(&self) -> Result<Verify> {
        let mut s = self.con.prepare("SELECT b.sha256, coalesce((SELECT r.name FROM resources r WHERE r.sha256=b.sha256 LIMIT 1), b.sha256) FROM blobs b")?;
        let list: Vec<(String, String)> = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut v = Verify::default();
        for (sha, name) in list {
            let ok = match std::fs::read(self.blob_file(&sha)) {
                Ok(d) if ecu_core::hash::sha256(&d) == sha => {
                    v.ok += 1;
                    true
                }
                Ok(_) => {
                    v.damaged.push(name);
                    false
                }
                Err(_) => {
                    v.missing.push(name);
                    false
                }
            };
            self.con.execute("UPDATE blobs SET ok=?1, verified=?2 WHERE sha256=?3", params![ok, self.now(), sha])?;
        }
        Ok(v)
    }

    /// Makes a pack for other people. Only files whose license permits it go in; the rest are
    /// listed as refused. `noncommercial` means the user confirms a non-commercial purpose.
    pub fn export_pack(&self, ids: &[i64], noncommercial: bool, to: &Path) -> Result<Exported> {
        let mut out = Exported::default();
        let mut files = vec![];
        for id in ids {
            let d = self.get(*id)?;
            let ok = match d.license.state.redistribute() {
                Gate::Allowed => true,
                Gate::AfterAcceptance => noncommercial,
                Gate::Refused => false,
            };
            if !ok {
                self.event(Some(*id), "export refused", d.license.state.id())?;
                out.refused.push((d.hit.name.clone(), d.license.state));
            } else if !d.hit.stored {
                out.not_stored.push(d.hit.name.clone());
            } else {
                files.push((self.load(*id)?, d));
            }
        }
        if files.is_empty() {
            return Ok(out);
        }
        let mut z = zip::ZipWriter::new(std::fs::File::create(to)?);
        let opt = zip::write::SimpleFileOptions::default();
        let mut list = vec![];
        for (n, (data, d)) in files.iter().enumerate() {
            let name = format!("files/{:03}_{}", n + 1, d.hit.name);
            z.start_file(&name, opt).map_err(|e| Error::Other(e.to_string()))?;
            z.write_all(data)?;
            list.push(serde_json::json!({
                "file": name, "sha256": d.sha256, "source": d.source.url, "path": d.hit.path, "commit": d.commit,
                "author": d.meta.author, "published_by": d.source.owner, "license_state": d.license.state.id(), "license": d.license.spdx, "license_evidence": d.license.evidence,
            }));
            self.event(Some(d.hit.id), "exported", d.license.state.id())?;
        }
        z.start_file("ATTRIBUTION.json", opt).map_err(|e| Error::Other(e.to_string()))?;
        z.write_all(serde_json::to_string_pretty(&list)?.as_bytes())?;
        z.finish().map_err(|e| Error::Other(e.to_string()))?;
        out.included = files.len();
        Ok(out)
    }
}

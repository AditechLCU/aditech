//! The user's local library (SQLite, in the app's data folder).
//!
//! * Files are stored once, by the SHA-256 of their memory contents, and marked read-only:
//!   nothing in the app ever writes over a stored file.
//! * "Stock" files are ones the user marked as factory originals. "Backup" files were saved
//!   automatically before editing. "Version" files are edits the user saved.
//! * Every change is written to the audit log.

use std::path::{Path, PathBuf};

use ecu_core::Image;
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    File(#[from] ecu_core::Error),
    #[error("{0}")]
    Pack(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// marked by the user as the factory original
    Stock,
    /// kept automatically before the file was edited
    Backup,
    /// an edited file the user saved
    Version,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Stock => "stock",
            Kind::Backup => "backup",
            Kind::Version => "version",
        }
    }
    fn parse(s: &str) -> Kind {
        match s {
            "stock" => Kind::Stock,
            "version" => Kind::Version,
            _ => Kind::Backup,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vehicle {
    pub id: i64,
    pub make: String,
    pub model: String,
    pub year: String,
    pub engine: String,
    pub vin: String,
    pub notes: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub customer: String,
    pub vehicle_id: Option<i64>,
    pub status: String,
    pub notes: String,
    pub created: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileEntry {
    pub id: i64,
    pub kind: Kind,
    pub name: String,
    pub format: String,
    /// SHA-256 of the memory contents (same for a BIN and a HEX of the same data)
    pub sha256: String,
    pub size: u64,
    pub vehicle_id: Option<i64>,
    pub project_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub ecu_maker: String,
    pub ecu_model: String,
    pub hw_number: String,
    pub sw_number: String,
    pub notes: String,
    pub created: String,
}

/// What we know about an image the user opened.
#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    /// the same contents are already in the library
    Exact(FileEntry),
    /// a stock file of the same size, differing in `bytes` bytes
    Near { entry: FileEntry, bytes: usize },
    Unknown,
}

pub struct Library {
    db: Connection,
    dir: PathBuf,
}

fn now() -> String {
    // seconds since 1970 → "YYYY-MM-DD HH:MM" (UTC), without a time crate
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = s.div_euclid(86400);
    let rem = s.rem_euclid(86400);
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS vehicles(id INTEGER PRIMARY KEY, make TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '', year TEXT NOT NULL DEFAULT '', engine TEXT NOT NULL DEFAULT '', vin TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS projects(id INTEGER PRIMARY KEY, name TEXT NOT NULL, customer TEXT NOT NULL DEFAULT '', vehicle_id INTEGER REFERENCES vehicles(id) ON DELETE SET NULL, status TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS files(id INTEGER PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, format TEXT NOT NULL, sha256 TEXT NOT NULL, size INTEGER NOT NULL,
  vehicle_id INTEGER REFERENCES vehicles(id) ON DELETE SET NULL, project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL, parent_id INTEGER,
  ecu_maker TEXT NOT NULL DEFAULT '', ecu_model TEXT NOT NULL DEFAULT '', hw_number TEXT NOT NULL DEFAULT '', sw_number TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS files_sha ON files(sha256);
CREATE TABLE IF NOT EXISTS audit(id INTEGER PRIMARY KEY, time TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
";

const FILE_COLS: &str = "id, kind, name, format, sha256, size, vehicle_id, project_id, parent_id, ecu_maker, ecu_model, hw_number, sw_number, notes, created";

fn file_row(r: &rusqlite::Row) -> rusqlite::Result<FileEntry> {
    Ok(FileEntry {
        id: r.get(0)?,
        kind: Kind::parse(&r.get::<_, String>(1)?),
        name: r.get(2)?,
        format: r.get(3)?,
        sha256: r.get(4)?,
        size: r.get::<_, i64>(5)? as u64,
        vehicle_id: r.get(6)?,
        project_id: r.get(7)?,
        parent_id: r.get(8)?,
        ecu_maker: r.get(9)?,
        ecu_model: r.get(10)?,
        hw_number: r.get(11)?,
        sw_number: r.get(12)?,
        notes: r.get(13)?,
        created: r.get(14)?,
    })
}

impl Library {
    /// Opens (or creates) the library in `dir`.
    pub fn open(dir: &Path) -> Result<Library> {
        std::fs::create_dir_all(dir.join("files"))?;
        let db = Connection::open(dir.join("library.sqlite"))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        db.execute_batch(SCHEMA)?;
        Ok(Library { db, dir: dir.to_path_buf() })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn log(&self, action: &str, detail: &str) -> Result<()> {
        self.db.execute("INSERT INTO audit(time, action, detail) VALUES (?1, ?2, ?3)", params![now(), action, detail])?;
        Ok(())
    }

    /// Newest first.
    pub fn audit(&self, limit: usize) -> Result<Vec<(String, String, String)>> {
        let mut s = self.db.prepare("SELECT time, action, detail FROM audit ORDER BY id DESC LIMIT ?1")?;
        let v = s.query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    // ---------------------------------------------------------- vehicles and projects

    pub fn save_vehicle(&self, v: &Vehicle) -> Result<i64> {
        if v.id == 0 {
            self.db.execute("INSERT INTO vehicles(make, model, year, engine, vin, notes) VALUES (?1,?2,?3,?4,?5,?6)", params![v.make, v.model, v.year, v.engine, v.vin, v.notes])?;
            let id = self.db.last_insert_rowid();
            self.log("vehicle added", &format!("#{id} {} {} {}", v.make, v.model, v.year))?;
            Ok(id)
        } else {
            self.db.execute("UPDATE vehicles SET make=?1, model=?2, year=?3, engine=?4, vin=?5, notes=?6 WHERE id=?7", params![v.make, v.model, v.year, v.engine, v.vin, v.notes, v.id])?;
            self.log("vehicle changed", &format!("#{} {} {}", v.id, v.make, v.model))?;
            Ok(v.id)
        }
    }

    pub fn vehicles(&self) -> Result<Vec<Vehicle>> {
        let mut s = self.db.prepare("SELECT id, make, model, year, engine, vin, notes FROM vehicles ORDER BY make, model, year")?;
        let v = s
            .query_map([], |r| Ok(Vehicle { id: r.get(0)?, make: r.get(1)?, model: r.get(2)?, year: r.get(3)?, engine: r.get(4)?, vin: r.get(5)?, notes: r.get(6)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn delete_vehicle(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM vehicles WHERE id=?1", [id])?;
        self.log("vehicle deleted", &format!("#{id} (its files stay in the library)"))
    }

    pub fn save_project(&self, p: &Project) -> Result<i64> {
        if p.id == 0 {
            self.db.execute("INSERT INTO projects(name, customer, vehicle_id, status, notes, created) VALUES (?1,?2,?3,?4,?5,?6)", params![p.name, p.customer, p.vehicle_id, p.status, p.notes, now()])?;
            let id = self.db.last_insert_rowid();
            self.log("project added", &format!("#{id} {}", p.name))?;
            Ok(id)
        } else {
            self.db.execute("UPDATE projects SET name=?1, customer=?2, vehicle_id=?3, status=?4, notes=?5 WHERE id=?6", params![p.name, p.customer, p.vehicle_id, p.status, p.notes, p.id])?;
            self.log("project changed", &format!("#{} {}", p.id, p.name))?;
            Ok(p.id)
        }
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut s = self.db.prepare("SELECT id, name, customer, vehicle_id, status, notes, created FROM projects ORDER BY id DESC")?;
        let v = s
            .query_map([], |r| Ok(Project { id: r.get(0)?, name: r.get(1)?, customer: r.get(2)?, vehicle_id: r.get(3)?, status: r.get(4)?, notes: r.get(5)?, created: r.get(6)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM projects WHERE id=?1", [id])?;
        self.log("project deleted", &format!("#{id} (its files stay in the library)"))
    }

    // ---------------------------------------------------------- files

    fn blob_path(&self, sha: &str) -> PathBuf {
        self.dir.join("files").join(format!("{sha}.bin"))
    }

    /// Stores the image's memory contents once (read-only on disk) and returns the hash.
    fn store_blob(&self, img: &Image) -> Result<String> {
        let sha = ecu_core::hash::sha256(&img.data);
        let p = self.blob_path(&sha);
        if !p.exists() {
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, &img.data)?;
            std::fs::rename(&tmp, &p)?;
            let mut perm = std::fs::metadata(&p)?.permissions();
            perm.set_readonly(true);
            std::fs::set_permissions(&p, perm)?;
        }
        Ok(sha)
    }

    /// Adds a file. When the same contents with the same kind are there already, returns that entry.
    pub fn add(&self, img: &Image, mut e: FileEntry) -> Result<FileEntry> {
        let sha = self.store_blob(img)?;
        if let Some(old) = self.find(&sha)?.into_iter().find(|f| f.kind == e.kind) {
            return Ok(old);
        }
        e.sha256 = sha;
        e.size = img.data.len() as u64;
        e.format = img.format.name().to_string();
        e.created = now();
        self.db.execute(
            &format!("INSERT INTO files({}) VALUES (NULL,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)", FILE_COLS),
            params![e.kind.as_str(), e.name, e.format, e.sha256, e.size as i64, e.vehicle_id, e.project_id, e.parent_id, e.ecu_maker, e.ecu_model, e.hw_number, e.sw_number, e.notes, e.created],
        )?;
        e.id = self.db.last_insert_rowid();
        self.log(&format!("{} saved", e.kind.as_str()), &format!("#{} {} sha256 {}", e.id, e.name, &e.sha256[..16]))?;
        Ok(e)
    }

    /// Changes the description of a file (never its contents).
    pub fn update_info(&self, e: &FileEntry) -> Result<()> {
        self.db.execute(
            "UPDATE files SET kind=?1, name=?2, vehicle_id=?3, project_id=?4, ecu_maker=?5, ecu_model=?6, hw_number=?7, sw_number=?8, notes=?9 WHERE id=?10",
            params![e.kind.as_str(), e.name, e.vehicle_id, e.project_id, e.ecu_maker, e.ecu_model, e.hw_number, e.sw_number, e.notes, e.id],
        )?;
        self.log("file info changed", &format!("#{} {} ({})", e.id, e.name, e.kind.as_str()))
    }

    pub fn files(&self) -> Result<Vec<FileEntry>> {
        let mut s = self.db.prepare(&format!("SELECT {FILE_COLS} FROM files ORDER BY id DESC"))?;
        let v = s.query_map([], file_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn find(&self, sha: &str) -> Result<Vec<FileEntry>> {
        let mut s = self.db.prepare(&format!("SELECT {FILE_COLS} FROM files WHERE sha256=?1 ORDER BY id"))?;
        let v = s.query_map([sha], file_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn get(&self, id: i64) -> Result<Option<FileEntry>> {
        Ok(self.db.query_row(&format!("SELECT {FILE_COLS} FROM files WHERE id=?1"), [id], file_row).optional()?)
    }

    /// The stored contents, as a plain BIN image.
    pub fn load(&self, e: &FileEntry) -> Result<Image> {
        let data = std::fs::read(self.blob_path(&e.sha256))?;
        if ecu_core::hash::sha256(&data) != e.sha256 {
            return Err(Error::Pack(format!("the stored copy of '{}' is damaged (SHA-256 does not match)", e.name)));
        }
        Ok(Image::from_bin(data))
    }

    /// Removes a library entry. The stored contents stay while another entry uses them.
    pub fn delete_file(&self, id: i64) -> Result<()> {
        let Some(e) = self.get(id)? else { return Ok(()) };
        self.db.execute("DELETE FROM files WHERE id=?1", [id])?;
        if self.find(&e.sha256)?.is_empty() {
            let p = self.blob_path(&e.sha256);
            if let Ok(m) = std::fs::metadata(&p) {
                let mut perm = m.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                let _ = std::fs::set_permissions(&p, perm);
            }
            let _ = std::fs::remove_file(p);
        }
        self.log("file deleted", &format!("#{} {} ({})", e.id, e.name, e.kind.as_str()))
    }

    /// Is this image (or something close to it) in the library?
    pub fn identify(&self, img: &Image) -> Result<Match> {
        let sha = ecu_core::hash::sha256(&img.data);
        let same = self.find(&sha)?;
        if let Some(e) = same.iter().find(|e| e.kind == Kind::Stock).or(same.first()) {
            return Ok(Match::Exact(e.clone()));
        }
        let mut best: Option<(FileEntry, usize)> = None;
        for e in self.files()?.into_iter().filter(|e| e.kind == Kind::Stock && e.size == img.data.len() as u64).take(200) {
            let Ok(other) = self.load(&e) else { continue };
            let n = other.data.iter().zip(&img.data).filter(|(a, b)| a != b).count();
            if best.as_ref().is_none_or(|b| n < b.1) {
                best = Some((e, n));
            }
        }
        Ok(match best {
            // more than a quarter different: a different software, not a modified copy
            Some((entry, bytes)) if bytes * 4 < img.data.len() => Match::Near { entry, bytes },
            _ => Match::Unknown,
        })
    }

    // ---------------------------------------------------------- packs

    /// Writes chosen entries (with their contents) into a .ecupack zip file.
    pub fn export_pack(&self, ids: &[i64], dest: &Path) -> Result<usize> {
        use std::io::Write;
        let entries: Vec<FileEntry> = ids.iter().filter_map(|id| self.get(*id).ok().flatten()).collect();
        let f = std::fs::File::create(dest)?;
        let mut z = zip::ZipWriter::new(f);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let manifest = serde_json::json!({ "format": "aditech-ecupack", "version": 1, "files": entries });
        z.start_file("manifest.json", opt).map_err(|e| Error::Pack(e.to_string()))?;
        z.write_all(serde_json::to_string_pretty(&manifest).unwrap_or_default().as_bytes())?;
        for e in &entries {
            let data = std::fs::read(self.blob_path(&e.sha256))?;
            z.start_file(format!("files/{}.bin", e.sha256), opt).map_err(|e| Error::Pack(e.to_string()))?;
            z.write_all(&data)?;
        }
        z.finish().map_err(|e| Error::Pack(e.to_string()))?;
        self.log("pack exported", &format!("{} files → {}", entries.len(), dest.display()))?;
        Ok(entries.len())
    }

    /// Reads a .ecupack. Each file's contents are checked against its SHA-256 before it is added.
    /// Returns (added, skipped because already there).
    pub fn import_pack(&self, src: &Path) -> Result<(usize, usize)> {
        use std::io::Read;
        let mut z = zip::ZipArchive::new(std::fs::File::open(src)?).map_err(|e| Error::Pack(e.to_string()))?;
        let mut m = String::new();
        z.by_name("manifest.json").map_err(|_| Error::Pack("this is not an Aditech ECU pack (no manifest.json)".into()))?.read_to_string(&mut m)?;
        let v: serde_json::Value = serde_json::from_str(&m).map_err(|e| Error::Pack(e.to_string()))?;
        if v["format"] != "aditech-ecupack" {
            return Err(Error::Pack("this is not an Aditech ECU pack".into()));
        }
        let entries: Vec<FileEntry> = serde_json::from_value(v["files"].clone()).map_err(|e| Error::Pack(e.to_string()))?;
        let (mut added, mut skipped) = (0, 0);
        for e in entries {
            let mut data = vec![];
            z.by_name(&format!("files/{}.bin", e.sha256)).map_err(|_| Error::Pack(format!("'{}' is missing from the pack", e.name)))?.read_to_end(&mut data)?;
            if ecu_core::hash::sha256(&data) != e.sha256 {
                return Err(Error::Pack(format!("'{}' in the pack is damaged (SHA-256 does not match); nothing more was imported", e.name)));
            }
            if self.find(&e.sha256)?.iter().any(|f| f.kind == e.kind) {
                skipped += 1;
                continue;
            }
            // vehicles and projects are local to each library
            let entry = FileEntry { vehicle_id: None, project_id: None, parent_id: None, notes: format!("{}{}(from pack {})", e.notes, if e.notes.is_empty() { "" } else { " " }, src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), ..e };
            self.add(&Image::from_bin(data), entry)?;
            added += 1;
        }
        self.log("pack imported", &format!("{added} added, {skipped} already there, from {}", src.display()))?;
        Ok((added, skipped))
    }
}

impl FileEntry {
    pub fn new(kind: Kind, name: &str) -> FileEntry {
        FileEntry {
            id: 0,
            kind,
            name: name.to_string(),
            format: String::new(),
            sha256: String::new(),
            size: 0,
            vehicle_id: None,
            project_id: None,
            parent_id: None,
            ecu_maker: String::new(),
            ecu_model: String::new(),
            hw_number: String::new(),
            sw_number: String::new(),
            notes: String::new(),
            created: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_444), (2025, 12, 22));
        assert!(now().ends_with("UTC"));
    }

    #[test]
    fn library_flow() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        let vid = lib.save_vehicle(&Vehicle { make: "Toyota".into(), model: "Hilux Revo".into(), year: "2018".into(), ..Default::default() }).unwrap();
        let pid = lib.save_project(&Project { name: "Revo stock check".into(), vehicle_id: Some(vid), ..Default::default() }).unwrap();
        assert_eq!(lib.projects().unwrap()[0].vehicle_id, Some(vid));

        let stock = Image::from_bin((0..4096u32).map(|i| (i * 7) as u8).collect());
        let mut e = FileEntry::new(Kind::Stock, "revo_stock.bin");
        e.vehicle_id = Some(vid);
        e.project_id = Some(pid);
        e.sw_number = "89663-0K010".into();
        let s = lib.add(&stock, e).unwrap();
        assert_eq!(s.size, 4096);
        // same contents again: no duplicate
        assert_eq!(lib.add(&stock, FileEntry::new(Kind::Stock, "again.bin")).unwrap().id, s.id);
        // stored copy is read-only
        assert!(std::fs::metadata(lib.blob_path(&s.sha256)).unwrap().permissions().readonly());
        assert_eq!(lib.identify(&stock).unwrap(), Match::Exact(s.clone()));

        let mut tuned = stock.clone();
        tuned.data[100] ^= 0xFF;
        tuned.data[101] ^= 0xFF;
        assert_eq!(lib.identify(&tuned).unwrap(), Match::Near { entry: s.clone(), bytes: 2 });
        let other = Image::from_bin(vec![0xAA; 4096]);
        assert_eq!(lib.identify(&other).unwrap(), Match::Unknown);

        let mut v = FileEntry::new(Kind::Version, "tuned v1");
        v.parent_id = Some(s.id);
        let v = lib.add(&tuned, v).unwrap();
        assert_eq!(lib.load(&v).unwrap().data, tuned.data);

        // pack round trip into a second library
        let pack = d.path().join("shop.ecupack");
        assert_eq!(lib.export_pack(&[s.id, v.id], &pack).unwrap(), 2);
        let d2 = tempfile::tempdir().unwrap();
        let lib2 = Library::open(d2.path()).unwrap();
        assert_eq!(lib2.import_pack(&pack).unwrap(), (2, 0));
        assert_eq!(lib2.import_pack(&pack).unwrap(), (0, 2));
        let got = lib2.files().unwrap();
        assert!(got.iter().any(|f| f.kind == Kind::Stock && f.sw_number == "89663-0K010" && f.vehicle_id.is_none()));
        assert_eq!(lib2.identify(&stock).unwrap().clone(), Match::Exact(lib2.find(&s.sha256).unwrap()[0].clone()));

        // deleting the last entry removes the stored copy
        lib.delete_file(v.id).unwrap();
        assert!(!lib.blob_path(&v.sha256).exists());
        assert!(lib.blob_path(&s.sha256).exists());
        lib.delete_vehicle(vid).unwrap();
        assert_eq!(lib.get(s.id).unwrap().unwrap().vehicle_id, None);
        assert!(lib.audit(100).unwrap().len() >= 6);
    }
}

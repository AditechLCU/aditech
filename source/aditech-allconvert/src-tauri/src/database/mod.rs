//! SQLite store: conversion history, settings and recent files.

use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

pub struct Db {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryRow {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub input: String,
    pub output: String,
    pub status: String,
    pub error: String,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub started: i64,
    pub finished: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecentFile {
    pub path: String,
    pub name: String,
    pub size: i64,
    pub kind: String,
    pub used: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Stats {
    pub total: i64,
    pub completed: i64,
    pub failed: i64,
    pub cancelled: i64,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub by_tool: Vec<(String, i64)>,
    pub last_7_days: Vec<(String, i64)>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history(
  id TEXT PRIMARY KEY, tool TEXT NOT NULL, title TEXT NOT NULL, input TEXT NOT NULL, output TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL, error TEXT NOT NULL DEFAULT '', bytes_in INTEGER NOT NULL DEFAULT 0, bytes_out INTEGER NOT NULL DEFAULT 0,
  started INTEGER NOT NULL, finished INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS history_finished ON history(finished DESC);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS recent_files(path TEXT PRIMARY KEY, name TEXT NOT NULL, size INTEGER NOT NULL, kind TEXT NOT NULL, used INTEGER NOT NULL);
PRAGMA user_version = 1;
";

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn add_history(&self, h: &HistoryRow) -> rusqlite::Result<()> {
        self.conn.lock().execute(
            "INSERT OR REPLACE INTO history VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![h.id, h.tool, h.title, h.input, h.output, h.status, h.error, h.bytes_in, h.bytes_out, h.started, h.finished],
        )?;
        Ok(())
    }

    pub fn history(&self, limit: i64, query: &str) -> rusqlite::Result<Vec<HistoryRow>> {
        let c = self.conn.lock();
        let q = format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"));
        let mut st = c.prepare(
            "SELECT id,tool,title,input,output,status,error,bytes_in,bytes_out,started,finished FROM history
             WHERE (?2 = '%%' OR title LIKE ?2 ESCAPE '\\' OR input LIKE ?2 ESCAPE '\\' OR output LIKE ?2 ESCAPE '\\')
             ORDER BY finished DESC LIMIT ?1",
        )?;
        let rows = st.query_map(params![limit, q], |r| {
            Ok(HistoryRow {
                id: r.get(0)?,
                tool: r.get(1)?,
                title: r.get(2)?,
                input: r.get(3)?,
                output: r.get(4)?,
                status: r.get(5)?,
                error: r.get(6)?,
                bytes_in: r.get(7)?,
                bytes_out: r.get(8)?,
                started: r.get(9)?,
                finished: r.get(10)?,
            })
        })?;
        rows.collect()
    }

    pub fn clear_history(&self) -> rusqlite::Result<usize> {
        self.conn.lock().execute("DELETE FROM history", [])
    }

    pub fn delete_history(&self, id: &str) -> rusqlite::Result<usize> {
        self.conn.lock().execute("DELETE FROM history WHERE id = ?1", [id])
    }

    pub fn stats(&self, now_ms: i64) -> rusqlite::Result<Stats> {
        let c = self.conn.lock();
        let mut s = Stats::default();
        c.query_row(
            "SELECT COUNT(*), COALESCE(SUM(status='completed'),0), COALESCE(SUM(status='failed'),0), COALESCE(SUM(status='cancelled'),0),
                    COALESCE(SUM(bytes_in),0), COALESCE(SUM(bytes_out),0) FROM history",
            [],
            |r| {
                s.total = r.get(0)?;
                s.completed = r.get(1)?;
                s.failed = r.get(2)?;
                s.cancelled = r.get(3)?;
                s.bytes_in = r.get(4)?;
                s.bytes_out = r.get(5)?;
                Ok(())
            },
        )?;
        let mut st = c.prepare("SELECT tool, COUNT(*) FROM history GROUP BY tool ORDER BY 2 DESC")?;
        s.by_tool = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        // last 7 days, local dates
        let day = 86_400_000i64;
        let mut days = Vec::new();
        for i in (0..7).rev() {
            let t = now_ms - i * day;
            let d = chrono::DateTime::from_timestamp_millis(t).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_default();
            days.push(d);
        }
        let mut counts: HashMap<String, i64> = HashMap::new();
        let mut st = c.prepare("SELECT finished FROM history WHERE finished >= ?1")?;
        for f in st.query_map([now_ms - 7 * day], |r| r.get::<_, i64>(0))? {
            let f = f?;
            if let Some(d) = chrono::DateTime::from_timestamp_millis(f) {
                *counts.entry(d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).or_default() += 1;
            }
        }
        s.last_7_days = days.into_iter().map(|d| {
            let n = counts.get(&d).copied().unwrap_or(0);
            (d, n)
        }).collect();
        Ok(s)
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.conn.lock().execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
        Ok(())
    }

    pub fn all_settings(&self) -> rusqlite::Result<HashMap<String, String>> {
        let c = self.conn.lock();
        let mut st = c.prepare("SELECT key, value FROM settings")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    pub fn touch_recent(&self, f: &RecentFile) -> rusqlite::Result<()> {
        let c = self.conn.lock();
        c.execute("INSERT OR REPLACE INTO recent_files VALUES(?1,?2,?3,?4,?5)", params![f.path, f.name, f.size, f.kind, f.used])?;
        // keep the 50 newest
        c.execute("DELETE FROM recent_files WHERE path NOT IN (SELECT path FROM recent_files ORDER BY used DESC LIMIT 50)", [])?;
        Ok(())
    }

    pub fn recent(&self, limit: i64) -> rusqlite::Result<Vec<RecentFile>> {
        let c = self.conn.lock();
        let mut st = c.prepare("SELECT path,name,size,kind,used FROM recent_files ORDER BY used DESC LIMIT ?1")?;
        let rows = st.query_map([limit], |r| Ok(RecentFile { path: r.get(0)?, name: r.get(1)?, size: r.get(2)?, kind: r.get(3)?, used: r.get(4)? }))?;
        rows.collect()
    }

    pub fn clear_recent(&self) -> rusqlite::Result<usize> {
        self.conn.lock().execute("DELETE FROM recent_files", [])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, status: &str, fin: i64) -> HistoryRow {
        HistoryRow { id: id.into(), tool: "analyze".into(), title: format!("file {id}"), input: format!("C:/x/{id}.png"), output: String::new(), status: status.into(), error: String::new(), bytes_in: 10, bytes_out: 0, started: fin - 5, finished: fin }
    }

    #[test]
    fn history_and_stats() {
        let db = Db::open_in_memory().unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        db.add_history(&row("a", "completed", now)).unwrap();
        db.add_history(&row("b", "failed", now - 1000)).unwrap();
        db.add_history(&row("c", "cancelled", now - 2000)).unwrap();
        let h = db.history(10, "").unwrap();
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].id, "a");
        assert_eq!(db.history(10, "b.png").unwrap().len(), 1);
        assert_eq!(db.history(10, "100%").unwrap().len(), 0);
        let s = db.stats(now).unwrap();
        assert_eq!((s.total, s.completed, s.failed, s.cancelled, s.bytes_in), (3, 1, 1, 1, 30));
        assert_eq!(s.last_7_days.len(), 7);
        assert_eq!(s.last_7_days.iter().map(|d| d.1).sum::<i64>(), 3);
        db.delete_history("a").unwrap();
        assert_eq!(db.history(10, "").unwrap().len(), 2);
        db.clear_history().unwrap();
        assert!(db.history(10, "").unwrap().is_empty());
    }

    #[test]
    fn settings_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("lang"), None);
        db.set_setting("lang", "th").unwrap();
        db.set_setting("lang", "en").unwrap();
        assert_eq!(db.get_setting("lang").as_deref(), Some("en"));
        assert_eq!(db.all_settings().unwrap().len(), 1);
    }

    #[test]
    fn recent_keeps_newest_50() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..60 {
            db.touch_recent(&RecentFile { path: format!("p{i}"), name: format!("n{i}"), size: 1, kind: "image".into(), used: i }).unwrap();
        }
        let r = db.recent(100).unwrap();
        assert_eq!(r.len(), 50);
        assert_eq!(r[0].path, "p59");
    }
}

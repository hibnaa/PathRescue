//! SQLite storage for the index, move history and settings.

use crate::error::{IoExt, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA_VERSION: i64 = 2;

pub struct Store {
    pub(crate) conn: Connection,
    dir: PathBuf,
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Store {
    /// Opens (or creates) the database inside `dir`. Every thread opens its own `Store`.
    pub fn open(dir: &Path) -> Result<Store> {
        std::fs::create_dir_all(dir).at(dir)?;
        let conn = Connection::open(dir.join("pathrescue.db"))?;
        conn.busy_timeout(Duration::from_secs(20))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-16000;
             PRAGMA temp_store=MEMORY; PRAGMA journal_size_limit=33554432;",
        )?;
        conn.set_prepared_statement_cache_capacity(64);
        let s = Store { conn, dir: dir.to_path_buf() };
        s.migrate()?;
        Ok(s)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn migrate(&self) -> Result<()> {
        let v: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v > SCHEMA_VERSION {
            return Err(crate::Error::Unsupported("the database was created by a newer version of PathRescue".into()));
        }
        if v == SCHEMA_VERSION {
            return Ok(());
        }
        self.conn.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS roots(
                path TEXT PRIMARY KEY, entry INTEGER NOT NULL, volume INTEGER NOT NULL,
                scanned_at INTEGER, journal INTEGER, usn INTEGER) WITHOUT ROWID;
             -- One row per file system entry. `parent` avoids repeating long path prefixes and lets a
             -- moved directory be updated by changing a single row.
             CREATE TABLE IF NOT EXISTS entries(
                id INTEGER PRIMARY KEY, parent INTEGER NOT NULL, name TEXT NOT NULL, key TEXT NOT NULL,
                kind INTEGER NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, ctime INTEGER NOT NULL,
                volume INTEGER NOT NULL, fid INTEGER NOT NULL,
                listed INTEGER NOT NULL DEFAULT 0, gone INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS repos(entry INTEGER PRIMARY KEY, remote TEXT, head TEXT);
             CREATE TABLE IF NOT EXISTS moves(
                id INTEGER PRIMARY KEY, old_path TEXT NOT NULL, new_path TEXT NOT NULL,
                old_key TEXT NOT NULL, is_dir INTEGER NOT NULL, method TEXT NOT NULL,
                cross_volume INTEGER NOT NULL, detected_at INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS moves_old ON moves(old_key);
             -- Identity of files and folders that applications refer to, taken while they existed.
             CREATE TABLE IF NOT EXISTS known(
                key TEXT PRIMARY KEY, path TEXT NOT NULL, is_dir INTEGER NOT NULL,
                volume INTEGER, fid INTEGER, size INTEGER, mtime INTEGER, ctime INTEGER,
                hash TEXT, remote TEXT, head TEXT, children TEXT, seen_at INTEGER NOT NULL) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS known_fid ON known(fid);
             -- Content of a few files in remembered folders, to recognise a copy on another drive.
             CREATE TABLE IF NOT EXISTS samples(
                key TEXT NOT NULL, name TEXT NOT NULL, hash TEXT NOT NULL, PRIMARY KEY(key, name)) WITHOUT ROWID;
             PRAGMA user_version={SCHEMA_VERSION};
             COMMIT;"
        ))?;
        self.create_indexes()
    }

    pub(crate) fn create_indexes(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS entries_parent ON entries(parent, key);
             CREATE INDEX IF NOT EXISTS entries_key ON entries(key);
             CREATE INDEX IF NOT EXISTS entries_fid ON entries(fid);
             CREATE INDEX IF NOT EXISTS entries_gone ON entries(gone) WHERE gone<>0;",
        )?;
        Ok(())
    }

    pub(crate) fn drop_indexes(&self) -> Result<()> {
        self.conn.execute_batch(
            "DROP INDEX IF EXISTS entries_parent; DROP INDEX IF EXISTS entries_key; DROP INDEX IF EXISTS entries_fid;",
        )?;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> =
            self.conn.query_row("SELECT value FROM settings WHERE key=?", [key], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
    }

    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, serde_json::to_string(value).expect("serialisable setting")],
        )?;
        Ok(())
    }
}

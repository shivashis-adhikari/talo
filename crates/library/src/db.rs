use crate::error::Result;
use rusqlite::{Connection, OptionalExtension, Params, Row};
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- `disk` is the fingerprint of the file on disk when TALO last read or wrote it, and `stamp` its
-- time and size. `unsaved` means the newest version is only in TALO so far, and `problem` says why.
CREATE TABLE files (
  id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL, kind TEXT NOT NULL,
  revision INTEGER NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL, updated_by TEXT NOT NULL,
  opened INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, listed INTEGER NOT NULL DEFAULT 1,
  disk TEXT NOT NULL, stamp TEXT NOT NULL, unsaved INTEGER NOT NULL DEFAULT 0, problem TEXT);
CREATE TABLE revisions (
  file TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, number INTEGER NOT NULL, manifest TEXT NOT NULL, digest TEXT NOT NULL,
  author TEXT NOT NULL, name TEXT NOT NULL, via TEXT, at INTEGER NOT NULL, summary TEXT NOT NULL, label TEXT, PRIMARY KEY (file, number)) WITHOUT ROWID;
CREATE TABLE changes (
  id TEXT PRIMARY KEY, file TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, name TEXT NOT NULL, via TEXT,
  at INTEGER NOT NULL, title TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', reason TEXT NOT NULL DEFAULT '',
  state TEXT NOT NULL DEFAULT 'open', closed INTEGER);
CREATE INDEX changes_file ON changes(file, state);
CREATE TABLE items (
  change TEXT NOT NULL REFERENCES changes(id) ON DELETE CASCADE, n INTEGER NOT NULL, op TEXT NOT NULL, diff TEXT NOT NULL,
  needs TEXT NOT NULL DEFAULT '[]', state TEXT NOT NULL DEFAULT 'open', note TEXT NOT NULL DEFAULT '', PRIMARY KEY (change, n)) WITHOUT ROWID;
CREATE TABLE links (
  id TEXT PRIMARY KEY, file TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, source TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  sheet TEXT NOT NULL, cell TEXT, as_shown INTEGER NOT NULL DEFAULT 0, auto INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL);
CREATE INDEX links_source ON links(source);
CREATE INDEX links_file ON links(file);
CREATE TABLE mentions (
  id TEXT PRIMARY KEY, file TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, target TEXT NOT NULL, place TEXT NOT NULL, start INTEGER NOT NULL, text TEXT NOT NULL, around TEXT NOT NULL,
  source TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, sheet TEXT NOT NULL, cell TEXT NOT NULL, label TEXT NOT NULL, old REAL NOT NULL, sure INTEGER NOT NULL, at INTEGER NOT NULL, dismissed INTEGER NOT NULL DEFAULT 0);
CREATE INDEX mentions_file ON mentions(file);
CREATE TABLE comments (
  id TEXT PRIMARY KEY, file TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, parent TEXT REFERENCES comments(id) ON DELETE CASCADE,
  target TEXT NOT NULL, quote TEXT NOT NULL DEFAULT '', name TEXT NOT NULL, via TEXT, body TEXT NOT NULL, at INTEGER NOT NULL, edited INTEGER, resolved INTEGER);
CREATE INDEX comments_file ON comments(file);
CREATE TABLE record (
  seq INTEGER PRIMARY KEY, at INTEGER NOT NULL, actor TEXT NOT NULL, name TEXT NOT NULL, via TEXT, action TEXT NOT NULL, file TEXT, detail TEXT NOT NULL,
  previous TEXT NOT NULL, hash TEXT NOT NULL, signature TEXT NOT NULL);
CREATE INDEX record_file ON record(file);
-- What each linked number says right now, so that lists do not have to open every file.
CREATE TABLE shown (file TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, target TEXT NOT NULL, figure TEXT NOT NULL, text TEXT NOT NULL, PRIMARY KEY (file, target, figure)) WITHOUT ROWID;
CREATE VIRTUAL TABLE texts USING fts5(file UNINDEXED, target UNINDEXED, place UNINDEXED, text, tokenize = 'unicode61 remove_diacritics 2');
";

pub fn open(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    // Later versions add their own step here and raise the number.
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version == 0 {
        db.execute_batch(&format!("BEGIN; {SCHEMA} PRAGMA user_version = 1; COMMIT;"))?;
    }
    Ok(db)
}

/// Runs a query and collects every row.
pub fn all<T>(db: &Connection, sql: &str, params: impl Params, map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>) -> Result<Vec<T>> {
    Ok(db.prepare_cached(sql)?.query_map(params, map)?.collect::<rusqlite::Result<_>>()?)
}

/// Runs a query that finds one row or none.
pub fn one<T>(db: &Connection, sql: &str, params: impl Params, map: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>) -> Result<Option<T>> {
    Ok(db.prepare_cached(sql)?.query_row(params, map).optional()?)
}

pub fn run(db: &Connection, sql: &str, params: impl Params) -> Result<usize> {
    Ok(db.prepare_cached(sql)?.execute(params)?)
}

pub fn setting(db: &Connection, key: &str) -> Result<Option<String>> {
    one(db, "SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
}

pub fn set_setting(db: &Connection, key: &str, value: &str) -> Result<()> {
    run(db, "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", [key, value]).map(drop)
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A date such as 2026-09-30T10:15:00Z.
pub fn iso(at: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(at / 1000)
        .ok()
        .and_then(|t| t.format(time::macros::format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]Z")).ok())
        .unwrap_or_default()
}

/// A random identifier. Twelve characters from 32 give 60 bits, plenty for names that are not secret.
pub fn new_id() -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let bytes: [u8; 12] = rand::random();
    bytes.iter().map(|b| LETTERS[(b % 32) as usize] as char).collect()
}

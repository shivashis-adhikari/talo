//! Versions of files. Each version is a list of parts, and a part that did not change between
//! versions is stored once.

use crate::db::{self, all, now, one, run};
use crate::error::{Fail, Result};
use crate::record::{self, Actor};
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, Transaction};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use talo_engine::package::hex;
use talo_engine::xlsx::SheetView;
use talo_engine::{File, Kind, Package};

/// Files kept open in memory. The least recently used one is closed first.
const KEEP_OPEN: usize = 12;

/// Whoever makes a change: you, an assistant working for you, or a link doing its job.
#[derive(Debug, Clone)]
pub struct Who {
    pub name: String,
    pub via: Option<String>,
    /// Whether edits are saved straight away. When not, they become suggestions.
    pub direct: bool,
}

impl Who {
    pub fn actor(&self) -> Actor {
        Actor { id: if self.name.is_empty() { "outside" } else { "me" }.into(), name: self.name.clone(), via: self.via.clone() }
    }
    /// Another program that saved the file.
    pub(crate) fn outside() -> Who {
        Who { name: String::new(), via: None, direct: true }
    }
    pub fn shown(&self) -> String {
        match &self.via {
            Some(v) => v.clone(),
            None if self.name.is_empty() => "Another program".into(),
            None => self.name.clone(),
        }
    }
}

type Listener = Box<dyn Fn(Live) + Send + Sync>;

pub struct Library {
    pub dir: PathBuf,
    pub key: SigningKey,
    listener: OnceLock<Listener>,
    db: Mutex<Connection>,
    open: Mutex<HashMap<String, Slot>>,
    /// What was last copied from a slide, and its text. Every window can paste it.
    pub copied: Mutex<(String, Vec<Value>)>,
}

struct Slot {
    used: Instant,
    file: Arc<Mutex<Open>>,
}

/// Something that happened, for the windows that show it.
#[derive(Debug, Clone, Serialize)]
pub struct Live {
    pub kind: &'static str,
    pub file: String,
    pub data: Value,
}

pub type Cells = HashMap<(String, u32, u32), f64>;

pub struct Open {
    pub id: String,
    pub kind: Kind,
    pub revision: i64,
    pub pkg: Package,
    /// Empty after a failed edit, so that a half-made change is never kept.
    file: Option<File>,
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
    /// The number in every cell before the current edit, for finding what depends on it.
    pub cells: Option<Cells>,
    views: HashMap<usize, (i64, Arc<SheetView>)>,
}

/// What an edit did to the parts of a file: name, contents before, contents after.
#[derive(Clone)]
pub struct Step(pub Vec<(String, Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>)>);

impl Open {
    pub fn file(&mut self) -> Result<&mut File> {
        if self.file.is_none() {
            self.file = Some(File::open(self.pkg.clone())?);
        }
        self.file.as_mut().ok_or_else(|| Fail::missing("This file could not be opened."))
    }
    pub fn set_file(&mut self, file: File) {
        self.file = Some(file);
    }
    /// Throws away edits that were not saved.
    pub fn reset(&mut self) {
        self.file = None;
    }
    pub fn sheet(&mut self, i: usize) -> Result<Arc<SheetView>> {
        let revision = self.revision;
        if let Some((r, v)) = self.views.get(&i)
            && *r == revision
        {
            return Ok(v.clone());
        }
        let v = Arc::new(self.file()?.workbook()?.view(i)?);
        self.views.insert(i, (revision, v.clone()));
        Ok(v)
    }
    pub fn last_sheet(&self, i: usize) -> Option<(i64, Arc<SheetView>)> {
        self.views.get(&i).cloned()
    }
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic elsewhere must not take TALO down. Database work runs in transactions, and an open
    // file is reset before use, so what is behind the lock is sound.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Details of a new version, for the history.
pub struct Note<'a> {
    pub action: &'a str,
    pub summary: String,
    pub detail: Value,
}

impl Library {
    /// Opens the library in this folder, making it if needed. The app and an assistant's own
    /// process can have the same library open at once.
    pub fn open_in(dir: &Path) -> Result<Arc<Library>> {
        std::fs::create_dir_all(dir.join("blobs"))?;
        #[cfg(unix)]
        std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(Arc::new(Library {
            db: Mutex::new(db::open(&dir.join("talo.db"))?),
            key: record::load_key(&dir.join("signing.key"))?,
            dir: dir.to_path_buf(),
            listener: OnceLock::new(),
            open: Mutex::default(),
            copied: Mutex::default(),
        }))
    }

    pub fn listen(&self, f: impl Fn(Live) + Send + Sync + 'static) {
        let _ = self.listener.set(Box::new(f));
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        lock(&self.db)
    }

    pub fn tell(&self, kind: &'static str, file: &str, data: Value) {
        if let Some(f) = self.listener.get() {
            f(Live { kind, file: file.into(), data });
        }
    }

    pub fn me(&self) -> Who {
        let name = db::setting(&self.db(), "name").ok().flatten().unwrap_or_else(|| "Me".into());
        Who { name, via: None, direct: true }
    }

    fn blob(&self, hash: &str) -> PathBuf {
        self.dir.join("blobs").join(&hash[..2]).join(&hash[2..])
    }

    fn put(&self, data: &[u8]) -> Result<String> {
        let hash = hex(&Sha256::digest(data));
        let path = self.blob(&hash);
        if !path.exists() {
            let dir = path.parent().unwrap_or(&self.dir);
            std::fs::create_dir_all(dir)?;
            // Written under another name first, so that a power cut cannot leave half a file.
            let temp = dir.join(format!(".{}", db::new_id()));
            let mut f = std::fs::File::create(&temp)?;
            std::io::Write::write_all(&mut f, &zstd::bulk::compress(data, 3)?)?;
            f.sync_all()?;
            std::fs::rename(temp, path)?;
        }
        Ok(hash)
    }

    fn get(&self, hash: &str) -> Result<Vec<u8>> {
        let data = zstd::stream::decode_all(std::fs::File::open(self.blob(hash))?)?;
        if hex(&Sha256::digest(&data)) != hash {
            return Err(Fail::new(
                "damaged",
                "Part of this version is damaged in TALO's own storage. Go back to another version, or open the file from a backup.",
            ));
        }
        Ok(data)
    }

    pub fn save_parts(&self, pkg: &Package) -> Result<String> {
        let parts = pkg.parts().map(|(name, data)| Ok((name.clone(), self.put(data)?))).collect::<Result<Vec<_>>>()?;
        Ok(serde_json::to_string(&parts)?)
    }

    pub fn load_parts(&self, manifest: &str) -> Result<Package> {
        let parts: Vec<(String, String)> = serde_json::from_str(manifest)?;
        let parts = parts.into_iter().map(|(name, hash)| Ok((name, Arc::new(self.get(&hash)?)))).collect::<Result<Vec<_>>>()?;
        Ok(Package::from_parts(parts))
    }

    pub fn at_revision(&self, file: &str, number: i64) -> Result<Package> {
        let manifest: Option<String> =
            one(&self.db(), "SELECT manifest FROM revisions WHERE file = ?1 AND number = ?2", (file, number), |r| r.get(0))?;
        self.load_parts(&manifest.ok_or_else(|| Fail::missing("That version is not in the history any more."))?)
    }

    /// The file, opened for work. Hold only one of these at a time.
    pub fn open(&self, id: &str) -> Result<Arc<Mutex<Open>>> {
        let (revision, kind): (i64, String) =
            one(&self.db(), "SELECT revision, kind FROM files WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .ok_or_else(|| Fail::missing("TALO doesn't know that file any more. Open it again."))?;
        let known = lock(&self.open).get_mut(id).map(|s| {
            s.used = Instant::now();
            s.file.clone()
        });
        if let Some(file) = known {
            // An assistant runs in a process of its own and may have saved a newer version.
            if let Ok(mut o) = file.try_lock()
                && o.revision < revision
            {
                o.pkg = self.at_revision(id, revision)?;
                o.revision = revision;
                o.cells = None;
                o.reset();
            }
            return Ok(file);
        }
        let kind = serde_json::from_value(Value::String(kind))?;
        let pkg = self.at_revision(id, revision)?;
        let mut open = lock(&self.open);
        // Another thread may have opened it in the meantime. There must be only one.
        let slot = open.entry(id.into()).or_insert_with(|| Slot {
            used: Instant::now(),
            file: Arc::new(Mutex::new(Open {
                id: id.into(),
                kind,
                revision,
                pkg,
                file: None,
                undo: vec![],
                redo: vec![],
                cells: None,
                views: HashMap::new(),
            })),
        });
        let file = slot.file.clone();
        while open.len() > KEEP_OPEN {
            let Some(oldest) = open
                .iter()
                .filter(|(k, s)| *k != id && Arc::strong_count(&s.file) == 1)
                .min_by_key(|(_, s)| s.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            open.remove(&oldest);
        }
        Ok(file)
    }

    pub fn close(&self, id: &str) {
        lock(&self.open).remove(id);
    }

    /// Saves the open file as a new version, together with its entry in the record and whatever
    /// else `also` writes. Either all of it is stored or none of it. Writing it to its place on
    /// disk follows shortly after, in `disk.rs`.
    pub fn commit<T>(&self, open: &mut Open, who: &Who, note: Note, step: bool, also: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let saved = self.store(open, who, note, step, also);
        if saved.is_err() {
            open.reset();
        }
        saved
    }

    fn store<T>(&self, open: &mut Open, who: &Who, note: Note, step: bool, also: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let pkg = open.file()?.package()?;
        let mut parts = Vec::new();
        for (name, data) in pkg.parts() {
            if open.pkg.get(name).is_none_or(|old| !Arc::ptr_eq(old, data) && old != data) {
                parts.push((name.clone(), open.pkg.get(name).cloned(), Some(data.clone())));
            }
        }
        parts.extend(open.pkg.parts().filter(|(n, _)| !pkg.has(n)).map(|(n, d)| (n.clone(), Some(d.clone()), None)));
        let manifest = self.save_parts(&pkg)?;
        let digest = pkg.digest();
        let actor = who.actor();
        let at = now();
        let number = open.revision + 1;
        let mut db = self.db();
        let tx = db.transaction()?;
        let updated = run(
            &tx,
            "UPDATE files SET revision = ?2, updated = ?3, updated_by = ?4, unsaved = 1 WHERE id = ?1 AND revision = ?5",
            (&open.id, number, at, who.shown(), open.revision),
        )?;
        if updated != 1 {
            return Err(Fail::conflict("This file changed at the same moment. Try that again."));
        }
        // Someone typing saves every few seconds. Keep one version per ten minutes of that.
        let recent: Vec<(i64, i64, bool)> = all(
            &tx,
            "SELECT number, at, author = ?2 AND via IS ?3 AND label IS NULL AND summary = 'Edited' FROM revisions WHERE file = ?1 ORDER BY number DESC LIMIT 2",
            (&open.id, &actor.id, &actor.via),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if let [(last, last_at, true), (_, before_at, true)] = recent[..]
            && note.summary == "Edited"
            && at - last_at < 120_000
            && at - before_at < 600_000
        {
            run(&tx, "DELETE FROM revisions WHERE file = ?1 AND number = ?2", (&open.id, last))?;
        }
        run(
            &tx,
            "INSERT INTO revisions VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL)",
            (&open.id, number, &manifest, &digest, &actor.id, &actor.name, &actor.via, at, &note.summary),
        )?;
        let mut detail = note.detail;
        detail["version"] = json!(number);
        detail["contents"] = json!(digest);
        record::add(&tx, &self.key, &actor, note.action, Some(&open.id), detail)?;
        let out = also(&tx)?;
        let id = open.id.clone();
        index(&tx, &id, open.file()?)?;
        tx.commit()?;
        drop(db);
        open.revision = number;
        open.pkg = pkg;
        if step {
            open.redo.clear();
            open.undo.push(Step(parts));
            // A fixed count. Limit by size instead if big files make this too large.
            if open.undo.len() > 100 {
                open.undo.remove(0);
            }
        }
        self.tell("file", &open.id, json!({"revision": number, "by": actor}));
        Ok(out)
    }

    /// Removes stored parts that no version uses. Anything written in the last day is left alone,
    /// since an assistant may be about to use it.
    pub fn clean(&self) -> Result<()> {
        let mut used = HashSet::new();
        for m in all(&self.db(), "SELECT manifest FROM revisions", [], |r| r.get::<_, String>(0))? {
            used.extend(serde_json::from_str::<Vec<(String, String)>>(&m)?.into_iter().map(|p| p.1));
        }
        let recent = SystemTime::now() - Duration::from_secs(86_400);
        for dir in std::fs::read_dir(self.dir.join("blobs"))? {
            let dir = dir?;
            if !dir.file_type()?.is_dir() {
                continue;
            }
            for f in std::fs::read_dir(dir.path())? {
                let f = f?;
                let old = f.metadata()?.modified().is_ok_and(|m| m < recent);
                if old && !used.contains(&format!("{}{}", dir.file_name().to_string_lossy(), f.file_name().to_string_lossy())) {
                    std::fs::remove_file(f.path())?;
                }
            }
        }
        Ok(())
    }

    /// Checks the whole history and every stored file against it.
    pub fn verify(&self) -> Result<std::result::Result<(usize, usize), String>> {
        let entries = all(&self.db(), "SELECT * FROM record ORDER BY seq", [], record::Entry::read)?;
        let mut last: HashMap<String, String> = HashMap::new();
        for e in &entries {
            if let (Some(f), Some(c)) = (&e.file, e.detail["contents"].as_str()) {
                last.insert(f.clone(), c.into());
            }
        }
        let n = match record::verify(entries.into_iter(), &record::public(&self.key)) {
            Ok(n) => n,
            Err(e) => return Ok(Err(e)),
        };
        let files: Vec<(String, String, i64)> =
            all(&self.db(), "SELECT id, name, revision FROM files", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for (id, name, revision) in &files {
            match self.at_revision(id, *revision) {
                Ok(p) if last.get(id) == Some(&p.digest()) => {}
                _ => return Ok(Err(format!("\u{201c}{name}\u{201d} does not match what the history says about it"))),
            }
        }
        Ok(Ok((n, files.len())))
    }
}

/// Refreshes what search and the linked numbers know about a file.
pub(crate) fn index(tx: &Transaction, id: &str, file: &File) -> Result<()> {
    run(tx, "DELETE FROM texts WHERE file = ?1", [id])?;
    let mut add = tx.prepare_cached("INSERT INTO texts (file, target, place, text) VALUES (?1, ?2, ?3, ?4)")?;
    // The first 20,000 pieces of text. Index in the background if longer files matter.
    let words = |t: &talo_engine::docx::TextBlock| {
        !t.text.trim().is_empty() && (!matches!(file, File::Workbook(_)) || t.text.chars().any(char::is_alphabetic))
    };
    for t in file.text()?.iter().filter(|t| words(t)).take(20_000) {
        add.execute((id, &t.id, &t.place, &t.text))?;
    }
    run(tx, "DELETE FROM shown WHERE file = ?1", [id])?;
    for (figure, target, text) in file.figures() {
        run(tx, "INSERT OR REPLACE INTO shown VALUES (?1, ?2, ?3, ?4)", (id, target, figure, text))?;
    }
    Ok(())
}

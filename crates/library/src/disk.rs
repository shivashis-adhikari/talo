//! Reading and writing the files themselves, wherever they are on this computer.

use crate::db::{all, new_id, now, one, run};
use crate::error::{Fail, Result};
use crate::store::{Library, Note, Who, index, lock};
use crate::{export, record};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use talo_engine::package::hex;
use talo_engine::{File, Package};

const LARGEST: u64 = 200 << 20;

fn fingerprint(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The time and size of a file, to see cheaply whether it may have changed.
fn stamp(path: &Path) -> Option<String> {
    let m = std::fs::metadata(path).ok()?;
    let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{at}:{}", m.len()))
}

pub fn title(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
fn full_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let name = full_name(path);
    let fail = |e: std::io::Error| match e.kind() {
        ErrorKind::NotFound => {
            Fail::missing(format!("\u{201c}{name}\u{201d} isn't there any more. It may have been moved, renamed or deleted."))
        }
        ErrorKind::PermissionDenied => {
            Fail::new("denied", format!("This computer doesn't let TALO read \u{201c}{name}\u{201d}. Check the file's permissions."))
        }
        _ => Fail::new("disk", format!("\u{201c}{name}\u{201d} couldn't be read: {e}.")),
    };
    if std::fs::metadata(path).map_err(fail)?.len() > LARGEST {
        return Err(Fail::invalid(format!("\u{201c}{name}\u{201d} is larger than 200 MB, which is more than TALO can open.")));
    }
    std::fs::read(path).map_err(fail)
}

/// Replaces a file in one step, so that no other program ever sees half of it.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
    let temp = dir.join(format!(".~talo-{}.tmp", new_id()));
    let done = (|| {
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
            return Err(ErrorKind::ReadOnlyFilesystem.into());
        }
        let mut f = std::fs::File::create_new(&temp)?;
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()?;
        drop(f);
        if let Ok(old) = std::fs::metadata(path) {
            std::fs::set_permissions(&temp, old.permissions())?;
            // Labels and comments people gave the file in their file manager.
            #[cfg(unix)]
            for name in xattr::list(path).into_iter().flatten() {
                if let Ok(Some(value)) = xattr::get(path, &name) {
                    let _ = xattr::set(&temp, &name, &value);
                }
            }
        }
        std::fs::rename(&temp, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

fn write_problem(path: &Path, e: &std::io::Error) -> String {
    let name = full_name(path);
    match e.kind() {
        ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => format!(
            "\u{201c}{name}\u{201d} is read-only, so your changes are only kept in TALO. Use \u{201c}Make a copy\u{201d} to save them to a new file."
        ),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            format!("There is no space left to save \u{201c}{name}\u{201d}. Your changes are kept in TALO and will be saved once there is.")
        }
        _ => format!(
            "\u{201c}{name}\u{201d} can't be saved right now, probably because another program is using it. Your changes are kept in TALO, which keeps trying."
        ),
    }
}

/// A name that works as a file name on macOS, Windows and Linux.
pub fn clean_name(name: &str) -> Result<String> {
    let name: String = name
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
        .collect();
    let name = name.trim().trim_end_matches('.').trim_start_matches('.').split_whitespace().collect::<Vec<_>>().join(" ");
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    if name.is_empty() || name.chars().count() > 120 || reserved {
        return Err(Fail::invalid("Give the file a name of up to 120 characters."));
    }
    Ok(name)
}

/// The first free name: \u{201c}Essay.docx\u{201d}, then \u{201c}Essay 2.docx\u{201d}.
fn free(dir: &Path, name: &str, ending: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{ending}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{name} {n}.{ending}"))).find(|p| !p.exists()).unwrap_or(first)
}

struct Row {
    path: PathBuf,
    disk: String,
    stamp: String,
    unsaved: bool,
    revision: i64,
}

impl Library {
    fn row(&self, id: &str) -> Result<Row> {
        one(&self.db(), "SELECT path, disk, stamp, unsaved, revision FROM files WHERE id = ?1", [id], |r| {
            Ok(Row {
                path: PathBuf::from(r.get::<_, String>(0)?),
                disk: r.get(1)?,
                stamp: r.get(2)?,
                unsaved: r.get(3)?,
                revision: r.get(4)?,
            })
        })?
        .ok_or_else(|| Fail::missing("TALO doesn't know that file any more. Open it again."))
    }

    fn moved_to(&self, id: &str, path: &Path) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        // Whatever used to be at that place is gone, so its entry must not stand in the way.
        run(&tx, "UPDATE files SET path = path || '#' || id, listed = 0 WHERE path = ?1 AND id != ?2", (path.to_string_lossy(), id))?;
        run(&tx, "UPDATE files SET path = ?2, name = ?3, problem = NULL WHERE id = ?1", (id, path.to_string_lossy(), title(path)))?;
        tx.commit()?;
        drop(db);
        self.tell("info", id, json!({}));
        Ok(())
    }

    /// Puts a file at the top of the list.
    pub fn used(&self, id: &str) -> Result<()> {
        run(&self.db(), "UPDATE files SET listed = 1, opened = ?2 WHERE id = ?1", (id, now()))?;
        self.tell("info", id, json!({}));
        Ok(())
    }

    /// Opens a file from disk and returns its id. A CSV or text file is not changed: TALO makes an
    /// Office file with the same contents next to it.
    pub fn open_path(&self, who: &Who, path: &Path) -> Result<String> {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let known: Option<String> = one(&self.db(), "SELECT id FROM files WHERE path = ?1", [path.to_string_lossy()], |r| r.get(0))?;
        if let Some(id) = known {
            if !path.exists() {
                read(&path)?;
            }
            self.sync(&id)?;
            self.used(&id)?;
            return Ok(id);
        }
        let bytes = read(&path)?;
        let pkg = export::import(&full_name(&path), &bytes)?;
        if matches!(ending.as_str(), "csv" | "tsv" | "txt") {
            let to = free(path.parent().unwrap_or(&path), &title(&path), pkg.kind()?.as_str());
            return self.create(who, &to, pkg, json!({"from": full_name(&path)}));
        }
        let disk = fingerprint(&bytes);
        // The same contents under a new name, and nothing under the old one: it was moved.
        let twins = all(&self.db(), "SELECT id, path FROM files WHERE disk = ?1 ORDER BY opened DESC", [&disk], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for (id, old) in twins {
            if !Path::new(&old).exists() {
                self.moved_to(&id, &path)?;
                run(&self.db(), "UPDATE files SET stamp = ?2 WHERE id = ?1", (&id, stamp(&path).unwrap_or_default()))?;
                self.used(&id)?;
                return Ok(id);
            }
        }
        self.add(who, &path, pkg, &disk, "Opened for the first time", "opened", json!({}))
    }

    /// Puts a new file on disk and in the library.
    pub fn create(&self, who: &Who, path: &Path, pkg: Package, detail: Value) -> Result<String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Fail::new("disk", format!("The folder {} couldn't be made: {e}.", dir.display())))?;
        }
        let bytes = pkg.write()?;
        write(path, &bytes).map_err(|e| Fail::new("disk", write_problem(path, &e)))?;
        let path = std::fs::canonicalize(path)?;
        self.add(who, &path, pkg, &fingerprint(&bytes), "Created", "created", detail)
    }

    #[allow(clippy::too_many_arguments)]
    fn add(&self, who: &Who, path: &Path, pkg: Package, disk: &str, summary: &str, action: &str, mut detail: Value) -> Result<String> {
        let kind = pkg.kind()?;
        let file = File::open(pkg.clone())?;
        let manifest = self.save_parts(&pkg)?;
        let digest = pkg.digest();
        let (id, at, actor) = (new_id(), now(), who.actor());
        let mut db = self.db();
        let tx = db.transaction()?;
        run(&tx, "UPDATE files SET path = path || '#' || id, listed = 0 WHERE path = ?1", [path.to_string_lossy()])?;
        run(
            &tx,
            "INSERT INTO files (id, path, name, kind, revision, created, updated, updated_by, opened, disk, stamp) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5, ?6, ?5, ?7, ?8)",
            (&id, path.to_string_lossy(), title(path), kind.as_str(), at, who.shown(), disk, stamp(path).unwrap_or_default()),
        )?;
        run(
            &tx,
            "INSERT INTO revisions VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
            (&id, manifest, &digest, &actor.id, &actor.name, &actor.via, at, summary),
        )?;
        detail["name"] = json!(full_name(path));
        detail["version"] = json!(1);
        detail["contents"] = json!(digest);
        record::add(&tx, &self.key, &actor, action, Some(&id), detail)?;
        index(&tx, &id, &file)?;
        tx.commit()?;
        drop(db);
        self.tell("info", &id, json!({}));
        Ok(id)
    }

    /// One reader or writer of files at a time, across this app and any assistant's process.
    fn turn(&self) -> Result<std::fs::File> {
        // Windows only locks files that are also open for reading.
        let f = std::fs::OpenOptions::new().read(true).create(true).append(true).open(self.dir.join("disk.lock"))?;
        f.lock()?;
        Ok(f)
    }

    /// Takes in what another program saved. Returns whether anything was new.
    pub fn sync(&self, id: &str) -> Result<bool> {
        let _turn = self.turn()?;
        self.take_in(id)
    }

    fn take_in(&self, id: &str) -> Result<bool> {
        let f = self.row(id)?;
        let Some(is) = stamp(&f.path).filter(|s| *s != f.stamp) else { return Ok(false) };
        let bytes = read(&f.path)?;
        let disk = fingerprint(&bytes);
        if disk == f.disk {
            run(&self.db(), "UPDATE files SET stamp = ?2 WHERE id = ?1", (id, is))?;
            return Ok(false);
        }
        let new = File::open(export::import(&full_name(&f.path), &bytes)?)?;
        let shared = self.open(id)?;
        let mut open = lock(&shared);
        self.remember_cells(&mut open)?;
        open.set_file(new);
        let summary = "Changed in another program".to_string();
        self.commit(&mut open, &Who::outside(), Note { action: "changed_outside", summary, detail: json!({}) }, false, |tx| {
            run(tx, "UPDATE files SET disk = ?2, stamp = ?3, unsaved = 0, problem = NULL WHERE id = ?1", (id, &disk, &is)).map(drop)
        })?;
        let work = self.dependents(&mut open, &[])?;
        drop(open);
        self.update_dependents(id, work)?;
        Ok(true)
    }

    /// Writes the newest version to the file's place on disk. If something stands in the way, the
    /// reason is kept with the file and the changes stay safe in TALO.
    pub fn flush(&self, id: &str) -> Result<()> {
        let _turn = self.turn()?;
        let f = self.row(id)?;
        if !f.unsaved {
            return Ok(());
        }
        let problem = |p: String| -> Result<()> {
            run(&self.db(), "UPDATE files SET problem = ?2 WHERE id = ?1", (id, &p))?;
            self.tell("info", id, json!({}));
            Ok(())
        };
        match stamp(&f.path) {
            None => {
                // Renamed in the same folder is common enough to follow without asking.
                let near = f.path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path());
                let size = f.stamp.split(':').nth(1).unwrap_or_default().to_string();
                let found = near
                    .filter(|p| p.extension() == f.path.extension() && stamp(p).is_some_and(|s| s.ends_with(&format!(":{size}"))))
                    .find(|p| read(p).is_ok_and(|b| fingerprint(&b) == f.disk));
                match found {
                    Some(p) => self.moved_to(id, &p)?,
                    None => {
                        return problem(format!(
                            "\u{201c}{}\u{201d} was moved or deleted. Your changes are kept in TALO. Use \u{201c}Make a copy\u{201d} to save them to a new file.",
                            full_name(&f.path)
                        ));
                    }
                }
            }
            Some(s) if s != f.stamp && read(&f.path).is_ok_and(|b| fingerprint(&b) != f.disk) => {
                // Another program saved it first. Both versions end up in the history, and the
                // file on disk is never overwritten with something that doesn't include it.
                self.take_in(id)?;
                self.tell("overtaken", id, json!({}));
                return Ok(());
            }
            Some(_) => {}
        }
        let path = self.row(id)?.path;
        let (bytes, revision) = {
            let shared = self.open(id)?;
            let open = lock(&shared);
            (open.pkg.write()?, open.revision)
        };
        if let Err(e) = write(&path, &bytes) {
            return problem(write_problem(&path, &e));
        }
        run(
            &self.db(),
            "UPDATE files SET disk = ?2, stamp = ?3, unsaved = revision > ?4, problem = NULL WHERE id = ?1",
            (id, fingerprint(&bytes), stamp(&path).unwrap_or_default(), revision),
        )?;
        self.tell("info", id, json!({}));
        Ok(())
    }

    /// Writes everything that is waiting. Runs before TALO closes and after an assistant's edit.
    pub fn flush_all(&self) -> Result<()> {
        let waiting = all(&self.db(), "SELECT id FROM files WHERE unsaved = 1", [], |r| r.get::<_, String>(0))?;
        for id in waiting {
            self.flush(&id)?;
        }
        Ok(())
    }

    /// The regular round while the app runs: save what has been still for a moment, and look for
    /// changes that other programs made to the files in open windows.
    pub fn tick(&self, round: u64, showing: &[String]) -> Result<()> {
        let due = all(&self.db(), "SELECT id, problem IS NOT NULL FROM files WHERE unsaved = 1 AND updated < ?1", [now() - 700], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
        })?;
        for (id, _) in due.into_iter().filter(|d| !d.1 || round.is_multiple_of(12)) {
            self.flush(&id)?;
        }
        if round.is_multiple_of(4) {
            for id in showing {
                // Half-written files fail to open. The next round gets them.
                if let Err(e) = self.sync(id) {
                    tracing::debug!("{id}: {e}");
                }
            }
        }
        Ok(())
    }

    /// A number that goes up when another process, such as an assistant's, saves something.
    pub fn others(&self) -> Result<i64> {
        Ok(self.db().query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    pub fn path_of(&self, id: &str) -> Result<PathBuf> {
        Ok(self.row(id)?.path)
    }

    pub fn new_path(&self, dir: &Path, name: &str, ending: &str) -> Result<PathBuf> {
        Ok(free(dir, &clean_name(name)?, ending))
    }

    /// Gives the file another name in the same folder.
    pub fn rename(&self, who: &Who, id: &str, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        let from = self.row(id)?.path;
        let ending = from.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        self.move_file(who, id, &from.with_file_name(format!("{name}.{ending}")))
    }

    /// Moves the file to a new place, along with its history.
    pub fn move_file(&self, who: &Who, id: &str, to: &Path) -> Result<()> {
        self.flush(id)?;
        let f = self.row(id)?;
        if to == f.path {
            return Ok(());
        }
        // On most computers "essay" and "Essay" are the same file, and that is a fair rename.
        let same = std::fs::canonicalize(to).is_ok_and(|p| p.to_string_lossy().to_lowercase() == f.path.to_string_lossy().to_lowercase());
        if to.exists() && !same {
            return Err(Fail::invalid(format!("There is already a file called \u{201c}{}\u{201d} in that folder.", full_name(to))));
        }
        if to.extension().map(|e| e.to_ascii_lowercase()) != f.path.extension().map(|e| e.to_ascii_lowercase()) {
            return Err(Fail::invalid(format!(
                "Keep the ending .{}. To get another kind of file, use Export.",
                f.path.extension().unwrap_or_default().to_string_lossy()
            )));
        }
        if std::fs::rename(&f.path, to).is_err() {
            // A different disk needs a copy first.
            write(to, &read(&f.path)?).map_err(|e| Fail::new("disk", write_problem(to, &e)))?;
            std::fs::remove_file(&f.path)
                .map_err(|e| Fail::new("disk", format!("The file was copied, but the old one couldn't be removed: {e}.")))?;
        }
        let to = std::fs::canonicalize(to)?;
        self.moved_to(id, &to)?;
        let db = self.db();
        run(&db, "UPDATE files SET stamp = ?2 WHERE id = ?1", (id, stamp(&to).unwrap_or_default()))?;
        record::add(&db, &self.key, &who.actor(), "renamed", Some(id), json!({"from": full_name(&f.path), "to": full_name(&to)}))
    }

    /// Saves what the file holds now as a new file, linked numbers included.
    pub fn copy_to(&self, who: &Who, id: &str, version: Option<i64>, to: &Path) -> Result<String> {
        let f = self.row(id)?;
        if to == f.path || std::fs::canonicalize(to).is_ok_and(|p| p == f.path) {
            return Err(Fail::invalid("That is the file you are copying. Choose another name."));
        }
        let pkg = self.at_revision(id, version.unwrap_or(f.revision))?;
        let copy = self.create(who, to, pkg, json!({"from": full_name(&f.path)}))?;
        self.copy_links(who, id, &copy)?;
        self.flush(&copy)?;
        Ok(copy)
    }

    /// Saves in another format, or an Office file as it was at some version.
    pub fn export_to(&self, id: &str, format: &str, sheet: usize, version: Option<i64>, to: &Path) -> Result<()> {
        let f = self.row(id)?;
        let pkg = self.at_revision(id, version.unwrap_or(f.revision))?;
        let bytes = if format.is_empty() { pkg.write()? } else { export::save_as(&File::open(pkg)?, format, sheet)?.into_bytes() };
        write(to, &bytes).map_err(|e| Fail::new("disk", write_problem(to, &e)))
    }

    pub fn write_bytes(&self, to: &Path, bytes: &[u8]) -> Result<()> {
        write(to, bytes).map_err(|e| Fail::new("disk", write_problem(to, &e)))
    }
}

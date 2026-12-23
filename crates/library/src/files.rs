//! The list of files TALO knows, and what surrounds each one.

use crate::db::{self, all, now, one, run};
use crate::error::{Fail, Result};
use crate::store::{Library, Who};
use rusqlite::{Connection, Row};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use talo_engine::Kind;

#[derive(Debug, Clone, Serialize)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub path: String,
    /// The folder it is in, the way people write it.
    pub folder: String,
    pub revision: i64,
    pub created: i64,
    pub updated: i64,
    pub updated_by: String,
    pub opened: i64,
    pub pinned: bool,
    /// Suggestions waiting for a decision.
    pub waiting: i64,
    /// The newest version is not on disk yet.
    pub unsaved: bool,
    pub problem: Option<String>,
    /// Nothing is at its place on disk.
    pub gone: bool,
}

const SELECT: &str = "SELECT f.*, (SELECT count(*) FROM changes c WHERE c.file = f.id AND c.state = 'open') AS waiting FROM files f";

fn read(r: &Row<'_>) -> rusqlite::Result<FileInfo> {
    let path: String = r.get("path")?;
    Ok(FileInfo {
        id: r.get("id")?,
        name: r.get("name")?,
        kind: match r.get::<_, String>("kind")?.as_str() {
            "xlsx" => Kind::Xlsx,
            "pptx" => Kind::Pptx,
            _ => Kind::Docx,
        },
        folder: Path::new(&path).parent().map(shown).unwrap_or_default(),
        gone: !Path::new(&path).exists(),
        path,
        revision: r.get("revision")?,
        created: r.get("created")?,
        updated: r.get("updated")?,
        updated_by: r.get("updated_by")?,
        opened: r.get("opened")?,
        pinned: r.get("pinned")?,
        waiting: r.get("waiting")?,
        unsaved: r.get("unsaved")?,
        problem: r.get("problem")?,
    })
}

fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|h| h.is_absolute())
}
fn shown(folder: &Path) -> String {
    match home().and_then(|h| folder.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "Home".into(),
        Some(rest) => rest.display().to_string(),
        None => folder.display().to_string(),
    }
}

pub fn find(db: &Connection, id: &str) -> Result<FileInfo> {
    one(db, &format!("{SELECT} WHERE f.id = ?1"), [id], read)?
        .ok_or_else(|| Fail::missing("TALO doesn't know that file any more. Open it again."))
}

/// What people can set. Everything has a default, so nothing has to be filled in to start.
#[derive(Debug, Clone, Serialize)]
pub struct Settings {
    pub name: String,
    pub folder: String,
    /// `suggest` or `edit`.
    pub assistants: String,
    /// Whether assistants may open files that were never opened in TALO.
    pub assistants_open: bool,
    /// Whether the welcome of the first start has been shown.
    pub welcomed: bool,
}

impl Library {
    pub fn list(&self) -> Result<Vec<FileInfo>> {
        all(&self.db(), &format!("{SELECT} WHERE f.listed = 1 ORDER BY f.opened DESC LIMIT 1000"), [], read)
    }

    pub fn info(&self, id: &str) -> Result<FileInfo> {
        find(&self.db(), id)
    }

    pub fn pin(&self, id: &str, pinned: bool) -> Result<()> {
        run(&self.db(), "UPDATE files SET pinned = ?2 WHERE id = ?1", (id, pinned)).map(drop)
    }

    /// Takes the file off the list. The file itself stays where it is, and so does its history, in
    /// case it is opened again.
    pub fn unlist(&self, id: &str) -> Result<()> {
        run(&self.db(), "UPDATE files SET listed = 0, pinned = 0 WHERE id = ?1", [id]).map(drop)
    }

    pub fn settings(&self) -> Result<Settings> {
        let db = self.db();
        let get = |k: &str| db::setting(&db, k);
        let fallback = home().map(|h| h.join("Documents").join("TALO")).unwrap_or_else(|| self.dir.join("Files"));
        Ok(Settings {
            name: get("name")?.unwrap_or_else(|| "Me".into()),
            folder: get("folder")?.unwrap_or_else(|| fallback.display().to_string()),
            assistants: get("assistants")?.unwrap_or_else(|| "suggest".into()),
            assistants_open: get("assistants_open")?.as_deref() == Some("true"),
            welcomed: get("welcomed")?.is_some(),
        })
    }

    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        let value = value.trim();
        let ok = match key {
            "name" => !value.is_empty() && value.chars().count() <= 80,
            "folder" => Path::new(value).is_absolute(),
            "assistants" => matches!(value, "suggest" | "edit"),
            "assistants_open" => matches!(value, "true" | "false"),
            "welcomed" => value == "true",
            _ => false,
        };
        if !ok {
            return Err(Fail::invalid(if key == "name" { "Enter a name of up to 80 characters." } else { "That setting can't be saved." }));
        }
        db::set_setting(&self.db(), key, value)
    }

    /// Uses the name of this computer's account until someone enters another.
    pub fn first_name(&self, name: &str) -> Result<()> {
        let db = self.db();
        if db::setting(&db, "name")?.is_none() && !name.trim().is_empty() {
            db::set_setting(&db, "name", name.trim())?;
        }
        Ok(())
    }

    /// An assistant that says it is called this, working for the person at this computer.
    pub fn assistant(&self, name: &str) -> Result<Who> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        let name = if name.trim().is_empty() { "Assistant".to_string() } else { name.trim().to_string() };
        Ok(Who { name: self.me().name, via: Some(name), direct: self.settings()?.assistants == "edit" })
    }

    /// Finds files by name and by what is in them.
    pub fn search(&self, query: &str, file: Option<&str>, limit: usize) -> Result<Vec<Value>> {
        let words: Vec<String> = query.split_whitespace().map(|w| format!("\"{}\"", w.replace('"', ""))).filter(|w| w.len() > 2).collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        // The last word may still be being typed.
        let q = format!("{}*", words.join(" "));
        let files = self.list()?;
        let mut out: Vec<Value> = Vec::new();
        if file.is_none() {
            let low = query.trim().to_lowercase();
            out.extend(
                files
                    .iter()
                    .filter(|f| f.name.to_lowercase().contains(&low))
                    .take(limit)
                    .map(|f| json!({"file": f.id, "name": f.name, "kind": f.kind, "place": "", "text": ""})),
            );
        }
        let db = self.db();
        let mut st = db.prepare_cached("SELECT file, target, place, snippet(texts, 3, char(2), char(3), '\u{2026}', 18) FROM texts WHERE texts MATCH 'text : (' || ?1 || ')' AND (?2 IS NULL OR file = ?2) ORDER BY rank LIMIT 500")?;
        let mut rows = st.query((q, file))?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            if let Some(f) = files.iter().find(|f| f.id == id) {
                out.push(json!({"file": id, "name": f.name, "kind": f.kind, "target": r.get::<_, String>(1)?, "place": r.get::<_, String>(2)?, "text": r.get::<_, String>(3)?}));
                if out.len() >= limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    pub fn history(&self, id: &str) -> Result<Vec<Value>> {
        all(
            &self.db(),
            "SELECT number, at, summary, label, author, name, via FROM revisions WHERE file = ?1 ORDER BY number DESC LIMIT 1000",
            [id],
            |r| {
                Ok(
                    json!({"number": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "summary": r.get::<_, String>(2)?, "label": r.get::<_, Option<String>>(3)?, "author": r.get::<_, String>(4)?, "name": r.get::<_, String>(5)?, "via": r.get::<_, Option<String>>(6)?}),
                )
            },
        )
    }

    /// Names a version, which also keeps it from being merged with the ones around it.
    pub fn label(&self, id: &str, number: i64, label: &str) -> Result<()> {
        let label: String = label.trim().chars().take(120).collect();
        if run(
            &self.db(),
            "UPDATE revisions SET label = ?3 WHERE file = ?1 AND number = ?2",
            (id, number, Some(label).filter(|l| !l.is_empty())),
        )? == 0
        {
            return Err(Fail::missing("That version is not in the history any more."));
        }
        Ok(())
    }

    /// Forgets versions older than this many days, except named ones and the newest of each file.
    pub fn forget_before(&self, days: i64) -> Result<usize> {
        let n = run(
            &self.db(),
            "DELETE FROM revisions WHERE at < ?1 AND label IS NULL AND number < (SELECT revision FROM files f WHERE f.id = file)",
            [now() - days.max(1) * 86_400_000],
        )?;
        self.clean()?;
        Ok(n)
    }

    pub fn storage(&self) -> Result<u64> {
        let mut n = 0;
        for dir in std::fs::read_dir(self.dir.join("blobs"))? {
            for f in std::fs::read_dir(dir?.path()).into_iter().flatten() {
                n += f?.metadata()?.len();
            }
        }
        Ok(n)
    }
}

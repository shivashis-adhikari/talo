//! Everything the windows can ask for, by name. The app passes each request here and nothing else,
//! which keeps the window free of logic and lets all of it be tested without one.

use crate::changes::{Edit, Outcome};
use crate::error::{Fail, Result};
use crate::links::{NewLink, Place};
use crate::store::{Library, lock};
use crate::{db, record, templates};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use talo_engine::xlsx::SheetView;
use talo_engine::{File, Kind, blank};

fn get<T: DeserializeOwned>(a: &Value, name: &str) -> Result<T> {
    serde_json::from_value(a.get(name).cloned().unwrap_or(Value::Null)).map_err(|e| Fail::invalid(format!("{name}: {e}")))
}

fn view(f: &mut File, sheet: usize) -> Result<Value> {
    Ok(match f {
        File::Document(d) => json!(d.view()),
        File::Deck(d) => json!(d.view()),
        File::Workbook(b) => {
            let tabs = b.tabs();
            // Files made elsewhere can start with a hidden sheet.
            let i = if tabs.get(sheet).is_some_and(|t| !t.hidden) { sheet } else { tabs.iter().position(|t| !t.hidden).unwrap_or(0) };
            json!({"tabs": tabs, "looks": b.looks()?, "sheet": {"index": i, "view": b.view(i)?}})
        }
    })
}

/// The parts of a sheet that differ from the one the window has.
fn difference(old: &SheetView, new: &SheetView) -> Value {
    let key = |c: &talo_engine::xlsx::CellView| (c.0, c.1);
    let before: std::collections::HashMap<_, _> = old.cells.iter().map(|c| (key(c), c)).collect();
    let after: std::collections::HashSet<_> = new.cells.iter().map(key).collect();
    let changed: Vec<_> = new.cells.iter().filter(|c| before.get(&key(c)).is_none_or(|b| b != c)).collect();
    let removed: Vec<_> = old.cells.iter().map(key).filter(|k| !after.contains(k)).collect();
    let mut rest = json!(SheetView { cells: vec![], ..new.clone() });
    rest["cells"] = json!(changed);
    json!({"view": rest, "removed": removed, "partial": true})
}

/// What a window needs to show a file after an edit, without loading all of it again.
fn after(lib: &Library, id: &str, had: i64, sheet: usize, targets: Option<&[String]>) -> Result<Value> {
    let shared = lib.open(id)?;
    let mut open = lock(&shared);
    let mut out = json!({"revision": open.revision, "undo": !open.undo.is_empty(), "redo": !open.redo.is_empty()});
    if open.kind == Kind::Xlsx {
        let last = open.last_sheet(sheet);
        let b = open.file()?.workbook()?;
        let (tabs, looks) = (b.tabs(), b.looks()?);
        let i = sheet.min(tabs.len().saturating_sub(1));
        let new = open.sheet(i)?;
        let mut s = match last {
            Some((r, old)) if r == had && i == sheet && old.name == new.name => difference(&old, &new),
            _ => json!({"view": &*new}),
        };
        s["index"] = json!(i);
        out["sheet"] = s;
        out["tabs"] = json!(tabs);
        out["looks"] = json!(looks);
        return Ok(out);
    }
    match (open.file()?, targets) {
        (File::Document(d), Some(targets)) => {
            out["blocks"] = Value::Object(targets.iter().map(|t| (t.clone(), json!(d.block(t)))).collect());
            out["page"] = json!(d.page());
            out["lists"] = json!(d.lists());
        }
        (f, _) => out["view"] = view(f, 0)?,
    }
    Ok(out)
}

fn full(lib: &Library, id: &str, sheet: usize) -> Result<Value> {
    let shared = lib.open(id)?;
    let mut open = lock(&shared);
    let v = if open.kind == Kind::Xlsx {
        let (tabs, looks) = {
            let b = open.file()?.workbook()?;
            (b.tabs(), b.looks()?)
        };
        let i = if tabs.get(sheet).is_some_and(|t| !t.hidden) { sheet } else { tabs.iter().position(|t| !t.hidden).unwrap_or(0) };
        json!({"tabs": tabs, "looks": looks, "sheet": {"index": i, "view": &*open.sheet(i)?}})
    } else {
        view(open.file()?, 0)?
    };
    Ok(json!({"revision": open.revision, "undo": !open.undo.is_empty(), "redo": !open.redo.is_empty(), "view": v}))
}

/// Carries out one request. `name` and `a` come from `ui/src/api.ts`.
pub fn handle(lib: &Library, name: &str, a: &Value) -> Result<Value> {
    let me = lib.me();
    let id = || get::<String>(a, "id");
    let sheet = || get::<Option<usize>>(a, "sheet").map(Option::unwrap_or_default);
    let to = || get::<PathBuf>(a, "to");
    let done = |()| json!({});
    match name {
        // Files
        "files" => Ok(json!(lib.list()?)),
        "info" => Ok(json!(lib.info(&id()?)?)),
        "templates" => Ok(json!(templates::list())),
        "template" => view(&mut File::open(templates::build(&id()?)?.0)?, 0),
        "new" => {
            let template: Option<String> = get(a, "template")?;
            let (pkg, called) = match &template {
                Some(t) => templates::build(t)?,
                None => {
                    let kind: Kind = get(a, "kind")?;
                    let called = match kind {
                        Kind::Docx => "Untitled document",
                        Kind::Xlsx => "Untitled spreadsheet",
                        Kind::Pptx => "Untitled presentation",
                    };
                    (blank(kind)?, called.to_string())
                }
            };
            let path = lib.new_path(Path::new(&lib.settings()?.folder), &called, pkg.kind()?.as_str())?;
            Ok(json!(lib.create(&me, &path, pkg, json!({}))?))
        }
        "examples" => Ok(json!(crate::examples::fill(lib)?)),
        "open_path" => Ok(json!(lib.open_path(&me, &get::<PathBuf>(a, "path")?)?)),
        "open" => {
            let id = id()?;
            // Something else may have changed the file since. If it is gone, what TALO has is shown.
            let missing = lib.sync(&id).err().filter(|e| e.code != "missing").map(|e| e.message);
            let mut out = full(lib, &id, sheet()?)?;
            out["file"] = json!(lib.info(&id)?);
            out["trouble"] = json!(missing);
            Ok(out)
        }
        "sheet" => {
            let (id, i) = (id()?, sheet()?);
            let shared = lib.open(&id)?;
            let mut open = lock(&shared);
            let v = open.sheet(i)?;
            Ok(json!({"revision": open.revision, "sheet": {"index": i, "view": &*v}}))
        }
        "version" => view(&mut File::open(lib.at_revision(&id()?, get(a, "number")?)?)?, sheet()?),
        "rename" => lib.rename(&me, &id()?, &get::<String>(a, "name")?).and_then(|()| Ok(json!(lib.info(&id()?)?))),
        "move" => lib.move_file(&me, &id()?, &to()?).and_then(|()| Ok(json!(lib.info(&id()?)?))),
        "copy" => Ok(json!(lib.copy_to(&me, &id()?, get(a, "version")?, &to()?)?)),
        "export" => {
            lib.export_to(&id()?, &get::<Option<String>>(a, "format")?.unwrap_or_default(), sheet()?, get(a, "version")?, &to()?).map(done)
        }
        "pin" => lib.pin(&id()?, get(a, "pinned")?).map(done),
        "unlist" => lib.unlist(&id()?).map(done),
        "save" => lib.flush(&id()?).and_then(|()| Ok(json!(lib.info(&id()?)?))),
        "search" => Ok(json!(lib.search(&get::<String>(a, "query")?, get::<Option<String>>(a, "file")?.as_deref(), 60)?)),

        // Editing
        "edit" => {
            let id = id()?;
            let result = lib.edit(
                &me,
                &id,
                serde_json::from_value::<Edit>(a.clone())
                    .map_err(|e| Fail::invalid(format!("That edit is not written correctly: {e}.")))?,
            )?;
            let mut out = json!(result);
            if let Outcome::Saved { changes, .. } = &result {
                let targets: Vec<String> = changes.iter().map(|c| c.target.clone()).collect();
                let more = after(lib, &id, get(a, "revision")?, sheet()?, Some(&targets))?;
                out.as_object_mut().into_iter().for_each(|o| o.extend(more.as_object().cloned().unwrap_or_default()));
            }
            Ok(out)
        }
        "try" => {
            let (id, edit) = (id()?, serde_json::from_value::<Edit>(a.clone())?);
            let (revision, pkg) = {
                let shared = lib.open(&id)?;
                let open = lock(&shared);
                (open.revision, open.pkg.clone())
            };
            let mut file = File::open(pkg)?;
            let changes = edit.ops.iter().map(|op| file.apply(op, &|_| None)).collect::<std::result::Result<Vec<_>, _>>()?.concat();
            Ok(json!({"revision": revision, "changes": changes, "view": view(&mut file, sheet()?)?}))
        }
        // Things copied from a slide. They are read from the version they were copied from, so that
        // what was cut, or has changed since, can still be pasted.
        "clip" => {
            let file = File::open(lib.at_revision(&id()?, get(a, "revision")?)?)?;
            let File::Deck(d) = file else { return Err(Fail::invalid("That file has no slides.")) };
            let slide: String = get(a, "slide")?;
            let clips = get::<Vec<String>>(a, "shapes")?
                .iter()
                .map(|s| d.clip(&slide, s).map(|c| json!(c)))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            *lock(&lib.copied) = (get::<Option<String>>(a, "text")?.unwrap_or_default(), clips);
            Ok(json!(null))
        }
        // What was last copied from a slide in any window. With `text`, only if that is still what the
        // computer's clipboard holds.
        "copied" => {
            let copied = lock(&lib.copied);
            let same = get::<Option<String>>(a, "text")?.is_none_or(|t| t.trim() == copied.0.trim());
            Ok(if same { json!(copied.1) } else { json!([]) })
        }
        "totals" => {
            let (id, range) = (id()?, get::<String>(a, "range")?);
            let ops: Vec<talo_engine::ops::Op> = get::<Option<_>>(a, "ops")?.unwrap_or_default();
            let shared = lib.open(&id)?;
            let mut open = lock(&shared);
            if ops.is_empty() {
                return Ok(json!(open.file()?.workbook()?.totals(sheet()?, &range)?));
            }
            // Suggestions that are not sent yet count too, since they are what the window shows.
            let pkg = open.pkg.clone();
            drop(open);
            let mut file = File::open(pkg)?;
            for op in &ops {
                file.apply(op, &|_| None)?;
            }
            Ok(json!(file.workbook()?.totals(sheet()?, &range)?))
        }
        "undo" | "redo" => {
            lib.undo(&me, &id()?, name == "redo")?;
            after(lib, &id()?, get(a, "revision")?, sheet()?, None)
        }

        // History
        "history" => Ok(json!(lib.history(&id()?)?)),
        "compare" => Ok(json!(lib.compare(&id()?, get(a, "number")?)?)),
        "label" => lib.label(&id()?, get(a, "number")?, &get::<String>(a, "label")?).map(done),
        "restore" => Ok(json!(lib.restore(&me, &id()?, get(a, "number")?)?)),
        "record" => {
            let file: Option<String> = get(a, "file")?;
            let e = record::entries(&lib.db(), file.as_deref(), get::<Option<i64>>(a, "before")?.unwrap_or(i64::MAX), 200)?;
            Ok(json!(e.iter().map(|e| json!({"seq": e.seq, "at": e.at, "name": e.name, "via": e.via, "action": e.action, "file": e.file, "detail": e.detail})).collect::<Vec<_>>()))
        }
        "verify" => Ok(match lib.verify()? {
            Ok((entries, files)) => json!({"sound": true, "entries": entries, "files": files}),
            Err(why) => json!({"sound": false, "why": why}),
        }),
        "export_record" => {
            let file: Option<String> = get(a, "file")?;
            let mut all = record::entries(&lib.db(), file.as_deref(), i64::MAX, i64::MAX)?;
            all.reverse();
            let out = json!({"talo": env!("CARGO_PKG_VERSION"), "public_key": record::public(&lib.key), "entries": all});
            lib.write_bytes(&to()?, &serde_json::to_vec_pretty(&out)?).map(done)
        }

        // Checks and linked numbers
        "checks" => Ok(json!(lib.check(&id()?)?)),
        "matches" => Ok(json!(lib.matches(&id()?, &get::<String>(a, "source")?)?)),
        "new_link" => {
            let (id, text) = lib.new_link(
                &id()?,
                &serde_json::from_value::<NewLink>(a.clone())?,
                get::<Option<String>>(a, "text")?.as_deref().unwrap_or_default(),
            )?;
            Ok(json!({"id": id, "text": text}))
        }
        "attach" => {
            let id = id()?;
            let result =
                lib.attach(&me, &id, &serde_json::from_value::<NewLink>(a.clone())?, &serde_json::from_value::<Place>(a.clone())?)?;
            Ok(json!(result))
        }
        "link_options" => lib.update_link_options(&id()?, get(a, "auto")?).map(done),
        "dismiss" => lib.dismiss_mention(&id()?).map(done),
        "numbers" => lib.numbers(get::<Option<String>>(a, "file")?.as_deref()),

        // Suggestions and comments
        "suggestions" => Ok(json!(lib.suggestions(
            get::<Option<String>>(a, "file")?.as_deref(),
            &get::<Option<String>>(a, "state")?.unwrap_or_else(|| "open".into())
        )?)),
        "decide" => {
            let left = lib.decide(&me, &id()?, &get::<Vec<i64>>(a, "accept")?, &get::<Vec<i64>>(a, "decline")?)?;
            Ok(json!(left.into_iter().map(|(n, why)| json!({"n": n, "why": why})).collect::<Vec<_>>()))
        }
        "tracked" => lib.write_bytes(&to()?, &lib.as_tracked(&id()?)?).map(done),
        "comments" => Ok(json!(lib.comments(&id()?)?)),
        "comment" => Ok(json!(lib.comment(
            &me,
            &id()?,
            get::<Option<String>>(a, "parent")?.as_deref(),
            &get::<Option<String>>(a, "target")?.unwrap_or_default(),
            &get::<Option<String>>(a, "quote")?.unwrap_or_default(),
            &get::<String>(a, "body")?
        )?)),
        "update_comment" => lib.update_comment(&id()?, get::<Option<String>>(a, "body")?.as_deref(), get(a, "resolved")?).map(done),
        "delete_comment" => lib.delete_comment(&id()?).map(done),

        // Settings
        "settings" => {
            let mut s = json!(lib.settings()?);
            s["stored"] = json!(lib.storage()?);
            s["library"] = json!(lib.dir);
            Ok(s)
        }
        "set" => lib.set(&get::<String>(a, "key")?, &get::<String>(a, "value")?).map(done),
        "forget" => Ok(json!(lib.forget_before(get(a, "days")?)?)),
        "now" => Ok(json!(db::now())),
        _ => Err(Fail::invalid(format!("TALO doesn't know how to {name}."))),
    }
}

impl Library {
    /// A picture inside a file, for showing it in a window. Anything that is not a picture is
    /// refused.
    pub fn picture(&self, id: &str, part: &str) -> Result<(Vec<u8>, &'static str)> {
        let shared = self.open(id)?;
        let data = lock(&shared).pkg.get(part).cloned().ok_or_else(|| Fail::missing("That picture is not in the file."))?;
        let kind = talo_engine::package::image_type(&data).ok_or_else(|| Fail::invalid("That is not a picture."))?.1;
        Ok((data.to_vec(), kind))
    }
}

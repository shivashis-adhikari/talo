//! Edits, suggestions, and the decisions made about them.

use crate::db::{all, new_id, now, one, run};
use crate::error::{Fail, Result};
use crate::files::find;
use crate::record;
use crate::store::{Library, Note, Open, Step, Who, lock};
use rusqlite::{Connection, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use talo_engine::ops::{Change, Op};
use talo_engine::refs::{Range, Shift, cell_name, parse_cell};
use talo_engine::{File, Kind, Package, redline};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub ops: Vec<Op>,
    /// Ask for a decision even if the edit could be saved straight away.
    pub suggest: bool,
    pub title: String,
    pub note: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Saved { revision: i64, changes: Vec<Change> },
    Suggested { change: String, changes: Vec<Change> },
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub n: i64,
    #[serde(skip)]
    pub op: Op,
    pub diff: Vec<Change>,
    pub needs: Vec<i64>,
    pub state: String,
    pub note: String,
}

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub id: String,
    pub file: String,
    pub file_name: String,
    pub kind: Kind,
    pub name: String,
    pub via: Option<String>,
    pub at: i64,
    pub title: String,
    pub note: String,
    pub reason: String,
    pub state: String,
    pub items: Vec<Item>,
}

/// Long values are shortened in the record. The versions themselves hold everything.
fn brief(changes: &[Change]) -> Value {
    let cut =
        |t: &str| if t.chars().count() > 300 { format!("{}\u{2026}", t.chars().take(300).collect::<String>()) } else { t.to_string() };
    json!({
        "changes": changes.iter().take(50).map(|c| json!({"place": c.place, "before": cut(&c.before), "after": cut(&c.after)})).collect::<Vec<_>>(),
        "count": changes.len(),
    })
}

fn items(db: &Connection, change: &str) -> Result<Vec<Item>> {
    let rows = all(db, "SELECT n, op, diff, needs, state, note FROM items WHERE change = ?1 ORDER BY n", [change], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    rows.into_iter()
        .map(|(n, op, diff, needs, state, note)| {
            Ok(Item {
                n,
                op: serde_json::from_str(&op)?,
                diff: serde_json::from_str(&diff)?,
                needs: serde_json::from_str(&needs)?,
                state,
                note,
            })
        })
        .collect()
}

fn save_op(db: &Connection, change: &str, i: &Item) -> Result<()> {
    run(
        db,
        "UPDATE items SET op = ?3, diff = ?4, state = ?5, note = ?6 WHERE change = ?1 AND n = ?2",
        (change, i.n, serde_json::to_string(&i.op)?, serde_json::to_string(&i.diff)?, &i.state, &i.note),
    )
    .map(drop)
}

/// The names an edit uses for things: slide, shape, block, sheet and the block it goes after.
fn field(op: &Op, name: &str) -> Option<String> {
    serde_json::to_value(op).ok()?.get(name)?.as_str().map(Into::into)
}

fn set_field(op: &mut Op, name: &str, value: Option<&str>) -> Result<()> {
    let mut v = serde_json::to_value(&*op)?;
    v[name] = json!(value);
    *op = serde_json::from_value(v)?;
    Ok(())
}

/// Which earlier edits this one can't do without: the slide it writes on, or the row it fills.
fn needs(op: &Op, earlier: &[Item]) -> Vec<i64> {
    let (slide, shape, block, sheet) = (field(op, "slide"), field(op, "shape"), field(op, "block"), op.sheet());
    let same = |a: Option<&str>, b: Option<&str>| a.is_some() && a.zip(b).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    earlier
        .iter()
        .filter(|e| {
            if e.op.moves().is_some_and(|(s, _)| same(Some(s), sheet)) {
                return true;
            }
            let made = e.diff.first().map(|c| c.target.as_str());
            if !e.op.creates() {
                return false;
            }
            match &e.op {
                Op::AddSheet { name } | Op::RenameSheet { name, .. } => same(Some(name), sheet),
                Op::AddSlide { .. } | Op::DuplicateSlide { .. } => {
                    slide.as_deref() == made || block.as_deref().and_then(|b| b.split_once('/')).is_some_and(|(s, _)| Some(s) == made)
                }
                Op::InsertParagraph { .. } | Op::InsertTable { .. } | Op::InsertImage { .. } => block.as_deref() == made,
                _ => {
                    let here = slide.as_ref().zip(shape.as_ref()).map(|(a, b)| format!("{a}/{b}")).or(block.clone());
                    here.as_deref() == made
                }
            }
        })
        .map(|e| e.n)
        .collect()
}

/// Points edits at the right place when what they follow is itself still waiting or was declined.
fn settle_after(op: &mut Op, all: &[Item]) -> Result<()> {
    for _ in 0..all.len() {
        let Some(after) = field(op, "after") else { return Ok(()) };
        let Some(e) = all.iter().find(|e| e.state != "accepted" && e.op.creates() && e.diff.first().is_some_and(|c| c.target == after))
        else {
            return Ok(());
        };
        let before = field(&e.op, "after");
        set_field(op, "after", before.as_deref())?;
    }
    Ok(())
}

/// Moves a cell address in `Sheet!B5` form. Nothing is returned if the cell was deleted.
pub fn move_target(target: &str, sheet: &str, by: &Shift) -> Option<String> {
    let Some((s, cell)) = target.rsplit_once('!').filter(|(s, _)| s.eq_ignore_ascii_case(sheet)) else { return Some(target.into()) };
    if let Some((r, c)) = parse_cell(cell) {
        return by.cell(r, c).map(|(r, c)| format!("{s}!{}", cell_name(r, c)));
    }
    match Range::parse(cell) {
        Some(r) => by.range(r).map(|r| format!("{s}!{}", r.name())),
        None => Some(target.into()),
    }
}

/// Keeps everything that points into a spreadsheet pointing at the same cells after rows or columns
/// move or a sheet is renamed: waiting suggestions, links and comments.
/// `skip` is the suggestion being applied and the item in it, since later items already allow for it.
fn carry_along(db: &Connection, file: &str, op: &Op, skip: Option<(&str, i64)>) -> Result<()> {
    let rename = if let Op::RenameSheet { sheet, name } = op { Some((sheet.clone(), name.clone())) } else { None };
    let shift = op.moves().map(|(s, by)| (s.to_string(), by));
    if rename.is_none() && shift.is_none() {
        return Ok(());
    }
    let retarget = |t: &str| -> Option<String> {
        match (&rename, &shift) {
            (Some((old, new)), _) => Some(match t.rsplit_once('!') {
                Some((s, c)) if s.eq_ignore_ascii_case(old) => format!("{new}!{c}"),
                _ => t.into(),
            }),
            (_, Some((sheet, by))) => move_target(t, sheet, by),
            _ => Some(t.into()),
        }
    };
    for change in all(db, "SELECT id FROM changes WHERE file = ?1 AND state = 'open'", [file], |r| r.get::<_, String>(0))? {
        // Later items in a suggestion are written as if the earlier ones were already in place.
        let mut by = shift.clone();
        for mut i in items(db, &change)?.into_iter().filter(|i| i.state == "open" && skip.is_none_or(|(c, n)| c != change || i.n < n)) {
            if let Some((old, new)) = &rename {
                i.op.rename_sheet(old, new);
            }
            let moved = i.op.moves().map(|(s, m)| (s.to_string(), m));
            if let Some((sheet, b)) = &mut by {
                if !i.op.shift(sheet, b) {
                    i.state = "stale".into();
                    i.note = "The cells this was about have been deleted.".into();
                }
                if let Some((s, m)) = moved
                    && s.eq_ignore_ascii_case(sheet)
                    && m.rows == b.rows
                {
                    b.at = m.line(b.at).unwrap_or(m.at);
                }
            }
            for c in &mut i.diff {
                if let Some(t) = retarget(&c.target) {
                    if c.place == c.target.replace('!', " ") {
                        c.place = t.replace('!', " ");
                    }
                    c.target = t;
                }
            }
            save_op(db, &change, &i)?;
        }
    }
    for (id, sheet, cell) in all(db, "SELECT id, sheet, cell FROM links WHERE source = ?1 AND cell IS NOT NULL", [file], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })? {
        let new = retarget(&format!("{sheet}!{cell}"));
        let (s, c) = new.as_deref().and_then(|t| t.rsplit_once('!')).map_or((sheet.as_str(), None), |(s, c)| (s, Some(c)));
        run(db, "UPDATE links SET sheet = ?2, cell = ?3 WHERE id = ?1", (&id, s, c))?;
    }
    for (id, sheet, cell) in all(db, "SELECT id, sheet, cell FROM mentions WHERE source = ?1", [file], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })? {
        match retarget(&format!("{sheet}!{cell}")).as_deref().and_then(|t| t.rsplit_once('!')) {
            Some((s, c)) => run(db, "UPDATE mentions SET sheet = ?2, cell = ?3 WHERE id = ?1", (&id, s, c))?,
            None => run(db, "DELETE FROM mentions WHERE id = ?1", [&id])?,
        };
    }
    for (id, target) in
        all(db, "SELECT id, target FROM comments WHERE file = ?1", [file], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
    {
        // A comment on a deleted cell stays, attached to the file as a whole.
        run(db, "UPDATE comments SET target = ?2 WHERE id = ?1", (&id, retarget(&target).unwrap_or_default()))?;
    }
    Ok(())
}

impl Library {
    /// Finds an object that an earlier version had, so that undoing a deletion can bring it back.
    fn older(&self, file: &str, object: &str) -> Option<String> {
        let numbers =
            all(&self.db(), "SELECT number FROM revisions WHERE file = ?1 ORDER BY number DESC LIMIT 30", [file], |r| r.get::<_, i64>(0))
                .ok()?;
        numbers.into_iter().find_map(|n| File::open(self.at_revision(file, n).ok()?).ok()?.object_xml(object))
    }

    pub fn edit(&self, who: &Who, id: &str, edit: Edit) -> Result<Outcome> {
        if edit.ops.is_empty() {
            return Err(Fail::invalid("There is nothing to change."));
        }
        if edit.ops.len() > 2000 {
            return Err(Fail::invalid("That is more than 2,000 edits at once. Send them in smaller groups."));
        }
        let shared = self.open(id)?;
        let mut open = lock(&shared);
        if edit.suggest || !who.direct {
            return self.suggest(&mut open, who, edit, "");
        }
        self.remember_cells(&mut open)?;
        let older = |o: &str| self.older(id, o);
        let made = edit.ops.iter().map(|op| Ok(open.file()?.apply(op, &older)?)).collect::<Result<Vec<_>>>();
        let changes: Vec<Change> = made.inspect_err(|_| open.reset())?.concat();
        let note = Note { action: "edited", summary: "Edited".into(), detail: brief(&changes) };
        self.commit(&mut open, who, note, true, |tx| edit.ops.iter().try_for_each(|op| carry_along(tx, id, op, None)))?;
        let revision = open.revision;
        let work = self.dependents(&mut open, &edit.ops)?;
        drop(open);
        self.update_dependents(id, work)?;
        Ok(Outcome::Saved { revision, changes })
    }

    /// Stores edits for someone to decide on. They are tried out on a copy first, so that only
    /// edits that work can be suggested.
    pub fn suggest(&self, open: &mut Open, who: &Who, edit: Edit, reason: &str) -> Result<Outcome> {
        let mut file = File::open(open.pkg.clone())?;
        let id_of_file = open.id.clone();
        let older = |o: &str| self.older(&id_of_file, o);
        let mut ops = Vec::new();
        for op in edit.ops {
            match op {
                // One cell per item, so that each can be decided on its own.
                Op::SetCells { sheet, cells } if cells.len() > 1 && cells.len() <= 50 => {
                    ops.extend(cells.into_iter().map(|c| Op::SetCells { sheet: sheet.clone(), cells: vec![c] }))
                }
                op => ops.push(op),
            }
        }
        let mut made: Vec<Item> = Vec::new();
        for (n, mut op) in ops.into_iter().enumerate() {
            if let Op::InsertParagraph { id, .. } | Op::InsertTable { id, .. } | Op::InsertImage { id, .. } = &mut op
                && id.is_none()
            {
                *id = Some(format!("{:08X}", rand::random::<u32>() & 0x7fff_ffff));
            }
            file.pin(&mut op)?;
            let diff = file.apply(&op, &older)?;
            let needs = needs(&op, &made);
            made.push(Item { n: n as i64, op, diff, needs, state: "open".into(), note: String::new() });
        }
        let changes: Vec<Change> = made.iter().flat_map(|i| i.diff.clone()).collect();
        let id = new_id();
        let title = match edit.title.trim() {
            "" => title_for(&changes),
            t => t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect(),
        };
        let mut db = self.db();
        let tx = db.transaction()?;
        run(
            &tx,
            "INSERT INTO changes (id, file, name, via, at, title, note, reason) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            (&id, &open.id, &who.name, &who.via, now(), &title, edit.note.trim(), reason),
        )?;
        insert_items(&tx, &id, &made)?;
        let mut detail = brief(&changes);
        detail["title"] = json!(title);
        detail["suggestion"] = json!(id);
        record::add(&tx, &self.key, &who.actor(), "suggested", Some(&open.id), detail)?;
        tx.commit()?;
        drop(db);
        self.tell("changes", &open.id, json!({}));
        Ok(Outcome::Suggested { change: id, changes })
    }

    fn read_suggestions(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Suggestion>> {
        let db = self.db();
        let read = |r: &Row<'_>| {
            Ok(Suggestion {
                id: r.get("id")?,
                file: r.get("file")?,
                file_name: String::new(),
                kind: Kind::Docx,
                name: r.get("name")?,
                via: r.get("via")?,
                at: r.get("at")?,
                title: r.get("title")?,
                note: r.get("note")?,
                reason: r.get("reason")?,
                state: r.get("state")?,
                items: vec![],
            })
        };
        let mut out = all(&db, &format!("SELECT * FROM changes {sql}"), params, read)?;
        for s in &mut out {
            let f = find(&db, &s.file)?;
            s.items = items(&db, &s.id)?;
            (s.file_name, s.kind) = (f.name, f.kind);
        }
        Ok(out)
    }

    pub fn suggestions(&self, file: Option<&str>, state: &str) -> Result<Vec<Suggestion>> {
        self.read_suggestions("WHERE (?1 IS NULL OR file = ?1) AND (?2 = 'all' OR state = ?2) AND file IN (SELECT id FROM files WHERE listed = 1 OR id = ?1) ORDER BY at DESC LIMIT 200", (file, state))
    }

    pub fn suggestion(&self, id: &str) -> Result<Suggestion> {
        self.read_suggestions("WHERE id = ?1", [id])?.pop().ok_or_else(|| Fail::missing("That suggestion is not here any more."))
    }

    /// Accepts and declines parts of a suggestion. Returns a sentence for each part that could not
    /// go through, with its number.
    pub fn decide(&self, who: &Who, id: &str, accept: &[i64], decline: &[i64]) -> Result<Vec<(i64, String)>> {
        if who.via.is_some() {
            return Err(Fail::invalid("Only you can decide on suggestions, not an assistant."));
        }
        let file = self.suggestion(id)?.file;
        let shared = self.open(&file)?;
        let mut open = lock(&shared);
        self.remember_cells(&mut open)?;
        // Read again now that nothing else can decide at the same time.
        let mut s = self.suggestion(id)?;
        if s.state != "open" {
            return Err(Fail::conflict("This suggestion was already settled."));
        }
        let mut left: Vec<(i64, String)> = Vec::new();

        for n in decline {
            let mut gone = vec![*n];
            while let Some(n) = gone.pop() {
                let Some(i) = s.items.iter_mut().find(|i| i.n == n && i.state == "open") else { continue };
                i.state = "declined".into();
                if !decline.contains(&n) {
                    i.note = "It depended on something that was declined.".into();
                }
                gone.extend(s.items.iter().filter(|i| i.needs.contains(&n)).map(|i| i.n));
            }
        }

        let mut ready = Vec::new();
        let mut wanted: Vec<i64> = accept.to_vec();
        wanted.sort_unstable();
        wanted.dedup();
        for n in &wanted {
            let Some(at) = s.items.iter().position(|i| i.n == *n && i.state == "open") else { continue };
            let i = &s.items[at];
            if let Some(first) = i.needs.iter().find_map(|m| s.items.iter().find(|x| x.n == *m && x.state == "open" && !wanted.contains(m)))
            {
                left.push((*n, format!("Accept \u{201c}{}\u{201d} first. This depends on it.", title_for(&first.diff))));
                continue;
            }
            if i.needs.iter().any(|m| left.iter().any(|l| l.0 == *m)) {
                left.push((*n, "Something it depends on isn't accepted yet.".into()));
                continue;
            }
            ready.push(at);
        }

        let older = |o: &str| self.older(&file, o);
        let mut applied: Vec<(i64, Op, Vec<Change>)> = Vec::new();
        for at in ready {
            let mut op = s.items[at].op.clone();
            settle_after(&mut op, &s.items)?;
            match open.file()?.apply(&op, &older) {
                Ok(diff) => {
                    let (was, is) = (s.items[at].diff.first().map(|c| c.target.clone()), diff.first().map(|c| c.target.clone()));
                    s.items[at].state = "accepted".into();
                    if let (true, Some(was), Some(is)) = (op.creates() && op.sheet().is_none(), was, is)
                        && was != is
                    {
                        s.items.iter_mut().filter(|i| i.state == "open").try_for_each(|i| renumber(i, &was, &is))?;
                    }
                    applied.push((s.items[at].n, op, diff));
                }
                Err(e) => {
                    // The failed edit may have got part of the way, so start over without it.
                    open.reset();
                    for (_, op, _) in &applied {
                        open.file()?.apply(op, &older)?;
                    }
                    let mut why = Fail::from(e).message;
                    if why.contains("has changed since") {
                        why = "What this was about has changed since it was suggested.".into();
                    }
                    s.items[at].state = "stale".into();
                    s.items[at].note = why.clone();
                    left.push((s.items[at].n, why));
                }
            }
        }

        let save = |db: &Connection| -> Result<()> {
            for i in &s.items {
                save_op(db, id, i)?;
            }
            if !s.items.iter().any(|i| i.state == "open") {
                let state = if s.items.iter().any(|i| i.state == "accepted") { "accepted" } else { "declined" };
                run(db, "UPDATE changes SET state = ?2, closed = ?3 WHERE id = ?1", (id, state, now()))?;
            }
            Ok(())
        };
        let by = json!({"title": s.title, "suggestion": id, "from": s.via.as_ref().unwrap_or(&s.name)});
        if applied.is_empty() {
            open.reset();
            let mut db = self.db();
            let tx = db.transaction()?;
            save(&tx)?;
            if !decline.is_empty() {
                record::add(&tx, &self.key, &who.actor(), "declined", Some(&s.file), by)?;
            }
            tx.commit()?;
        } else {
            let changes: Vec<Change> = applied.iter().flat_map(|a| a.2.clone()).collect();
            let mut detail = brief(&changes);
            detail.as_object_mut().into_iter().for_each(|d| d.extend(by.as_object().cloned().unwrap_or_default()));
            let summary = format!("Accepted \u{201c}{}\u{201d}", s.title);
            self.commit(&mut open, who, Note { action: "accepted", summary, detail }, true, |tx| {
                save(tx)?;
                applied.iter().try_for_each(|(n, op, _)| carry_along(tx, &s.file, op, Some((id, *n))))
            })?;
            let ops: Vec<Op> = applied.into_iter().map(|a| a.1).collect();
            let work = self.dependents(&mut open, &ops)?;
            drop(open);
            self.update_dependents(&s.file, work)?;
        }
        self.tell("changes", &s.file, json!({}));
        Ok(left)
    }

    /// Takes back the last edit made since the file was opened, or puts it back when `forward`.
    pub fn undo(&self, who: &Who, id: &str, forward: bool) -> Result<i64> {
        type Part = Option<Arc<Vec<u8>>>;
        let shared = self.open(id)?;
        let mut open = lock(&shared);
        self.remember_cells(&mut open)?;
        let stack = if forward { &mut open.redo } else { &mut open.undo };
        let Step(changed) = stack
            .last()
            .cloned()
            .ok_or_else(|| Fail::invalid(if forward { "There is nothing to redo." } else { "There is nothing to undo." }))?;
        let side = |p: &(String, Part, Part)| if forward { (p.1.clone(), p.2.clone()) } else { (p.2.clone(), p.1.clone()) };
        if changed.iter().any(|p| open.pkg.get(&p.0) != side(p).0.as_ref()) {
            open.undo.clear();
            open.redo.clear();
            return Err(Fail::conflict(
                "The file was changed from outside this window since, so there is nothing left to undo. Earlier versions are in History.",
            ));
        }
        let mut parts: Vec<(String, Arc<Vec<u8>>)> = open.pkg.parts().map(|(n, d)| (n.clone(), d.clone())).collect();
        for p in &changed {
            let new = side(p).1;
            match (parts.iter().position(|x| x.0 == p.0), new) {
                (Some(i), Some(d)) => parts[i].1 = d,
                (Some(i), None) => drop(parts.remove(i)),
                (None, Some(d)) => parts.push((p.0.clone(), d)),
                (None, None) => {}
            }
        }
        let action = if forward { "redid" } else { "undid" };
        self.replace(&mut open, who, Package::from_parts(parts), Note { action, summary: "Edited".into(), detail: json!({}) })?;
        let o = &mut *open;
        let (from, to) = if forward { (&mut o.redo, &mut o.undo) } else { (&mut o.undo, &mut o.redo) };
        to.extend(from.pop());
        let revision = open.revision;
        let work = self.dependents(&mut open, &[])?;
        drop(open);
        self.update_dependents(id, work)?;
        Ok(revision)
    }

    /// Puts a whole other version in place.
    fn replace(&self, open: &mut Open, who: &Who, pkg: Package, mut note: Note) -> Result<()> {
        let new = File::open(pkg)?;
        let changes = talo_engine::diff(open.file()?, &new)?;
        if let (Some(d), Some(b)) = (note.detail.as_object_mut(), brief(&changes).as_object()) {
            d.extend(b.clone());
        }
        open.set_file(new);
        self.commit(open, who, note, false, |_| Ok(()))
    }

    pub fn restore(&self, who: &Who, id: &str, number: i64) -> Result<i64> {
        let pkg = self.at_revision(id, number)?;
        let shared = self.open(id)?;
        let mut open = lock(&shared);
        self.remember_cells(&mut open)?;
        self.replace(
            &mut open,
            who,
            pkg,
            Note { action: "restored", summary: format!("Went back to version {number}"), detail: json!({"from": number}) },
        )?;
        let revision = open.revision;
        let work = self.dependents(&mut open, &[])?;
        drop(open);
        self.update_dependents(id, work)?;
        Ok(revision)
    }

    /// What changed between a version and the one before it that is still kept.
    pub fn compare(&self, id: &str, number: i64) -> Result<Vec<Change>> {
        let before: Option<i64> =
            one(&self.db(), "SELECT max(number) FROM revisions WHERE file = ?1 AND number < ?2", (id, number), |r| r.get(0))?.flatten();
        let new = File::open(self.at_revision(id, number)?)?;
        let Some(before) = before else { return Ok(vec![]) };
        Ok(talo_engine::diff(&File::open(self.at_revision(id, before)?)?, &new)?)
    }

    /// A Word file with the open parts of a suggestion as tracked changes.
    pub fn as_tracked(&self, id: &str) -> Result<Vec<u8>> {
        let s = self.suggestion(id)?;
        if s.kind != Kind::Docx {
            return Err(Fail::invalid("Tracked changes only exist in Word documents."));
        }
        let shared = self.open(&s.file)?;
        let old = lock(&shared).pkg.clone();
        let mut file = File::open(old.clone())?;
        let older = |o: &str| self.older(&s.file, o);
        for i in s.items.iter().filter(|i| i.state == "open") {
            let mut op = i.op.clone();
            settle_after(&mut op, &s.items.iter().filter(|i| i.state != "open").cloned().collect::<Vec<_>>())?;
            file.apply(&op, &older)?;
        }
        Ok(redline::redline(&old, &file.finish()?, s.via.as_ref().unwrap_or(&s.name), &crate::db::iso(s.at))?.write()?)
    }
}

/// Slides and shapes get their number when they are added, which may differ from the one expected
/// when the suggestion was written.
fn renumber(i: &mut Item, was: &str, is: &str) -> Result<()> {
    match (was.split_once('/'), is.split_once('/')) {
        (Some((slide, a)), Some((_, b))) => {
            if field(&i.op, "slide").as_deref() == Some(slide) && field(&i.op, "shape").as_deref() == Some(a) {
                set_field(&mut i.op, "shape", Some(b))?;
            }
            if field(&i.op, "block").as_deref() == Some(was) {
                set_field(&mut i.op, "block", Some(is))?;
            }
        }
        _ => {
            for name in ["slide", "after"] {
                if field(&i.op, name).as_deref() == Some(was) {
                    set_field(&mut i.op, name, Some(is))?;
                }
            }
            if let Some(rest) = field(&i.op, "block").as_deref().and_then(|b| b.strip_prefix(was)).filter(|r| r.starts_with('/')) {
                set_field(&mut i.op, "block", Some(&format!("{is}{rest}")))?;
            }
        }
    }
    Ok(())
}

pub fn insert_items(db: &Connection, change: &str, made: &[Item]) -> Result<()> {
    for i in made {
        run(
            db,
            "INSERT INTO items (change, n, op, diff, needs) VALUES (?1, ?2, ?3, ?4, ?5)",
            (change, i.n, serde_json::to_string(&i.op)?, serde_json::to_string(&i.diff)?, serde_json::to_string(&i.needs)?),
        )?;
    }
    Ok(())
}

/// A short name for a suggestion that came without one.
pub fn title_for(changes: &[Change]) -> String {
    let Some(c) = changes.first() else { return "Suggestion".into() };
    let place = c.place.as_str();
    let what = if c.before.is_empty() {
        format!("Add to {place}")
    } else if c.after.is_empty() {
        format!("Remove from {place}")
    } else {
        format!("Change {place}")
    };
    if changes.len() > 1 { format!("{what} and {} more", changes.len() - 1) } else { what }
}

//! Numbers in documents and slides that come from a spreadsheet cell.

use crate::changes::{Edit, Item, insert_items};
use crate::db::{all, new_id, now, one, run};
use crate::error::{Fail, Result};
use crate::files::find;
use crate::store::{Cells, Library, Open, Who, lock};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use talo_engine::figures::{Likeness, likeness, numbers, rewrite};
use talo_engine::ops::{Axis, LineAction, Op};
use talo_engine::refs::{Shift, cell_name, parse_cell};
use talo_engine::xlsx::{Book, Value};
use talo_engine::{File, Kind};

/// Who linked numbers are brought up to date by.
pub const LINKED: &str = "Linked numbers";

/// What a change to a spreadsheet means for other files, worked out while it is open.
#[derive(Default)]
pub struct Work {
    /// Link, and what its number should now say.
    links: Vec<(String, String)>,
    /// Cells whose number changed: sheet, row, column, label, old and new.
    changed: Vec<(String, u32, u32, String, f64, f64)>,
}

#[derive(Debug, Deserialize)]
pub struct NewLink {
    pub source: String,
    /// `Sheet!B5`
    pub cell: String,
    /// Show the number the way the spreadsheet does, instead of the way the text has it.
    #[serde(default)]
    pub as_shown: bool,
    #[serde(default)]
    pub auto: bool,
}

#[derive(Debug, Deserialize)]
pub struct Place {
    pub target: String,
    /// Position and length in characters.
    pub start: usize,
    pub length: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Match {
    pub target: String,
    pub place: String,
    pub start: usize,
    pub length: usize,
    pub text: String,
    pub around: String,
    pub cell: String,
    pub label: String,
    pub value: String,
    pub sure: bool,
}

fn cells(b: &Book) -> Result<Cells> {
    let mut out = HashMap::new();
    for (i, t) in b.tabs().iter().enumerate() {
        for (r, c, v, ..) in b.filled(i)? {
            if let Value::Number(n) = v {
                out.insert((t.name.clone(), r, c), n);
            }
        }
    }
    Ok(out)
}

/// The few words around a number, with the number itself between two control characters.
fn around(text: &str, from: usize, len: usize) -> String {
    let c: Vec<char> = text.chars().collect();
    let (a, z) = (from.saturating_sub(48), (from + len + 48).min(c.len()));
    let part = |a: usize, z: usize| c[a..z].iter().collect::<String>();
    format!(
        "{}{}\u{2}{}\u{3}{}{}",
        if a > 0 { "\u{2026}" } else { "" },
        part(a, from),
        part(from, from + len),
        part(from + len, z),
        if z < c.len() { "\u{2026}" } else { "" }
    )
}

/// What a link should say for the value its cell has now.
fn wanted(b: &Book, sheet: &str, cell: &str, as_shown: bool, now: &str) -> Result<String> {
    let i = b.sheet_index(sheet)?;
    let (r, c) = parse_cell(cell).ok_or_else(|| Fail::invalid("That is not a cell address."))?;
    if !as_shown
        && let Value::Number(n) = b.value(i, r, c)?
        && let Some(t) = rewrite(now, n)
    {
        return Ok(t);
    }
    Ok(b.shown(i, r, c)?.trim().to_string())
}

fn split(cell: &str) -> Result<(&str, &str)> {
    cell.rsplit_once('!')
        .filter(|(_, c)| parse_cell(c).is_some())
        .ok_or_else(|| Fail::invalid("Write the cell with its sheet, like Budget!B5."))
}

impl Library {
    /// Takes note of every number in a spreadsheet, so that an edit's effects can be worked out.
    pub fn remember_cells(&self, open: &mut Open) -> Result<()> {
        if open.kind == Kind::Xlsx && open.cells.is_none() {
            open.cells = Some(cells(open.file()?.workbook()?)?);
        }
        Ok(())
    }

    /// Compares the numbers before and after an edit. Call it with the spreadsheet still open, and
    /// `update_dependents` after letting go of it.
    pub fn dependents(&self, open: &mut Open, ops: &[Op]) -> Result<Work> {
        if open.kind != Kind::Xlsx {
            return Ok(Work::default());
        }
        let id = open.id.clone();
        let mut old = open.cells.take().unwrap_or_default();
        let new = cells(open.file()?.workbook()?)?;
        for op in ops {
            // Follow cells that only moved, so that they don't count as changed.
            if let Op::EditLines { sheet, axis, action, at, count } = op {
                let by = Shift {
                    rows: *axis == Axis::Rows,
                    at: *at,
                    count: if *action == LineAction::Insert { *count as i64 } else { -(*count as i64) },
                };
                old = old
                    .into_iter()
                    .filter_map(|((s, r, c), v)| {
                        if s.eq_ignore_ascii_case(sheet) { by.cell(r, c).map(|(r, c)| ((s, r, c), v)) } else { Some(((s, r, c), v)) }
                    })
                    .collect();
            }
            if let Op::RenameSheet { sheet, name } = op {
                old = old
                    .into_iter()
                    .map(|((s, r, c), v)| ((if s.eq_ignore_ascii_case(sheet) { name.clone() } else { s }, r, c), v))
                    .collect();
            }
        }
        let book = open.file()?.workbook()?;
        let mut work = Work::default();
        // Sorting and copying move numbers around without making the old ones wrong.
        if !ops.iter().any(|o| matches!(o, Op::SortRange { .. } | Op::CopyCells { .. })) {
            let mut diff: Vec<_> = old.iter().filter_map(|(k, a)| new.get(k).filter(|b| *b != a).map(|b| (k, *a, *b))).collect();
            diff.sort_by(|a, b| a.0.cmp(b.0));
            for ((s, r, c), a, b) in diff.into_iter().take(300) {
                work.changed.push((s.clone(), *r, *c, book.label(book.sheet_index(s)?, *r, *c), a, b));
            }
        }
        let links = all(
            &self.db(),
            "SELECT l.id, l.sheet, l.cell, l.as_shown, s.text FROM links l JOIN shown s ON s.figure = l.id AND s.file = l.file WHERE l.source = ?1 AND l.cell IS NOT NULL",
            [&id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?, r.get::<_, String>(4)?)),
        )?;
        for (link, sheet, cell, as_shown, text) in links {
            if let Ok(t) = wanted(book, &sheet, &cell, as_shown, &text) {
                work.links.push((link, t));
            }
        }
        open.cells = Some(new);
        Ok(work)
    }

    pub fn update_dependents(&self, source: &str, work: Work) -> Result<()> {
        for (link, text) in work.links {
            self.update_link(&link, &text)?;
        }
        if !work.changed.is_empty() {
            self.find_mentions(source, &work.changed)?;
        }
        self.tell("links", source, json!({}));
        Ok(())
    }

    /// Brings one linked number up to date, or asks for it to be.
    fn update_link(&self, link: &str, text: &str) -> Result<()> {
        let row = one(
            &self.db(),
            "SELECT l.file, l.auto, s.text FROM links l JOIN shown s ON s.figure = l.id AND s.file = l.file WHERE l.id = ?1",
            [link],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, String>(2)?)),
        )?;
        let Some((file, auto, now_says)) = row else { return Ok(()) };
        let who = Who { via: Some(LINKED.into()), ..self.me() };
        if auto && now_says != text {
            let edit = Edit {
                ops: vec![Op::SetFigure { figure: link.into(), text: text.into() }],
                title: "Linked number to update".into(),
                ..Edit::default()
            };
            // When something stands in the way, it becomes a suggestion like any other.
            if self.edit(&who, &file, edit).is_ok() {
                return Ok(());
            }
        }
        // All waiting updates to a file are kept in one suggestion, and the latest number wins.
        let shared = self.open(&file)?;
        let open = &mut *lock(&shared);
        let mut db = self.db();
        let tx = db.transaction()?;
        for (change, n) in all(
            &tx,
            "SELECT i.change, i.n FROM items i JOIN changes c ON c.id = i.change WHERE c.file = ?1 AND c.state = 'open' AND c.reason = 'link' AND i.state = 'open' AND json_extract(i.op, '$.figure') = ?2",
            (&file, link),
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )? {
            run(&tx, "DELETE FROM items WHERE change = ?1 AND n = ?2", (&change, n))?;
        }
        if now_says != text {
            let op = Op::SetFigure { figure: link.into(), text: text.into() };
            let mut copy = File::open(open.pkg.clone())?;
            let diff = copy.apply(&op, &|_| None)?;
            let waiting: Option<String> =
                one(&tx, "SELECT id FROM changes WHERE file = ?1 AND state = 'open' AND reason = 'link'", [&file], |r| r.get(0))?;
            let change = match waiting {
                Some(c) => {
                    run(&tx, "UPDATE changes SET at = ?2 WHERE id = ?1", (&c, now()))?;
                    c
                }
                None => {
                    let c = new_id();
                    run(
                        &tx,
                        "INSERT INTO changes (id, file, name, via, at, title, reason) VALUES (?1, ?2, ?3, ?4, ?5, 'Linked numbers to update', 'link')",
                        (&c, &file, &who.name, LINKED, now()),
                    )?;
                    c
                }
            };
            let n: i64 = one(&tx, "SELECT coalesce(max(n), -1) + 1 FROM items WHERE change = ?1", [&change], |r| r.get(0))?.unwrap_or(0);
            insert_items(&tx, &change, &[Item { n, op, diff, needs: vec![], state: "open".into(), note: String::new() }])?;
        }
        run(
            &tx,
            "DELETE FROM changes WHERE file = ?1 AND reason = 'link' AND state = 'open' AND NOT EXISTS (SELECT 1 FROM items WHERE change = changes.id)",
            [&file],
        )?;
        tx.commit()?;
        drop(db);
        self.tell("changes", &file, json!({}));
        Ok(())
    }

    /// Looks through documents and slides for the old numbers, typed in by hand.
    fn find_mentions(&self, source: &str, changed: &[(String, u32, u32, String, f64, f64)]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        // Reads the text of every file TALO knows. Keep an index of numbers if that gets slow.
        let texts = all(
            &tx,
            "SELECT t.file, t.target, t.place, t.text FROM texts t JOIN files f ON f.id = t.file WHERE f.kind != 'xlsx' AND f.listed = 1",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
        )?;
        let linked = figures_by_place(&tx)?;
        for (file, target, place, text) in &texts {
            for n in numbers(text) {
                let token = &text[n.start..n.end];
                if linked.get(&(file.clone(), target.clone())).is_some_and(|f| f.contains(token)) {
                    continue;
                }
                let start = text[..n.start].chars().count();
                if changed.iter().any(|c| n.precise >= 3 && n.shows(c.5)) {
                    run(
                        &tx,
                        "DELETE FROM mentions WHERE file = ?1 AND target = ?2 AND start = ?3 AND source = ?4",
                        (file, target, start as i64, source),
                    )?;
                    continue;
                }
                let best = changed.iter().filter_map(|c| likeness(&n, c.4, &c.3, text).map(|l| (l, c))).max_by_key(|x| x.0);
                let Some((l, (sheet, r, c, label, old, _))) = best else { continue };
                run(&tx, "DELETE FROM mentions WHERE file = ?1 AND target = ?2 AND start = ?3", (file, target, start as i64))?;
                run(
                    &tx,
                    "INSERT INTO mentions VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 0)",
                    (
                        new_id(),
                        file,
                        target,
                        place,
                        start as i64,
                        token,
                        around(text, start, token.chars().count()),
                        source,
                        sheet,
                        cell_name(*r, *c),
                        label,
                        old,
                        l == Likeness::Likely,
                        now(),
                    ),
                )?;
            }
        }
        Ok(tx.commit()?)
    }

    /// Registers a link and returns its id and the text to show. The editor then puts it in place.
    pub fn new_link(&self, file: &str, l: &NewLink, now_says: &str) -> Result<(String, String)> {
        let f = find(&self.db(), file)?;
        if f.kind == Kind::Xlsx {
            return Err(Fail::invalid("In a spreadsheet, use a formula to bring in a number."));
        }
        let s = find(&self.db(), &l.source)?;
        if s.kind != Kind::Xlsx {
            return Err(Fail::invalid("A number can only be linked to a spreadsheet."));
        }
        let (sheet, cell) = split(&l.cell)?;
        let shared = self.open(&l.source)?;
        let text = {
            let mut open = lock(&shared);
            let book = open.file()?.workbook()?;
            wanted(book, sheet, cell, l.as_shown, now_says)?
        };
        if text.is_empty() {
            return Err(Fail::invalid(format!("{sheet} {cell} is empty, so there is no number to show.")));
        }
        let id = new_id();
        run(
            &self.db(),
            "INSERT INTO links VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            (&id, file, &l.source, sheet, cell.to_uppercase(), l.as_shown, l.auto, now()),
        )?;
        Ok((id, text))
    }

    /// Turns a number that is already in the text into a linked one, and brings it up to date.
    pub fn attach(&self, who: &Who, file: &str, l: &NewLink, at: &Place) -> Result<crate::changes::Outcome> {
        let shared = self.open(file)?;
        let text = lock(&shared)
            .file()?
            .text()?
            .into_iter()
            .find(|t| t.id == at.target)
            .ok_or_else(|| Fail::missing("That text is not in the file any more."))?
            .text;
        let token: String = text.chars().skip(at.start).take(at.length).collect();
        let (id, says) = self.new_link(file, l, &token)?;
        let op = lock(&shared).file()?.link_op(&at.target, at.start, at.length, &id, &says)?;
        let out = self.edit(
            who,
            file,
            Edit { ops: vec![op], title: format!("Link {token} to {}", l.cell.replace('!', " ")), ..Edit::default() },
        )?;
        run(&self.db(), "DELETE FROM mentions WHERE file = ?1 AND target = ?2 AND start = ?3", (file, &at.target, at.start as i64))?;
        Ok(out)
    }

    /// Links in a copied file keep their ids inside the file, so each is registered again for it.
    pub fn copy_links(&self, who: &Who, from: &str, to: &str) -> Result<()> {
        let rows = all(
            &self.db(),
            "SELECT l.id, l.source, l.sheet, l.cell, l.as_shown, l.auto FROM links l JOIN shown s ON s.figure = l.id AND s.file = l.file WHERE l.file = ?1",
            [from],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, bool>(4)?,
                    r.get::<_, bool>(5)?,
                ))
            },
        )?;
        if rows.is_empty() {
            return Ok(());
        }
        let shared = self.open(to)?;
        let mut open = lock(&shared);
        let ids: HashMap<String, String> = rows.iter().map(|r| (r.0.clone(), new_id())).collect();
        open.file()?.rename_figures(&ids)?;
        self.commit(&mut open, who, crate::store::Note { action: "edited", summary: "Edited".into(), detail: json!({}) }, false, |tx| {
            for (old, source, sheet, cell, as_shown, auto) in &rows {
                run(
                    tx,
                    "INSERT INTO links VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    (&ids[old], to, source, sheet, cell, as_shown, auto, now()),
                )?;
            }
            Ok(())
        })
    }

    pub fn update_link_options(&self, id: &str, auto: bool) -> Result<()> {
        if run(&self.db(), "UPDATE links SET auto = ?2 WHERE id = ?1", (id, auto))? == 0 {
            return Err(Fail::missing("That number isn't linked any more."));
        }
        Ok(())
    }

    pub fn dismiss_mention(&self, id: &str) -> Result<()> {
        run(&self.db(), "UPDATE mentions SET dismissed = 1 WHERE id = ?1", [id]).map(drop)
    }

    /// Linked numbers and possible stale copies, for one file or for all of them.
    pub fn numbers(&self, file: Option<&str>) -> Result<Json> {
        let db = self.db();
        let files: HashMap<String, crate::files::FileInfo> = all(&db, "SELECT id FROM files", [], |r| r.get::<_, String>(0))?
            .into_iter()
            .map(|id| find(&db, &id).map(|f| (id, f)))
            .collect::<Result<_>>()?;
        let name = |id: &str| files.get(id).map(|f| json!({"id": f.id, "name": f.name, "kind": f.kind}));
        let links = all(
            &db,
            "SELECT l.id, l.file, l.source, l.sheet, l.cell, l.as_shown, l.auto, s.target, s.text,
               (SELECT place FROM texts t WHERE t.file = s.file AND t.target = s.target) AS place,
               (SELECT json_extract(i.op, '$.text') FROM items i JOIN changes c ON c.id = i.change WHERE c.file = l.file AND c.state = 'open' AND i.state = 'open' AND json_extract(i.op, '$.figure') = l.id LIMIT 1) AS next,
               (SELECT c.id FROM items i JOIN changes c ON c.id = i.change WHERE c.file = l.file AND c.state = 'open' AND i.state = 'open' AND json_extract(i.op, '$.figure') = l.id LIMIT 1) AS waiting
             FROM links l JOIN shown s ON s.figure = l.id AND s.file = l.file WHERE ?1 IS NULL OR l.file = ?1 OR l.source = ?1 ORDER BY l.at",
            [file],
            |r| {
                let cell: Option<String> = r.get("cell")?;
                let next: Option<String> = r.get("next")?;
                let gone = files.get(&r.get::<_, String>("source")?).is_none_or(|f| f.gone);
                let state = if cell.is_none() { "cell_deleted" } else if gone { "source_missing" } else if next.is_some() { "changed" } else { "current" };
                Ok((r.get::<_, String>("file")?, r.get::<_, String>("source")?, json!({
                    "id": r.get::<_, String>("id")?, "sheet": r.get::<_, String>("sheet")?, "cell": cell, "as_shown": r.get::<_, bool>("as_shown")?, "auto": r.get::<_, bool>("auto")?,
                    "target": r.get::<_, String>("target")?, "text": r.get::<_, String>("text")?, "place": r.get::<_, Option<String>>("place")?, "state": state, "next": next, "suggestion": r.get::<_, Option<String>>("waiting")?
                })))
            },
        )?;
        let links: Vec<Json> = links
            .into_iter()
            .filter_map(|(f, s, mut j)| {
                j["file"] = name(&f)?;
                j["source"] = json!(name(&s));
                Some(j)
            })
            .collect();
        let mentions = all(
            &db,
            "SELECT m.*, t.text AS whole FROM mentions m JOIN texts t ON t.file = m.file AND t.target = m.target WHERE m.dismissed = 0 AND (?1 IS NULL OR m.file = ?1 OR m.source = ?1) ORDER BY m.sure DESC, m.at DESC LIMIT 200",
            [file],
            |r| {
                let (start, text, whole): (i64, String, String) = (r.get("start")?, r.get("text")?, r.get("whole")?);
                let still = whole.chars().skip(start as usize).take(text.chars().count()).eq(text.chars());
                Ok((
                    still,
                    r.get::<_, String>("file")?,
                    r.get::<_, String>("source")?,
                    json!({
                        "id": r.get::<_, String>("id")?, "target": r.get::<_, String>("target")?, "place": r.get::<_, String>("place")?, "start": start, "length": text.chars().count(), "text": text, "around": r.get::<_, String>("around")?,
                        "cell": format!("{}!{}", r.get::<_, String>("sheet")?, r.get::<_, String>("cell")?), "label": r.get::<_, String>("label")?, "sure": r.get::<_, bool>("sure")?
                    }),
                ))
            },
        )?;
        let mentions: Vec<Json> = mentions
            .into_iter()
            .filter(|m| m.0)
            .filter_map(|(_, f, s, mut j)| {
                j["file"] = name(&f)?;
                j["source"] = name(&s)?;
                Some(j)
            })
            .collect();
        Ok(json!({"links": links, "mentions": mentions}))
    }

    /// Numbers in a document or presentation that match cells in a spreadsheet and could be linked.
    pub fn matches(&self, file: &str, source: &str) -> Result<Vec<Match>> {
        let f = find(&self.db(), file)?;
        let s = find(&self.db(), source)?;
        if f.kind == Kind::Xlsx || s.kind != Kind::Xlsx {
            return Err(Fail::invalid("Choose a document or presentation, and a spreadsheet to match it with."));
        }
        let texts = lock(&*self.open(file)?).file()?.text()?;
        let shared = self.open(source)?;
        let mut open = lock(&shared);
        let book = open.file()?.workbook()?;
        // The first 5,000 numbers of the workbook, since each is compared with each number
        // in the text.
        let mut values = Vec::new();
        for (i, t) in book.tabs().iter().enumerate().filter(|(_, t)| !t.hidden) {
            for (r, c, v, shown, _) in book.filled(i)? {
                if let Value::Number(n) = v
                    && values.len() < 5000
                {
                    values.push((i, t.name.clone(), r, c, n, shown));
                }
            }
        }
        let mut labels: HashMap<usize, String> = HashMap::new();
        let linked = figures_by_place(&self.db())?;
        let mut out = Vec::new();
        for t in &texts {
            for n in numbers(&t.text) {
                let token = &t.text[n.start..n.end];
                if linked.get(&(file.to_string(), t.id.clone())).is_some_and(|f| f.contains(token)) {
                    continue;
                }
                let mut best: Option<(Likeness, usize)> = None;
                for (k, (i, _, r, c, v, _)) in values.iter().enumerate().filter(|(_, v)| n.shows(v.4)) {
                    let label = labels.entry(k).or_insert_with(|| book.label(*i, *r, *c));
                    if let Some(l) = likeness(&n, *v, label, &t.text)
                        && best.is_none_or(|b| l > b.0)
                    {
                        best = Some((l, k));
                    }
                }
                if let Some((l, k)) = best {
                    let (_, sheet, r, c, _, shown) = &values[k];
                    let start = t.text[..n.start].chars().count();
                    let length = token.chars().count();
                    out.push(Match {
                        target: t.id.clone(),
                        place: t.place.clone(),
                        start,
                        length,
                        text: token.into(),
                        around: around(&t.text, start, length),
                        cell: format!("{sheet}!{}", cell_name(*r, *c)),
                        label: labels.remove(&k).unwrap_or_default(),
                        value: shown.trim().into(),
                        sure: l == Likeness::Likely,
                    });
                }
            }
        }
        Ok(out)
    }

    /// The mistakes TALO can see in a file, including linked numbers that are behind.
    pub fn check(&self, id: &str) -> Result<Vec<Json>> {
        let mut out: Vec<Json> = lock(&*self.open(id)?).file()?.check()?.iter().map(|i| json!(i)).collect();
        for l in self.numbers(Some(id))?["links"].as_array().into_iter().flatten().filter(|l| l["file"]["id"] == id) {
            let message = match l["state"].as_str() {
                Some("changed") => {
                    format!("This linked number is behind. The spreadsheet now says {}.", l["next"].as_str().unwrap_or_default())
                }
                Some("cell_deleted") => "The spreadsheet cell this number came from has been deleted.".into(),
                Some("source_missing") => {
                    "The spreadsheet this number came from was moved or deleted. Open it in TALO again to reconnect it.".into()
                }
                _ => continue,
            };
            out.push(json!({"target": l["target"], "place": l["place"], "level": "error", "message": message}));
        }
        Ok(out)
    }
}

/// The linked numbers shown in each piece of text.
fn figures_by_place(db: &Connection) -> Result<HashMap<(String, String), HashSet<String>>> {
    let mut out: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for (f, t, x) in all(db, "SELECT file, target, text FROM shown", [], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)))? {
        out.entry((f, t)).or_default().insert(x);
    }
    Ok(out)
}

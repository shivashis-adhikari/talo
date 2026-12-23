//! The behaviour people rely on, tested through the same functions the app and assistants use.

use crate::changes::{Edit, Outcome};
use crate::commands::handle;
use crate::db::one;
use crate::error::Fail;
use crate::links::{NewLink, Place};
use crate::store::{Library, Who, lock};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use talo_engine::ops::Op;
use talo_engine::refs::parse_cell;
use talo_engine::{File, Kind, blank};

struct Desk {
    lib: Arc<Library>,
    me: Who,
    folder: PathBuf,
    dir: tempfile::TempDir,
}

fn desk() -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open_in(&dir.path().join("library")).unwrap();
    let folder = dir.path().canonicalize().unwrap().join("files");
    lib.set("folder", folder.to_str().unwrap()).unwrap();
    lib.set("name", "Maya").unwrap();
    Desk { me: lib.me(), lib, folder, dir }
}

fn ops(v: Value) -> Vec<Op> {
    serde_json::from_value(v).unwrap()
}

impl Desk {
    fn new_file(&self, kind: Kind, name: &str, made: Value) -> String {
        self.lib
            .create(
                &self.me,
                &self.lib.new_path(&self.folder, name, kind.as_str()).unwrap(),
                crate::templates::apply(blank(kind).unwrap(), &ops(made)).unwrap(),
                json!({}),
            )
            .unwrap()
    }
    fn book(&self, cells: &[(&str, &str)]) -> String {
        let cells: Vec<_> = cells.iter().map(|(c, v)| json!({"cell": c, "value": v})).collect();
        self.new_file(
            Kind::Xlsx,
            "Budget",
            json!([{"op": "rename_sheet", "sheet": "Sheet1", "name": "Budget"}, {"op": "set_cells", "sheet": "Budget", "cells": cells}]),
        )
    }
    fn doc(&self, name: &str, paragraphs: &[&str]) -> String {
        self.new_file(Kind::Docx, name, paragraphs.iter().map(|p| json!({"op": "insert_paragraph", "paragraph": {"text": p}})).collect())
    }
    fn edit(&self, who: &Who, file: &str, v: Value) -> Result<Outcome, Fail> {
        self.lib.edit(who, file, Edit { ops: ops(v), ..Edit::default() })
    }
    fn set(&self, who: &Who, file: &str, cell: &str, value: &str) -> Result<Outcome, Fail> {
        self.edit(who, file, json!([{"op": "set_cells", "sheet": "Budget", "cells": [{"cell": cell, "value": value}]}]))
    }
    fn cell(&self, file: &str, cell: &str) -> String {
        let shared = self.lib.open(file).unwrap();
        let mut open = lock(&shared);
        let (r, c) = parse_cell(cell).unwrap();
        open.file().unwrap().workbook().unwrap().input(0, r, c).unwrap()
    }
    fn texts(&self, file: &str) -> Vec<String> {
        lock(&*self.lib.open(file).unwrap()).file().unwrap().text().unwrap().into_iter().map(|t| t.text).collect()
    }
    fn id_of(&self, file: &str, text: &str) -> String {
        lock(&*self.lib.open(file).unwrap()).file().unwrap().text().unwrap().into_iter().find(|t| t.text.contains(text)).unwrap().id
    }
    fn link(&self, file: &str, number: &str, source: &str, cell: &str, auto: bool) {
        let id = self.id_of(file, number);
        let text = self.texts(file).into_iter().find(|t| t.contains(number)).unwrap();
        let start = text[..text.find(number).unwrap()].chars().count();
        self.lib
            .attach(
                &self.me,
                file,
                &NewLink { source: source.into(), cell: cell.into(), as_shown: false, auto },
                &Place { target: id, start, length: number.chars().count() },
            )
            .unwrap();
    }
    fn open_items(&self, file: &str) -> Vec<(String, i64, String)> {
        self.lib
            .suggestions(Some(file), "open")
            .unwrap()
            .into_iter()
            .flat_map(|s| s.items.into_iter().filter(|i| i.state == "open").map(move |i| (s.id.clone(), i.n, i.diff[0].after.clone())))
            .collect()
    }
}

fn suggested(o: Outcome) -> String {
    match o {
        Outcome::Suggested { change, .. } => change,
        Outcome::Saved { .. } => panic!("saved instead of suggested"),
    }
}
fn saved(o: Outcome) -> i64 {
    match o {
        Outcome::Saved { revision, .. } => revision,
        Outcome::Suggested { .. } => panic!("suggested instead of saved"),
    }
}

#[test]
fn parts_of_a_suggestion_are_decided_one_by_one() {
    let d = desk();
    let f = d.doc("Notes", &["First.", "Second.", "Third."]);
    let ids: Vec<String> = ["First", "Second", "Third"].iter().map(|t| d.id_of(&f, t)).collect();
    let assistant = d.lib.assistant("Helper").unwrap();
    let change = suggested(
        d.edit(
            &assistant,
            &f,
            json!([
                {"op": "set_text", "block": ids[0], "text": "First, better."},
                {"op": "insert_paragraph", "after": ids[1], "paragraph": {"text": "New one."}},
                {"op": "set_text", "block": ids[2], "text": "Third, changed."}
            ]),
        )
        .unwrap(),
    );
    assert_eq!(d.texts(&f), ["First.", "Second.", "Third."]);
    assert_eq!(d.lib.decide(&assistant, &change, &[0], &[]).unwrap_err().code, "invalid");
    // The third paragraph changes while the suggestion waits.
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": ids[2], "text": "Third, by hand."}])).unwrap());
    let left = d.lib.decide(&d.me, &change, &[1, 2], &[0]).unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].1.contains("changed since"), "{left:?}");
    assert_eq!(d.texts(&f), ["First.", "Second.", "New one.", "Third, by hand."]);
    let s = d.lib.suggestion(&change).unwrap();
    assert_eq!(
        (s.state.as_str(), s.items.iter().map(|i| i.state.as_str()).collect::<Vec<_>>()),
        ("accepted", vec!["declined", "accepted", "stale"])
    );
    assert!(d.lib.decide(&d.me, &change, &[0], &[]).is_err());
}

#[test]
fn a_part_can_not_be_accepted_without_what_it_needs() {
    let d = desk();
    let f = d.new_file(Kind::Pptx, "Talk", json!([]));
    let change = suggested(
        d.lib.edit(&d.me, &f, Edit { ops: ops(json!([{"op": "add_slide", "layout": "Title and content"}, {"op": "set_shape_text", "slide": "257", "shape": "2", "paragraphs": [{"text": "Second slide"}]}, {"op": "set_notes", "slide": "256", "text": "Say hello"}])), suggest: true, ..Edit::default() })
            .unwrap(),
    );
    let left = d.lib.decide(&d.me, &change, &[1], &[]).unwrap();
    assert!(left[0].1.contains("first"), "{left:?}");
    // The number the new slide was expected to get is taken in the meantime.
    saved(
        d.edit(
            &d.me,
            &f,
            json!([{"op": "add_slide"}, {"op": "set_shape_text", "slide": "257", "shape": "2", "paragraphs": [{"text": "Mine"}]}]),
        )
        .unwrap(),
    );
    assert!(d.lib.decide(&d.me, &change, &[0, 1], &[]).unwrap().is_empty());
    let t = d.texts(&f);
    assert!(t.contains(&"Mine".into()) && t.contains(&"Second slide".into()), "{t:?}");
    // Declining what something depends on declines that too.
    let change = suggested(d.lib.edit(&d.me, &f, Edit { ops: ops(json!([{"op": "add_slide"}, {"op": "set_shape_text", "slide": "259", "shape": "2", "paragraphs": [{"text": "Gone"}]}])), suggest: true, ..Edit::default() }).unwrap());
    d.lib.decide(&d.me, &change, &[], &[0]).unwrap();
    assert_eq!(d.lib.suggestion(&change).unwrap().state, "declined");
}

#[test]
fn waiting_suggestions_follow_their_cells() {
    let d = desk();
    let f = d.book(&[("A2", "Rent"), ("B2", "10"), ("B3", "20"), ("B4", "=SUM(B2:B3)")]);
    let change = suggested(d.lib.edit(&d.me, &f, Edit { ops: ops(json!([{"op": "set_cells", "sheet": "Budget", "cells": [{"cell": "B3", "value": "25"}, {"cell": "C4", "value": "=B4*2"}]}])), suggest: true, ..Edit::default() }).unwrap());
    let comment = d.lib.comment(&d.me, &f, None, "Budget!B3", "", "Check this").unwrap();
    saved(d.edit(&d.me, &f, json!([{"op": "edit_lines", "sheet": "Budget", "axis": "rows", "action": "insert", "at": 2, "count": 2}, {"op": "rename_sheet", "sheet": "Budget", "name": "Plan"}])).unwrap());
    assert!(d.lib.decide(&d.me, &change, &[0, 1], &[]).unwrap().is_empty());
    assert_eq!((d.cell(&f, "B5"), d.cell(&f, "C6"), d.cell(&f, "B6")), ("25".into(), "=B6*2".into(), "=SUM(B4:B5)".into()));
    let c = d.lib.comments(&f).unwrap();
    assert_eq!((c[0]["id"].as_str(), c[0]["target"].as_str()), (Some(comment.as_str()), Some("Plan!B5")));
}

#[test]
fn a_changed_cell_reaches_every_linked_number() {
    let d = desk();
    let b = d.book(&[("A2", "Rent"), ("B2", "1200"), ("A3", "Food"), ("B3", "300"), ("A4", "Total"), ("B4", "=B2+B3")]);
    let report = d.doc("Report", &["The total is $1,500 a month.", "Rent is $1.2 thousand of that."]);
    let letter = d.doc("Letter", &["We pay a total of $1,500 each month."]);
    let auto = d.doc("Sheet", &["Total now: 1500"]);
    d.link(&report, "$1,500", &b, "Budget!B4", false);
    d.link(&auto, "1500", &b, "Budget!B4", true);
    assert!(d.open_items(&report).is_empty());
    saved(d.set(&d.me, &b, "B2", "1350").unwrap());
    // One is offered, one is done at once, and the copy typed by hand is pointed out.
    let open = d.open_items(&report);
    assert_eq!(open.len(), 1);
    assert!(open[0].2.contains("$1,650"), "{open:?}");
    assert_eq!(d.texts(&auto), ["Total now: 1650"]);
    let n = d.lib.numbers(None).unwrap();
    let stale: Vec<_> = n["mentions"].as_array().unwrap().iter().filter(|m| m["file"]["id"] == letter.as_str()).collect();
    assert_eq!((stale.len(), stale[0]["text"].as_str(), stale[0]["cell"].as_str()), (1, Some("$1,500"), Some("Budget!B4")));
    // A second change replaces the waiting one, and changing back leaves nothing to do.
    saved(d.set(&d.me, &b, "B2", "1400").unwrap());
    let open = d.open_items(&report);
    assert!(open.len() == 1 && open[0].2.contains("$1,700"), "{open:?}");
    d.lib.decide(&d.me, &open[0].0, &[open[0].1], &[]).unwrap();
    assert_eq!(d.texts(&report)[0], "The total is $1,700 a month.");
    saved(d.set(&d.me, &b, "B2", "1500").unwrap());
    saved(d.set(&d.me, &b, "B2", "1400").unwrap());
    assert!(d.open_items(&report).is_empty());
    // Links follow the cell when rows move.
    saved(
        d.edit(&d.me, &b, json!([{"op": "edit_lines", "sheet": "Budget", "axis": "rows", "action": "insert", "at": 1, "count": 1}]))
            .unwrap(),
    );
    assert!(d.open_items(&report).is_empty());
    saved(d.set(&d.me, &b, "B3", "1000").unwrap());
    assert!(d.open_items(&report)[0].2.contains("$1,300"));
}

#[test]
fn numbers_already_in_the_text_are_found_and_linked() {
    let d = desk();
    let b = d.book(&[("A2", "Tickets sold"), ("B2", "482"), ("A3", "Income"), ("B3", "6266")]);
    let r = d.doc("Play", &["We sold 482 tickets in 2026.", "Income was $6,266."]);
    let m = d.lib.matches(&r, &b).unwrap();
    let found: Vec<_> = m.iter().map(|m| (m.text.as_str(), m.cell.as_str())).collect();
    assert_eq!(found, [("482", "Budget!B2"), ("$6,266", "Budget!B3")]);
    let l = NewLink { source: b.clone(), cell: m[1].cell.clone(), as_shown: false, auto: false };
    d.lib.attach(&d.me, &r, &l, &Place { target: m[1].target.clone(), start: m[1].start, length: m[1].length }).unwrap();
    assert_eq!(d.lib.matches(&r, &b).unwrap().len(), 1);
    // A copy of the file has links of its own.
    let copy = d.lib.copy_to(&d.me, &r, None, &d.folder.join("Copy.docx")).unwrap();
    saved(d.set(&d.me, &b, "B3", "6300").unwrap());
    assert_eq!((d.open_items(&r).len(), d.open_items(&copy).len()), (1, 1));
}

#[test]
fn versions_can_be_compared_and_restored() {
    let d = desk();
    let f = d.book(&[("B2", "10")]);
    saved(d.set(&d.me, &f, "B2", "20").unwrap());
    let c = d.lib.compare(&f, 2).unwrap();
    assert_eq!((c.len(), c[0].before.as_str(), c[0].after.as_str()), (1, "10", "20"));
    d.lib.restore(&d.me, &f, 1).unwrap();
    assert_eq!(d.cell(&f, "B2"), "10");
    let h = d.lib.history(&f).unwrap();
    assert!(serde_json::to_string(&h).unwrap().contains("Went back to version 1"));
    // Reopened from disk it is the same.
    d.lib.close(&f);
    assert_eq!(d.cell(&f, "B2"), "10");
}

#[test]
fn tampering_with_files_or_history_is_noticed() {
    let d = desk();
    let f = d.book(&[("B2", "10")]);
    saved(d.set(&d.me, &f, "B2", "20").unwrap());
    let (entries, files) = d.lib.verify().unwrap().unwrap();
    assert!(entries == 2 && files == 1);
    let old: String = one(&d.lib.db(), "SELECT detail FROM record WHERE action = 'edited'", [], |r| r.get(0)).unwrap().unwrap();
    d.lib.db().execute("UPDATE record SET detail = replace(detail, '20', '21') WHERE action = 'edited'", []).unwrap();
    assert!(d.lib.verify().unwrap().unwrap_err().contains("was changed after it was written"));
    d.lib.db().execute("UPDATE record SET detail = ?1 WHERE action = 'edited'", [old]).unwrap();
    assert!(d.lib.verify().unwrap().is_ok());
    // Pointing the file at other contents doesn't pass either.
    d.lib.db().execute("UPDATE revisions SET manifest = (SELECT manifest FROM revisions WHERE number = 1) WHERE number = 2", []).unwrap();
    assert!(d.lib.verify().unwrap().unwrap_err().contains("Budget"));
}

#[test]
fn text_formats_come_in_and_go_out() {
    let d = desk();
    let pkg = crate::export::import("list.csv", "\u{feff}Name,Points\nAnn,12\n\"Ben, Jr\",=1+1\n".as_bytes()).unwrap();
    let f = File::open(pkg).unwrap();
    let csv = crate::export::save_as(&f, "csv", 0).unwrap();
    assert!(csv.starts_with("Name,Points\r\nAnn,12\r\n\"Ben, Jr\","), "{csv}");
    let doc = d.new_file(Kind::Docx, "Notes", json!([{"op": "insert_paragraph", "paragraph": {"text": "Plan", "style": "Heading1"}}, {"op": "insert_paragraph", "paragraph": {"inlines": [{"type": "text", "text": "Buy "}, {"type": "text", "text": "flour", "bold": true}]}}, {"op": "insert_paragraph", "paragraph": {"text": "one", "list": {"num": "number"}}}, {"op": "insert_paragraph", "paragraph": {"text": "two", "list": {"num": "number"}}}, {"op": "insert_table", "rows": [["A", "B"], ["1", "2"]]}]));
    let md = crate::export::save_as(&File::open(d.lib.at_revision(&doc, 1).unwrap()).unwrap(), "md", 0).unwrap();
    assert_eq!(md, "# Plan\n\nBuy **flour**\n\n1. one\n2. two\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n");
    let txt = crate::export::import("a.txt", b"One\nTwo").unwrap();
    assert_eq!(File::open(txt).unwrap().text().unwrap().len(), 2);
    assert!(crate::export::import("old.doc", b"\xd0\xcf").unwrap_err().message.contains("older .doc format"));
    assert!(crate::export::import("fake.docx", b"not a zip").is_err());
    assert!(crate::export::import("photo.png", b"x").unwrap_err().message.contains("can't open"));
    crate::export::import("b.csv", b"1;2").unwrap();
}

#[test]
fn undo_steps_back_and_forward() {
    let d = desk();
    let f = d.doc("Notes", &["One.", "Two."]);
    let (a, b) = (d.id_of(&f, "One"), d.id_of(&f, "Two"));
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": a, "text": "One, changed."}])).unwrap());
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": b, "text": "Two, changed."}])).unwrap());
    d.lib.undo(&d.me, &f, false).unwrap();
    d.lib.undo(&d.me, &f, false).unwrap();
    assert_eq!(d.texts(&f), ["One.", "Two."]);
    assert!(d.lib.undo(&d.me, &f, false).unwrap_err().message.contains("nothing to undo"));
    d.lib.undo(&d.me, &f, true).unwrap();
    assert_eq!(d.texts(&f), ["One, changed.", "Two."]);
}

fn put(path: &Path, text: &str) {
    let made = ops(json!([{"op": "insert_paragraph", "paragraph": {"text": text}}]));
    std::fs::write(path, crate::templates::apply(blank(Kind::Docx).unwrap(), &made).unwrap().write().unwrap()).unwrap();
}
fn on_disk(path: &Path) -> Vec<String> {
    File::open(talo_engine::Package::read(&std::fs::read(path).unwrap()).unwrap())
        .unwrap()
        .text()
        .unwrap()
        .into_iter()
        .map(|t| t.text)
        .collect()
}
fn names(folder: &Path) -> Vec<String> {
    let mut n: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    n.sort();
    n
}

#[test]
fn edits_reach_the_file_on_disk_and_nothing_else_is_left_behind() {
    let d = desk();
    let f = d.doc("Notes", &["One."]);
    let path = d.lib.path_of(&f).unwrap();
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": d.id_of(&f, "One"), "text": "Two."}])).unwrap());
    assert_eq!(on_disk(&path), ["One."]);
    assert!(d.lib.info(&f).unwrap().unsaved);
    d.lib.flush(&f).unwrap();
    assert_eq!(on_disk(&path), ["Two."]);
    assert!(!d.lib.info(&f).unwrap().unsaved);
    assert_eq!(names(&d.folder), ["Notes.docx"]);
    // Opening it again finds the same file with its history.
    assert_eq!(d.lib.open_path(&d.me, &path).unwrap(), f);
    assert_eq!(d.lib.history(&f).unwrap().len(), 2);
}

#[test]
fn changes_by_other_programs_are_taken_in() {
    let d = desk();
    std::fs::create_dir_all(&d.folder).unwrap();
    let path = d.folder.join("Essay.docx");
    put(&path, "First.");
    let f = d.lib.open_path(&d.me, &path).unwrap();
    assert_eq!(d.texts(&f), ["First."]);
    put(&path, "Second, from Word.");
    assert!(d.lib.sync(&f).unwrap());
    assert_eq!(d.texts(&f), ["Second, from Word."]);
    assert!(!d.lib.sync(&f).unwrap());
    // Both sides changed: neither is lost, and the file on disk stays as the other program left it.
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": d.id_of(&f, "Second"), "text": "Mine."}])).unwrap());
    put(&path, "Third, from Word.");
    d.lib.flush(&f).unwrap();
    assert_eq!((d.texts(&f), on_disk(&path)), (vec!["Third, from Word.".to_string()], vec!["Third, from Word.".to_string()]));
    let texts: Vec<_> = d
        .lib
        .history(&f)
        .unwrap()
        .iter()
        .map(|v| File::open(d.lib.at_revision(&f, v["number"].as_i64().unwrap()).unwrap()).unwrap().text().unwrap()[0].text.clone())
        .collect();
    assert_eq!(texts, ["Third, from Word.", "Mine.", "Second, from Word.", "First."]);
    // A file that no longer opens is reported, and what TALO has is kept.
    std::fs::write(&path, b"broken").unwrap();
    assert_eq!(d.lib.sync(&f).unwrap_err().code, "unsupported");
    assert_eq!(d.texts(&f), ["Third, from Word."]);
}

#[test]
fn moved_and_missing_files_are_followed_or_explained() {
    let d = desk();
    let f = d.doc("Notes", &["One."]);
    let path = d.lib.path_of(&f).unwrap();
    d.lib.rename(&d.me, &f, "Better: name?").unwrap();
    assert_eq!(names(&d.folder), ["Better name.docx"]);
    assert_eq!(d.lib.info(&f).unwrap().name, "Better name");
    let other = d.doc("Other", &["x"]);
    assert!(d.lib.rename(&d.me, &other, "Better name").unwrap_err().message.contains("already a file"));
    assert!(d.lib.rename(&d.me, &f, "  ").is_err());
    // Renamed in the file manager while an edit waits.
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": d.id_of(&f, "One"), "text": "Two."}])).unwrap());
    std::fs::rename(d.folder.join("Better name.docx"), &path).unwrap();
    d.lib.flush(&f).unwrap();
    assert_eq!((d.lib.path_of(&f).unwrap(), on_disk(&path)), (path.clone(), vec!["Two.".to_string()]));
    // Moved to another folder and opened there.
    let far = d.folder.join("Far");
    std::fs::create_dir(&far).unwrap();
    std::fs::rename(&path, far.join("Notes.docx")).unwrap();
    assert_eq!(d.lib.open_path(&d.me, &far.join("Notes.docx")).unwrap(), f);
    // Deleted: the edit stays in TALO and the person is told.
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": d.id_of(&f, "Two"), "text": "Three."}])).unwrap());
    std::fs::remove_file(far.join("Notes.docx")).unwrap();
    d.lib.flush(&f).unwrap();
    let info = d.lib.info(&f).unwrap();
    assert!(info.gone && info.unsaved && info.problem.unwrap().contains("moved or deleted"));
    let copy = d.lib.copy_to(&d.me, &f, None, &d.folder.join("Rescued.docx")).unwrap();
    assert_eq!(d.texts(&copy), ["Three."]);
}

#[cfg(unix)]
#[test]
fn a_read_only_file_is_never_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let d = desk();
    let f = d.doc("Notes", &["One."]);
    let path = d.lib.path_of(&f).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    saved(d.edit(&d.me, &f, json!([{"op": "set_text", "block": d.id_of(&f, "One"), "text": "Two."}])).unwrap());
    d.lib.flush(&f).unwrap();
    assert!(d.lib.info(&f).unwrap().problem.unwrap().contains("read-only"));
    assert_eq!((on_disk(&path), d.texts(&f)), (vec!["One.".to_string()], vec!["Two.".to_string()]));
    // Once it can be written again, the edit arrives and the permissions stay as they were.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    d.lib.flush(&f).unwrap();
    assert_eq!(on_disk(&path), ["Two."]);
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
}

#[test]
fn an_assistant_in_its_own_process_works_on_the_same_files() {
    let d = desk();
    let b = d.book(&[("A2", "Total"), ("B2", "1500")]);
    let r = d.doc("Report", &["The total is $1,500."]);
    d.link(&r, "$1,500", &b, "Budget!B2", false);
    // A second library on the same folder stands in for the assistant's process.
    let theirs = Library::open_in(&d.dir.path().join("library")).unwrap();
    let helper = theirs.assistant("Helper").unwrap();
    let before = d.lib.others().unwrap();
    let edit = json!({"file": b, "title": "Raise the total", "edits": [{"op": "set_cells", "sheet": "Budget", "cells": [{"cell": "B2", "value": "1600"}]}]});
    assert!(crate::tools::call(&theirs, &helper, "edit_file", edit.clone()).unwrap().contains("suggestion"));
    assert_ne!(d.lib.others().unwrap(), before);
    assert_eq!(d.cell(&b, "B2"), "1500");
    let s = d.lib.suggestions(Some(&b), "open").unwrap();
    assert_eq!((s.len(), s[0].via.as_deref(), s[0].title.as_str()), (1, Some("Helper"), "Raise the total"));
    // With direct editing allowed, this window sees the new version and the link follows.
    d.lib.set("assistants", "edit").unwrap();
    let helper = theirs.assistant("Helper").unwrap();
    assert!(crate::tools::call(&theirs, &helper, "edit_file", edit).unwrap().contains("Saved"));
    theirs.flush_all().unwrap();
    assert_eq!(d.cell(&b, "B2"), "1600");
    assert!(d.open_items(&r)[0].2.contains("$1,600"));
    saved(d.set(&d.me, &b, "B2", "1700").unwrap());
    assert!(d.lib.undo(&d.me, &b, false).is_ok());
    // Opening other files needs a setting, and deciding is never theirs.
    std::fs::write(d.folder.join("list.csv"), "a,1").unwrap();
    let path = json!({"path": d.folder.join("list.csv")});
    assert!(crate::tools::call(&theirs, &helper, "open_file", path.clone()).unwrap_err().message.contains("settings"));
    d.lib.set("assistants_open", "true").unwrap();
    assert!(!d.lib.settings().unwrap().welcomed);
    d.lib.set("welcomed", "true").unwrap();
    assert!(d.lib.settings().unwrap().welcomed);
    crate::tools::call(&theirs, &helper, "open_file", path).unwrap();
    assert!(names(&d.folder).contains(&"list.xlsx".into()));
    assert!(d.lib.verify().unwrap().is_ok());
}

#[test]
fn files_are_found_by_name_and_by_what_they_say() {
    let d = desk();
    let f = d.doc("Recipe", &["Knead the dough for ten minutes."]);
    assert_eq!(d.lib.search("doug", None, 10).unwrap().len(), 1);
    assert_eq!(d.lib.search("recip", None, 10).unwrap()[0]["name"], "Recipe");
    // Marks that mean something to the search engine are just text here.
    assert!(d.lib.search("\"dough* OR (", None, 10).is_ok());
    d.lib.unlist(&f).unwrap();
    assert!(d.lib.search("dough", None, 10).unwrap().is_empty() && d.lib.list().unwrap().is_empty());
    d.lib.open_path(&d.me, &d.lib.path_of(&f).unwrap()).unwrap();
    assert_eq!(d.lib.list().unwrap().len(), 1);
}

#[test]
fn old_versions_can_be_cleared_without_losing_named_ones() {
    let d = desk();
    let f = d.book(&[("B2", "1")]);
    for n in 2..6 {
        saved(d.set(&d.me, &f, "B2", &n.to_string()).unwrap());
    }
    d.lib.label(&f, 1, "Before the holidays").unwrap();
    d.lib.db().execute("UPDATE revisions SET at = at - 40 * 86400000", []).unwrap();
    d.lib.forget_before(30).unwrap();
    let kept: Vec<_> = d.lib.history(&f).unwrap().iter().map(|v| v["number"].as_i64().unwrap()).collect();
    assert_eq!(kept, [5, 1]);
    assert_eq!(d.cell(&f, "B2"), "5");
    assert!(d.lib.verify().unwrap().is_ok());
}

#[test]
fn a_window_can_do_its_work_through_commands() {
    let d = desk();
    let ask = |name: &str, a: Value| handle(&d.lib, name, &a).unwrap_or_else(|e| panic!("{name}: {e}"));
    let id = ask("new", json!({"kind": "xlsx"}));
    let first = ask("open", json!({"id": id}));
    assert_eq!((first["file"]["name"].as_str(), first["revision"].as_i64()), (Some("Untitled spreadsheet"), Some(1)));
    let edit = |cell: &str, value: &str, revision: i64| {
        ask(
            "edit",
            json!({"id": id, "revision": revision, "sheet": 0, "ops": [{"op": "set_cells", "sheet": "Sheet1", "cells": [{"cell": cell, "value": value}]}]}),
        )
    };
    edit("A1", "2", 1);
    let after = edit("A2", "=A1*3", 2);
    // Only the cell that changed is sent back.
    assert_eq!(
        (after["revision"].as_i64(), after["sheet"]["partial"].as_bool(), after["sheet"]["view"]["cells"].as_array().unwrap().len()),
        (Some(3), Some(true), 1)
    );
    assert_eq!(after["sheet"]["view"]["cells"][0][4], "6");
    assert_eq!(ask("undo", json!({"id": id, "revision": 3, "sheet": 0}))["sheet"]["removed"], json!([[2, 1]]));
    let tried =
        ask("try", json!({"id": id, "sheet": 0, "ops": [{"op": "set_cells", "sheet": "Sheet1", "cells": [{"cell": "A1", "value": "9"}]}]}));
    assert_eq!((tried["view"]["sheet"]["view"]["cells"][0][4].as_str(), d.cell(id.as_str().unwrap(), "A1")), (Some("9"), "2".into()));
    let doc = ask("new", json!({"template": "essay"}));
    assert!(ask("open", json!({"id": doc}))["view"]["blocks"].as_array().unwrap().len() > 3);
    ask("rename", json!({"id": doc, "name": "My essay"}));
    ask("export", json!({"id": doc, "format": "md", "to": d.folder.join("e.md")}));
    ask("export_record", json!({"to": d.folder.join("record.json")}));
    ask(
        "decide",
        json!({"id": match d.lib.edit(&d.lib.assistant("H").unwrap(), id.as_str().unwrap(), Edit { ops: ops(json!([{"op": "add_sheet", "name": "Two"}])), ..Edit::default() }).unwrap() { Outcome::Suggested { change, .. } => change, _ => panic!() }, "accept": [0], "decline": []}),
    );
    assert_eq!(ask("open", json!({"id": id}))["view"]["tabs"].as_array().unwrap().len(), 2);
    for (name, a) in [
        ("files", json!({})),
        ("templates", json!({})),
        ("template", json!({"id": "invoice"})),
        ("settings", json!({})),
        ("numbers", json!({})),
        ("suggestions", json!({"state": "all"})),
        ("record", json!({})),
        ("verify", json!({})),
        ("checks", json!({"id": id})),
        ("history", json!({"id": id})),
        ("compare", json!({"id": id, "number": ask("open", json!({"id": id}))["revision"]})),
        ("version", json!({"id": id, "number": 1})),
        ("comments", json!({"id": id})),
        ("search", json!({"query": "essay"})),
        ("save", json!({"id": id})),
        ("sheet", json!({"id": id, "sheet": 1})),
    ] {
        ask(name, a);
    }
    assert_eq!(handle(&d.lib, "nonsense", &json!({})).unwrap_err().code, "invalid");
    assert_eq!(names(&d.folder), ["My essay.docx", "Untitled spreadsheet.xlsx", "e.md", "record.json"]);
}

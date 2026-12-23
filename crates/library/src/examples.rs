//! Example files that show what TALO does: a bakery's accounts and a school experiment, each with
//! documents and slides whose numbers come from a spreadsheet.

use crate::changes::Edit;
use crate::error::{Fail, Result};
use crate::links::{NewLink, Place};
use crate::store::{Library, Who, lock};
use serde_json::{Value, json};
use std::path::PathBuf;
use talo_engine::ops::Op;
use talo_engine::{Kind, blank};

fn ops(v: Value) -> Result<Vec<Op>> {
    Ok(serde_json::from_value(v)?)
}

fn cells(sheet: &str, row: usize, rows: &[Vec<Value>]) -> Value {
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        for (j, v) in r.iter().enumerate() {
            let value = v.as_str().map_or_else(|| v.to_string(), Into::into);
            if !value.is_empty() {
                out.push(json!({"cell": talo_engine::refs::cell_name((row + i) as u32, j as u32 + 1), "value": value}));
            }
        }
    }
    json!({"op": "set_cells", "sheet": sheet, "cells": out})
}

fn paragraph(text: &str, style: Option<&str>) -> Value {
    json!({"op": "insert_paragraph", "paragraph": {"text": text, "style": style}})
}

struct Fill<'a> {
    lib: &'a Library,
    me: Who,
    folder: PathBuf,
}

impl Fill<'_> {
    fn file(&self, kind: Kind, name: &str, made: Value) -> Result<String> {
        self.lib.create(
            &self.me,
            &self.lib.new_path(&self.folder, name, kind.as_str())?,
            crate::templates::apply(blank(kind)?, &ops(made)?)?,
            json!({}),
        )
    }

    /// Finds the id of the text that contains some words.
    fn text(&self, file: &str, words: &str) -> Result<(String, String)> {
        let texts = lock(&*self.lib.open(file)?).file()?.text()?;
        texts
            .into_iter()
            .find(|t| t.text.contains(words))
            .map(|t| (t.id, t.text))
            .ok_or_else(|| Fail::missing(format!("The sample file does not say \u{201c}{words}\u{201d}")))
    }

    fn link(&self, file: &str, words: &str, number: &str, source: &str, cell: &str) -> Result<()> {
        let (target, text) = self.text(file, words)?;
        let from = text.find(words).unwrap_or(0) + words.find(number).unwrap_or(0);
        let at = Place { target, start: text[..from].chars().count(), length: number.chars().count() };
        self.lib.attach(&self.me, file, &NewLink { source: source.into(), cell: cell.into(), as_shown: false, auto: false }, &at).map(drop)
    }
}

/// Makes the example files in a folder of their own and returns the id of the report to open first.
pub fn fill(lib: &Library) -> Result<String> {
    let folder = PathBuf::from(lib.settings()?.folder).join("Examples");
    let f = Fill { lib, me: lib.me(), folder };

    // The bakery
    let months = [
        ("Jan", [18420, 6210, 1150, 8190, 9400, 3150]),
        ("Feb", [17980, 6480, 980, 8020, 9400, 3150]),
        ("Mar", [19870, 7120, 1640, 8890, 9400, 3050]),
        ("Apr", [21340, 7350, 2210, 9420, 10150, 2980]),
        ("May", [22110, 7810, 2890, 9870, 10150, 2900]),
        ("Jun", [21560, 8240, 3120, 9990, 10150, 2860]),
        ("Jul", [20480, 8410, 3340, 9760, 10150, 2860]),
        ("Aug", [19230, 8030, 3180, 9310, 10150, 2880]),
        ("Sep", [22870, 8960, 2740, 10420, 10600, 2940]),
    ];
    let mut rows = vec![
        ["Month", "Shop", "Caf\u{e9}s", "Markets", "Sales", "Ingredients", "Wages", "Rent and energy", "Costs", "Left over"]
            .map(|h| json!(h))
            .to_vec(),
    ];
    for (i, (m, v)) in months.iter().enumerate() {
        let r = i + 2;
        rows.push(vec![
            json!(m),
            json!(v[0]),
            json!(v[1]),
            json!(v[2]),
            json!(format!("=SUM(B{r}:D{r})")),
            json!(v[3]),
            json!(v[4]),
            json!(v[5]),
            json!(format!("=SUM(F{r}:H{r})")),
            json!(format!("=E{r}-I{r}")),
        ]);
    }
    rows.push(std::iter::once(json!("Total")).chain("BCDEFGHIJ".chars().map(|c| json!(format!("=SUM({c}2:{c}10)")))).collect());
    let summary = [
        ["January to September", "", ""],
        ["", "Amount", "Share of sales"],
        ["Total sales", "=Months!E11", ""],
        ["Shop", "=Months!B11", "=B4/B3"],
        ["Caf\u{e9}s", "=Months!C11", "=B5/B3"],
        ["Markets", "=Months!D11", "=B6/B3"],
        ["Total costs", "=Months!I11", "=B7/B3"],
        ["Ingredients", "=Months!F11", "=B8/B3"],
        ["Wages", "=Months!G11", "=B9/B3"],
        ["Rent and energy", "=Months!H11", "=B10/B3"],
        ["Left over", "=B3-B7", "=B11/B3"],
        ["Best month for sales", "=INDEX(Months!A2:A10,MATCH(MAX(Months!E2:E10),Months!E2:E10,0))", "=MAX(Months!E2:E10)"],
    ]
    .map(|r| r.map(|c| json!(c)).to_vec());
    let head = json!({"bold": true, "color": "FFFFFF", "fill": "1F7A5C"});
    let accounts = f.file(
        Kind::Xlsx,
        "Sales and costs 2026",
        json!([
            {"op": "rename_sheet", "sheet": "Sheet1", "name": "Summary"},
            {"op": "add_sheet", "name": "Months"},
            cells("Months", 1, &rows),
            cells("Summary", 1, &summary),
            {"op": "format_cells", "sheet": "Months", "range": "A1:J1", "format": head},
            {"op": "format_cells", "sheet": "Months", "range": "B1:J1", "format": {"align": "right"}},
            {"op": "format_cells", "sheet": "Months", "range": "B2:J11", "format": {"number_format": "#,##0"}},
            {"op": "format_cells", "sheet": "Months", "range": "A11:J11", "format": {"bold": true, "border": "top"}},
            {"op": "size_lines", "sheet": "Months", "axis": "columns", "from": 1, "to": 1, "size": 62},
            {"op": "size_lines", "sheet": "Months", "axis": "columns", "from": 2, "to": 10, "size": 82},
            {"op": "size_lines", "sheet": "Months", "axis": "columns", "from": 8, "to": 8, "size": 112},
            {"op": "freeze", "sheet": "Months", "rows": 1, "columns": 1},
            {"op": "add_rule", "sheet": "Months", "range": "E2:E10", "rule": {"when": "top", "values": ["1"], "fill": "CFE9DD", "bold": true}},
            {"op": "add_rule", "sheet": "Months", "range": "J2:J10", "rule": {"when": "bars", "colors": ["8CCBB2"]}},
            {"op": "add_chart", "sheet": "Months", "kind": "column", "range": "A1:D10", "title": "Sales by month", "at": "B14"},
            {"op": "format_cells", "sheet": "Summary", "range": "A1:C1", "format": {"bold": true, "size": 16}},
            {"op": "format_cells", "sheet": "Summary", "range": "A2:C2", "format": head},
            {"op": "format_cells", "sheet": "Summary", "range": "B2:C12", "format": {"align": "right"}},
            {"op": "format_cells", "sheet": "Summary", "range": "B3:B11", "format": {"number_format": "#,##0"}},
            {"op": "format_cells", "sheet": "Summary", "range": "C3:C11", "format": {"number_format": "0.0%"}},
            {"op": "format_cells", "sheet": "Summary", "range": "C12:C12", "format": {"number_format": "#,##0"}},
            {"op": "format_cells", "sheet": "Summary", "range": "A3:C3", "format": {"bold": true}},
            {"op": "format_cells", "sheet": "Summary", "range": "A7:C7", "format": {"bold": true, "border": "top"}},
            {"op": "format_cells", "sheet": "Summary", "range": "A11:C11", "format": {"bold": true, "border": "top", "fill": "E3F1EB"}},
            {"op": "size_lines", "sheet": "Summary", "axis": "columns", "from": 1, "to": 1, "size": 210},
            {"op": "size_lines", "sheet": "Summary", "axis": "columns", "from": 2, "to": 3, "size": 110},
            {"op": "add_chart", "sheet": "Summary", "kind": "pie", "range": "A8:B10", "title": "Where the money goes", "at": "E2"}
        ]),
    )?;
    let report = f.file(
        Kind::Docx,
        "Report for the bank",
        json!([
            paragraph("Northside Bakery: the first nine months", Some("Title")),
            {"op": "insert_paragraph", "paragraph": {"inlines": [{"type": "text", "text": "Prepared by Maya Lindqvist for Harbour Savings Bank, October 2026", "color": "5B6472"}]}},
            paragraph("In short", Some("Heading1")),
            paragraph("Sales from January to September came to $273,720. After ingredients, wages, rent and energy we had $73,530 left over, which is 26.9% of sales. We are asking for a loan of $45,000 to replace the main oven, which is now nineteen years old.", None),
            paragraph("Where sales came from", Some("Heading1")),
            paragraph("The shop is still the largest part of the business at $183,860. Supplying caf\u{e9}s brought in $68,610 and has grown almost every month since January. Weekend markets added $21,250, most of it between May and August.", None),
            {"op": "insert_table", "rows": [["Source", "Sales", "Share"], ["Shop", "$183,860", "67%"], ["Caf\u{e9}s", "$68,610", "25%"], ["Markets", "$21,250", "8%"]]},
            paragraph("What it cost", Some("Heading1")),
            paragraph("Wages were our biggest cost at $89,550, because we took on a second baker in April. Ingredients came to $83,870. We have a fixed price for flour until March, so we expect that share to stay where it is.", None),
            paragraph("What the new oven changes", Some("Heading1")),
            {"op": "insert_paragraph", "paragraph": {"text": "It bakes 40% more bread per hour, so one person can do the early shift", "list": {"num": "bullet"}}},
            {"op": "insert_paragraph", "paragraph": {"text": "It uses about a third less energy than the old one", "list": {"num": "bullet"}}},
            {"op": "insert_paragraph", "paragraph": {"text": "It lets us say yes to the two caf\u{e9}s now on our waiting list", "list": {"num": "bullet"}}},
            paragraph("Paying it back", Some("Heading1")),
            paragraph("We would like to pay the loan back over five years. At the current rate that comes to roughly $900 a month, which is a small part of what the business has left over in a normal month.", None)
        ]),
    )?;
    let lines = [0, 1, 2].map(|i| json!({"shape": "3", "paragraph": i, "effect": "fade"}));
    let slides = f.file(
        Kind::Pptx,
        "Team meeting, October",
        json!([
            {"op": "set_shape_text", "slide": "256", "shape": "2", "paragraphs": [{"text": "How the year is going"}]},
            {"op": "set_shape_text", "slide": "256", "shape": "3", "paragraphs": [{"text": "Team meeting, 12 October 2026"}]},
            {"op": "add_slide", "layout": "Title only"},
            {"op": "set_shape_text", "slide": "257", "shape": "2", "paragraphs": [{"text": "We sold $273,720 of bread and cake"}]},
            {"op": "add_slide_chart", "slide": "257", "kind": "column", "title": "Sales by month", "labels": months.iter().map(|m| m.0).collect::<Vec<_>>(), "series": [{"name": "Sales", "values": months.iter().map(|m| m.1[0] + m.1[1] + m.1[2]).collect::<Vec<_>>()}], "x": 60, "y": 130, "w": 840, "h": 350},
            {"op": "set_notes", "slide": "257", "text": "September was the best month so far. Thank everyone for the Saturday shifts."},
            {"op": "add_slide", "layout": "Title and content"},
            {"op": "set_shape_text", "slide": "258", "shape": "2", "paragraphs": [{"text": "What we kept: 26.9% of sales"}]},
            {"op": "set_shape_text", "slide": "258", "shape": "3", "paragraphs": [{"text": "$73,530 is left after all costs"}, {"text": "Caf\u{e9}s are growing fastest"}, {"text": "Energy costs are down since the new windows"}]},
            {"op": "add_slide", "layout": "Title only"},
            {"op": "set_shape_text", "slide": "259", "shape": "2", "paragraphs": [{"text": "Next steps"}]},
            {"op": "add_table", "slide": "259", "rows": [["What", "Who", "By"], ["Send the report to the bank", "Maya", "16 October"], ["Get a second quote for the oven", "Sam", "23 October"], ["Plan the December markets", "Priya", "1 November"]], "x": 60, "y": 140, "w": 840, "h": 200},
            {"op": "set_transition", "transition": {"effect": "push", "from": "right", "seconds": 0.6}},
            {"op": "set_animations", "slide": "257", "steps": [{"shape": "3", "effect": "wipe", "from": "bottom", "seconds": 0.8}]},
            {"op": "set_animations", "slide": "258", "steps": lines}
        ]),
    )?;
    f.file(
        Kind::Docx,
        "Letter to the landlord",
        json!([
            {"op": "insert_paragraph", "paragraph": {"text": "Northside Bakery\n14 Mill Lane", "align": "right"}},
            {"op": "insert_paragraph", "paragraph": {"text": "9 October 2026", "align": "right"}},
            paragraph("Dear Mr Halvorsen,", None),
            paragraph("Our lease runs out in June, and we would like to renew it for five years.", None),
            paragraph("The business is doing well. Our total sales from January to September came to $273,720, and we employ six people from the neighbourhood. We are also about to replace the main oven, which means some work on the wiring in the back room.", None),
            paragraph("Could we meet in the first week of November to talk about the terms?", None),
            paragraph("Yours sincerely,", None),
            paragraph("Maya Lindqvist", None)
        ]),
    )?;
    for (words, number, cell) in [
        ("came to $273,720.", "$273,720", "Summary!B3"),
        ("we had $73,530 left", "$73,530", "Summary!B11"),
        ("which is 26.9% of", "26.9%", "Summary!C11"),
        ("business at $183,860", "$183,860", "Summary!B4"),
        ("brought in $68,610 and", "$68,610", "Summary!B5"),
        ("markets added $21,250", "$21,250", "Summary!B6"),
        ("cost at $89,550", "$89,550", "Summary!B9"),
        ("came to $83,870", "$83,870", "Summary!B8"),
    ] {
        f.link(&report, words, number, &accounts, cell)?;
    }
    f.link(&slides, "We sold $273,720", "$273,720", &accounts, "Summary!B3")?;
    f.link(&slides, "kept: 26.9%", "26.9%", &accounts, "Summary!C11")?;
    f.link(&slides, "$73,530 is left", "$73,530", &accounts, "Summary!B11")?;

    // School
    let people = [
        (312, 291),
        (287, 280),
        (341, 309),
        (298, 295),
        (325, 301),
        (276, 279),
        (334, 312),
        (305, 288),
        (319, 296),
        (293, 284),
        (347, 318),
        (301, 293),
    ];
    let mut rows = vec![["Person", "Before (ms)", "After (ms)", "Difference"].map(|h| json!(h)).to_vec()];
    rows.extend(
        people
            .iter()
            .enumerate()
            .map(|(i, (a, b))| vec![json!(format!("Person {}", i + 1)), json!(a), json!(b), json!(format!("=C{0}-B{0}", i + 2))]),
    );
    rows.push(["Average", "=AVERAGE(B2:B13)", "=AVERAGE(C2:C13)", "=AVERAGE(D2:D13)"].map(|c| json!(c)).to_vec());
    rows.push(["Spread (SD)", "=STDEV.S(B2:B13)", "=STDEV.S(C2:C13)", "=STDEV.S(D2:D13)"].map(|c| json!(c)).to_vec());
    let results = f.file(
        Kind::Xlsx,
        "Reaction times",
        json!([
            {"op": "rename_sheet", "sheet": "Sheet1", "name": "Results"},
            cells("Results", 1, &rows),
            {"op": "format_cells", "sheet": "Results", "range": "A1:D1", "format": head},
            {"op": "format_cells", "sheet": "Results", "range": "B1:D1", "format": {"align": "right"}},
            {"op": "format_cells", "sheet": "Results", "range": "B14:D15", "format": {"number_format": "0.0", "bold": true}},
            {"op": "format_cells", "sheet": "Results", "range": "A14:D14", "format": {"border": "top", "bold": true}},
            {"op": "format_cells", "sheet": "Results", "range": "A15:A15", "format": {"bold": true}},
            {"op": "size_lines", "sheet": "Results", "axis": "columns", "from": 1, "to": 4, "size": 96},
            {"op": "freeze", "sheet": "Results", "rows": 1, "columns": 0},
            {"op": "add_chart", "sheet": "Results", "kind": "column", "range": "A1:C13", "title": "Reaction time before and after coffee", "at": "F2"}
        ]),
    )?;
    let essay = f.file(
        Kind::Docx,
        "Does coffee speed up reactions?",
        json!([
            paragraph("Does coffee speed up reactions?", Some("Title")),
            {"op": "insert_paragraph", "paragraph": {"inlines": [{"type": "text", "text": "Biology report, Maya Lindqvist, class 11B", "color": "5B6472"}]}},
            paragraph("Question", Some("Heading1")),
            paragraph("Many people say that coffee makes them quicker. I wanted to find out if a single cup changes how fast people press a button when a light turns on.", None),
            paragraph("What I did", Some("Heading1")),
            {"op": "insert_paragraph", "paragraph": {"text": "Twelve people pressed a button ten times when a light came on, and I noted their average time", "list": {"num": "number"}}},
            {"op": "insert_paragraph", "paragraph": {"text": "Each person drank one cup of coffee and waited thirty minutes", "list": {"num": "number"}}},
            {"op": "insert_paragraph", "paragraph": {"text": "They did the test again in the same room", "list": {"num": "number"}}},
            paragraph("Results", Some("Heading1")),
            paragraph("Before coffee, the average reaction time was 311.5 ms. After coffee it was 295.5 ms. That is a difference of 16.0 ms. Eleven of the twelve people were quicker the second time.", None),
            paragraph("What it means", Some("Heading1")),
            paragraph("The results fit the idea that coffee makes people react faster, but they don\u{2019}t prove it. Everyone did the test with coffee second, so they may simply have got better with practice. If I did it again, half the group would drink decaf without knowing it.", None)
        ]),
    )?;
    f.link(&essay, "time was 311.5 ms", "311.5", &results, "Results!B14")?;
    f.link(&essay, "it was 295.5 ms", "295.5", &results, "Results!C14")?;

    // Something to look at right away: a comment, a suggestion, and a number that changed.
    let helper = Who { via: Some("Example assistant".into()), direct: false, ..f.me.clone() };
    let (oven, _) = f.text(&report, "a third less energy")?;
    lib.comment(
        &f.me,
        &report,
        None,
        &oven,
        "about a third less energy",
        "Attach the page from the second quote that says this. The bank will ask.",
    )?;
    let (short, _) = f.text(&report, "In short")?;
    let (rate, _) = f.text(&report, "roughly $900 a month")?;
    let (wages, _) = f.text(&report, "one person can do")?;
    let edits = json!([
        {"op": "set_text", "block": short, "text": "Summary"},
        {"op": "set_text", "block": rate, "text": "We would like to pay the loan back over five years. At the current rate that comes to about $900 a month. In an average month we have about $8,000 left over."},
        {"op": "set_text", "block": wages, "text": "It bakes 40% more bread per hour, so one baker can run the early shift alone"}
    ]);
    lib.edit(
        &helper,
        &report,
        Edit {
            ops: ops(edits)?,
            title: "Make the repayment part clearer".into(),
            note: "The bank will look for what is left over next to what we pay back.".into(),
            suggest: true,
        },
    )?;
    let (practice, _) = f.text(&essay, "decaf without knowing")?;
    let edits = json!([{"op": "set_text", "block": practice, "text": "The results fit the idea that coffee makes people react faster, but they don\u{2019}t prove it. Everyone did the test with coffee second, so practice alone could explain the difference. To check, half the group could drink decaf without knowing it."}]);
    lib.edit(&helper, &essay, Edit { ops: ops(edits)?, title: "Tighten the conclusion".into(), note: String::new(), suggest: true })?;
    lib.edit(
        &f.me,
        &accounts,
        Edit { ops: ops(json!([{"op": "set_cells", "sheet": "Months", "cells": [{"cell": "C10", "value": "9310"}]}]))?, ..Edit::default() },
    )?;
    lib.flush_all()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_have_something_to_review_everywhere() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open_in(&dir.path().join("library")).unwrap();
        lib.set("folder", dir.path().join("files").to_str().unwrap()).unwrap();
        fill(&lib).unwrap();
        let open = lib.suggestions(None, "open").unwrap();
        let found: Vec<_> = open.iter().map(|s| (s.file_name.as_str(), s.reason.as_str(), s.items.len())).collect();
        assert!(found.contains(&("Report for the bank", "link", 4)), "{found:?}");
        assert!(found.contains(&("Team meeting, October", "link", 3)), "{found:?}");
        assert!(found.contains(&("Report for the bank", "", 3)), "{found:?}");
        let n = lib.numbers(None).unwrap();
        let stale = n["mentions"].as_array().unwrap();
        assert!(
            stale.iter().any(|m| m["file"]["name"] == "Letter to the landlord" && m["text"] == "$273,720" && m["sure"] == true),
            "{stale:#?}"
        );
        for f in lib.list().unwrap() {
            assert!(!f.gone && !f.unsaved, "{f:?}");
            let wrong: Vec<_> = lib
                .check(&f.id)
                .unwrap()
                .into_iter()
                .filter(|i| i["level"] == "error" && !i["message"].as_str().unwrap().contains("is behind"))
                .collect();
            assert!(wrong.is_empty(), "{}: {wrong:?}", f.name);
        }
        assert!(lib.verify().unwrap().is_ok());
    }
}

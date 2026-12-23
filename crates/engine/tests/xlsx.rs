#![allow(clippy::unwrap_used, clippy::panic)]

use talo_engine::ops::Op;
use talo_engine::xlsx::{self, Book, Value};
use talo_engine::{Error, Package};

fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v).unwrap()
}
fn board() -> Package {
    xlsx::prepare(Package::read(include_bytes!("fixtures/board.xlsx")).unwrap()).unwrap()
}
fn num(b: &Book, sheet: usize, r: u32, c: u32) -> f64 {
    match b.value(sheet, r, c).unwrap() {
        Value::Number(n) => n,
        v => panic!("{v:?} at {r},{c}"),
    }
}
/// Saves, reads the bytes back and opens the result, as a user would.
fn reopen(b: Book) -> Book {
    let bytes = b.finish().unwrap().write().unwrap();
    Book::open(Package::read(&bytes).unwrap()).unwrap()
}
fn set(b: &mut Book, sheet: &str, cell: &str, value: &str) -> Vec<talo_engine::ops::Change> {
    b.apply(&op(serde_json::json!({"op":"set_cells","sheet":sheet,"cells":[{"cell":cell,"value":value}]}))).unwrap()
}

#[test]
fn results_missing_from_the_file_are_worked_out_on_import() {
    let b = Book::open(board()).unwrap();
    assert_eq!(num(&b, 0, 6, 4), 5600.75);
    assert_eq!(b.shown(0, 6, 4).unwrap(), "5,600.75");
    assert_eq!(b.shown(0, 2, 5).unwrap(), "45.5%");
    assert_eq!(b.shown(0, 8, 2).unwrap(), "30 Sep 2026");
    assert_eq!(b.input(0, 8, 2).unwrap(), "2026-09-30");
    assert_eq!(b.input(0, 6, 4).unwrap(), "=SUM(D2:D4)");
    assert_eq!(num(&b, 1, 2, 2), 11201.5);
    assert_eq!(b.label(0, 2, 3), "North, Q2");
    let v = b.view(0).unwrap();
    assert_eq!(v.freeze, (1, 1));
    assert_eq!(v.merges, ["A10:C10"]);
    assert_eq!(v.lists[0].options, ["Open", "Closed"]);
    assert_eq!(v.charts[0].chart.title, "Revenue by region");
    assert_eq!(v.charts[0].chart.series[1].values[0], Some(1350.5));
    assert!(v.unsolved.is_empty());
    let look = &b.looks().unwrap()[v.cells[0].2 as usize];
    assert_eq!((look.bold, look.fill.as_deref()), (true, Some("1F4E79")));
}

#[test]
fn an_edit_recalculates_other_sheets_and_leaves_other_parts_alone() {
    let before = board();
    let mut b = Book::open(before.clone()).unwrap();
    let c = set(&mut b, "Revenue", "B2", "2200");
    assert_eq!((c[0].before.as_str(), c[0].after.as_str(), c[0].place.as_str()), ("1200", "2200", "Revenue B2: North, Q1"));
    let after = b.finish().unwrap();
    for (name, data) in before.parts() {
        if !["xl/workbook.xml", "xl/worksheets/sheet1.xml", "xl/worksheets/sheet2.xml"].contains(&name.as_str()) {
            assert_eq!(after.get(name), Some(data), "{name} changed");
        }
    }
    let b = Book::open(after).unwrap();
    assert_eq!((num(&b, 0, 6, 4), num(&b, 1, 2, 2), num(&b, 1, 3, 2)), (6600.75, 13201.5, 6600.75));
}

#[test]
fn typed_values_are_understood() {
    let mut b = Book::open(xlsx::prepare(xlsx::blank().unwrap()).unwrap()).unwrap();
    for (cell, value, shown, input) in [
        ("A1", "12.5%", "12.50%", "12.5%"),
        ("A2", "$1,250.40", "$1,250.40", "1250.4"),
        ("A3", "'007", "007", "'007"),
        ("A4", "true", "TRUE", "TRUE"),
        ("A5", "=1/0", "#DIV/0!", "=1/0"),
        ("A6", "Net <sales> & \"more\"", "Net <sales> & \"more\"", "Net <sales> & \"more\""),
        ("A7", "=UPPER(A6)&\" \"&TEXT(A2,\"0\")", "NET <SALES> & \"MORE\" 1250", "=UPPER(A6)&\" \"&TEXT(A2,\"0\")"),
        ("A8", "2026-03-15", "2026-03-15", "2026-03-15"),
        ("A9", "0.1", "0.1", "0.1"),
        ("A10", "=A9*3", "0.3", "=A9*3"),
        ("A11", "-4", "-4", "-4"),
    ] {
        set(&mut b, "Sheet1", cell, value);
        let row = cell[1..].parse().unwrap();
        assert_eq!((b.shown(0, row, 1).unwrap().as_str(), b.input(0, row, 1).unwrap().as_str()), (shown, input), "{cell}");
    }
    let b = reopen(b);
    assert_eq!(b.input(0, 7, 1).unwrap(), "=UPPER(A6)&\" \"&TEXT(A2,\"0\")");
    assert_eq!(b.shown(0, 6, 1).unwrap(), "Net <sales> & \"more\"");
}

#[test]
fn what_the_formula_bar_shows_can_be_typed_back_unchanged() {
    let b = Book::open(board()).unwrap();
    let mut again = Book::open(board()).unwrap();
    for (r, c, ..) in b.filled(0).unwrap() {
        let input = b.input(0, r, c).unwrap();
        let cell = talo_engine::refs::cell_name(r, c);
        assert!(set(&mut again, "Revenue", &cell, &input).is_empty(), "{cell} {input}");
    }
    for (r, c, v, shown, _) in b.filled(0).unwrap() {
        assert_eq!(again.shown(0, r, c).unwrap(), shown, "{r},{c} {v:?}");
    }
}

#[test]
fn stale_and_broken_edits_are_refused() {
    let mut b = Book::open(board()).unwrap();
    let stale = b.apply(&op(serde_json::json!({"op":"set_cells","sheet":"Revenue","cells":[{"cell":"B2","base":"999","value":"1"}]})));
    assert!(matches!(stale, Err(Error::Conflict { .. })));
    assert!(matches!(
        b.apply(&op(serde_json::json!({"op":"set_cells","sheet":"Revenue","cells":[{"cell":"B2","value":"=SUM(1,"}]}))),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(b.apply(&op(serde_json::json!({"op":"set_cells","sheet":"Nowhere","cells":[]}))), Err(Error::NotFound(_))));
    assert!(matches!(b.apply(&op(serde_json::json!({"op":"delete_sheet","sheet":"Revenue"}))), Err(Error::Unsupported(_))));
    assert_eq!(num(&b, 0, 2, 2), 1200.0);
}

#[test]
fn formulas_with_missing_values_are_refused() {
    let mut b = Book::open(board()).unwrap();
    let mut put = |v: &str| b.apply(&op(serde_json::json!({"op":"set_cells","sheet":"Revenue","cells":[{"cell":"H9","value":v}]})));
    assert!(matches!(put("=SUBSTITUTE(A1)"), Err(Error::Invalid(m)) if m.contains("too few")));
    assert!(matches!(put("=ROUND(1,2,3)"), Err(Error::Invalid(_))));
    assert!(put("=ROUND(1.234,2)").is_ok());
    assert_eq!(b.input(0, 9, 8).unwrap(), "=ROUND(1.234,2)");
}

#[test]
fn a_selection_adds_up() {
    let b = Book::open(board()).unwrap();
    let t = b.totals(0, "D2:E4").unwrap();
    assert_eq!(t.numbers, 6);
    // Each end looks the way it does in its own cell.
    assert!(t.low.ends_with('%') && !t.high.ends_with('%'), "{} {}", t.low, t.high);
}

#[test]
fn a_series_carries_on() {
    let mut b = Book::open(board()).unwrap();
    let mut fill = |first: &[&str]| {
        for (i, v) in first.iter().enumerate() {
            set(&mut b, "Notes", &format!("H{}", i + 1), v);
        }
        b.apply(&op(
            serde_json::json!({"op":"copy_cells","sheet":"Notes","from":format!("H1:H{}", first.len()),"to":"H1:H4","series":true}),
        ))
        .unwrap();
        let out: Vec<_> = (1..=4).map(|r| b.input(1, r, 8).unwrap()).collect();
        b.apply(&op(serde_json::json!({"op":"format_cells","sheet":"Notes","range":"H1:H4","format":{"clear":true}}))).unwrap();
        out
    };
    assert_eq!(fill(&["Sat"]), ["Sat", "Sun", "Mon", "Tue"]);
    assert_eq!(fill(&["JAN", "MAR"]), ["JAN", "MAR", "MAY", "JUL"]);
    assert_eq!(fill(&["Week 1"]), ["Week 1", "Week 2", "Week 3", "Week 4"]);
    assert_eq!(fill(&["A-008"]), ["A-008", "A-009", "A-010", "A-011"]);
    assert_eq!(fill(&["7"]), ["7", "7", "7", "7"]);
    assert_eq!(fill(&["2026-01-30"]), ["2026-01-30", "2026-01-31", "2026-02-01", "2026-02-02"]);
    assert_eq!(fill(&["one", "two"]), ["one", "two", "one", "two"]);
}

#[test]
fn inserting_and_deleting_rows_moves_everything_that_points_at_them() {
    let mut b = Book::open(board()).unwrap();
    b.apply(&op(serde_json::json!({"op":"edit_lines","sheet":"Revenue","axis":"rows","action":"insert","at":3,"count":2}))).unwrap();
    set(&mut b, "Revenue", "B3", "1000");
    let mut b = reopen(b);
    assert_eq!(b.input(0, 8, 2).unwrap(), "=SUM(B2:B6)");
    assert_eq!(b.input(0, 5, 5).unwrap(), "=D5/$D$8");
    assert_eq!(num(&b, 0, 8, 2), 3640.0);
    assert_eq!(b.input(1, 2, 2).unwrap(), "=Revenue!D8*2");
    assert_eq!(num(&b, 1, 3, 2), 5600.75);
    let v = b.view(0).unwrap();
    assert_eq!(v.merges, ["A12:C12"]);
    assert_eq!(v.lists[0].ranges, ["B14"]);
    assert_eq!(v.charts[0].chart.series[0].values, [Some(1200.0), Some(1000.0), None, Some(800.0), Some(640.0)]);
    b.apply(&op(serde_json::json!({"op":"edit_lines","sheet":"Revenue","axis":"rows","action":"delete","at":3,"count":2}))).unwrap();
    assert_eq!(b.input(0, 6, 2).unwrap(), "=SUM(B2:B4)");
    b.apply(&op(serde_json::json!({"op":"edit_lines","sheet":"Revenue","axis":"columns","action":"delete","at":2,"count":1}))).unwrap();
    assert_eq!(b.input(0, 2, 3).unwrap(), "=SUM(B2:B2)");
    assert_eq!(b.input(1, 3, 2).unwrap(), "=GrandTotal");
    assert_eq!(num(&b, 1, 3, 2), 2960.75);
    // The note on A2 and the table on the second sheet.
    b.apply(&op(serde_json::json!({"op":"edit_lines","sheet":"Notes","axis":"rows","action":"insert","at":1,"count":1}))).unwrap();
    assert!(b.apply(&op(serde_json::json!({"op":"edit_lines","sheet":"Notes","axis":"rows","action":"delete","at":2,"count":1}))).is_err());
    let pkg = b.finish().unwrap();
    let part =
        |p: &str| pkg.parts().filter(|(n, _)| n.contains(p)).map(|(_, d)| String::from_utf8_lossy(d).to_string()).collect::<String>();
    assert!(part("tables/table").contains("ref=\"A2:B4\""));
    assert!(part("comment").contains("ref=\"A3\""));
    assert!(part("mmentsDrawing").to_lowercase().contains("<x:row>2</x:row>") || part(".vml").to_lowercase().contains("<x:row>2</x:row>"));
}

#[test]
fn sheets_can_be_added_renamed_moved_and_deleted() {
    let mut b = Book::open(board()).unwrap();
    b.apply(&op(serde_json::json!({"op":"rename_sheet","sheet":"Revenue","name":"Revenue 2026"}))).unwrap();
    b.apply(&op(serde_json::json!({"op":"add_sheet","name":"Scratch"}))).unwrap();
    set(&mut b, "Scratch", "A1", "='Revenue 2026'!D6");
    b.apply(&op(serde_json::json!({"op":"move_sheet","sheet":"Scratch","to":0}))).unwrap();
    let mut b = reopen(b);
    assert_eq!(b.tabs().iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Scratch", "Revenue 2026", "Notes"]);
    assert_eq!((num(&b, 0, 1, 1), b.input(2, 2, 2).unwrap().as_str()), (5600.75, "='Revenue 2026'!D6*2"));
    assert_eq!(b.view(1).unwrap().charts[0].chart.series[0].name, "Q1");
    b.apply(&op(serde_json::json!({"op":"delete_sheet","sheet":"Scratch"}))).unwrap();
    let b = reopen(b);
    assert_eq!(b.tabs().len(), 2);
    assert_eq!(num(&b, 1, 3, 2), 5600.75);
}

#[test]
fn formatting_sorting_filling_and_copying() {
    let mut b = Book::open(board()).unwrap();
    b.apply(&op(serde_json::json!({"op":"format_cells","sheet":"Revenue","range":"B2:C4","format":{"bold":true,"fill":"FFF2CC","number_format":"$#,##0","border":"outside"}}))).unwrap();
    assert_eq!(b.shown(0, 2, 3).unwrap(), "$1,351");
    b.apply(&op(serde_json::json!({"op":"sort_range","sheet":"Revenue","range":"A1:E4","column":"C","descending":false,"header":true})))
        .unwrap();
    assert_eq!(
        (b.shown(0, 2, 1).unwrap().as_str(), b.input(0, 2, 4).unwrap().as_str(), num(&b, 0, 2, 4)),
        ("East", "=SUM(B2:C2)", 1340.25)
    );
    assert_eq!(b.input(0, 2, 5).unwrap(), "=D2/$D$6");
    b.apply(&op(serde_json::json!({"op":"copy_cells","sheet":"Revenue","from":"D2:D2","to":"D2:D5"}))).unwrap();
    assert_eq!(b.input(0, 5, 4).unwrap(), "=SUM(B5:C5)");
    set(&mut b, "Notes", "D1", "1");
    set(&mut b, "Notes", "D2", "3");
    b.apply(&op(serde_json::json!({"op":"copy_cells","sheet":"Notes","from":"D1:D2","to":"D1:D6","series":true}))).unwrap();
    assert_eq!((3..=6).map(|r| num(&b, 1, r, 4)).collect::<Vec<_>>(), [5.0, 7.0, 9.0, 11.0]);
    b.apply(&op(serde_json::json!({"op":"copy_cells","sheet":"Revenue","from":"D2:E3","to_sheet":"Notes","to":"F1","what":"values"})))
        .unwrap();
    assert_eq!(b.input(1, 1, 6).unwrap(), "1340.25");
    let look = b.looks().unwrap();
    let v = b.view(0).unwrap();
    let cell = v.cells.iter().find(|c| (c.0, c.1) == (2, 3)).unwrap();
    let l = &look[cell.2 as usize];
    assert!(l.bold && l.fill.as_deref() == Some("FFF2CC") && l.borders.is_some());
}

#[test]
fn merges_sizes_freezes_and_charts() {
    let mut b = Book::open(board()).unwrap();
    for o in [
        serde_json::json!({"op":"merge_cells","sheet":"Revenue","range":"A12:C13","merge":true}),
        serde_json::json!({"op":"merge_cells","sheet":"Revenue","range":"A10:C10","merge":false}),
        serde_json::json!({"op":"size_lines","sheet":"Revenue","axis":"columns","from":2,"to":3,"size":140}),
        serde_json::json!({"op":"size_lines","sheet":"Revenue","axis":"rows","from":1,"to":1,"size":40}),
        serde_json::json!({"op":"freeze","sheet":"Revenue","rows":2,"columns":0}),
        serde_json::json!({"op":"add_chart","sheet":"Revenue","kind":"line","range":"A1:C4","title":"Trend & more","at":"G20"}),
    ] {
        b.apply(&op(o)).unwrap();
    }
    let mut b = reopen(b);
    let v = b.view(0).unwrap();
    assert_eq!((v.merges, v.freeze), (vec!["A12:C13".to_string()], (2, 0)));
    assert!(v.widths.contains(&(2, 3, 140.0)) && v.widths.iter().any(|w| w.0 == 1 && w.2 > 100.0));
    assert!(v.heights.contains(&(1, 40.0)));
    let c = &v.charts[1];
    assert_eq!((c.chart.title.as_str(), c.chart.labels.len(), c.chart.series.len(), c.anchor.from.0), ("Trend & more", 3, 2, 7));
    let id = c.id.clone();
    b.apply(&op(serde_json::json!({"op":"move_chart","sheet":"Revenue","chart":id,"at":"H30","width":600,"height":300}))).unwrap();
    assert_eq!(b.view(0).unwrap().charts[1].anchor.size, Some((600.0, 300.0)));
    b.apply(&op(serde_json::json!({"op":"delete_chart","sheet":"Revenue","chart":id}))).unwrap();
    assert_eq!(b.view(0).unwrap().charts.len(), 1);
}

#[test]
fn formulas_that_fill_several_cells() {
    let mut b = Book::open(board()).unwrap();
    set(&mut b, "Notes", "D1", "=SORT(Revenue!B2:B4)");
    assert_eq!((1..=3).map(|r| num(&b, 1, r, 4)).collect::<Vec<_>>(), [640.0, 800.0, 1200.0]);
    set(&mut b, "Revenue", "B4", "5000");
    let b = reopen(b);
    assert_eq!((1..=3).map(|r| num(&b, 1, r, 4)).collect::<Vec<_>>(), [800.0, 1200.0, 5000.0]);
    let pkg = b.finish().unwrap();
    assert!(pkg.has("xl/metadata.xml"));
    let sheet = String::from_utf8_lossy(pkg.get("xl/worksheets/sheet2.xml").unwrap()).to_string();
    assert!(sheet.contains("_xlfn._xlws.SORT") && sheet.contains("cm=\"1\""), "{sheet}");
}

#[test]
fn functions_talo_lacks_keep_their_saved_results() {
    let mut pkg = board();
    let sheet = String::from_utf8_lossy(pkg.get("xl/worksheets/sheet2.xml").unwrap()).replace(
        "</row></sheetData>",
        "</row><row r=\"9\"><c r=\"A9\"><f>CUBEVALUE(\"x\",\"y\")</f><v>42</v></c><c r=\"B9\"><f>A9*2</f><v>84</v></c></row></sheetData>",
    );
    assert!(sheet.contains("CUBEVALUE"));
    pkg.set("xl/worksheets/sheet2.xml", sheet.into_bytes());
    let mut b = Book::open(xlsx::prepare(pkg).unwrap()).unwrap();
    set(&mut b, "Revenue", "B2", "1");
    assert_eq!((num(&b, 1, 9, 1), num(&b, 1, 9, 2), num(&b, 1, 3, 2)), (42.0, 84.0, 4401.75));
    assert_eq!(b.view(1).unwrap().unsolved, ["A9"]);
}

#[test]
fn csv_files_open_as_workbooks_and_cannot_carry_formulas() {
    let b = Book::open(xlsx::from_csv("Name;Amount\n\"Smith; Jones\";12,5\nX;=1+1\n\"two\nlines\";-3\n").unwrap()).unwrap();
    assert_eq!(b.shown(0, 2, 1).unwrap(), "Smith; Jones");
    assert_eq!(b.value(0, 3, 2).unwrap(), Value::Text("=1+1".into()));
    assert_eq!((b.shown(0, 4, 1).unwrap().as_str(), num(&b, 0, 4, 2)), ("two\nlines", -3.0));
}

#[test]
fn common_mistakes_are_pointed_out() {
    let mut b = Book::open(board()).unwrap();
    set(&mut b, "Revenue", "D3", "1710");
    set(&mut b, "Revenue", "C3", "'910");
    set(&mut b, "Notes", "D4", "=1/0");
    let found: Vec<(String, &str)> = talo_engine::checks::workbook(&b).unwrap().into_iter().map(|i| (i.target, i.level)).collect();
    assert_eq!(found, [("Revenue!C3".to_string(), "error"), ("Revenue!D3".into(), "error"), ("Notes!D4".into(), "error")]);
}

/// A sheet of orders: status, amount, due date.
fn orders() -> Book {
    let mut b = Book::open(xlsx::blank().unwrap()).unwrap();
    let rows = [
        ["Status", "Amount", "Due"],
        ["Open", "100", "2026-01-05"],
        ["Closed", "250", "2026-02-10"],
        ["Open", "50", "2026-02-20"],
        ["", "400", "2026-03-01"],
        ["Late", "-20", "2026-01-31"],
    ];
    let cells: Vec<_> = rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.iter().enumerate().map(move |(c, v)| serde_json::json!({"cell": format!("{}{}", ["A", "B", "C"][c], r + 1), "value": v}))
        })
        .collect();
    b.apply(&op(serde_json::json!({"op":"set_cells","sheet":"Sheet1","cells":cells}))).unwrap();
    b
}
fn hidden(b: &Book) -> Vec<u32> {
    b.view(0).unwrap().heights.iter().filter(|h| h.1 == 0.0).map(|h| h.0).collect()
}

#[test]
fn filters_hide_rows_and_follow_the_table() {
    let mut b = orders();
    // The dates found room by themselves.
    assert!(b.view(0).unwrap().widths.iter().any(|w| w.0 <= 3 && w.1 >= 3 && w.2 > 80.0));
    let run = |b: &mut Book, v: serde_json::Value| b.apply(&op(v));
    run(&mut b, serde_json::json!({"op":"set_filter","sheet":"Sheet1","range":"A1:C6"})).unwrap();
    run(&mut b, serde_json::json!({"op":"filter_column","sheet":"Sheet1","column":"A","show":["open", ""]})).unwrap();
    assert_eq!(hidden(&b), [3, 6]);
    // The status bar adds up what can be seen.
    assert_eq!(b.totals(0, "B2:B6").unwrap().sum, "550");
    // Sorting moves the rows, and the filter still hides the same ones.
    run(&mut b, serde_json::json!({"op":"sort_range","sheet":"Sheet1","range":"A1:C6","column":"B","header":true})).unwrap();
    assert_eq!((b.shown(0, 2, 1).unwrap().as_str(), hidden(&b)), ("Late", vec![2, 5]));
    // A column put in front moves the filter along with the column it is about.
    run(&mut b, serde_json::json!({"op":"edit_lines","sheet":"Sheet1","axis":"columns","action":"insert","at":1})).unwrap();
    let mut b = reopen(b);
    let f = b.view(0).unwrap().filter.unwrap();
    assert_eq!((f.range.as_str(), f.columns), ("B1:D6", vec![(2, Some(vec!["open".to_string(), String::new()]))]));
    let names = String::from_utf8(b.package().unwrap().get("xl/workbook.xml").unwrap().to_vec()).unwrap();
    assert!(names.contains("Sheet1!$B$1:$D$6"), "{names}");
    run(&mut b, serde_json::json!({"op":"set_filter","sheet":"Sheet1"})).unwrap();
    assert!(hidden(&b).is_empty() && b.view(0).unwrap().filter.is_none());
    assert!(!String::from_utf8(b.package().unwrap().get("xl/workbook.xml").unwrap().to_vec()).unwrap().contains("_FilterDatabase"));
}

#[test]
fn drop_down_lists_can_be_added_replaced_and_cut() {
    let mut b = orders();
    let mut run = |v: serde_json::Value| b.apply(&op(v));
    run(serde_json::json!({"op":"set_list","sheet":"Sheet1","range":"A2:A9","options":["Open","Closed","Open"," Late "]})).unwrap();
    run(serde_json::json!({"op":"set_list","sheet":"Sheet1","range":"A4:A5","from":"=B2:B3","open":true})).unwrap();
    assert!(run(serde_json::json!({"op":"set_list","sheet":"Sheet1","range":"A2","options":["1,5"]})).is_err());
    assert!(run(serde_json::json!({"op":"set_list","sheet":"Sheet1","range":"A2","from":"B2:C3"})).is_err());
    let mut b = reopen(b);
    let l = b.view(0).unwrap().lists;
    assert_eq!(
        (l[0].ranges.clone(), l[0].options.clone(), l[0].strict),
        (vec!["A2:A3".into(), "A6:A9".into()], vec!["Open".into(), "Closed".into(), "Late".into()], true)
    );
    assert_eq!(
        (l[1].options.clone(), l[1].from.as_deref(), l[1].strict),
        (vec!["100".to_string(), "250".into()], Some("$B$2:$B$3"), false)
    );
    b.apply(&op(serde_json::json!({"op":"set_list","sheet":"Sheet1","range":"A:A"}))).unwrap();
    assert!(b.view(0).unwrap().lists.is_empty());
}

#[test]
fn colour_rules_find_the_right_cells() {
    let mut b = orders();
    let mut add = |range: &str, rule: serde_json::Value| {
        b.apply(&op(serde_json::json!({"op":"add_rule","sheet":"Sheet1","range":range,"rule":rule}))).unwrap()
    };
    add("C2:C6", serde_json::json!({"when":"greater","values":["2026-02-15"],"fill":"FFC7CE"}));
    add("A2:C6", serde_json::json!({"when":"formula","values":["=$B2>=B$3"],"bold":true}));
    add("A2:A6", serde_json::json!({"when":"duplicate","color":"#9c0006"}));
    add("B2:B6", serde_json::json!({"when":"scale","colors":["FFFFFF","1F7A5C"]}));
    add("B2:B6", serde_json::json!({"when":"bars","colors":["7FB8A4"]}));
    let mut b = reopen(b);
    let v = b.view(0).unwrap();
    let at = |cell: (u32, u32)| v.paints.iter().find(|p| (p.0, p.1) == cell).map(|p| p.2.clone()).unwrap_or_default();
    assert_eq!([4, 5, 6].map(|r| at((r, 3)).fill.is_some()), [true, true, false]);
    assert_eq!([2, 3, 4, 5].map(|r| at((r, 1)).bold), [None, Some(true), None, Some(true)]);
    assert_eq!([2, 3, 4].map(|r| at((r, 1)).color), [Some("9C0006".into()), None, Some("9C0006".into())]);
    assert_eq!((at((5, 2)).fill.as_deref(), at((6, 2)).fill.as_deref()), (Some("1F7A5C"), Some("FFFFFF")));
    assert_eq!(at((6, 2)).bar.map(|b| b.0), Some(0.0));
    assert_eq!(v.rules.len(), 5);
    let last = v.rules.last().unwrap();
    assert_eq!((last.when, last.values.as_slice()), (Some(talo_engine::ops::When::Greater), &["2026-02-15".to_string()][..]));

    // Taking the first rows out of a rule leaves its formula right for the rest.
    b.apply(&op(serde_json::json!({"op":"delete_rules","sheet":"Sheet1","range":"A2:C3"}))).unwrap();
    let v = b.view(0).unwrap();
    let r = v.rules.iter().find(|r| r.when == Some(talo_engine::ops::When::Formula)).unwrap();
    assert_eq!((r.ranges.as_slice(), r.values.as_slice()), (&["A4:C6".to_string()][..], &["=$B4>=B$3".to_string()][..]));
    let gone = serde_json::json!({"op":"delete_rules","sheet":"Sheet1","rule":r.id});
    b.apply(&op(gone.clone())).unwrap();
    assert!(b.apply(&op(gone)).is_err());
    b.apply(&op(serde_json::json!({"op":"delete_rules","sheet":"Sheet1"}))).unwrap();
    assert!(b.view(0).unwrap().rules.is_empty());
}

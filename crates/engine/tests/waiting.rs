#![allow(clippy::unwrap_used, clippy::panic)]

use talo_engine::{File, Kind, blank, ops::Op, refs::Shift};

fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v).unwrap()
}
fn json(o: &Op) -> String {
    serde_json::to_string(o).unwrap()
}

/// Edits can wait for review while the sheet they are about moves underneath them.
#[test]
fn waiting_edits_follow_their_cells() {
    let down = Shift { rows: true, at: 3, count: 2 };
    let mut set = op(
        serde_json::json!({"op":"set_cells","sheet":"Data","cells":[{"cell":"B5","base":"=A5","value":"=SUM(B1:B4)"},{"cell":"B1","value":"1"}]}),
    );
    assert!(set.shift("Data", &down));
    let s = json(&set);
    assert!(s.contains("\"cell\":\"B7\",\"base\":\"=A7\",\"value\":\"=SUM(B1:B6)\"") && s.contains("\"cell\":\"B1\""), "{s}");
    set.rename_sheet("data", "Results");
    assert_eq!(set.sheet(), Some("Results"));
    let mut elsewhere = op(serde_json::json!({"op":"set_cells","sheet":"Notes","cells":[{"cell":"A5","value":"=Data!B5"}]}));
    assert!(elsewhere.shift("Data", &down));
    assert!(json(&elsewhere).contains("\"cell\":\"A5\",\"value\":\"=Data!B7\""));
    let gone = Shift { rows: true, at: 5, count: -1 };
    assert!(!op(serde_json::json!({"op":"format_cells","sheet":"Data","range":"A5:C5","format":{}})).shift("Data", &gone));
}

#[test]
fn an_edit_is_pinned_to_what_it_was_written_against() {
    let mut f = File::open(blank(Kind::Docx).unwrap()).unwrap();
    f.apply(&op(serde_json::json!({"op":"insert_paragraph","id":"00AA00AA","paragraph":{"text":"We raised $412 in May"}})), &|_| None)
        .unwrap();
    let mut edit = op(serde_json::json!({"op":"set_text","block":"00AA00AA","text":"We raised $500 in May"}));
    f.pin(&mut edit).unwrap();
    let link = f.link_op("00AA00AA", 10, 4, "f1", "$412").unwrap();
    f.apply(&link, &|_| None).unwrap();
    assert_eq!(f.figures(), [("f1".to_string(), "00AA00AA".to_string(), "$412".to_string())]);
    assert_eq!(f.text().unwrap().iter().find(|t| t.id == "00AA00AA").unwrap().text, "We raised $412 in May");
    let r = f.apply(&edit, &|_| None);
    assert!(matches!(r, Err(talo_engine::Error::Conflict { .. })), "{r:?}");
}

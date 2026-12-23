#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use talo_engine::ops::Op;
use talo_engine::pptx::{self, Deck, ShapeView};
use talo_engine::{Error, Package};

fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v).unwrap()
}
fn new() -> Deck {
    Deck::open(pptx::prepare(pptx::blank().unwrap()).unwrap()).unwrap()
}
fn reopen(d: Deck) -> Deck {
    let bytes = d.finish().unwrap().write().unwrap();
    Deck::open(Package::read(&bytes).unwrap()).unwrap()
}
fn text(s: &ShapeView) -> String {
    s.text
        .as_ref()
        .unwrap()
        .paragraphs
        .iter()
        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
fn plain(t: &str) -> serde_json::Value {
    serde_json::json!([{"text":t}])
}
/// Sets text the way the editor does: read the paragraphs, change them, send them back.
fn as_edit(s: &ShapeView) -> serde_json::Value {
    let ps = &s.text.as_ref().unwrap().paragraphs;
    serde_json::json!(
        ps.iter()
            .map(|p| serde_json::json!({"align":p.align,"level":p.level,"bullet":p.bullet.is_some(),"runs":p.runs}))
            .collect::<Vec<_>>()
    )
}

#[test]
fn a_new_deck_resolves_layout_master_and_theme() {
    let v = new().view();
    assert_eq!((v.width, v.height, v.slides.len(), v.layouts.len()), (960.0, 540.0, 1, 6));
    let s = &v.slides[0];
    assert_eq!((s.layout.as_str(), s.background.color.as_deref()), ("Title slide", Some("1D3557")));
    let title = s.shapes.iter().find(|x| x.placeholder.as_deref() == Some("ctrTitle")).unwrap();
    assert_eq!(
        (title.x, title.prompt.as_deref(), title.text.as_ref().unwrap().anchor.as_str()),
        (54.0, Some("Click to add title"), "bottom")
    );
    assert_eq!(title.text.as_ref().unwrap().paragraphs[0].size, 44.0);
    assert!(s.shapes.iter().any(|x| x.fixed && x.name == "Band"));
}

#[test]
fn text_edits_write_only_what_changed() {
    let mut d = new();
    let slide = d.view().slides[0].id.clone();
    d.apply(&op(serde_json::json!({"op":"set_shape_text","slide":slide,"shape":"2","paragraphs":plain("Volcanoes & <plates>")}))).unwrap();
    let v = d.view();
    let t = &v.slides[0].shapes.iter().find(|s| s.id == "2" && !s.fixed).unwrap();
    let r = &t.text.as_ref().unwrap().paragraphs[0].runs[0];
    // Plain text carries no size or weight of its own, so the layout's 44 points still apply.
    assert_eq!((r.size, r.font.as_deref(), v.slides[0].title.as_str()), (Some(44.0), Some("Calibri"), "Volcanoes & <plates>"));
    let hash = t.hash.clone();
    let same = as_edit(t);
    d.apply(&op(serde_json::json!({"op":"set_shape_text","slide":slide,"shape":"2","base":hash,"paragraphs":same}))).unwrap();
    let pkg = d.finish().unwrap();
    let xml = String::from_utf8_lossy(pkg.get("ppt/slides/slide1.xml").unwrap()).to_string();
    assert!(!xml.contains("sz=\"4400\"") && !xml.contains("typeface") && !xml.contains("algn=\"l\""), "{xml}");
    let mut d = Deck::open(pkg).unwrap();
    let stale = d.apply(&op(serde_json::json!({"op":"set_shape_text","slide":slide,"shape":"2","base":"0","paragraphs":[]})));
    assert!(matches!(stale, Err(Error::Conflict { .. })));
    let mixed = serde_json::json!([{"align":"center","runs":[{"text":"Volcanoes ","bold":true},{"text":"& plates","bold":true,"italic":true,"color":"C0392B","size":40.0,"link":"https://example.org/"}]},{"bullet":true,"runs":[{"text":"Second line"}]}]);
    d.apply(&op(serde_json::json!({"op":"set_shape_text","slide":slide,"shape":"2","paragraphs":mixed}))).unwrap();
    let d = reopen(d);
    let v = d.view();
    let p = &v.slides[0].shapes.iter().find(|s| s.id == "2" && !s.fixed).unwrap().text.as_ref().unwrap().paragraphs;
    let r = &p[0].runs[1];
    assert_eq!(
        (p[0].align.as_str(), r.italic, r.color.as_deref(), r.size, r.link.as_deref()),
        ("center", true, Some("C0392B"), Some(40.0), Some("https://example.org/"))
    );
    assert_eq!(p[1].bullet.as_deref(), Some("\u{2022}"));
    assert!(!p[0].runs[0].italic);
}

#[test]
fn slides_can_be_added_copied_moved_hidden_and_deleted() {
    let mut d = new();
    let first = d.view().slides[0].id.clone();
    let second = d.apply(&op(serde_json::json!({"op":"add_slide","layout":"Two columns"}))).unwrap()[0].target.clone();
    d.apply(&op(serde_json::json!({"op":"set_notes","slide":second,"text":"Mention the map\nThen the video"}))).unwrap();
    d.apply(&op(serde_json::json!({"op":"add_slide_chart","slide":second,"kind":"column","title":"Rainfall","labels":["Jan","Feb"],"series":[{"name":"mm","values":[12.5,null]}],"x":60,"y":130,"w":400,"h":300}))).unwrap();
    let copy = d.apply(&op(serde_json::json!({"op":"duplicate_slide","slide":second}))).unwrap()[0].target.clone();
    d.apply(&op(serde_json::json!({"op":"set_notes","slide":copy,"text":"Changed"}))).unwrap();
    d.apply(&op(serde_json::json!({"op":"move_slide","slide":copy,"to":0}))).unwrap();
    d.apply(&op(serde_json::json!({"op":"hide_slide","slide":first,"hidden":true}))).unwrap();
    let mut d = reopen(d);
    let v = d.view();
    assert_eq!(v.slides.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [&copy, &first, &second]);
    assert_eq!(
        (v.slides[0].notes.as_str(), v.slides[2].notes.as_str(), v.slides[1].hidden),
        ("Changed", "Mention the map\nThen the video", true)
    );
    let c = v.slides[0].shapes.iter().find_map(|s| s.chart.as_ref()).unwrap();
    assert_eq!((c.title.as_str(), c.labels.len(), c.series[0].values.clone()), ("Rainfall", 2, vec![Some(12.5), None]));
    d.apply(&op(serde_json::json!({"op":"delete_slide","slide":copy}))).unwrap();
    let pkg = d.finish().unwrap();
    assert!(!pkg.parts().any(|(n, _)| n == "ppt/slides/slide3.xml"));
    // Nothing may point at a part that is gone.
    for (name, _) in pkg.parts().filter(|(n, _)| !n.ends_with(".rels")) {
        for r in pkg.rels(name) {
            assert!(r.external || pkg.has(&r.target), "{name} -> {}", r.target);
        }
    }
}

#[test]
fn shapes_pictures_and_tables() {
    let mut d = new();
    let s = d.view().slides[0].id.clone();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    for o in [
        serde_json::json!({"op":"add_shape","slide":s,"kind":"roundRect","x":100,"y":100,"w":200,"h":80,"text":"Start"}),
        serde_json::json!({"op":"add_shape","slide":s,"kind":"arrow","x":300,"y":140,"w":80,"h":0}),
        serde_json::json!({"op":"add_picture","slide":s,"data":png,"x":10,"y":10,"w":50,"h":50,"alt":"A dot"}),
        serde_json::json!({"op":"add_table","slide":s,"rows":[["Plant","Height"],["Fern","12"]],"x":100,"y":250,"w":400,"h":80}),
    ] {
        d.apply(&op(o)).unwrap();
    }
    let v = d.view();
    let by = |k: &str| v.slides[0].shapes.iter().rfind(|x| x.kind == k && !x.fixed).unwrap().clone();
    let (shape, line, pic, table) = (by("shape"), by("line"), by("picture"), by("table"));
    assert_eq!((text(&shape).as_str(), shape.fill.color.as_deref(), shape.geometry.as_str()), ("Start", Some("1F5FAE"), "roundRect"));
    assert!(line.line.as_ref().unwrap().tail);
    assert_eq!(pic.alt, "A dot");
    let t = table.table.as_ref().unwrap();
    assert_eq!(
        (t.columns.clone(), t.rows[0].cells[0].text.paragraphs[0].runs[0].color.as_deref(), t.rows[0].cells[0].fill.color.as_deref()),
        (vec![200.0, 200.0], Some("FFFFFF"), Some("1F5FAE"))
    );
    for o in [
        serde_json::json!({"op":"move_shape","slide":s,"shape":shape.id,"x":120,"y":110,"w":220,"h":90,"rotation":15}),
        serde_json::json!({"op":"style_shape","slide":s,"shape":shape.id,"style":{"fill":"2E8B63","line":"1B2330","line_width":2,"anchor":"bottom","alt":"First step"}}),
        serde_json::json!({"op":"order_shape","slide":s,"shape":shape.id,"to":"front"}),
        serde_json::json!({"op":"set_shape_text","slide":s,"shape":table.id,"cell":[1,0],"paragraphs":plain("Tree fern")}),
        serde_json::json!({"op":"edit_table","block":format!("{s}/{}", table.id),"action":"insert_row","at":2}),
        serde_json::json!({"op":"edit_table","block":format!("{s}/{}", table.id),"action":"insert_column","at":1}),
        serde_json::json!({"op":"duplicate_shape","slide":s,"shape":shape.id}),
        serde_json::json!({"op":"delete_shape","slide":s,"shape":line.id}),
    ] {
        d.apply(&op(o)).unwrap();
    }
    let v = reopen(d).view();
    let find = |id: &str| v.slides[0].shapes.iter().find(|x| x.id == id && !x.fixed);
    let m = find(&shape.id).unwrap();
    assert_eq!((m.x, m.y, m.w, m.h, m.rotation), (120.0, 110.0, 220.0, 90.0, 15.0));
    assert_eq!((m.fill.color.as_deref(), m.line.as_ref().unwrap().width, m.alt.as_str()), (Some("2E8B63"), 2.0, "First step"));
    let t = find(&table.id).unwrap().table.as_ref().unwrap();
    assert_eq!((t.rows.len(), t.columns.len(), t.columns.iter().sum::<f64>().round()), (3, 3, 400.0));
    assert_eq!(t.rows[1].cells[0].text.paragraphs[0].runs[0].text, "Tree fern");
    assert!(find(&line.id).is_none());
    assert_eq!(text(v.slides[0].shapes.last().unwrap()), "Start");
}

#[test]
fn figures_can_be_linked_and_updated() {
    let mut d = new();
    let s = d.view().slides[0].id.clone();
    d.apply(&op(serde_json::json!({"op":"set_shape_text","slide":s,"shape":"2","paragraphs":[{"runs":[{"text":"We raised "},{"text":"$412","figure":"f1"},{"text":" this term"}]}]}))).unwrap();
    assert_eq!(d.figures(), [("f1".to_string(), format!("{s}/2"), "$412".to_string())]);
    let c = d.apply(&op(serde_json::json!({"op":"set_figure","figure":"f1","text":"$530"}))).unwrap();
    assert_eq!((c[0].before.as_str(), c[0].after.as_str(), c[0].place.as_str()), ("$412", "$530", "Slide 1, Title"));
    let d = reopen(d);
    assert_eq!(d.text()[0].text, "We raised $530 this term");
    let v = d.view();
    let link = d.link_op(&format!("{s}/2"), 15, 4, "f2", "TERM").unwrap();
    let mut again = Deck::open(d.finish().unwrap()).unwrap();
    again.apply(&link).unwrap();
    assert_eq!(again.text()[0].text, "We raised $530 TERM term");
    assert_eq!(again.figures().len(), 2);
    let t = v.slides[0].shapes.iter().find(|x| x.id == "2" && !x.fixed).unwrap();
    assert_eq!(t.text.as_ref().unwrap().paragraphs[0].runs[1].figure.as_deref(), Some("f1"));
}

#[test]
fn layout_problems_are_pointed_out() {
    let mut d = new();
    let s = d.view().slides[0].id.clone();
    let long = "This sentence is repeated until it cannot possibly fit. ".repeat(12);
    for o in [
        serde_json::json!({"op":"set_shape_text","slide":s,"shape":"2","paragraphs":plain("Our garden")}),
        serde_json::json!({"op":"add_shape","slide":s,"kind":"text","x":60,"y":20,"w":200,"h":40,"text":long}),
        serde_json::json!({"op":"add_shape","slide":s,"kind":"text","x":900,"y":400,"w":200,"h":40,"text":"Off"}),
        serde_json::json!({"op":"add_shape","slide":s,"kind":"text","x":60,"y":230,"w":300,"h":60,"text":"On top of the title"}),
    ] {
        d.apply(&op(o)).unwrap();
    }
    let found = talo_engine::checks::deck(&d.view());
    let has = |t: &str| found.iter().any(|i| i.message.contains(t));
    assert!(has("more text here than fits") && has("outside the slide") && has("overlaps"), "{found:?}");
    assert_eq!(talo_engine::checks::deck(&new().view()).len(), 1, "an empty deck only lacks a title");
}

#[test]
fn lists_fitting_and_proportions() {
    let mut d = new();
    let layout = d.view().layouts.iter().find(|l| l.name == "Title and content").unwrap().id.clone();
    let slide = d.apply(&op(json!({"op": "add_slide", "layout": layout}))).unwrap()[0].target.clone();
    let body =
        |d: &Deck| d.view().slides.into_iter().find(|s| s.id == slide).unwrap().shapes.into_iter().filter(|s| !s.fixed).nth(1).unwrap();
    // An empty box says what typing in it will look like.
    let b = body(&d);
    let p = &b.text.as_ref().unwrap().paragraphs[0];
    assert!(p.bullet.is_some() && p.look.as_ref().unwrap().size.is_some());

    d.apply(&op(json!({"op": "set_shape_text", "slide": slide, "shape": b.id, "scale": 0.7, "paragraphs": [
        {"bullet": true, "numbered": true, "runs": [{"text": "One"}]},
        {"bullet": true, "numbered": true, "runs": []},
        {"bullet": true, "numbered": true, "runs": [{"text": "Two"}]},
        {"bullet": true, "numbered": false, "runs": [{"text": "Dot"}]},
        {"bullet": false, "runs": [{"text": "None"}]}]})))
        .unwrap();
    let mut d = reopen(d);
    let t = body(&d).text.unwrap();
    let marks: Vec<_> = t.paragraphs.iter().map(|p| p.bullet.clone().unwrap_or_default()).collect();
    assert_eq!(marks, ["1.", "2.", "2.", "\u{2022}", ""]);
    assert_eq!((t.scale, t.tight, t.fit.as_deref()), (0.7, 0.2, Some("shrink")));
    // Text that keeps its list as it is doesn't have to say which kind it is.
    d.apply(&op(
        json!({"op": "set_shape_text", "slide": slide, "shape": b.id, "paragraphs": [{"bullet": true, "runs": [{"text": "One again"}]}]}),
    ))
    .unwrap();
    let t = body(&d).text.unwrap();
    assert!(t.paragraphs[0].numbered && t.scale == 1.0);

    let line = d.apply(&op(json!({"op": "add_shape", "slide": slide, "kind": "arrow", "x": 10, "y": 10, "w": 100, "h": 50}))).unwrap()[0]
        .target
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let shape = |d: &Deck| d.view().slides.into_iter().find(|s| s.id == slide).unwrap().shapes.into_iter().find(|s| s.id == line).unwrap();
    d.apply(&op(json!({"op": "move_shape", "slide": slide, "shape": line, "x": 10, "y": 10, "w": 100, "h": 50, "flip_v": true}))).unwrap();
    assert!(shape(&d).flip_v && !shape(&d).flip_h);
    d.apply(&op(json!({"op": "move_shape", "slide": slide, "shape": line, "x": 20, "y": 10, "w": 100, "h": 50}))).unwrap();
    assert!(shape(&d).flip_v, "moving keeps the direction");
    d.apply(&op(json!({"op": "move_shape", "slide": slide, "shape": line, "x": 20, "y": 10, "w": 100, "h": 50, "flip_v": false}))).unwrap();
    assert!(!shape(&d).flip_v);
}

#[test]
fn anything_can_be_copied_to_another_slide() {
    let mut d = new();
    let a = d.view().slides[0].id.clone();
    let layout = d.view().layouts.iter().find(|l| l.name == "Blank").unwrap().id.clone();
    let b = d.apply(&op(json!({"op": "add_slide", "layout": layout}))).unwrap()[0].target.clone();
    d.apply(&op(json!({"op": "set_shape_text", "slide": a, "shape": "2", "paragraphs": [{"runs": [{"text": "Hello", "bold": true, "link": "https://example.org/"}]}]}))).unwrap();
    d.apply(&op(json!({"op": "add_slide_chart", "slide": a, "kind": "pie", "title": "Pie", "labels": ["x", "y"], "series": [{"name": "s", "values": [1, 2]}], "x": 10, "y": 10, "w": 200, "h": 200}))).unwrap();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    d.apply(&op(json!({"op": "add_picture", "slide": a, "data": png, "x": 5, "y": 6, "w": 70, "h": 80, "alt": "Dot"}))).unwrap();
    let on = |d: &Deck, s: &str| {
        d.view().slides.into_iter().find(|x| x.id == s).unwrap().shapes.into_iter().filter(|s| !s.fixed).collect::<Vec<_>>()
    };
    let from = on(&d, &a);
    let wanted: Vec<_> = from.iter().filter(|s| s.kind != "shape" || s.id == "2").cloned().collect();
    for s in &wanted {
        d.apply(&op(json!({"op": "duplicate_shape", "slide": a, "shape": s.id, "to": b}))).unwrap();
    }
    let d = reopen(d);
    let copies = on(&d, &b);
    assert_eq!(copies.len(), 3);
    for (old, new) in wanted.iter().zip(&copies) {
        assert_eq!((&old.kind, old.x, old.y, old.w, old.h, &old.alt), (&new.kind, new.x, new.y, new.w, new.h, &new.alt));
        assert!(new.placeholder.is_none());
    }
    let (t, u) = (wanted[0].text.as_ref().unwrap(), copies[0].text.as_ref().unwrap());
    assert_eq!((&t.paragraphs[0].runs, &t.anchor), (&u.paragraphs[0].runs, &u.anchor), "the copy looks the same without its layout");
    assert_eq!(copies[1].chart.as_ref().unwrap().series[0].values, wanted[1].chart.as_ref().unwrap().series[0].values);
    assert_eq!(copies[2].image, wanted[2].image);

    // Into another presentation, by way of text, the way the clipboard carries it.
    let mut other = new();
    let c = other.view().slides[0].id.clone();
    let had = on(&other, &c).len();
    for s in &wanted {
        let clip = serde_json::to_value(d.clip(&a, &s.id).unwrap()).unwrap();
        other.apply(&op(json!({"op": "paste_shape", "slide": c, "clip": clip}))).unwrap();
    }
    let pasted = on(&reopen(other), &c).split_off(had);
    assert_eq!(pasted[1].chart.as_ref().unwrap().labels, ["x", "y"]);
    assert!(pasted[2].image.is_some() && pasted[0].text.as_ref().unwrap().paragraphs[0].runs[0].link.is_some());

    // Nothing but slide objects and their pictures, charts and links gets in.
    let mut bad = serde_json::to_value(d.clip(&a, &wanted[2].id).unwrap()).unwrap();
    bad["links"][0]["kind"] = json!("vbaProject");
    assert!(new().apply(&op(json!({"op": "paste_shape", "slide": c, "clip": bad}))).is_err());
    bad["links"] = json!([]);
    bad["xml"] = json!("<p:timing/>");
    assert!(new().apply(&op(json!({"op": "paste_shape", "slide": c, "clip": bad}))).is_err());
}

#[test]
fn base64_goes_both_ways() {
    for n in 0..9 {
        let data: Vec<u8> = (0..n).map(|i: u32| (i * 31 + 200) as u8).collect();
        assert_eq!(talo_engine::base64_decode(&talo_engine::base64_encode(&data)).unwrap(), data);
    }
}

#[test]
fn tables_stretch_and_columns_can_be_sized() {
    let mut d = new();
    let s = d.view().slides[0].id.clone();
    let t = d
        .apply(&op(json!({"op": "add_table", "slide": s, "rows": [["a", "b"], ["c", "d"]], "x": 50, "y": 50, "w": 200, "h": 80})))
        .unwrap()[0]
        .target
        .clone();
    let id = t.split('/').nth(1).unwrap().to_string();
    let table = |d: &Deck| d.view().slides[0].shapes.iter().find(|x| x.id == id && !x.fixed).cloned().unwrap();
    d.apply(&op(json!({"op": "size_table", "slide": s, "shape": id, "columns": [150, 50], "rows": [30, 60]}))).unwrap();
    let v = table(&d);
    assert_eq!((v.table.as_ref().unwrap().columns.clone(), v.w, v.h), (vec![150.0, 50.0], 200.0, 90.0));
    d.apply(&op(json!({"op": "move_shape", "slide": s, "shape": id, "x": 50, "y": 50, "w": 400, "h": 180, "rotation": 0}))).unwrap();
    let mut d = reopen(d);
    let g = table(&d).table.unwrap();
    d.apply(&op(json!({"op": "edit_table", "block": format!("{s}/{id}"), "action": "insert_column", "at": 1}))).unwrap();
    d.apply(&op(json!({"op": "edit_table", "block": format!("{s}/{id}"), "action": "insert_row", "at": 1}))).unwrap();
    let wider = table(&d);
    assert_eq!((wider.w.round(), wider.h), (400.0, 300.0));
    assert_eq!((g.columns, g.rows.iter().map(|r| r.height).collect::<Vec<_>>()), (vec![300.0, 100.0], vec![60.0, 120.0]));
    assert!(new().apply(&op(json!({"op": "size_table", "slide": s, "shape": id, "columns": [1]}))).is_err());
}

#[test]
fn a_theme_changes_every_slide_and_text_stays_readable() {
    let mut d = new();
    let theme =
        |colors: &[&str]| op(serde_json::json!({"op":"set_theme","name":"Moss","colors":colors,"heading":"Georgia","body":"Calibri"}));
    let colors = ["1F2A24", "FFFFFF", "23483A", "EEF3EE", "2F7D57", "D9A227", "8A5A3C", "3C7FA6", "B4483C", "6E7F3A"];
    assert!(d.apply(&theme(&colors[..9])).is_err());
    assert!(d.apply(&theme(&["red"; 10])).is_err());
    let c = d.apply(&theme(&colors)).unwrap();
    assert_eq!((c[0].before.as_str(), c[0].after.as_str()), ("Theme: Harbour", "Theme: Moss"));
    d.apply(&op(serde_json::json!({"op":"add_slide","layout":"Title and content"}))).unwrap();
    for slide in ["256", "257"] {
        d.apply(&op(serde_json::json!({"op":"add_shape","slide":slide,"kind":"text","x":50,"y":50,"w":200,"h":40,"text":"Hello"})))
            .unwrap();
    }
    let v = reopen(d).view();
    assert_eq!(v.colors[4], "2F7D57");
    assert_eq!(v.slides[0].background.color.as_deref(), Some("23483A"));
    let look = |i: usize, name: &str| {
        v.slides[i]
            .shapes
            .iter()
            .find(|s| s.name.starts_with(name))
            .and_then(|s| s.text.as_ref())
            .and_then(|t| t.paragraphs[0].runs.first().cloned().or(t.paragraphs[0].look.clone()))
            .unwrap()
    };
    assert_eq!(look(0, "Title").font.as_deref(), Some("Georgia"));
    assert_eq!(look(0, "Text").color.as_deref(), Some("FFFFFF"));
    assert_eq!(look(1, "Text").color.as_deref(), Some("1F2A24"));
}

#[test]
fn charts_on_slides_follow_the_theme() {
    let mut d = Deck::open(talo_engine::blank(talo_engine::Kind::Pptx).unwrap()).unwrap();
    let slide = d.view().slides[0].id.clone();
    d.apply(&op(json!({"op": "add_slide_chart", "slide": slide, "kind": "column", "title": "Visits", "labels": ["a"], "series": [{"name": "x", "values": [1]}, {"name": "y", "values": [2]}], "x": 0, "y": 0, "w": 300, "h": 200}))).unwrap();
    let colors = ["1F2A24", "FFFFFF", "23483A", "EEF3EE", "2F7D57", "D9A227", "8A5A3C", "3C7FA6", "B4483C", "6E7F3A"];
    d.apply(&op(json!({"op": "set_theme", "name": "Moss", "colors": colors, "heading": "Georgia", "body": "Calibri"}))).unwrap();
    let v = Deck::open(d.finish().unwrap()).unwrap().view();
    let chart = v.slides[0].shapes.iter().find_map(|s| s.chart.as_ref()).unwrap();
    assert_eq!(chart.series.iter().map(|s| s.color.as_deref()).collect::<Vec<_>>(), [Some("2F7D57"), Some("D9A227")]);
}

#[test]
fn slides_arrive_and_objects_appear_as_asked() {
    let mut d = Deck::open(pptx::blank().unwrap()).unwrap();
    let run = |d: &mut Deck, v: serde_json::Value| d.apply(&serde_json::from_value(v).unwrap());
    let s = d.view().slides[0].id.clone();
    run(&mut d, json!({"op":"add_shape","slide":s,"kind":"rect","x":60,"y":130,"w":300,"h":80,"text":"One"})).unwrap();
    run(&mut d, json!({"op":"add_shape","slide":s,"kind":"text","x":60,"y":230,"w":300,"h":80,"text":"A"})).unwrap();
    let ids: Vec<String> = d.view().slides[0].shapes.iter().rev().take(2).map(|x| x.id.clone()).collect();
    let (text, rect) = (ids[0].clone(), ids[1].clone());
    run(&mut d, json!({"op":"set_shape_text","slide":s,"shape":text,"paragraphs":[{"text":"A"},{"text":"B"},{"text":"C"}]})).unwrap();

    run(&mut d, json!({"op":"set_transition","transition":{"effect":"push","from":"left","seconds":1.2,"after":4.0}})).unwrap();
    let steps = json!([
        {"shape":rect,"effect":"fly","from":"left","start":"with","seconds":0.8},
        {"shape":text,"paragraph":0,"effect":"fade","start":"click","seconds":0.5},
        {"shape":text,"paragraph":1,"effect":"wipe","from":"top","start":"after","seconds":0.5,"delay":0.25},
        {"shape":text,"paragraph":2,"effect":"appear","start":"click","seconds":0.0},
        {"shape":rect,"effect":"zoom","out":true,"start":"click","seconds":0.4},
    ]);
    run(&mut d, json!({"op":"set_animations","slide":s,"steps":steps})).unwrap();
    let mut d = Deck::open(d.finish().unwrap()).unwrap();
    let v = d.view().slides[0].clone();
    assert_eq!(serde_json::to_value(&v.transition).unwrap(), json!({"effect":"push","from":"left","seconds":1.2,"after":4.0,"click":true}));
    let wanted: Vec<talo_engine::ops::Step> = serde_json::from_value(steps.clone()).unwrap();
    assert!(!v.steps_fixed);
    assert_eq!(v.steps, wanted);

    // Every number in the tree is used once, and every build in the list belongs to an animation.
    let xml = String::from_utf8(d.package().get("ppt/slides/slide1.xml").unwrap().to_vec()).unwrap();
    let all: Vec<&str> = xml.split("<p:cTn id=\"").skip(1).filter_map(|x| x.split('"').next()).collect();
    let mut once = all.clone();
    once.sort();
    once.dedup();
    assert_eq!(all.len(), once.len());
    assert_eq!(xml.matches("<p:bldP ").count(), 3);
    assert!(xml.find("<mc:AlternateContent").unwrap() < xml.find("<p:timing").unwrap());

    // A line or an object that goes takes its animations along.
    run(&mut d, json!({"op":"set_shape_text","slide":s,"shape":text,"paragraphs":[{"text":"A"}]})).unwrap();
    assert_eq!(d.view().slides[0].steps.len(), 3);
    run(&mut d, json!({"op":"delete_shape","slide":s,"shape":rect})).unwrap();
    assert_eq!(d.view().slides[0].steps, wanted[1..2]);
    assert!(run(&mut d, json!({"op":"set_animations","slide":s,"steps":[{"shape":rect,"effect":"fade"}]})).is_err());
    run(&mut d, json!({"op":"set_animations","slide":s,"steps":[]})).unwrap();
    run(&mut d, json!({"op":"set_transition"})).unwrap();
    let xml = String::from_utf8(d.package().get("ppt/slides/slide1.xml").unwrap().to_vec()).unwrap();
    assert!(!xml.contains("p:timing") && !xml.contains("p:transition"));
}

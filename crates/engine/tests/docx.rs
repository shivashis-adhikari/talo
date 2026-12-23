#![allow(clippy::unwrap_used, clippy::panic)]

use talo_engine::docx::{self, Block, Document};
use talo_engine::ops::{ContentsLine, Inline, ListRef, Marks, Op, Paragraph, TableAction};
use talo_engine::{Package, redline};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn with_body(body: &str) -> Package {
    let mut pkg = docx::blank().unwrap();
    pkg.set("word/document.xml", format!("<w:document {NS}><w:body>{body}<w:sectPr/></w:body></w:document>").into_bytes());
    docx::prepare(pkg).unwrap()
}
fn xml(pkg: &Package) -> String {
    String::from_utf8(pkg.get("word/document.xml").unwrap().to_vec()).unwrap()
}
fn apply(pkg: &Package, op: Op) -> talo_engine::Result<Package> {
    let mut d = Document::open(pkg.clone())?;
    d.apply(&op, &|_| None)?;
    Ok(d.finish())
}
fn texts(pkg: &Package) -> Vec<String> {
    Document::open(pkg.clone()).unwrap().text().into_iter().map(|t| t.text).collect()
}
fn ids(pkg: &Package) -> Vec<String> {
    Document::open(pkg.clone()).unwrap().text().into_iter().map(|t| t.id).collect()
}
fn para(text: &str) -> Paragraph {
    Paragraph { text: Some(text.into()), ..Default::default() }
}

const RICH: &str = r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Revenue</w:t></w:r></w:p><w:p w:rsidR="00AB12CD"><w:r><w:t xml:space="preserve">Revenue was </w:t></w:r><w:bookmarkStart w:id="4" w:name="rev"/><w:r><w:rPr><w:b/></w:rPr><w:t>$4.2 million</w:t></w:r><w:bookmarkEnd w:id="4"/><w:proofErr w:type="spellStart"/><w:r><w:t xml:space="preserve"> in </w:t></w:r><w:hyperlink w:anchor="q3"><w:r><w:t>Q3</w:t></w:r></w:hyperlink><w:r><w:footnoteReference w:id="2"/></w:r><w:r><w:t>.</w:t></w:r></w:p><w:p><w:r><w:t>Untouched  paragraph</w:t></w:r></w:p>"#;

#[test]
fn a_text_edit_keeps_formatting_bookmarks_links_and_footnotes() {
    let pkg = with_body(RICH);
    let id = &ids(&pkg)[1];
    let out = apply(&pkg, Op::SetText { block: id.clone(), base: None, text: "Revenue was $4.5 million in Q3.".into() }).unwrap();
    let x = xml(&out);
    assert!(x.contains(r#"<w:footnoteReference w:id="2"/>"#));
    assert!(x.contains(r#"<w:rPr><w:b/></w:rPr><w:t xml:space="preserve">$4.5 million</w:t>"#), "{x}");
    assert!(x.contains(r#"<w:bookmarkStart w:id="4" w:name="rev"/>"#) && x.contains(r#"<w:bookmarkEnd w:id="4"/>"#));
    assert!(x.contains(r#"<w:hyperlink w:anchor="q3"><w:r><w:t xml:space="preserve">Q3</w:t></w:r></w:hyperlink>"#), "{x}");
    assert!(x.contains("<w:r><w:t>Untouched  paragraph</w:t></w:r>"));
}

#[test]
fn saving_back_what_was_read_changes_nothing_but_the_paragraph_tag() {
    let pkg = with_body(RICH);
    let d = Document::open(pkg.clone()).unwrap();
    for b in d.view().blocks {
        let Block::Paragraph(p) = b else { panic!() };
        let out = apply(&pkg, Op::ReplaceParagraph { block: p.id, base: Some(p.hash), paragraph: p.content }).unwrap();
        assert_eq!(xml(&out), xml(&pkg));
    }
}

#[test]
fn marks_are_written_only_where_they_changed() {
    let pkg = with_body(RICH);
    let Some(Block::Paragraph(p)) = Document::open(pkg.clone()).unwrap().block(&ids(&pkg)[1]) else { panic!() };
    let mut content = p.content;
    for i in &mut content.inlines {
        if let Inline::Text { text, marks, .. } = i
            && text.contains("in")
            && !marks.bold
        {
            marks.italic = true;
        }
    }
    let x = xml(&apply(&pkg, Op::ReplaceParagraph { block: p.id, base: Some(p.hash), paragraph: content }).unwrap());
    assert_eq!(x.matches("<w:i/>").count(), 1);
    assert_eq!(x.matches("<w:b/>").count(), 1);
    assert!(x.contains(r#"<w:footnoteReference w:id="2"/>"#));
}

#[test]
fn a_stale_edit_is_refused() {
    let pkg = with_body(RICH);
    let id = ids(&pkg)[1].clone();
    let err = apply(&pkg, Op::SetText { block: id, base: Some("0000000000000000".into()), text: "x".into() }).unwrap_err();
    assert!(matches!(err, talo_engine::Error::Conflict { .. }));
}

#[test]
fn changing_the_style_lets_the_style_decide_the_look() {
    let pkg = with_body(RICH);
    let Some(Block::Paragraph(p)) = Document::open(pkg.clone()).unwrap().block(&ids(&pkg)[2]) else { panic!() };
    let mut c = p.content;
    c.style = Some("Heading2".into());
    let out = apply(&pkg, Op::ReplaceParagraph { block: p.id.clone(), base: None, paragraph: c }).unwrap();
    assert!(!xml(&out).contains(r#"<w:b w:val="0"/>"#));
    let Some(Block::Paragraph(p)) = Document::open(out).unwrap().block(&p.id) else { panic!() };
    assert!(matches!(&p.content.inlines[0], Inline::Text { marks: Marks { bold: true, .. }, .. }));
}

#[test]
fn paragraphs_lists_tables_and_images_can_be_added() {
    let pkg = docx::blank().unwrap();
    let first = ids(&pkg)[0].clone();
    let mut p = apply(
        &pkg,
        Op::InsertParagraph {
            after: Some(first),
            id: Some("20000001".into()),
            paragraph: Paragraph { style: Some("Heading1".into()), ..para("Plan") },
        },
    )
    .unwrap();
    for (i, t) in ["One", "Two"].iter().enumerate() {
        let item = Paragraph { list: Some(ListRef { num: "number".into(), level: 0 }), ..para(t) };
        p = apply(
            &p,
            Op::InsertParagraph { after: Some(format!("2000000{}", i + 1)), id: Some(format!("2000000{}", i + 2)), paragraph: item },
        )
        .unwrap();
    }
    p = apply(
        &p,
        Op::InsertTable {
            after: Some("20000003".into()),
            id: Some("30000001".into()),
            rows: vec![vec!["Name".into(), "Value".into()], vec!["A".into(), "1".into()]],
        },
    )
    .unwrap();
    p = apply(&p, Op::EditTable { block: "t30000001".into(), base: None, action: TableAction::InsertRow, at: 2 }).unwrap();
    p = apply(&p, Op::EditTable { block: "t30000001".into(), base: None, action: TableAction::InsertColumn, at: 1 }).unwrap();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    p = apply(&p, Op::InsertImage { after: Some("20000001".into()), id: None, data: png.into(), alt: "A dot".into() }).unwrap();
    let d = Document::open(p.clone()).unwrap();
    let v = d.view();
    let lists: Vec<_> = v.blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { p.content.list.clone() } else { None }).collect();
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].num, lists[1].num, "consecutive items share one list");
    let Some(Block::Table(t)) = v.blocks.iter().find(|b| matches!(b, Block::Table(_))) else { panic!() };
    assert_eq!((t.rows.len(), t.rows[0].cells.len()), (3, 3));
    let all = ids(&p);
    assert_eq!(all.len(), all.iter().collect::<std::collections::HashSet<_>>().len(), "ids stay unique");
    assert_eq!(p.parts().filter(|(n, _)| n.starts_with("word/media/image") && n.ends_with(".png")).count(), 1);
    Package::read(&p.write().unwrap()).unwrap();
}

#[test]
fn the_redline_accepts_to_the_new_text_and_declines_to_the_old() {
    let old = with_body(RICH);
    let i = ids(&old);
    let mut new = apply(&old, Op::SetText { block: i[1].clone(), base: None, text: "Revenue was $4.5 million in Q3.".into() }).unwrap();
    new = apply(&new, Op::DeleteBlock { block: i[2].clone(), base: None }).unwrap();
    new = apply(&new, Op::InsertParagraph { after: Some(i[0].clone()), id: Some("20000001".into()), paragraph: para("Added") }).unwrap();
    let red = redline::redline(&old, &new, "Ana", "2026-01-01T00:00:00Z").unwrap();
    let x = xml(&red);
    assert!(x.contains("<w:delText") && x.contains(r#"w:author="Ana""#));
    let settle = |accept: bool| {
        let mut p = red.clone();
        for id in ids(&red) {
            p = apply(&p, Op::ResolveTracked { block: id, accept }).unwrap();
        }
        texts(&p)
    };
    assert_eq!(settle(true), texts(&new));
    assert_eq!(settle(false), texts(&old));
}

#[test]
fn figures_can_be_linked_updated_and_listed() {
    let pkg = with_body(RICH);
    let Some(Block::Paragraph(p)) = Document::open(pkg.clone()).unwrap().block(&ids(&pkg)[1]) else { panic!() };
    let mut c = p.content;
    c.inlines[1] = Inline::Figure { id: "abc123".into(), text: "$4.2 million".into(), marks: Marks { bold: true, ..Default::default() } };
    let out = apply(&pkg, Op::ReplaceParagraph { block: p.id.clone(), base: None, paragraph: c }).unwrap();
    let out = apply(&out, Op::SetFigure { figure: "abc123".into(), text: "$4.5 million".into() }).unwrap();
    assert_eq!(Document::open(out.clone()).unwrap().figures(), vec![("abc123".to_string(), p.id, "$4.5 million".to_string())]);
    // Rewording around a linked figure keeps the link; retyping the figure itself is refused.
    let id = ids(&out)[1].clone();
    let reworded = apply(&out, Op::SetText { block: id.clone(), base: None, text: "In Q3 revenue rose to $4.5 million.".into() }).unwrap();
    assert_eq!(Document::open(reworded).unwrap().figures().len(), 1);
    assert!(apply(&out, Op::SetText { block: id, base: None, text: "Revenue was $5 million.".into() }).is_err());
    assert!(xml(&out).contains(r#"<w:sdtContent><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">$4.5 million</w:t>"#), "{}", xml(&out));
}

#[test]
fn paragraphs_with_tracked_changes_or_open_fields_are_locked() {
    let pkg = with_body(
        r#"<w:p><w:ins w:id="1" w:author="B"><w:r><w:t>new</w:t></w:r></w:ins></w:p><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>TOC</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    );
    for id in ids(&pkg) {
        assert!(apply(&pkg, Op::SetText { block: id, base: None, text: "x".into() }).is_err());
    }
}

#[test]
fn header_and_page_setup() {
    let pkg = with_body(RICH);
    let out = apply(&pkg, Op::HeaderFooter { header: "Draft".into(), footer: "Company confidential".into(), page_numbers: true }).unwrap();
    let out = apply(&out, Op::PageSetup { width: 612.0, height: 792.0, top: 72.0, right: 72.0, bottom: 72.0, left: 72.0 }).unwrap();
    let p = Document::open(out).unwrap().page();
    assert_eq!((p.header.as_str(), p.footer.as_str(), p.page_numbers, p.header_editable), ("Draft", "Company confidential", true, true));
    assert_eq!(p.width, 612.0);
}

#[test]
fn contents_follow_the_headings() {
    let line = |text: &str, level: u8, page: u32| ContentsLine { text: text.into(), level, page };
    let mut d = Document::open(docx::prepare(docx::blank().unwrap()).unwrap()).unwrap();
    assert!(d.view().contents.is_none());
    assert!(d.apply(&Op::Contents { after: None, lines: vec![] }, &|_| None).is_err());
    let op = Op::Contents { after: Some("start".into()), lines: vec![line("Bees & flowers", 1, 1), line("Hives", 2, 3)] };
    let change = d.apply(&op, &|_| None).unwrap().remove(0);
    assert_eq!(change.after, "Contents\nBees & flowers\t1\nHives\t3");
    let read = |d: &Document| {
        d.text().into_iter().map(|t| (t.style, t.text)).filter(|t| t.0.to_lowercase().starts_with("toc")).collect::<Vec<_>>()
    };
    assert_eq!(
        read(&d),
        [("TOC Heading".into(), "Contents".to_string()), ("Toc 1".into(), "Bees & flowers\t1".into()), ("Toc 2".into(), "Hives\t3".into())]
    );
    // Again after a change, in a file that was saved and opened in between.
    let mut d = Document::open(Package::read(&d.finish().write().unwrap()).unwrap()).unwrap();
    assert!(d.view().contents.is_some());
    d.apply(&Op::Contents { after: None, lines: vec![line("Bees", 1, 2)] }, &|_| None).unwrap();
    assert_eq!(read(&d).len(), 2);
    let xml = String::from_utf8(d.package().get("word/document.xml").unwrap().to_vec()).unwrap();
    assert_eq!(
        (
            xml.matches("Table of Contents").count(),
            xml.matches("w:fldCharType=\"begin\"").count(),
            xml.matches("w:fldCharType=\"end\"").count()
        ),
        (1, 1, 1)
    );
    d.apply(&Op::Contents { after: None, lines: vec![] }, &|_| None).unwrap();
    assert!(d.view().contents.is_none() && read(&d).is_empty());
}

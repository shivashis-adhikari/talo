//! Word documents.

use crate::error::{Error, Result, bad, invalid, missing};
use crate::ops::*;
use crate::package::{Package, REL, image_size, short_hash};
use crate::xml::{Doc, El, Node};
use indexmap::IndexMap;
use serde::Serialize;
use similar::{Algorithm, DiffOp, capture_diff_slices};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub(crate) const RPR: &[&str] = &[
    "w:ins",
    "w:del",
    "w:moveFrom",
    "w:moveTo",
    "w:rStyle",
    "w:rFonts",
    "w:b",
    "w:bCs",
    "w:i",
    "w:iCs",
    "w:caps",
    "w:smallCaps",
    "w:strike",
    "w:dstrike",
    "w:outline",
    "w:shadow",
    "w:emboss",
    "w:imprint",
    "w:noProof",
    "w:snapToGrid",
    "w:vanish",
    "w:webHidden",
    "w:color",
    "w:spacing",
    "w:w",
    "w:kern",
    "w:position",
    "w:sz",
    "w:szCs",
    "w:highlight",
    "w:u",
    "w:effect",
    "w:bdr",
    "w:shd",
    "w:fitText",
    "w:vertAlign",
    "w:rtl",
    "w:cs",
    "w:em",
    "w:lang",
    "w:eastAsianLayout",
    "w:specVanish",
    "w:oMath",
    "w:rPrChange",
];
pub(crate) const PPR: &[&str] = &[
    "w:pStyle",
    "w:keepNext",
    "w:keepLines",
    "w:pageBreakBefore",
    "w:framePr",
    "w:widowControl",
    "w:numPr",
    "w:suppressLineNumbers",
    "w:pBdr",
    "w:shd",
    "w:tabs",
    "w:suppressAutoHyphens",
    "w:kinsoku",
    "w:wordWrap",
    "w:overflowPunct",
    "w:topLinePunct",
    "w:autoSpaceDE",
    "w:autoSpaceDN",
    "w:bidi",
    "w:adjustRightInd",
    "w:snapToGrid",
    "w:spacing",
    "w:ind",
    "w:contextualSpacing",
    "w:mirrorIndents",
    "w:suppressOverlap",
    "w:jc",
    "w:textDirection",
    "w:textAlignment",
    "w:textboxTightWrap",
    "w:outlineLvl",
    "w:divId",
    "w:cnfStyle",
    "w:rPr",
    "w:sectPr",
    "w:pPrChange",
];
const SECT: &[&str] = &[
    "w:headerReference",
    "w:footerReference",
    "w:footnotePr",
    "w:endnotePr",
    "w:type",
    "w:pgSz",
    "w:pgMar",
    "w:paperSrc",
    "w:pgBorders",
    "w:lnNumType",
    "w:pgNumType",
    "w:cols",
    "w:formProt",
    "w:vAlign",
    "w:noEndnote",
    "w:titlePg",
];

const HIGHLIGHTS: &[(&str, &str)] = &[
    ("yellow", "FFFF00"),
    ("green", "00FF00"),
    ("cyan", "00FFFF"),
    ("magenta", "FF00FF"),
    ("blue", "0000FF"),
    ("red", "FF0000"),
    ("darkBlue", "000080"),
    ("darkCyan", "008080"),
    ("darkGreen", "008000"),
    ("darkMagenta", "800080"),
    ("darkRed", "800000"),
    ("darkYellow", "808000"),
    ("darkGray", "808080"),
    ("lightGray", "C0C0C0"),
    ("black", "000000"),
    ("white", "FFFFFF"),
];

const STYLES_XML: &str = include_str!("../templates/docx/styles.xml");
pub const FIGURE_TAG: &str = "talo:fig:";

/// Finds an object that is no longer in the document, for example when a deletion is undone.
pub type FindObject<'a> = &'a dyn Fn(&str) -> Option<String>;

pub fn blank() -> Result<Package> {
    let parts = [
        ("[Content_Types].xml", include_str!("../templates/docx/content_types.xml")),
        ("_rels/.rels", include_str!("../templates/docx/rels.xml")),
        ("word/document.xml", include_str!("../templates/docx/document.xml")),
        ("word/_rels/document.xml.rels", include_str!("../templates/docx/document_rels.xml")),
        ("word/styles.xml", STYLES_XML),
        ("word/settings.xml", include_str!("../templates/docx/settings.xml")),
        ("word/numbering.xml", include_str!("../templates/docx/numbering.xml")),
    ];
    Ok(Package::from_parts(parts.map(|(n, x)| (n.to_string(), std::sync::Arc::new(x.as_bytes().to_vec())))))
}

// ---------------------------------------------------------------------------------------- styles

#[derive(Debug, Clone, Default)]
struct RunProps {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    color: Option<String>,
    highlight: Option<String>,
    size: Option<f64>,
    font: Option<String>,
    script: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ParaProps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<f64>,
    /// First-line indent; negative for a hanging indent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_exact: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shade: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_below: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contextual: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_next: Option<bool>,
    #[serde(skip)]
    page_break: Option<bool>,
    #[serde(skip)]
    num: Option<ListRef>,
    #[serde(skip)]
    outline: Option<u8>,
}

macro_rules! over {
    ($child:expr, $parent:expr, $($f:ident),*) => { $( if $child.$f.is_none() { $child.$f = $parent.$f.clone(); } )* };
}
impl RunProps {
    fn over(mut self, parent: &RunProps) -> RunProps {
        over!(self, parent, bold, italic, underline, strike, color, highlight, size, font, script);
        self
    }
}
impl ParaProps {
    fn over(mut self, parent: &ParaProps) -> ParaProps {
        over!(
            self, parent, align, left, right, first, before, after, line, line_exact, shade, rule_below, contextual, keep_next, page_break,
            num, outline
        );
        self
    }
}

struct StyleDef {
    name: String,
    kind: String,
    based_on: Option<String>,
    next: Option<String>,
    run: RunProps,
    para: ParaProps,
    hidden: bool,
}

struct Styles {
    all: IndexMap<String, StyleDef>,
    base_run: RunProps,
    base_para: ParaProps,
    normal: String,
    major: String,
    minor: String,
}

fn flag(el: &El, name: &str) -> Option<bool> {
    el.child(name).map(|e| !matches!(e.attr("w:val"), Some("0" | "false" | "off" | "none")))
}
fn twips(el: Option<&El>, names: &[&str]) -> Option<f64> {
    let el = el?;
    names.iter().find_map(|n| el.num(n)).map(|v| v / 20.0)
}
fn hex_color(v: Option<&str>) -> Option<String> {
    v.filter(|c| c.len() == 6 && c.chars().all(|c| c.is_ascii_hexdigit())).map(str::to_uppercase)
}

impl Styles {
    fn load(pkg: &Package, part: &str) -> Result<Styles> {
        let theme = pkg.rel_of_kind(part, "/theme").and_then(|r| pkg.xml(&r.target).ok());
        let typeface = |which: &str| {
            theme
                .as_ref()
                .and_then(|t| t.root.find(which)?.child("a:latin")?.attr("typeface").map(String::from))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Calibri".into())
        };
        let mut s = Styles {
            all: IndexMap::new(),
            base_run: RunProps::default(),
            base_para: ParaProps::default(),
            normal: "Normal".into(),
            major: typeface("a:majorFont"),
            minor: typeface("a:minorFont"),
        };
        let Some(rel) = pkg.rel_of_kind(part, "/styles") else { return Ok(s) };
        let doc = pkg.xml(&rel.target)?;
        if let Some(d) = doc.root.child("w:docDefaults") {
            s.base_run = s.run_props(d.path(&["w:rPrDefault", "w:rPr"]));
            s.base_para = para_props(d.path(&["w:pPrDefault", "w:pPr"]));
        }
        for e in doc.root.named("w:style") {
            let Some(id) = e.attr("w:styleId") else { continue };
            let val = |n: &str| e.child(n).and_then(|c| c.attr("w:val")).map(String::from);
            if e.attr("w:type") == Some("paragraph") && e.attr("w:default") == Some("1") {
                s.normal = id.into();
            }
            let def = StyleDef {
                name: val("w:name").unwrap_or_else(|| id.into()),
                kind: e.attr("w:type").unwrap_or("paragraph").into(),
                based_on: val("w:basedOn"),
                next: val("w:next"),
                run: s.run_props(e.child("w:rPr")),
                para: para_props(e.child("w:pPr")),
                hidden: e.child("w:semiHidden").is_some() || e.child("w:qFormat").is_none(),
            };
            s.all.insert(id.into(), def);
        }
        Ok(s)
    }

    fn run_props(&self, rpr: Option<&El>) -> RunProps {
        let Some(r) = rpr else { return RunProps::default() };
        let font = r.child("w:rFonts").and_then(|f| match f.attr("w:asciiTheme") {
            Some(t) if t.starts_with("major") => Some(self.major.clone()),
            Some(_) => Some(self.minor.clone()),
            None => f.attr("w:ascii").or_else(|| f.attr("w:hAnsi")).map(Into::into),
        });
        let highlight = r
            .child("w:highlight")
            .and_then(|h| h.attr("w:val"))
            .and_then(|v| HIGHLIGHTS.iter().find(|(n, _)| *n == v))
            .map(|(_, hex)| hex.to_string())
            .or_else(|| hex_color(r.child("w:shd").and_then(|s| s.attr("w:fill"))));
        RunProps {
            bold: flag(r, "w:b"),
            italic: flag(r, "w:i"),
            underline: flag(r, "w:u"),
            strike: flag(r, "w:strike"),
            // An empty string means "automatic", which hides a colour set further up.
            color: r.child("w:color").map(|c| hex_color(c.attr("w:val")).unwrap_or_default()),
            highlight,
            size: r.child("w:sz").and_then(|e| e.num("w:val")).map(|v| v / 2.0),
            font,
            script: r.child("w:vertAlign").and_then(|e| e.attr("w:val")).and_then(|v| match v {
                "superscript" => Some("super".into()),
                "subscript" => Some("sub".into()),
                _ => None,
            }),
        }
    }

    fn chain(&self, id: &str) -> Vec<&StyleDef> {
        let mut out: Vec<&StyleDef> = Vec::new();
        let mut next = Some(id);
        while let Some(def) = next.and_then(|id| self.all.get(id)) {
            if out.len() > 20 {
                break;
            }
            out.push(def);
            next = def.based_on.as_deref();
        }
        out
    }
    fn run(&self, id: &str) -> RunProps {
        self.chain(id).iter().fold(RunProps::default(), |acc, d| acc.over(&d.run))
    }
    fn para(&self, id: &str) -> ParaProps {
        self.chain(id).iter().fold(ParaProps::default(), |acc, d| acc.over(&d.para)).over(&self.base_para)
    }

    /// Formatting of a run on top of its paragraph style. Colour, size and font are only reported
    /// where they differ from the style, so that changing the style still changes the text.
    fn marks(&self, rpr: Option<&El>, style: &str, link: Option<String>) -> Marks {
        let p = self.run(style);
        let char_style =
            rpr.and_then(|r| r.child("w:rStyle")).and_then(|e| e.attr("w:val")).filter(|s| !(link.is_some() && s.contains("yperlink")));
        let c = char_style.map(|id| self.run(id)).unwrap_or_default();
        let d = self.run_props(rpr);
        let toggle =
            |d: Option<bool>, c: Option<bool>, p: Option<bool>, b: Option<bool>| d.unwrap_or(c.unwrap_or(false) ^ p.or(b).unwrap_or(false));
        let base = &self.base_run;
        let own = |d: Option<String>, c: Option<String>| d.or(c).filter(|v| !v.is_empty());
        Marks {
            bold: toggle(d.bold, c.bold, p.bold, base.bold),
            italic: toggle(d.italic, c.italic, p.italic, base.italic),
            strike: toggle(d.strike, c.strike, p.strike, base.strike),
            underline: d.underline.or(c.underline).or(p.underline).or(base.underline).unwrap_or(false),
            color: own(d.color, c.color),
            highlight: own(d.highlight, c.highlight),
            size: d.size.or(c.size),
            font: own(d.font, c.font),
            script: own(d.script, c.script),
            link,
        }
    }
}

fn para_props(ppr: Option<&El>) -> ParaProps {
    let Some(p) = ppr else { return ParaProps::default() };
    let (ind, sp) = (p.child("w:ind"), p.child("w:spacing"));
    let rule = sp.and_then(|s| s.attr("w:lineRule")).unwrap_or("auto");
    let line = sp.and_then(|s| s.num("w:line"));
    ParaProps {
        align: p.child("w:jc").and_then(|j| j.attr("w:val")).map(|v| {
            match v {
                "center" => "center",
                "right" | "end" => "right",
                "both" | "distribute" => "justify",
                _ => "left",
            }
            .into()
        }),
        left: twips(ind, &["w:left", "w:start"]),
        right: twips(ind, &["w:right", "w:end"]),
        first: twips(ind, &["w:hanging"]).map(|v| -v).or_else(|| twips(ind, &["w:firstLine"])),
        before: twips(sp, &["w:before"]),
        after: twips(sp, &["w:after"]),
        line: line.filter(|_| rule == "auto").map(|v| v / 240.0),
        line_exact: line.filter(|_| rule != "auto").map(|v| v / 20.0),
        shade: hex_color(p.child("w:shd").and_then(|s| s.attr("w:fill"))),
        rule_below: p
            .path(&["w:pBdr", "w:bottom"])
            .filter(|b| b.attr("w:val") != Some("nil"))
            .map(|b| hex_color(b.attr("w:color")).unwrap_or_else(|| "000000".into())),
        contextual: flag(p, "w:contextualSpacing"),
        keep_next: flag(p, "w:keepNext"),
        page_break: flag(p, "w:pageBreakBefore"),
        num: p.child("w:numPr").map(|n| ListRef {
            num: n.child("w:numId").and_then(|e| e.attr("w:val")).unwrap_or("0").into(),
            level: n.child("w:ilvl").and_then(|e| e.num("w:val")).unwrap_or(0.0) as u8,
        }),
        outline: p.child("w:outlineLvl").and_then(|e| e.num("w:val")).map(|v| v as u8),
    }
}

// ------------------------------------------------------------------------------------------ view

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Paragraph(ParagraphBlock),
    Table(TableBlock),
    /// Something TALO keeps but does not show in full.
    Other {
        id: String,
        label: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct ParagraphBlock {
    pub id: String,
    pub hash: String,
    #[serde(flatten)]
    pub content: Paragraph,
    pub layout: ParaProps,
    /// Why this paragraph cannot be edited, when it cannot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tracked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableBlock {
    pub id: String,
    pub hash: String,
    /// Column widths in points.
    pub columns: Vec<f64>,
    pub borders: Option<String>,
    pub rows: Vec<TableRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableRow {
    pub header: bool,
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableCell {
    pub span: u32,
    pub rows: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<String>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StyleView {
    pub id: String,
    pub name: String,
    pub listed: bool,
    pub next: String,
    pub outline: Option<u8>,
    pub font: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: Option<String>,
    pub para: ParaProps,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListLevel {
    pub format: String,
    pub text: String,
    pub start: u32,
    pub left: f64,
    pub hanging: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
    pub header: String,
    pub footer: String,
    pub page_numbers: bool,
    /// False when the header or footer holds more than plain text.
    pub header_editable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub page: Page,
    pub styles: Vec<StyleView>,
    pub lists: IndexMap<String, Vec<ListLevel>>,
    pub blocks: Vec<Block>,
    pub footnotes: IndexMap<String, String>,
    /// The first line of the table of contents, if there is one TALO can bring up to date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,
}

/// One paragraph as plain text, with its address.
#[derive(Debug, Clone, Serialize)]
pub struct TextBlock {
    pub id: String,
    pub hash: String,
    pub style: String,
    pub place: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<String>,
}

// ----------------------------------------------------------------------------------------- units

/// A paragraph taken apart into single characters and whole objects, each with its formatting.
#[derive(Debug, Clone)]
pub(crate) enum Piece {
    Char(char),
    Object {
        id: String,
        kind: &'static str,
        text: String,
        src: Option<String>,
        size: Option<(f64, f64)>,
        alt: Option<String>,
        xml: Vec<Node>,
    },
    Figure {
        id: String,
        text: String,
        el: El,
    },
    /// Takes up no space: the start of a bookmark, the end of a comment.
    Marker(El),
}

#[derive(Debug, Clone)]
pub(crate) struct Unit {
    pub piece: Piece,
    pub rpr: Option<Rc<El>>,
    pub wrap: Option<Rc<El>>,
    pub tracked: Option<Tracked>,
}

#[derive(PartialEq, Eq, Hash, PartialOrd, Ord, Clone, Debug)]
enum Tok {
    Char(char),
    Object(String),
    Figure(String),
}

fn tok(p: &Piece) -> Option<Tok> {
    match p {
        Piece::Char(c) => Some(Tok::Char(*c)),
        Piece::Object { id, .. } => Some(Tok::Object(id.clone())),
        Piece::Figure { id, .. } => Some(Tok::Figure(id.clone())),
        Piece::Marker(_) => None,
    }
}

struct Field {
    depth: i32,
    shown: bool,
    text: String,
    instr: String,
    nodes: Vec<Node>,
}

struct UnitReader<'a> {
    pkg: &'a Package,
    part: &'a str,
    units: Vec<Unit>,
    field: Option<Field>,
    locked: Option<String>,
}

fn emu(v: f64) -> f64 {
    v / 12700.0
}

impl UnitReader<'_> {
    fn push(&mut self, piece: Piece, rpr: &Option<Rc<El>>, wrap: &Option<Rc<El>>, tracked: &Option<Tracked>) {
        self.units.push(Unit { piece, rpr: rpr.clone(), wrap: wrap.clone(), tracked: tracked.clone() });
    }

    fn object(kind: &'static str, text: String, xml: Vec<Node>) -> Piece {
        let mut s = String::new();
        xml.iter().for_each(|n| n.write(&mut s));
        Piece::Object { id: short_hash(&s), kind, text, src: None, size: None, alt: None, xml }
    }

    fn drawing(&self, run: El, inner: &El) -> Piece {
        let mut s = String::new();
        run.write(&mut s);
        let size = inner.find("wp:extent").and_then(|e| Some((emu(e.num("cx")?), emu(e.num("cy")?))));
        let props = inner.find("wp:docPr");
        let alt = props.and_then(|p| p.attr("descr")).map(String::from);
        let src = inner
            .find("a:blip")
            .and_then(|b| b.attr("r:embed"))
            .and_then(|id| self.pkg.rel(self.part, id))
            .filter(|r| !r.external)
            .map(|r| r.target);
        let kind = if src.is_some() {
            "image"
        } else if inner.find("c:chart").is_some() {
            "chart"
        } else {
            "drawing"
        };
        let text = if src.is_some() { String::new() } else { inner.find("w:txbxContent").map(El::text).unwrap_or_default() };
        Piece::Object { id: short_hash(&s), kind, text, src, size, alt, xml: vec![run.into()] }
    }

    fn run(&mut self, r: &El, wrap: &Option<Rc<El>>, tracked: &Option<Tracked>) {
        let chars: Vec<&El> = r.named("w:fldChar").collect();
        if self.field.is_some() || !chars.is_empty() {
            for c in &chars {
                match c.attr("w:fldCharType") {
                    Some("begin") => match &mut self.field {
                        Some(f) => f.depth += 1,
                        None => {
                            self.field =
                                Some(Field { depth: 1, shown: false, text: String::new(), instr: String::new(), nodes: Vec::new() })
                        }
                    },
                    Some("separate") => match &mut self.field {
                        // A table of contents goes on in the paragraphs after this one.
                        Some(f) if f.depth == 1 && f.instr.trim_start().starts_with("TOC") => {
                            self.field = None;
                            self.lock_field();
                            return;
                        }
                        Some(f) if f.depth == 1 => f.shown = true,
                        Some(_) => {}
                        None => self.lock_field(),
                    },
                    Some("end") => match &mut self.field {
                        Some(f) => f.depth -= 1,
                        None => self.lock_field(),
                    },
                    _ => {}
                }
            }
            if let Some(f) = &mut self.field {
                f.nodes.push(r.clone().into());
                f.instr.push_str(&r.named("w:instrText").map(El::text).collect::<String>());
                if f.shown {
                    f.text.push_str(&r.named("w:t").map(El::text).collect::<String>());
                }
                if f.depth <= 0 {
                    let f = self.field.take().unwrap_or(Field {
                        depth: 0,
                        shown: false,
                        text: String::new(),
                        instr: String::new(),
                        nodes: Vec::new(),
                    });
                    let rpr = r.child("w:rPr").cloned().map(Rc::new);
                    self.push(Self::object("field", f.text, f.nodes), &rpr, wrap, tracked);
                }
                return;
            }
        }
        let rpr = r.child("w:rPr").cloned().map(Rc::new);
        let alone = |child: &El| {
            let mut run = El::new("w:r");
            run.children.extend(r.child("w:rPr").cloned().map(Node::from));
            run.child_of(child.clone())
        };
        for c in r.els() {
            match c.name.as_str() {
                "w:rPr" | "w:lastRenderedPageBreak" | "w:fldChar" | "w:instrText" => {}
                "w:t" | "w:delText" => {
                    for ch in c.text().chars() {
                        self.push(Piece::Char(if ch == '\n' { ' ' } else { ch }), &rpr, wrap, tracked);
                    }
                }
                "w:tab" => self.push(Piece::Char('\t'), &rpr, wrap, tracked),
                "w:cr" => self.push(Piece::Char('\n'), &rpr, wrap, tracked),
                "w:br" => match c.attr("w:type") {
                    Some("page") => self.push(Self::object("page_break", String::new(), vec![alone(c).into()]), &rpr, wrap, tracked),
                    Some("column") => self.push(Self::object("column_break", String::new(), vec![alone(c).into()]), &rpr, wrap, tracked),
                    _ => self.push(Piece::Char('\n'), &rpr, wrap, tracked),
                },
                "w:noBreakHyphen" => self.push(Piece::Char('\u{2011}'), &rpr, wrap, tracked),
                "w:softHyphen" => self.push(Piece::Char('\u{ad}'), &rpr, wrap, tracked),
                "w:commentReference" | "w:annotationRef" => self.push(Piece::Marker(alone(c)), &rpr, wrap, tracked),
                "w:footnoteReference" | "w:endnoteReference" => {
                    let id = c.attr("w:id").unwrap_or_default().to_string();
                    self.push(Self::object("footnote", id, vec![alone(c).into()]), &rpr, wrap, tracked);
                }
                "w:drawing" | "w:pict" | "w:object" | "mc:AlternateContent" => {
                    let piece = self.drawing(alone(c), c);
                    self.push(piece, &rpr, wrap, tracked);
                }
                "w:sym" => self.push(Self::object("symbol", "\u{25a1}".into(), vec![alone(c).into()]), &rpr, wrap, tracked),
                _ => self.push(Self::object("object", String::new(), vec![alone(c).into()]), &rpr, wrap, tracked),
            }
        }
    }

    fn lock_field(&mut self) {
        self.locked = Some("These lines are written automatically, so they can't be edited by hand.".into());
    }

    fn children(&mut self, parent: &El, wrap: &Option<Rc<El>>, tracked: &Option<Tracked>) {
        for c in parent.els() {
            match c.name.as_str() {
                "w:pPr" | "w:proofErr" => {}
                "w:r" => self.run(c, wrap, tracked),
                "w:hyperlink" => {
                    let mut shell = c.clone();
                    shell.children.clear();
                    self.children(c, &Some(Rc::new(shell)), tracked);
                }
                "w:ins" | "w:del" | "w:moveTo" | "w:moveFrom" => {
                    let kind = if matches!(c.name.as_str(), "w:ins" | "w:moveTo") { "insert" } else { "delete" };
                    let t = Tracked { kind: kind.into(), author: c.attr("w:author").unwrap_or("Unknown").into() };
                    self.children(c, wrap, &Some(t));
                }
                "w:sdt" => {
                    let text = c.child("w:sdtContent").map(El::text).unwrap_or_default();
                    let tag = c.path(&["w:sdtPr", "w:tag"]).and_then(|t| t.attr("w:val")).and_then(|t| t.strip_prefix(FIGURE_TAG));
                    let rpr = c.path(&["w:sdtContent", "w:r", "w:rPr"]).cloned().map(Rc::new);
                    let piece = match tag {
                        Some(id) => Piece::Figure { id: id.into(), text, el: c.clone() },
                        None => Self::object("control", text, vec![c.clone().into()]),
                    };
                    self.push(piece, &rpr, wrap, tracked);
                }
                "w:fldSimple" => {
                    let rpr = c.path(&["w:r", "w:rPr"]).cloned().map(Rc::new);
                    self.push(Self::object("field", c.text(), vec![c.clone().into()]), &rpr, wrap, tracked);
                }
                "m:oMath" | "m:oMathPara" => self.push(Self::object("equation", c.text(), vec![c.clone().into()]), &None, wrap, tracked),
                "w:smartTag" | "w:customXml" | "w:bdo" | "w:dir" => self.children(c, wrap, tracked),
                "w:bookmarkStart"
                | "w:bookmarkEnd"
                | "w:commentRangeStart"
                | "w:commentRangeEnd"
                | "w:permStart"
                | "w:permEnd"
                | "w:moveFromRangeStart"
                | "w:moveFromRangeEnd"
                | "w:moveToRangeStart"
                | "w:moveToRangeEnd" => self.push(Piece::Marker(c.clone()), &None, &None, &None),
                _ => self.push(Self::object("object", String::new(), vec![c.clone().into()]), &None, wrap, tracked),
            }
        }
    }
}

/// Turns pieces back into runs, joining neighbours that share formatting.
pub(crate) fn runs(units: &[Unit]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let wrap = units[i].wrap.clone();
        let end = units[i..].iter().position(|u| u.wrap != wrap).map_or(units.len(), |n| i + n);
        let inner = plain_runs(&units[i..end]);
        match wrap {
            Some(w) => {
                let mut el = (*w).clone();
                el.children = inner;
                out.push(el.into());
            }
            None => out.extend(inner),
        }
        i = end;
    }
    out
}

fn plain_runs(units: &[Unit]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    let mut i = 0;
    while i < units.len() {
        match &units[i].piece {
            Piece::Marker(el) => out.push(el.clone().into()),
            Piece::Object { xml, .. } => out.extend(xml.iter().cloned()),
            Piece::Figure { el, .. } => out.push(el.clone().into()),
            Piece::Char(_) => {
                let rpr = &units[i].rpr;
                let mut run = El::new("w:r");
                run.children.extend(rpr.as_ref().map(|r| Node::from((**r).clone())));
                let mut text = String::new();
                let flush = |text: &mut String, run: &mut El| {
                    if !text.is_empty() {
                        run.children.push(El::new("w:t").with("xml:space", "preserve").text_node(text).into());
                        text.clear();
                    }
                };
                while let Some(Unit { piece: Piece::Char(c), rpr: r, .. }) = units.get(i) {
                    if r != rpr {
                        break;
                    }
                    match c {
                        '\t' | '\n' => {
                            flush(&mut text, &mut run);
                            run.children.push(El::new(if *c == '\t' { "w:tab" } else { "w:br" }).into());
                        }
                        c => text.push(*c),
                    }
                    i += 1;
                }
                flush(&mut text, &mut run);
                out.push(run.into());
                continue;
            }
        }
        i += 1;
    }
    out
}

pub(crate) fn plain(units: &[Unit]) -> String {
    let mut s = String::new();
    for u in units.iter().filter(|u| u.tracked.as_ref().is_none_or(|t| t.kind != "delete")) {
        match &u.piece {
            Piece::Char(c) => s.push(*c),
            Piece::Object { kind, text, .. } if !matches!(*kind, "footnote" | "symbol") => s.push_str(text),
            Piece::Figure { text, .. } => s.push_str(text),
            _ => {}
        }
    }
    s
}

// -------------------------------------------------------------------------------------- document

pub struct Document {
    pub(crate) pkg: Package,
    pub(crate) part: String,
    pub(crate) doc: Doc,
    styles: Styles,
}

pub(crate) fn para_id(p: &El) -> &str {
    p.attr("w14:paraId").unwrap_or_default()
}
/// Tables are addressed by the first paragraph in them.
pub(crate) fn table_id(t: &El) -> String {
    format!("t{}", t.find("w:p").map(para_id).unwrap_or_default())
}

fn valid_id(id: &str) -> bool {
    id.len() == 8 && u32::from_str_radix(id, 16).is_ok_and(|n| n > 0 && n < 0x8000_0000)
}

/// Gives every paragraph the hidden marker Word uses to tell paragraphs apart, where it is missing.
pub fn prepare(mut pkg: Package) -> Result<Package> {
    let part = pkg.main_part()?;
    let mut doc = pkg.xml(&part)?;
    if doc.root.name != "w:document" {
        return Err(bad("This document uses an uncommon variant of the Word format. Open it in Word, save it as .docx and try again."));
    }
    let mut seen = HashSet::new();
    let mut changed = false;
    let mut n = 0u32;
    doc.root.walk_mut(&mut |e| {
        if e.name != "w:p" {
            return;
        }
        n += 1;
        let ok = e.attr("w14:paraId").is_some_and(|id| valid_id(id) && !seen.contains(id));
        if !ok {
            let mut salt = 0u32;
            let id = loop {
                let h = short_hash(&format!("{part}/{n}/{salt}"));
                let id = format!("{:08X}", u32::from_str_radix(&h[..8], 16).unwrap_or(1) & 0x7fff_ffff);
                if valid_id(&id) && !seen.contains(&id) {
                    break id;
                }
                salt += 1;
            };
            e.set("w14:paraId", id);
            changed = true;
        }
        seen.insert(e.attr("w14:paraId").unwrap_or_default().to_string());
    });
    if changed {
        let r = &mut doc.root;
        r.set("xmlns:w14", "http://schemas.microsoft.com/office/word/2010/wordml");
        r.set("xmlns:mc", "http://schemas.openxmlformats.org/markup-compatibility/2006");
        let ignorable = r.attr("mc:Ignorable").unwrap_or_default().to_string();
        if !ignorable.split(' ').any(|p| p == "w14") {
            r.set("mc:Ignorable", format!("{ignorable} w14").trim());
        }
        pkg.set(&part, doc.to_bytes());
    }
    Ok(pkg)
}

impl Document {
    pub fn open(pkg: Package) -> Result<Document> {
        let part = pkg.main_part()?;
        let doc = pkg.xml(&part)?;
        if doc.root.child("w:body").is_none() {
            return Err(bad("This Word document has no body"));
        }
        let styles = Styles::load(&pkg, &part)?;
        Ok(Document { pkg, part, doc, styles })
    }

    pub fn finish(mut self) -> Package {
        self.pkg.set(&self.part, self.doc.to_bytes());
        self.pkg
    }

    /// The file as it is now. The document stays open.
    pub fn package(&mut self) -> Package {
        self.pkg.set(&self.part, self.doc.to_bytes());
        self.pkg.clone()
    }

    fn body(&self) -> &El {
        self.doc.root.child("w:body").unwrap_or(&self.doc.root)
    }

    pub(crate) fn units(&self, p: &El) -> (Vec<Unit>, Option<String>) {
        let mut r = UnitReader { pkg: &self.pkg, part: &self.part, units: Vec::new(), field: None, locked: None };
        r.children(p, &None, &None);
        if r.field.is_some() {
            r.lock_field();
        }
        let tracked = r.units.iter().any(|u| u.tracked.is_some())
            || p.path(&["w:pPr", "w:rPr"]).is_some_and(|m| m.child("w:ins").is_some() || m.child("w:del").is_some());
        if tracked && r.locked.is_none() {
            r.locked = Some("This paragraph has tracked changes from Word. Accept or decline them before editing it.".into());
        }
        (r.units, r.locked)
    }

    fn style_of(&self, p: &El) -> String {
        p.path(&["w:pPr", "w:pStyle"])
            .and_then(|e| e.attr("w:val"))
            .filter(|s| self.styles.all.contains_key(*s))
            .unwrap_or(&self.styles.normal)
            .to_string()
    }

    fn link_of(&self, wrap: &Option<Rc<El>>) -> Option<String> {
        let w = wrap.as_ref()?;
        match w.attr("r:id") {
            Some(id) => self.pkg.rel(&self.part, id).map(|r| r.target),
            None => w.attr("w:anchor").map(|a| format!("#{a}")),
        }
    }

    fn content(&self, p: &El, units: &[Unit]) -> Paragraph {
        let style = self.style_of(p);
        let direct = para_props(p.child("w:pPr"));
        let list = direct.num.clone().or_else(|| self.styles.para(&style).num).filter(|l| l.num != "0");
        let mut inlines: Vec<Inline> = Vec::new();
        let mut last: Option<(&Unit, Marks)> = None;
        for u in units {
            let marks = match &last {
                Some((prev, m)) if prev.rpr == u.rpr && prev.wrap == u.wrap => m.clone(),
                _ => self.styles.marks(u.rpr.as_deref(), &style, self.link_of(&u.wrap)),
            };
            match &u.piece {
                Piece::Marker(_) => continue,
                Piece::Char(c) => match inlines.last_mut() {
                    Some(Inline::Text { text, marks: m, tracked }) if *m == marks && *tracked == u.tracked => text.push(*c),
                    _ => inlines.push(Inline::Text { text: c.to_string(), marks: marks.clone(), tracked: u.tracked.clone() }),
                },
                Piece::Object { id, kind, text, src, size, alt, .. } => inlines.push(Inline::Object {
                    id: id.clone(),
                    kind: kind.to_string(),
                    text: text.clone(),
                    src: src.clone(),
                    width: size.map(|s| s.0),
                    height: size.map(|s| s.1),
                    alt: alt.clone(),
                }),
                Piece::Figure { id, text, .. } => inlines.push(Inline::Figure { id: id.clone(), text: text.clone(), marks: marks.clone() }),
            }
            last = Some((u, marks));
        }
        Paragraph {
            style: Some(style),
            align: direct.align,
            list,
            indent: direct.left,
            line: direct.line,
            page_break: direct.page_break.unwrap_or(false),
            inlines,
            text: None,
        }
    }

    fn paragraph_block(&self, p: &El) -> ParagraphBlock {
        let (units, locked) = self.units(p);
        let mut layout = para_props(p.child("w:pPr"));
        // These travel with the editable part of the paragraph.
        (layout.align, layout.left, layout.line) = (None, None, None);
        let tracked = units.iter().any(|u| u.tracked.is_some());
        ParagraphBlock { id: para_id(p).into(), hash: short_hash(&p.xml()), content: self.content(p, &units), layout, locked, tracked }
    }

    fn blocks(&self, parent: &El) -> Vec<Block> {
        let mut out = Vec::new();
        for e in parent.els() {
            match e.name.as_str() {
                "w:p" => out.push(Block::Paragraph(self.paragraph_block(e))),
                "w:tbl" => out.push(Block::Table(self.table_block(e))),
                "w:sdt" => {
                    let mut inside = e.child("w:sdtContent").map(|c| self.blocks(c)).unwrap_or_default();
                    if is_contents(e) {
                        for b in &mut inside {
                            if let Block::Paragraph(p) = b {
                                p.locked =
                                    Some("The contents come from the headings. Choose Update Table of Contents in the Insert menu.".into());
                            }
                        }
                    }
                    out.extend(inside);
                }
                "w:customXml" | "w:ins" | "w:moveTo" => out.extend(self.blocks(e)),
                "w:altChunk" | "mc:AlternateContent" | "m:oMathPara" => {
                    out.push(Block::Other { id: short_hash(&e.xml()), label: "Embedded content".into() })
                }
                _ => {}
            }
        }
        out
    }

    fn table_block(&self, t: &El) -> TableBlock {
        let pr = t.child("w:tblPr");
        let style = pr.and_then(|p| p.child("w:tblStyle")).and_then(|s| s.attr("w:val")).unwrap_or_default();
        let rel = self.pkg.rel_of_kind(&self.part, "/styles");
        let sheet = rel.and_then(|r| self.pkg.xml(&r.target).ok());
        let find_style = |id: &str| sheet.as_ref().and_then(|s| s.root.named("w:style").find(|e| e.attr("w:styleId") == Some(id)).cloned());
        let mut chain = Vec::new();
        let mut next = find_style(style);
        while let Some(s) = next {
            next = s.child("w:basedOn").and_then(|b| b.attr("w:val")).filter(|_| chain.len() < 10).and_then(find_style);
            chain.push(s);
        }
        let border = |b: &El| {
            b.els()
                .find(|e| !matches!(e.attr("w:val"), None | Some("nil" | "none")))
                .map(|e| hex_color(e.attr("w:color")).unwrap_or_else(|| "000000".into()))
        };
        let borders = pr
            .and_then(|p| p.child("w:tblBorders"))
            .or_else(|| chain.iter().find_map(|s| s.path(&["w:tblPr", "w:tblBorders"])))
            .and_then(border)
            .or_else(|| t.find("w:tcBorders").and_then(border));
        let look = pr.and_then(|p| p.child("w:tblLook"));
        let first_row_on = look.is_none_or(|l| l.attr("w:firstRow") != Some("0"));
        let first_row =
            chain.iter().find_map(|s| s.named("w:tblStylePr").find(|p| p.attr("w:type") == Some("firstRow"))).filter(|_| first_row_on);

        let grid: Vec<f64> =
            t.child("w:tblGrid").map(|g| g.named("w:gridCol").map(|c| c.num("w:w").unwrap_or(1440.0) / 20.0).collect()).unwrap_or_default();
        let mut rows: Vec<TableRow> = Vec::new();
        // For each grid column, the row and cell that a vertical merge continues from.
        let mut open: HashMap<u32, (usize, usize)> = HashMap::new();
        for tr in t.named("w:tr") {
            let r = rows.len();
            let header = tr.path(&["w:trPr", "w:tblHeader"]).is_some();
            let mut cells = Vec::new();
            let mut col = tr.path(&["w:trPr", "w:gridBefore"]).and_then(|e| e.num("w:val")).unwrap_or(0.0) as u32;
            for tc in tr.named("w:tc") {
                let p = tc.child("w:tcPr");
                let span = p.and_then(|p| p.child("w:gridSpan")).and_then(|e| e.num("w:val")).unwrap_or(1.0).max(1.0) as u32;
                let merge = p.and_then(|p| p.child("w:vMerge"));
                let continues = merge.is_some_and(|m| m.attr("w:val") != Some("restart"));
                if let Some((or, oc)) = open.get(&col).copied().filter(|_| continues) {
                    if let Some(c) = rows.get_mut(or).and_then(|row: &mut TableRow| row.cells.get_mut(oc)) {
                        c.rows += 1;
                    }
                } else {
                    match merge {
                        Some(_) => open.insert(col, (r, cells.len())),
                        None => open.remove(&col),
                    };
                    let head = first_row.filter(|_| r == 0);
                    let head_run = head.map(|h| self.styles.run_props(h.child("w:rPr"))).unwrap_or_default();
                    cells.push(TableCell {
                        span,
                        rows: 1,
                        fill: hex_color(p.and_then(|p| p.child("w:shd")).and_then(|s| s.attr("w:fill")))
                            .or_else(|| hex_color(head.and_then(|h| h.path(&["w:tcPr", "w:shd"])).and_then(|s| s.attr("w:fill")))),
                        color: head_run.color.filter(|c| !c.is_empty()),
                        bold: head_run.bold.unwrap_or(false),
                        valign: p
                            .and_then(|p| p.child("w:vAlign"))
                            .and_then(|v| v.attr("w:val"))
                            .map(|v| if v == "center" { "middle".into() } else { v.into() }),
                        blocks: self.blocks(tc),
                    });
                }
                col += span;
            }
            rows.push(TableRow { header, cells });
        }
        TableBlock { id: table_id(t), hash: short_hash(&t.xml()), columns: grid, borders, rows }
    }

    pub fn block(&self, id: &str) -> Option<Block> {
        let el = self.doc.root.at(&self.locate(id).ok()?)?;
        Some(if el.name == "w:tbl" { Block::Table(self.table_block(el)) } else { Block::Paragraph(self.paragraph_block(el)) })
    }

    fn header_text(&self, kind: &str) -> (String, bool, bool) {
        let sect = self.body().child("w:sectPr");
        let Some(id) = sect.and_then(|s| s.named(kind).find(|h| h.attr("w:type") == Some("default"))).and_then(|h| h.attr("r:id")) else {
            return (String::new(), false, true);
        };
        let Some(doc) = self.pkg.rel(&self.part, id).and_then(|r| self.pkg.xml(&r.target).ok()) else {
            return (String::new(), false, true);
        };
        let mut lines = Vec::new();
        let (mut numbers, mut simple) = (false, true);
        for e in doc.root.els() {
            if e.name != "w:p" {
                simple = false;
                continue;
            }
            let (units, _) = self.units(e);
            let mut text = String::new();
            for u in &units {
                match &u.piece {
                    Piece::Char(c) => text.push(*c),
                    Piece::Object { kind: "field", xml, .. } => {
                        let mut raw = String::new();
                        xml.iter().for_each(|n| n.write(&mut raw));
                        numbers |= raw.contains("PAGE");
                        simple &= raw.contains("PAGE");
                    }
                    Piece::Object { .. } => simple = false,
                    _ => {}
                }
            }
            lines.push(text.trim_end().to_string());
        }
        (lines.join("\n").trim().to_string(), numbers, simple)
    }

    pub fn page(&self) -> Page {
        let sect = self.body().child("w:sectPr");
        let get = |el: &str, attr: &str, default: f64| sect.and_then(|s| s.child(el)).and_then(|e| e.num(attr)).unwrap_or(default) / 20.0;
        let (header, h_num, h_ok) = self.header_text("w:headerReference");
        let (footer, f_num, f_ok) = self.header_text("w:footerReference");
        Page {
            width: get("w:pgSz", "w:w", 11906.0),
            height: get("w:pgSz", "w:h", 16838.0),
            top: get("w:pgMar", "w:top", 1440.0).abs(),
            right: get("w:pgMar", "w:right", 1440.0),
            bottom: get("w:pgMar", "w:bottom", 1440.0).abs(),
            left: get("w:pgMar", "w:left", 1440.0),
            header,
            footer,
            page_numbers: h_num || f_num,
            header_editable: h_ok && f_ok,
        }
    }

    pub fn view(&self) -> View {
        let base = &self.styles.base_run;
        let styles = self
            .styles
            .all
            .iter()
            .filter(|(_, d)| d.kind == "paragraph")
            .map(|(id, d)| {
                let (r, p) = (self.styles.run(id).over(base), self.styles.para(id));
                StyleView {
                    id: id.clone(),
                    name: nice_name(&d.name),
                    listed: !d.hidden,
                    next: d.next.clone().unwrap_or_else(|| id.clone()),
                    outline: p.outline.filter(|o| *o < 9),
                    font: r.font.unwrap_or_else(|| "Times New Roman".into()),
                    size: r.size.unwrap_or(10.0),
                    bold: r.bold.unwrap_or(false),
                    italic: r.italic.unwrap_or(false),
                    underline: r.underline.unwrap_or(false),
                    color: r.color.filter(|c| !c.is_empty()),
                    para: p,
                }
            })
            .collect();
        View {
            page: self.page(),
            styles,
            lists: self.lists(),
            blocks: self.blocks(self.body()),
            footnotes: self.footnotes(),
            contents: self.contents_at().and_then(|i| self.body().children[i].el()?.find("w:p").map(|p| para_id(p).to_string())),
        }
    }

    fn footnotes(&self) -> IndexMap<String, String> {
        let Some(doc) = self.pkg.rel_of_kind(&self.part, "/footnotes").and_then(|r| self.pkg.xml(&r.target).ok()) else {
            return IndexMap::new();
        };
        doc.root
            .named("w:footnote")
            .filter(|f| f.attr("w:type").is_none())
            .filter_map(|f| Some((f.attr("w:id")?.to_string(), f.text().trim().to_string())))
            .collect()
    }

    pub fn lists(&self) -> IndexMap<String, Vec<ListLevel>> {
        let Some(doc) = self.pkg.rel_of_kind(&self.part, "/numbering").and_then(|r| self.pkg.xml(&r.target).ok()) else {
            return IndexMap::new();
        };
        let mut out = IndexMap::new();
        for num in doc.root.named("w:num") {
            let (Some(id), Some(abs)) = (num.attr("w:numId"), num.child("w:abstractNumId").and_then(|a| a.attr("w:val"))) else { continue };
            let Some(def) = doc.root.named("w:abstractNum").find(|a| a.attr("w:abstractNumId") == Some(abs)) else { continue };
            let levels = def
                .named("w:lvl")
                .map(|l| {
                    let own = num.named("w:lvlOverride").find(|o| o.attr("w:ilvl") == l.attr("w:ilvl"));
                    let start = own.and_then(|o| o.child("w:startOverride")).and_then(|e| e.num("w:val"));
                    let l = own.and_then(|o| o.child("w:lvl")).unwrap_or(l);
                    let val = |n: &str| l.child(n).and_then(|e| e.attr("w:val")).unwrap_or_default().to_string();
                    let ind = l.path(&["w:pPr", "w:ind"]);
                    ListLevel {
                        format: val("w:numFmt"),
                        text: val("w:lvlText"),
                        start: start.or_else(|| l.child("w:start").and_then(|e| e.num("w:val"))).unwrap_or(1.0) as u32,
                        left: twips(ind, &["w:left", "w:start"]).unwrap_or(0.0),
                        hanging: twips(ind, &["w:hanging"]).unwrap_or(0.0),
                    }
                })
                .collect();
            out.insert(id.to_string(), levels);
        }
        out
    }

    /// Every paragraph as plain text, in reading order.
    pub fn text(&self) -> Vec<TextBlock> {
        let mut out = Vec::new();
        let mut heading = String::new();
        self.collect_text(self.body(), None, &mut heading, &mut out);
        out
    }

    fn collect_text(&self, parent: &El, place: Option<&str>, heading: &mut String, out: &mut Vec<TextBlock>) {
        for e in parent.els() {
            match e.name.as_str() {
                "w:p" => {
                    let (units, locked) = self.units(e);
                    let style = self.style_of(e);
                    let level = self.styles.para(&style).outline.filter(|o| *o < 9);
                    let text = plain(&units);
                    let under = if heading.is_empty() { "Opening".to_string() } else { heading.clone() };
                    if level.is_some() && !text.trim().is_empty() {
                        *heading = text.trim().to_string();
                    }
                    out.push(TextBlock {
                        id: para_id(e).into(),
                        hash: short_hash(&e.xml()),
                        style: self.styles.all.get(&style).map(|s| nice_name(&s.name)).unwrap_or(style),
                        place: match place {
                            Some(p) => format!("{under}, {p}"),
                            None if level.is_some() => "Heading".into(),
                            None => under,
                        },
                        text,
                        heading: level.map(|l| l + 1),
                        locked,
                    });
                }
                "w:tbl" => {
                    for (r, tr) in e.named("w:tr").enumerate() {
                        for (c, tc) in tr.named("w:tc").enumerate() {
                            self.collect_text(tc, Some(&format!("table row {}, column {}", r + 1, c + 1)), heading, out);
                        }
                    }
                }
                "w:sdt" => {
                    if let Some(c) = e.child("w:sdtContent") {
                        self.collect_text(c, place, heading, out);
                    }
                }
                "w:customXml" | "w:ins" | "w:moveTo" => self.collect_text(e, place, heading, out),
                _ => {}
            }
        }
    }

    /// Every linked figure in the document: figure id, block id and the text shown.
    pub fn figures(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        self.body().walk(&mut |e| {
            if e.name == "w:p" {
                for s in e.named("w:sdt").chain(e.named("w:hyperlink").flat_map(|h| h.els())) {
                    if let Some(id) = s.path(&["w:sdtPr", "w:tag"]).and_then(|t| t.attr("w:val")).and_then(|t| t.strip_prefix(FIGURE_TAG)) {
                        out.push((id.into(), para_id(e).into(), s.child("w:sdtContent").map(El::text).unwrap_or_default()));
                    }
                }
            }
        });
        out
    }

    pub fn rename_figures(&mut self, ids: &std::collections::HashMap<String, String>) {
        self.doc.root.walk_mut(&mut |e| {
            if e.name == "w:tag"
                && let Some(new) = e.attr("w:val").and_then(|v| v.strip_prefix(FIGURE_TAG)).and_then(|id| ids.get(id))
            {
                e.set("w:val", format!("{FIGURE_TAG}{new}"));
            }
        });
    }

    /// An edit that turns part of a paragraph's text into a linked figure.
    pub fn link_op(&self, target: &str, from: usize, len: usize, figure: &str, text: &str) -> Result<Op> {
        let p = self
            .doc
            .root
            .at(&self.locate(target)?)
            .filter(|e| e.name == "w:p")
            .ok_or_else(|| invalid("Choose a number inside a paragraph"))?;
        let mut paragraph = self.content(p, &self.units(p).0);
        let (mut at, mut done) = (0, false);
        let mut out = Vec::new();
        for i in paragraph.inlines {
            match i {
                // The same text that `plain` counts: struck-out text and note marks are not in it.
                Inline::Text { tracked: Some(ref t), .. } if t.kind == "delete" => out.push(i),
                Inline::Object { ref kind, .. } if matches!(kind.as_str(), "footnote" | "symbol") => out.push(i),
                Inline::Text { text: t, marks, tracked } => {
                    let n = t.chars().count();
                    let start = at;
                    at += n;
                    if done || from < start || from + len > start + n {
                        out.push(Inline::Text { text: t, marks, tracked });
                        continue;
                    }
                    done = true;
                    let k = from - start;
                    let piece = |a: usize, z: usize| Inline::Text {
                        text: t.chars().skip(a).take(z - a).collect(),
                        marks: marks.clone(),
                        tracked: tracked.clone(),
                    };
                    out.extend((k > 0).then(|| piece(0, k)));
                    out.push(Inline::Figure { id: figure.into(), text: text.into(), marks: marks.clone() });
                    out.extend((k + len < n).then(|| piece(k + len, n)));
                }
                Inline::Figure { ref text, .. } | Inline::Object { ref text, .. } => {
                    at += text.chars().count();
                    out.push(i);
                }
            }
        }
        if !done {
            return Err(invalid("Choose a number inside one piece of text"));
        }
        paragraph.inlines = out;
        Ok(Op::ReplaceParagraph { block: target.into(), base: Some(short_hash(&p.xml())), paragraph })
    }

    /// The source of an object, so that a deletion can be undone later.
    pub fn object_xml(&self, id: &str) -> Option<String> {
        let mut found = None;
        self.body().walk(&mut |e| {
            if e.name == "w:p" && found.is_none() && e.els().any(|c| c.name != "w:pPr") {
                found = self.units(e).0.into_iter().find_map(|u| match u.piece {
                    Piece::Object { id: i, xml, .. } if i == id => {
                        let mut s = String::new();
                        xml.iter().for_each(|n| n.write(&mut s));
                        Some(s)
                    }
                    _ => None,
                });
            }
        });
        found
    }

    // -------------------------------------------------------------------------------- editing

    pub(crate) fn locate(&self, id: &str) -> Result<Vec<usize>> {
        let gone = || missing("That part of the document is no longer there");
        match id.strip_prefix('t').filter(|r| r.len() == 8) {
            Some(first) => self.doc.root.path_to(&|e: &El| e.name == "w:tbl" && e.find("w:p").is_some_and(|p| para_id(p) == first)),
            None => self.doc.root.path_to(&|e: &El| e.name == "w:p" && para_id(e) == id),
        }
        .ok_or_else(gone)
    }

    fn el(&self, path: &[usize]) -> Result<&El> {
        self.doc.root.at(path).ok_or_else(|| missing("That part of the document is no longer there"))
    }
    fn el_mut(&mut self, path: &[usize]) -> Result<&mut El> {
        self.doc.root.at_mut(path).ok_or_else(|| missing("That part of the document is no longer there"))
    }

    fn check(&self, path: &[usize], base: &Option<String>, what: &str) -> Result<()> {
        match base {
            Some(b) if *b != short_hash(&self.el(path)?.xml()) => Err(Error::Conflict { what: what.into() }),
            _ => Ok(()),
        }
    }

    fn new_id(&self, wanted: &Option<String>) -> Result<String> {
        if let Some(id) = wanted {
            let id = id.to_uppercase();
            if !valid_id(&id) {
                return Err(invalid("A new paragraph's id must be eight hexadecimal digits below 80000000"));
            }
            if self.locate(&id).is_ok() {
                return Err(invalid("A paragraph with that id already exists"));
            }
            return Ok(id);
        }
        let body = self.body().xml();
        let id = (0u32..)
            .map(|n| format!("{:08X}", u32::from_str_radix(&short_hash(&format!("{body}{n}"))[..8], 16).unwrap_or(1) & 0x7fff_ffff))
            .find(|id| valid_id(id) && self.locate(id).is_err());
        id.ok_or_else(|| invalid("No free paragraph id"))
    }

    fn place(&self, id: &str) -> String {
        self.text().into_iter().find(|t| t.id == id).map(|t| t.place).unwrap_or_default()
    }

    /// Puts a new block after another, or at the start.
    fn insert_after(&mut self, after: &Option<String>, el: El) -> Result<()> {
        match after.as_deref() {
            Some(a) if a != "start" => {
                let mut path = self.locate(a)?;
                let at = path.pop().unwrap_or(0);
                self.el_mut(&path)?.children.insert(at + 1, el.into());
            }
            start => {
                let body = self.doc.root.child_mut("w:body").ok_or_else(|| bad("This Word document has no body"))?;
                // The page settings close the document, so its last place is just before them.
                let end = body.children.iter().position(|n| n.el().is_some_and(|e| e.name == "w:sectPr")).unwrap_or(body.children.len());
                body.children.insert(if start.is_some() { 0 } else { end }, el.into());
            }
        }
        Ok(())
    }

    pub fn apply(&mut self, op: &Op, older: FindObject) -> Result<Vec<Change>> {
        let one =
            |target: &str, place: String, before: String, after: String| Ok(vec![Change { target: target.into(), place, before, after }]);
        match op {
            Op::ReplaceParagraph { block, base, paragraph } => {
                let place = self.place(block);
                let (before, after) = self.replace(block, base, paragraph, true, older)?;
                one(block, place, before, after)
            }
            Op::SetText { block, base, text } => {
                let place = self.place(block);
                let path = self.locate(block)?;
                self.check(&path, base, "This paragraph")?;
                let (units, _) = self.units(self.el(&path)?);
                let mut p = self.content(self.el(&path)?, &units);
                p.inlines = split_figures(&units, text)?;
                let (before, after) = self.replace(block, base, &p, false, older)?;
                one(block, place, before, after)
            }
            Op::InsertParagraph { after, id, paragraph } => {
                let id = self.new_id(id)?;
                self.insert_after(after, El::new("w:p").with("w14:paraId", &id))?;
                let mut p = paragraph.clone();
                if let Some(t) = p.text.take() {
                    p.inlines.push(Inline::Text { text: t, marks: Marks::default(), tracked: None });
                }
                let (_, text) = self.replace(&id, &None, &p, true, older)?;
                let place = self.place(&id);
                one(&id, place, String::new(), text)
            }
            Op::DeleteBlock { block, base } => {
                let path = self.locate(block)?;
                self.check(&path, base, "This paragraph")?;
                let el = self.el(&path)?;
                if el.find("w:sectPr").is_some() {
                    return Err(Error::Unsupported(
                        "This paragraph ends a section and holds its page setup, so it can't be deleted here.".into(),
                    ));
                }
                let place = self.place(block.strip_prefix('t').unwrap_or(block));
                let before = if el.name == "w:tbl" { table_text(el) } else { plain(&self.units(el).0) };
                let (at, parent) = path.split_last().ok_or_else(|| missing("Nothing to delete"))?;
                let parent = self.el_mut(parent)?;
                let last = parent.els().filter(|e| matches!(e.name.as_str(), "w:p" | "w:tbl")).count() == 1;
                if last && let Some(Node::El(el)) = parent.children.get_mut(*at) {
                    // A document or a table cell must keep at least one paragraph.
                    el.children.clear();
                } else {
                    parent.children.remove(*at);
                }
                one(block, place, before, String::new())
            }
            Op::InsertTable { after, id, rows } => {
                let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
                if rows.is_empty() || cols == 0 || cols > 63 || rows.len() > 2000 {
                    return Err(invalid("A table needs between 1 and 63 columns and up to 2,000 rows"));
                }
                self.ensure_style("TableGrid")?;
                let page = self.page();
                let width = (page.width - page.left - page.right) * 20.0;
                let mut t =
                    El::parse("<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr></w:tbl>")?;
                let mut grid = El::new("w:tblGrid");
                (0..cols).for_each(|_| grid.children.push(El::new("w:gridCol").with("w:w", (width / cols as f64).round()).into()));
                t.children.push(grid.into());
                let first = self.new_id(id)?;
                let seed = u32::from_str_radix(&first, 16).unwrap_or(1);
                for (r, row) in rows.iter().enumerate() {
                    let mut tr = El::new("w:tr");
                    if r == 0 {
                        tr.children.push(El::parse("<w:trPr><w:tblHeader/></w:trPr>")?.into());
                    }
                    for c in 0..cols {
                        let id = format!("{:08X}", ((seed + (r * cols + c) as u32) & 0x7fff_ffff).max(1));
                        let mut p = El::new("w:p").with("w14:paraId", id);
                        let text = row.get(c).map(String::as_str).unwrap_or_default();
                        if !text.is_empty() {
                            let bold = if r == 0 { "<w:rPr><w:b/><w:bCs/></w:rPr>" } else { "" };
                            p.children.push(
                                El::parse(&format!("<w:r>{bold}<w:t xml:space=\"preserve\">{}</w:t></w:r>", crate::xml::escape(text)))?
                                    .into(),
                            );
                        }
                        let pr = El::parse(&format!("<w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr>", (width / cols as f64).round()))?;
                        tr.children.push(El::new("w:tc").child_of(pr).child_of(p).into());
                    }
                    t.children.push(tr.into());
                }
                let text = table_text(&t);
                self.insert_after(after, t)?;
                // Word needs a paragraph between a table and whatever ends the document or cell.
                let path = self.locate(&format!("t{first}"))?;
                let (at, parent) = path.split_last().ok_or_else(|| missing("Table not found"))?;
                if !self.el(parent)?.children[at + 1..].iter().filter_map(Node::el).any(|e| e.name == "w:p") {
                    let pid = self.new_id(&None)?;
                    self.el_mut(parent)?.children.insert(at + 1, El::new("w:p").with("w14:paraId", pid).into());
                }
                let place = self.place(&first);
                one(&format!("t{first}"), place, String::new(), text)
            }
            Op::EditTable { block, base, action, at } => {
                let path = self.locate(block)?;
                self.check(&path, base, "This table")?;
                let before = table_text(self.el(&path)?);
                let fresh = self.new_id(&None)?;
                edit_table(self.el_mut(&path)?, *action, *at, u32::from_str_radix(&fresh, 16).unwrap_or(1))?;
                let after = table_text(self.el(&path)?);
                let place = self.place(block.trim_start_matches('t'));
                one(block, place, before, after)
            }
            Op::InsertImage { after, id, data, alt } => {
                let bytes = crate::base64_decode(data).ok_or_else(|| invalid("The image data could not be read"))?;
                let (w, h) = image_size(&bytes).ok_or_else(|| invalid("Only PNG, JPEG and GIF images can be inserted"))?;
                let page = self.page();
                let max = page.width - page.left - page.right;
                let (w, h) = (w as f64 * 0.75, h as f64 * 0.75);
                let k = (max / w).min((page.height - page.top - page.bottom) * 0.9 / h).min(1.0);
                let dir = self.part.rsplit_once('/').map_or("word", |(d, _)| d).to_string();
                let name = self.pkg.add_media(&format!("{dir}/media"), bytes)?;
                let rid = self.pkg.add_rel(&self.part.clone(), &format!("{REL}/image"), &name, false)?;
                let n = self.next_drawing_id();
                let (cx, cy) = ((w * k * 12700.0).round(), (h * k * 12700.0).round());
                let alt_x = crate::xml::escape(alt);
                let run = El::parse(&format!(
                    "<w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{alt_x}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Picture {n}\" descr=\"{alt_x}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip xmlns:r=\"{REL}\" r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
                ))?;
                let id = self.new_id(id)?;
                self.insert_after(after, El::new("w:p").with("w14:paraId", &id).child_of(run))?;
                let place = self.place(&id);
                one(&id, place, String::new(), if alt.is_empty() { "Image".into() } else { format!("Image: {alt}") })
            }
            Op::ResolveTracked { block, accept } => {
                let path = self.locate(block)?;
                let place = self.place(block);
                let before = plain(&self.units(self.el(&path)?).0);
                let gone = crate::redline::resolve(self.el_mut(&path)?, *accept)?;
                let after = if gone { String::new() } else { plain(&self.units(self.el(&path)?).0) };
                if gone {
                    let (at, parent) = path.split_last().ok_or_else(|| missing("Nothing to resolve"))?;
                    let parent = self.el_mut(parent)?;
                    if parent.els().filter(|e| e.name == "w:p").count() > 1 {
                        parent.children.remove(*at);
                    }
                }
                one(block, place, before, after)
            }
            Op::PageSetup { width, height, top, right, bottom, left } => {
                if !(72.0..=1584.0).contains(width)
                    || !(72.0..=1584.0).contains(height)
                    || left + right > width - 36.0
                    || top + bottom > height - 36.0
                    || [top, right, bottom, left].iter().any(|m| **m < 0.0)
                {
                    return Err(invalid("The margins leave no room for text on this page size"));
                }
                let describe = |p: &Page| format!("{:.0} × {:.0} mm", p.width * 25.4 / 72.0, p.height * 25.4 / 72.0);
                let before = describe(&self.page());
                let t = |v: &f64| (v * 20.0).round();
                let sect = self.section()?;
                let size = sect.ensure("w:pgSz", SECT);
                size.set("w:w", t(width));
                size.set("w:h", t(height));
                if width > height {
                    size.set("w:orient", "landscape");
                } else {
                    size.unset("w:orient");
                }
                let m = sect.ensure("w:pgMar", SECT);
                for (k, v) in [("w:top", top), ("w:right", right), ("w:bottom", bottom), ("w:left", left)] {
                    m.set(k, t(v));
                }
                for (k, v) in [("w:header", "708"), ("w:footer", "708"), ("w:gutter", "0")] {
                    if m.attr(k).is_none() {
                        m.set(k, v);
                    }
                }
                let after = describe(&self.page());
                one("page", "Page setup".into(), before, after)
            }
            Op::Contents { after, lines } => self.set_contents(after, lines),
            Op::HeaderFooter { header, footer, page_numbers } => {
                let p = self.page();
                if !p.header_editable {
                    return Err(Error::Unsupported("This document's header or footer has a table or image in it. Edit it in Word.".into()));
                }
                self.set_header("header", header, false)?;
                self.set_header("footer", footer, *page_numbers)?;
                one(
                    "header",
                    "Header and footer".into(),
                    format!("{}\n{}", p.header, p.footer).trim().into(),
                    format!("{header}\n{footer}").trim().into(),
                )
            }
            Op::SetFigure { figure, text } => {
                let tag = format!("{FIGURE_TAG}{figure}");
                let is_it = |e: &El| e.name == "w:sdt" && e.path(&["w:sdtPr", "w:tag"]).and_then(|t| t.attr("w:val")) == Some(tag.as_str());
                let path = self.doc.root.path_to(&is_it).ok_or_else(|| missing("That linked figure is no longer in the document"))?;
                let sdt = self.el_mut(&path)?;
                let before = sdt.child("w:sdtContent").map(El::text).unwrap_or_default();
                set_figure_text(sdt, text);
                let id = (0..path.len())
                    .rev()
                    .find_map(|n| self.doc.root.at(&path[..n]).filter(|e| e.name == "w:p").map(|p| para_id(p).to_string()))
                    .unwrap_or_default();
                let place = self.place(&id);
                one(&id, place, before, text.clone())
            }
            _ => Err(invalid("That edit does not apply to a Word document")),
        }
    }

    /// Where the table of contents stands among the blocks of the document.
    fn contents_at(&self) -> Option<usize> {
        self.body().children.iter().position(|n| n.el().is_some_and(is_contents))
    }

    fn said(&self, list: &[El]) -> String {
        list.iter().map(|p| plain(&self.units(p).0)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// The style this document has under a name, which Word translates in the id but not here.
    fn style_named(&mut self, name: &str, ours: &str) -> Result<String> {
        if let Some((id, _)) = self.styles.all.iter().find(|(_, d)| d.kind == "paragraph" && d.name.eq_ignore_ascii_case(name)) {
            return Ok(id.clone());
        }
        self.ensure_style(ours)?;
        Ok(ours.into())
    }

    fn set_contents(&mut self, after: &Option<String>, lines: &[ContentsLine]) -> Result<Vec<Change>> {
        let at = self.contents_at();
        let shell = at.and_then(|i| self.body().children.get(i)).and_then(Node::el).cloned();
        if shell.as_ref().is_some_and(|e| e.find("w:sectPr").is_some()) {
            return Err(Error::Unsupported(
                "This table of contents ends a section and holds its page setup, so it can't be changed here.".into(),
            ));
        }
        let old: Vec<El> = shell.iter().filter_map(|e| e.child("w:sdtContent")).flat_map(|c| c.els()).cloned().collect();
        let before = self.said(&old);
        if lines.is_empty() && at.is_none() {
            return Err(invalid("This document has no headings yet. Give some paragraphs a heading style first."));
        }
        if lines.len() > 5000 || lines.iter().any(|l| !(1..=9).contains(&l.level)) {
            return Err(invalid("A table of contents has up to 5,000 lines on nine levels"));
        }
        if lines.is_empty() {
            let body = self.doc.root.child_mut("w:body").ok_or_else(|| bad("This Word document has no body"))?;
            if let Some(i) = at {
                body.children.remove(i);
            }
            if !body.els().any(|e| matches!(e.name.as_str(), "w:p" | "w:tbl" | "w:sdt")) {
                self.insert_after(&Some("start".into()), El::new("w:p"))?;
            }
            return Ok(vec![Change { target: "contents".into(), place: "Table of contents".into(), before, after: String::new() }]);
        }
        let page = self.page();
        let right = ((page.width - page.left - page.right) * 20.0).round();
        // What stands above the lines, such as the word Contents, stays.
        let mut out: Vec<El> = old.into_iter().take_while(|p| p.find("w:fldChar").is_none() && p.find("w:fldSimple").is_none()).collect();
        let first = self.new_id(&None)?;
        let seed = u32::from_str_radix(&first, 16).unwrap_or(1);
        let paragraph = |n: usize, style: &str, tabs: &str| {
            let id = format!("{:08X}", (seed.wrapping_add(n as u32) & 0x7fff_ffff).max(1));
            El::parse(&format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{tabs}</w:pPr></w:p>")).map(|p| p.with("w14:paraId", id))
        };
        if at.is_none() {
            let style = self.style_named("toc heading", "TOCHeading")?;
            out.push(paragraph(lines.len(), &style, "")?.child_of(El::parse("<w:r><w:t>Contents</w:t></w:r>")?));
        }
        let mut looks = Vec::new();
        for level in 1..=lines.iter().map(|l| l.level).max().unwrap_or(1) {
            looks.push(self.style_named(&format!("toc {level}"), &format!("TOC{level}"))?);
        }
        let mark = |kind: &str| El::parse(&format!("<w:r><w:fldChar w:fldCharType=\"{kind}\"/></w:r>"));
        let words = |t: &str| El::new("w:r").child_of(El::new("w:t").with("xml:space", "preserve").text_node(t));
        let tabs = format!("<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{right}\"/></w:tabs>");
        for (n, line) in lines.iter().enumerate() {
            let mut p = paragraph(n, looks.get(usize::from(line.level) - 1).map_or("TOC1", String::as_str), &tabs)?;
            if n == 0 {
                p.children.push(mark("begin")?.into());
                p.children
                    .push(El::parse("<w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-3\" \\h \\z \\u </w:instrText></w:r>")?.into());
                p.children.push(mark("separate")?.into());
            }
            p.children.push(words(&line.text).into());
            p.children.push(El::parse("<w:r><w:tab/></w:r>")?.into());
            p.children.push(words(&line.page.to_string()).into());
            if n + 1 == lines.len() {
                p.children.push(mark("end")?.into());
            }
            out.push(p);
        }
        let text = self.said(&out);
        let mut shell = match shell {
            Some(s) => s,
            None => El::parse(
                "<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/><w:docPartUnique/></w:docPartObj></w:sdtPr></w:sdt>",
            )?,
        };
        shell.ensure("w:sdtContent", &["w:sdtPr", "w:sdtEndPr", "w:sdtContent"]).children = out.into_iter().map(Node::from).collect();
        match at {
            Some(i) => {
                let body = self.doc.root.child_mut("w:body").ok_or_else(|| bad("This Word document has no body"))?;
                if let Some(place) = body.children.get_mut(i) {
                    *place = shell.into();
                }
            }
            None => self.insert_after(after, shell)?,
        }
        Ok(vec![Change { target: "contents".into(), place: "Table of contents".into(), before, after: text }])
    }

    fn next_drawing_id(&self) -> u32 {
        let mut max = 0;
        self.doc.root.walk(&mut |e| {
            if matches!(e.name.as_str(), "wp:docPr" | "pic:cNvPr") {
                max = max.max(e.num("id").unwrap_or(0.0) as u32);
            }
        });
        max + 1
    }

    fn section(&mut self) -> Result<&mut El> {
        let body = self.doc.root.child_mut("w:body").ok_or_else(|| bad("This Word document has no body"))?;
        if body.child("w:sectPr").is_none() {
            body.children.push(El::new("w:sectPr").into());
        }
        body.child_mut("w:sectPr").ok_or_else(|| bad("This Word document has no page setup"))
    }

    fn set_header(&mut self, which: &str, text: &str, numbers: bool) -> Result<()> {
        let el = format!("w:{which}Reference");
        let existing =
            self.section()?.named(&el).find(|h| h.attr("w:type") == Some("default")).and_then(|h| h.attr("r:id")).map(String::from);
        if text.is_empty() && !numbers && existing.is_none() {
            return Ok(());
        }
        let style = if which == "header" { "Header" } else { "Footer" };
        self.ensure_style(style)?;
        let mut paras: Vec<String> =
            text.lines().map(|l| format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", crate::xml::escape(l))).collect();
        if numbers {
            let field = "<w:r><w:tab/></w:r><w:r><w:tab/></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";
            match paras.last_mut() {
                Some(p) => p.push_str(field),
                None => paras.push(field.into()),
            }
        }
        if paras.is_empty() {
            paras.push(String::new());
        }
        let body: String = paras.iter().map(|p| format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{p}</w:p>")).collect();
        let tag = if which == "header" { "w:hdr" } else { "w:ftr" };
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<{tag} xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"{REL}\">{body}</{tag}>"
        );
        if let Some(rel) = existing.and_then(|id| self.pkg.rel(&self.part, &id)) {
            self.pkg.set(&rel.target, xml.into_bytes());
            return Ok(());
        }
        let name = self.pkg.free_name(&format!("word/{which}"), ".xml");
        self.pkg.add_part(
            &name,
            &format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{which}+xml"),
            xml.into_bytes(),
        )?;
        let rid = self.pkg.add_rel(&self.part.clone(), &format!("{REL}/{which}"), &name, false)?;
        let reference = El::new(&el).with("w:type", "default").with("r:id", rid);
        self.section()?.children.insert(0, reference.into());
        if self.doc.root.attr("xmlns:r").is_none() {
            self.doc.root.set("xmlns:r", REL);
        }
        Ok(())
    }

    /// Adds one of TALO's own styles when the document does not define it.
    fn ensure_style(&mut self, id: &str) -> Result<()> {
        if self.styles.all.contains_key(id) {
            return Ok(());
        }
        let ours = Doc::parse(STYLES_XML.as_bytes())?;
        let Some(def) = ours.root.named("w:style").find(|s| s.attr("w:styleId") == Some(id)).cloned() else {
            return Err(missing(format!("This document has no style called {id}")));
        };
        let part = match self.pkg.rel_of_kind(&self.part, "/styles") {
            Some(r) => r.target,
            None => {
                let name = "word/styles.xml".to_string();
                let empty = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"/>";
                self.pkg.add_part(
                    &name,
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
                    empty.as_bytes().to_vec(),
                )?;
                self.pkg.add_rel(&self.part.clone(), &format!("{REL}/styles"), &name, false)?;
                name
            }
        };
        let mut doc = self.pkg.xml(&part)?;
        let mut def = def;
        let normal = self.styles.normal.clone();
        for link in ["w:basedOn", "w:next"] {
            if let Some(b) = def.child_mut(link)
                && b.attr("w:val") == Some("Normal")
            {
                b.set("w:val", &normal);
            }
        }
        doc.root.children.push(def.into());
        self.pkg.set(&part, doc.to_bytes());
        self.styles = Styles::load(&self.pkg, &self.part)?;
        Ok(())
    }

    /// Finds or creates a list and returns its id.
    fn start_list(&mut self, bullet: bool, neighbour: Option<&El>) -> Result<String> {
        let lists = self.lists();
        if let Some(l) = neighbour.and_then(|p| self.content(p, &[]).list) {
            let same = lists.get(&l.num).and_then(|v| v.get(l.level as usize)).is_some_and(|v| (v.format == "bullet") == bullet);
            if same {
                return Ok(l.num);
            }
        }
        let part = match self.pkg.rel_of_kind(&self.part, "/numbering") {
            Some(r) => r.target,
            None => {
                let name = "word/numbering.xml".to_string();
                self.pkg.add_part(
                    &name,
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
                    include_bytes!("../templates/docx/numbering.xml").to_vec(),
                )?;
                self.pkg.add_rel(&self.part.clone(), &format!("{REL}/numbering"), &name, false)?;
                name
            }
        };
        let mut doc = self.pkg.xml(&part)?;
        let nsid = if bullet { "7A100B01" } else { "7A100D01" };
        let ours = doc
            .root
            .named("w:abstractNum")
            .find(|a| a.child("w:nsid").and_then(|n| n.attr("w:val")) == Some(nsid))
            .and_then(|a| a.attr("w:abstractNumId"))
            .map(String::from);
        let abs = match ours {
            Some(a) => a,
            None => {
                let id = doc.root.named("w:abstractNum").filter_map(|a| a.num("w:abstractNumId")).fold(-1.0, f64::max) + 1.0;
                let levels: String = (0..9)
                    .map(|l| {
                        let left = 360 * (l + 1);
                        let (fmt, text) = match (bullet, l % 3) {
                            (true, 0) => ("bullet", "\u{2022}".to_string()),
                            (true, 1) => ("bullet", "\u{2013}".to_string()),
                            (true, _) => ("bullet", "\u{25AA}".to_string()),
                            (false, 0) => ("decimal", format!("%{}.", l + 1)),
                            (false, 1) => ("lowerLetter", format!("%{}.", l + 1)),
                            (false, _) => ("lowerRoman", format!("%{}.", l + 1)),
                        };
                        format!("<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{left}\" w:hanging=\"360\"/></w:pPr></w:lvl>")
                    })
                    .collect();
                let el = El::parse(&format!(
                    "<w:abstractNum w:abstractNumId=\"{id}\"><w:nsid w:val=\"{nsid}\"/><w:multiLevelType w:val=\"hybridMultilevel\"/>{levels}</w:abstractNum>"
                ))?;
                let at =
                    doc.root.children.iter().position(|n| n.el().is_some_and(|e| e.name == "w:num")).unwrap_or(doc.root.children.len());
                doc.root.children.insert(at, el.into());
                id.to_string()
            }
        };
        if bullet
            && let Some(n) = doc
                .root
                .named("w:num")
                .find(|n| n.child("w:abstractNumId").and_then(|a| a.attr("w:val")) == Some(&abs))
                .and_then(|n| n.attr("w:numId"))
        {
            return Ok(n.into());
        }
        let num = doc.root.named("w:num").filter_map(|n| n.num("w:numId")).fold(0.0, f64::max) + 1.0;
        let restart = if bullet { "" } else { "<w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride>" };
        let el = El::parse(&format!("<w:num w:numId=\"{num}\"><w:abstractNumId w:val=\"{abs}\"/>{restart}</w:num>"))?;
        let at = doc
            .root
            .children
            .iter()
            .rposition(|n| n.el().is_some_and(|e| e.name == "w:num" || e.name == "w:abstractNum"))
            .map_or(doc.root.children.len(), |i| i + 1);
        doc.root.children.insert(at, el.into());
        self.pkg.set(&part, doc.to_bytes());
        Ok(num.to_string())
    }

    fn replace(
        &mut self,
        id: &str,
        base: &Option<String>,
        want: &Paragraph,
        with_marks: bool,
        older: FindObject,
    ) -> Result<(String, String)> {
        let path = self.locate(id)?;
        self.check(&path, base, "This paragraph")?;
        let old = self.el(&path)?.clone();
        let (units, locked) = self.units(&old);
        if let Some(why) = locked {
            return Err(Error::Unsupported(why));
        }
        let cur = self.content(&old, &units);
        let mut p = old.clone();

        // Paragraph settings.
        let mut ppr = p.child("w:pPr").cloned().unwrap_or_else(|| El::new("w:pPr"));
        if let Some(style) = want.style.as_ref().filter(|s| Some(*s) != cur.style.as_ref()) {
            let id = self
                .styles
                .all
                .iter()
                .find(|(id, d)| *id == style || nice_name(&d.name) == *style)
                .map(|(id, _)| id.clone())
                .unwrap_or_else(|| style.replace(' ', ""));
            self.ensure_style(&id)?;
            ppr.ensure("w:pStyle", PPR).set("w:val", &id);
        }
        if want.align != cur.align {
            match want.align.as_deref() {
                None => ppr.remove("w:jc"),
                Some(a) => ppr.ensure("w:jc", PPR).set(
                    "w:val",
                    match a {
                        "left" | "center" | "right" => a,
                        "justify" => "both",
                        _ => return Err(invalid("Alignment must be left, center, right or justify")),
                    },
                ),
            }
        }
        if want.line != cur.line {
            let sp = ppr.ensure("w:spacing", PPR);
            match want.line {
                Some(l) => {
                    sp.set("w:line", (l.clamp(0.5, 10.0) * 240.0).round());
                    sp.set("w:lineRule", "auto");
                }
                None => {
                    sp.unset("w:line");
                    sp.unset("w:lineRule");
                }
            }
        }
        if want.page_break != cur.page_break {
            let el = ppr.ensure("w:pageBreakBefore", PPR);
            if want.page_break { el.unset("w:val") } else { el.set("w:val", "0") }
        }
        if want.list != cur.list {
            match &want.list {
                None => {
                    ppr.remove("w:numPr");
                    let from_style = self.styles.para(want.style.as_deref().unwrap_or_default()).num.is_some();
                    if from_style {
                        ppr.ensure("w:numPr", PPR).children = vec![El::new("w:numId").with("w:val", 0).into()];
                    }
                }
                Some(l) => {
                    let num = match l.num.as_str() {
                        "bullet" | "number" => {
                            let (at, parent) = path.split_last().ok_or_else(|| missing("Paragraph not found"))?;
                            let prev =
                                self.el(parent)?.children[..*at].iter().rev().find_map(Node::el).filter(|e| e.name == "w:p").cloned();
                            self.start_list(l.num == "bullet", prev.as_ref())?
                        }
                        n if self.lists().contains_key(n) => n.to_string(),
                        _ => return Err(missing("That list is not in this document")),
                    };
                    let el = ppr.ensure("w:numPr", PPR);
                    el.children =
                        vec![El::new("w:ilvl").with("w:val", l.level.min(8)).into(), El::new("w:numId").with("w:val", num).into()];
                    ppr.remove("w:ind");
                }
            }
        }
        if want.indent != cur.indent {
            let ind = ppr.ensure("w:ind", PPR);
            ind.unset("w:start");
            match want.indent {
                Some(v) => ind.set("w:left", (v.clamp(0.0, 720.0) * 20.0).round()),
                None => ind.unset("w:left"),
            }
        }

        // Text.
        let mut new_units = if with_marks && want.inlines == cur.inlines {
            units.clone()
        } else {
            self.merge(&units, &want.inlines, with_marks, &ppr, cur.style.as_deref().unwrap_or_default(), older)?
        };
        new_units.iter_mut().for_each(|u| u.tracked = None);
        let (before, after) = (plain(&units), plain(&new_units));
        let content = if with_marks && want.inlines == cur.inlines {
            p.children.iter().filter(|n| n.el().is_none_or(|e| e.name != "w:pPr")).cloned().collect()
        } else {
            runs(&new_units)
        };
        p.children = Vec::new();
        if !ppr.children.is_empty() {
            p.children.push(ppr.into());
        }
        p.children.extend(content);
        // The ids Word uses to merge edits no longer describe this paragraph.
        p.unset("w14:textId");
        *self.el_mut(&path)? = p;
        Ok((before, after))
    }

    /// Lays new text over old. Characters that survive keep their formatting, bookmarks and links;
    /// new characters take the formatting around them. Only marks that were actually changed are
    /// written.
    fn merge(&mut self, old: &[Unit], want: &[Inline], with_marks: bool, ppr: &El, style: &str, older: FindObject) -> Result<Vec<Unit>> {
        struct New<'a> {
            tok: Tok,
            marks: Option<&'a Marks>,
            inline: &'a Inline,
        }
        let mut new: Vec<New> = Vec::new();
        for i in want {
            match i {
                Inline::Text { text, marks, .. } => new.extend(text.chars().filter(|c| *c != '\r').map(|c| New {
                    tok: Tok::Char(c),
                    marks: with_marks.then_some(marks),
                    inline: i,
                })),
                Inline::Object { id, .. } => new.push(New { tok: Tok::Object(id.clone()), marks: None, inline: i }),
                Inline::Figure { id, marks, .. } => {
                    new.push(New { tok: Tok::Figure(id.clone()), marks: with_marks.then_some(marks), inline: i })
                }
            }
        }
        let mut solid: Vec<&Unit> = Vec::new();
        let mut old_toks: Vec<Tok> = Vec::new();
        let mut markers: Vec<(usize, &Unit)> = Vec::new();
        for u in old {
            match tok(&u.piece) {
                // Plain text cannot say where an image or footnote goes, so it stays where it was.
                Some(Tok::Object(_)) if !with_marks => markers.push((solid.len(), u)),
                Some(t) => {
                    old_toks.push(t);
                    solid.push(u);
                }
                None => markers.push((solid.len(), u)),
            }
        }
        let new_toks: Vec<Tok> = new.iter().map(|n| n.tok.clone()).collect();
        let mut markers = markers.into_iter().peekable();
        let mut out: Vec<Unit> = Vec::new();
        let mark_rpr = ppr.child("w:rPr").cloned().map(|mut r| {
            ["w:ins", "w:del", "w:rPrChange", "w:moveFrom", "w:moveTo"].iter().for_each(|n| r.remove(n));
            Rc::new(r)
        });
        let mut cache: HashMap<(usize, usize), (Option<Rc<El>>, Option<Rc<El>>)> = HashMap::new();
        for d in capture_diff_slices(Algorithm::Myers, &old_toks, &new_toks) {
            let (o, n) = (d.old_range(), d.new_range());
            let equal = matches!(d, DiffOp::Equal { .. });
            for (k, j) in n.enumerate() {
                let from = if equal { Some(o.start + k) } else { None };
                while markers.peek().is_some_and(|(at, _)| *at <= from.unwrap_or(o.start)) {
                    out.extend(markers.next().map(|(_, u)| u.clone()));
                }
                let item = &new[j];
                let near = from.or(match d {
                    DiffOp::Replace { .. } => Some(o.start),
                    _ if o.start > 0 => Some(o.start - 1),
                    _ if !solid.is_empty() => Some(0),
                    _ => None,
                });
                let source = near.and_then(|i| solid.get(i).copied());
                // New text next to a link does not become part of the link unless it is inside it.
                let inside_link = from.is_some()
                    || near.is_some_and(|i| solid.get(i).map(|u| &u.wrap) == solid.get(i + 1).map(|u| &u.wrap))
                    || item.marks.is_some_and(|m| m.link.is_some());
                let (mut rpr, mut wrap) = match source {
                    Some(u) => (u.rpr.clone(), u.wrap.clone().filter(|_| inside_link)),
                    None => (mark_rpr.clone(), None),
                };
                if let Some(m) = item.marks {
                    let key = (
                        rpr.as_ref().map_or(0, |r| Rc::as_ptr(r) as usize)
                            ^ wrap.as_ref().map_or(0, |r| (Rc::as_ptr(r) as usize).rotate_left(17)),
                        m as *const Marks as usize,
                    );
                    (rpr, wrap) = match cache.get(&key) {
                        Some(hit) => hit.clone(),
                        None => {
                            let made = self.restyle(rpr, wrap, m, style, source.is_some())?;
                            cache.insert(key, made.clone());
                            made
                        }
                    };
                }
                let piece = match (item.inline, from) {
                    (Inline::Text { .. }, _) => match item.tok {
                        Tok::Char(c) => Piece::Char(c),
                        _ => continue,
                    },
                    (Inline::Object { id, width, height, alt, .. }, from) => {
                        let mut piece = match from {
                            Some(i) => solid[i].piece.clone(),
                            None => {
                                let xml = self
                                    .object_xml(id)
                                    .or_else(|| older(id))
                                    .ok_or_else(|| missing("An image or object in this paragraph could not be found. Insert it again."))?;
                                let doc = Doc::parse(format!("<x>{xml}</x>").as_bytes())?;
                                Piece::Object {
                                    id: id.clone(),
                                    kind: "object",
                                    text: String::new(),
                                    src: None,
                                    size: None,
                                    alt: None,
                                    xml: doc.root.children,
                                }
                            }
                        };
                        let fresh = if from.is_none() { Some(self.next_drawing_id()) } else { None };
                        adjust_object(&mut piece, *width, *height, alt.as_deref(), fresh);
                        piece
                    }
                    (Inline::Figure { id, text, .. }, from) => {
                        let mut el = match from.map(|i| &solid[i].piece) {
                            Some(Piece::Figure { el, .. }) => el.clone(),
                            _ => new_figure(id)?,
                        };
                        if let Some(run) = el.path_mut(&["w:sdtContent", "w:r"])
                            && run.child("w:rPr") != rpr.as_deref()
                        {
                            run.remove("w:rPr");
                            if let Some(r) = &rpr {
                                run.children.insert(0, (**r).clone().into());
                            }
                        }
                        if el.child("w:sdtContent").map(El::text).as_deref() != Some(text) {
                            set_figure_text(&mut el, text);
                        }
                        Piece::Figure { id: id.clone(), text: text.clone(), el }
                    }
                };
                out.push(Unit { piece, rpr, wrap, tracked: None });
            }
        }
        out.extend(markers.map(|(_, u)| u.clone()));
        Ok(out)
    }

    fn restyle(
        &mut self,
        rpr: Option<Rc<El>>,
        wrap: Option<Rc<El>>,
        want: &Marks,
        style: &str,
        had_text: bool,
    ) -> Result<(Option<Rc<El>>, Option<Rc<El>>)> {
        let link = self.link_of(&wrap);
        let cur = self.styles.marks(rpr.as_deref(), style, link.clone());
        let wrap = if want.link == link {
            wrap
        } else {
            match want.link.as_deref().filter(|l| !l.is_empty()) {
                None => None,
                Some(l) => Some(Rc::new(match l.strip_prefix('#') {
                    Some(anchor) => El::new("w:hyperlink").with("w:anchor", anchor),
                    None => {
                        if !["https://", "http://", "mailto:"].iter().any(|p| l.starts_with(p)) {
                            return Err(invalid("Links must start with https://, http:// or mailto:"));
                        }
                        let rid = self.pkg.add_rel(&self.part.clone(), &format!("{REL}/hyperlink"), l, true)?;
                        if self.doc.root.attr("xmlns:r").is_none() {
                            self.doc.root.set("xmlns:r", REL);
                        }
                        El::new("w:hyperlink").with("r:id", rid)
                    }
                })),
            }
        };
        if cur == *want {
            return Ok((rpr, wrap));
        }
        let mut el = rpr.as_deref().cloned().unwrap_or_else(|| El::new("w:rPr"));
        let mut toggle = |names: &[&str], cur: bool, want: bool| {
            // In an empty paragraph "not bold" means "whatever the style says".
            if cur != want && (want || had_text) {
                for n in names {
                    let e = el.ensure(n, RPR);
                    if want { e.unset("w:val") } else { e.set("w:val", "0") }
                }
            }
        };
        toggle(&["w:b", "w:bCs"], cur.bold, want.bold);
        toggle(&["w:i", "w:iCs"], cur.italic, want.italic);
        toggle(&["w:strike"], cur.strike, want.strike);
        if cur.underline != want.underline && (want.underline || had_text) {
            el.ensure("w:u", RPR).set("w:val", if want.underline { "single" } else { "none" });
        }
        if cur.color != want.color {
            el.remove("w:color");
            if let Some(c) = hex_color(want.color.as_deref()) {
                el.ensure("w:color", RPR).set("w:val", c);
            }
        }
        if cur.highlight != want.highlight {
            el.remove("w:highlight");
            el.remove("w:shd");
            if let Some(c) = hex_color(want.highlight.as_deref()) {
                match HIGHLIGHTS.iter().find(|(_, h)| *h == c) {
                    Some((name, _)) => el.ensure("w:highlight", RPR).set("w:val", name),
                    None => {
                        let s = el.ensure("w:shd", RPR);
                        s.set("w:val", "clear");
                        s.set("w:color", "auto");
                        s.set("w:fill", c);
                    }
                }
            }
        }
        if cur.size != want.size {
            for n in ["w:sz", "w:szCs"] {
                match want.size {
                    Some(v) => el.ensure(n, RPR).set("w:val", (v.clamp(1.0, 1638.0) * 2.0).round()),
                    None => el.remove(n),
                }
            }
        }
        if cur.font != want.font {
            el.remove("w:rFonts");
            if let Some(f) = &want.font {
                let e = el.ensure("w:rFonts", RPR);
                ["w:ascii", "w:hAnsi", "w:cs"].iter().for_each(|k| e.set(k, f));
            }
        }
        if cur.script != want.script {
            el.remove("w:vertAlign");
            if let Some(s) = &want.script {
                el.ensure("w:vertAlign", RPR).set("w:val", if s == "sub" { "subscript" } else { "superscript" });
            }
        }
        if link.is_none() && wrap.is_some() && el.child("w:rStyle").is_none() {
            self.ensure_style("Hyperlink")?;
            el.ensure("w:rStyle", RPR).set("w:val", "Hyperlink");
        } else if link.is_some()
            && wrap.is_none()
            && el.child("w:rStyle").and_then(|s| s.attr("w:val")).is_some_and(|s| s.contains("yperlink"))
        {
            el.remove("w:rStyle");
        }
        Ok((Some(Rc::new(el)).filter(|e| !e.children.is_empty()), wrap))
    }
}

/// Finds the paragraph's linked figures inside replacement text, so that they stay linked.
fn split_figures(units: &[Unit], text: &str) -> Result<Vec<Inline>> {
    let plain = |t: &str| Inline::Text { text: t.into(), marks: Marks::default(), tracked: None };
    let mut rest = text;
    let mut out = Vec::new();
    for u in units {
        let Piece::Figure { id, text: shown, .. } = &u.piece else { continue };
        let at = rest.find(shown.as_str()).ok_or_else(|| {
            Error::Unsupported(format!("\u{201c}{shown}\u{201d} is linked to a spreadsheet. Change the number there, or unlink it first."))
        })?;
        out.push(plain(&rest[..at]));
        out.push(Inline::Figure { id: id.clone(), text: shown.clone(), marks: Marks::default() });
        rest = &rest[at + shown.len()..];
    }
    out.push(plain(rest));
    Ok(out)
}

/// Whether this holds a table of contents, as Word marks them.
fn is_contents(e: &El) -> bool {
    e.name == "w:sdt" && e.path(&["w:sdtPr", "w:docPartObj", "w:docPartGallery"]).and_then(|g| g.attr("w:val")) == Some("Table of Contents")
}
fn new_figure(id: &str) -> Result<El> {
    if id.is_empty() || id.len() > 40 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(invalid("That figure id is not valid"));
    }
    let n = u32::from_str_radix(&short_hash(id)[..8], 16).unwrap_or(1) & 0x3fff_ffff;
    El::parse(&format!(
        "<w:sdt><w:sdtPr><w:alias w:val=\"Linked figure\"/><w:tag w:val=\"{FIGURE_TAG}{id}\"/><w:id w:val=\"{n}\"/></w:sdtPr><w:sdtContent><w:r><w:t/></w:r></w:sdtContent></w:sdt>"
    ))
}

fn set_figure_text(sdt: &mut El, text: &str) {
    let content = sdt.ensure("w:sdtContent", &["w:sdtPr", "w:sdtEndPr", "w:sdtContent"]);
    let rpr = content.find("w:rPr").cloned();
    let mut run = El::new("w:r");
    run.children.extend(rpr.map(Node::from));
    content.children = vec![run.child_of(El::new("w:t").with("xml:space", "preserve").text_node(text)).into()];
}

fn adjust_object(piece: &mut Piece, width: Option<f64>, height: Option<f64>, alt: Option<&str>, fresh_id: Option<u32>) {
    let Piece::Object { xml, size, alt: old_alt, .. } = piece else { return };
    let resize = match (width, height, *size) {
        (Some(w), Some(h), Some((ow, oh))) if (w - ow).abs() > 0.5 || (h - oh).abs() > 0.5 => {
            Some((w.clamp(4.0, 3000.0), h.clamp(4.0, 3000.0)))
        }
        _ => None,
    };
    let new_alt = alt.filter(|a| old_alt.as_deref() != Some(a));
    if resize.is_none() && new_alt.is_none() && fresh_id.is_none() {
        return;
    }
    for n in xml.iter_mut().filter_map(Node::el_mut) {
        n.walk_mut(&mut |e| {
            if let Some((w, h)) = resize
                && (e.name == "wp:extent" || (e.name == "a:ext" && e.attr("cx").is_some()))
            {
                e.set("cx", (w * 12700.0).round());
                e.set("cy", (h * 12700.0).round());
            }
            if matches!(e.name.as_str(), "wp:docPr" | "pic:cNvPr") {
                if let Some(a) = new_alt {
                    e.set("descr", a);
                }
                if let Some(id) = fresh_id {
                    e.set("id", id);
                }
            }
        });
    }
}

pub(crate) fn table_text(t: &El) -> String {
    t.named("w:tr")
        .map(|r| {
            r.named("w:tc")
                .map(|c| c.els().filter(|e| e.name == "w:p").map(El::text).collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn edit_table(t: &mut El, action: TableAction, at: usize, seed: u32) -> Result<()> {
    let mut n = seed;
    let mut blank_cell = |tc: &El| {
        n = (n + 1) & 0x7fff_ffff;
        let mut cell = El::new("w:tc");
        cell.children.extend(tc.child("w:tcPr").cloned().map(Node::from));
        let mut p = El::new("w:p").with("w14:paraId", format!("{:08X}", n.max(1)));
        p.children.extend(tc.path(&["w:p", "w:pPr"]).cloned().map(Node::from));
        cell.child_of(p)
    };
    let merged = |t: &El| t.find("w:gridSpan").is_some() || t.find("w:vMerge").is_some();
    let rows: Vec<usize> =
        t.children.iter().enumerate().filter(|(_, c)| c.el().is_some_and(|e| e.name == "w:tr")).map(|(i, _)| i).collect();
    match action {
        TableAction::InsertRow => {
            let like = *rows.get(at.min(rows.len().saturating_sub(1))).ok_or_else(|| invalid("This table has no rows"))?;
            let model = t.children[like].el().cloned().ok_or_else(|| invalid("This table has no rows"))?;
            let mut tr = El::new("w:tr");
            tr.children.extend(model.child("w:trPr").cloned().map(|mut p| {
                p.remove("w:tblHeader");
                Node::from(p)
            }));
            tr.children.extend(model.named("w:tc").map(|c| {
                let mut c = blank_cell(c);
                if let Some(p) = c.child_mut("w:tcPr") {
                    p.remove("w:vMerge");
                }
                Node::from(c)
            }));
            let pos = rows.get(at).copied().unwrap_or(rows.last().map_or(t.children.len(), |l| l + 1));
            t.children.insert(pos, tr.into());
        }
        TableAction::DeleteRow => {
            let pos = *rows.get(at).ok_or_else(|| missing("That row is no longer in the table"))?;
            if rows.len() == 1 {
                return Err(invalid("This is the only row. Delete the table instead."));
            }
            if t.children[pos].el().and_then(|r| r.find("w:vMerge")).is_some() {
                return Err(Error::Unsupported("This row is part of a merged cell. Split the cell in Word first.".into()));
            }
            t.children.remove(pos);
        }
        TableAction::InsertColumn | TableAction::DeleteColumn => {
            if merged(t) {
                return Err(Error::Unsupported("Columns can't be added or removed while the table has merged cells.".into()));
            }
            let insert = action == TableAction::InsertColumn;
            if let Some(g) = t.child_mut("w:tblGrid") {
                let cols: Vec<usize> = g.children.iter().enumerate().filter(|(_, c)| c.el().is_some()).map(|(i, _)| i).collect();
                let total: f64 = g.els().filter_map(|c| c.num("w:w")).sum();
                if insert {
                    let pos = cols.get(at).copied().unwrap_or(g.children.len());
                    g.children.insert(pos, El::new("w:gridCol").into());
                } else {
                    if cols.len() == 1 {
                        return Err(invalid("This is the only column. Delete the table instead."));
                    }
                    let pos = *cols.get(at).ok_or_else(|| missing("That column is no longer in the table"))?;
                    g.children.remove(pos);
                }
                let each = (total / g.els().count().max(1) as f64).round();
                g.els_mut().for_each(|c| c.set("w:w", each));
            }
            for tr in t.els_mut().filter(|e| e.name == "w:tr") {
                let cells: Vec<usize> =
                    tr.children.iter().enumerate().filter(|(_, c)| c.el().is_some_and(|e| e.name == "w:tc")).map(|(i, _)| i).collect();
                if insert {
                    let like = cells.get(at).or(cells.last()).and_then(|i| tr.children[*i].el().cloned());
                    if let Some(like) = like {
                        let pos = cells.get(at).copied().unwrap_or(tr.children.len());
                        tr.children.insert(pos, blank_cell(&like).into());
                    }
                } else if let Some(pos) = cells.get(at) {
                    tr.children.remove(*pos);
                }
                tr.els_mut().filter(|e| e.name == "w:tc").for_each(|c| {
                    if let Some(p) = c.child_mut("w:tcPr") {
                        p.remove("w:tcW");
                    }
                });
            }
        }
    }
    Ok(())
}

fn nice_name(name: &str) -> String {
    let mut c = name.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

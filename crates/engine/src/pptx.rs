//! PowerPoint presentations.
//!
//! What a slide looks like is spread over the slide, its layout, its master and its theme. Reading
//! resolves all of that; writing changes only the slide, and only what the edit names.

use crate::chart::{self, Chart};
use crate::color;
use crate::docx::{FIGURE_TAG, TextBlock};
use crate::error::{Error, Result, bad, invalid, missing};
use crate::ops::*;
use crate::package::{Package, REL, hex, image_size, short_hash};
use crate::xml::{Doc, El, Node, escape};
use crate::{refs, xlsx};
use serde::Serialize;
use sha2::Digest;
use std::collections::HashMap;
use std::sync::Arc;

/// English Metric Units in a point.
const PT: f64 = 12_700.0;
const CT: &str = "application/vnd.openxmlformats-officedocument.presentationml.";
const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const RPR: &[&str] = &[
    "a:ln",
    "a:noFill",
    "a:solidFill",
    "a:gradFill",
    "a:blipFill",
    "a:pattFill",
    "a:grpFill",
    "a:effectLst",
    "a:effectDag",
    "a:highlight",
    "a:uLnTx",
    "a:uLn",
    "a:uFillTx",
    "a:uFill",
    "a:latin",
    "a:ea",
    "a:cs",
    "a:sym",
    "a:hlinkClick",
    "a:hlinkMouseOver",
    "a:rtl",
    "a:extLst",
];
const PPR: &[&str] = &[
    "a:lnSpc",
    "a:spcBef",
    "a:spcAft",
    "a:buClrTx",
    "a:buClr",
    "a:buSzTx",
    "a:buSzPct",
    "a:buSzPts",
    "a:buFontTx",
    "a:buFont",
    "a:buNone",
    "a:buAutoNum",
    "a:buChar",
    "a:buBlip",
    "a:tabLst",
    "a:defRPr",
    "a:extLst",
];
const SPPR: &[&str] = &[
    "a:xfrm",
    "a:custGeom",
    "a:prstGeom",
    "a:noFill",
    "a:solidFill",
    "a:gradFill",
    "a:blipFill",
    "a:pattFill",
    "a:grpFill",
    "a:ln",
    "a:effectLst",
    "a:effectDag",
    "a:scene3d",
    "a:sp3d",
    "a:extLst",
];
const FILLS: &[&str] = &["a:noFill", "a:solidFill", "a:gradFill", "a:blipFill", "a:pattFill", "a:grpFill"];

mod clip;
mod motion;
pub use clip::Clip;

const TABLE: &[&str] = &["a:graphic", "a:graphicData", "a:tbl"];
fn table_size(t: &El) -> (f64, f64) {
    let sum = |of: Option<&El>, name: &str, attr: &str| of.map_or(0.0, |e| e.named(name).filter_map(|c| c.num(attr)).sum::<f64>());
    (sum(t.child("a:tblGrid"), "a:gridCol", "w"), sum(Some(t), "a:tr", "h"))
}
/// Makes the frame around a table as large as the table.
fn frame_table(e: &mut El) {
    let Some((w, h)) = e.path_mut(TABLE).map(|t| table_size(t)) else { return };
    let ext = e.ensure("p:xfrm", &["p:nvGraphicFramePr", "p:xfrm", "a:graphic"]).ensure("a:ext", &["a:off", "a:ext"]);
    for (name, v) in [("cx", w), ("cy", h)] {
        if v > 0.0 {
            ext.set(name, v.round());
        }
    }
}
fn stretch(holder: &mut El, name: &str, attr: &str, by: f64) {
    if !by.is_finite() || by <= 0.0 || (by - 1.0).abs() < 0.0005 {
        return;
    }
    for e in holder.els_mut().filter(|e| e.name == name) {
        if let Some(v) = e.num(attr) {
            e.set(attr, (v * by).round());
        }
    }
}

/// Parts that belong to one slide, so that a copy of the slide needs copies of them too.
const OWN_PARTS: [&str; 7] = ["/chart", "/notesSlide", "/package", "/chartStyle", "/chartColorStyle", "/diagramData", "/diagramDrawing"];
/// Attributes that name something kept beside the slide.
const REL_ATTRS: [&str; 8] = ["r:id", "r:embed", "r:link", "r:pict", "r:dm", "r:lo", "r:qs", "r:cs"];

pub fn blank() -> Result<Package> {
    let layout_rels = include_str!("../templates/pptx/layout_rels.xml");
    let mut parts: Vec<(String, &str)> = vec![
        ("[Content_Types].xml".into(), include_str!("../templates/pptx/content_types.xml")),
        ("_rels/.rels".into(), include_str!("../templates/pptx/rels.xml")),
        ("ppt/presentation.xml".into(), include_str!("../templates/pptx/presentation.xml")),
        ("ppt/_rels/presentation.xml.rels".into(), include_str!("../templates/pptx/presentation_rels.xml")),
        ("ppt/slideMasters/slideMaster1.xml".into(), include_str!("../templates/pptx/master.xml")),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), include_str!("../templates/pptx/master_rels.xml")),
        ("ppt/theme/theme1.xml".into(), include_str!("../templates/pptx/theme.xml")),
        ("ppt/slides/slide1.xml".into(), include_str!("../templates/pptx/slide.xml")),
        ("ppt/slides/_rels/slide1.xml.rels".into(), include_str!("../templates/pptx/slide_rels.xml")),
    ];
    let layouts = [
        include_str!("../templates/pptx/layout1.xml"),
        include_str!("../templates/pptx/layout2.xml"),
        include_str!("../templates/pptx/layout3.xml"),
        include_str!("../templates/pptx/layout4.xml"),
        include_str!("../templates/pptx/layout5.xml"),
        include_str!("../templates/pptx/layout6.xml"),
    ];
    for (i, l) in layouts.into_iter().enumerate() {
        parts.push((format!("ppt/slideLayouts/slideLayout{}.xml", i + 1), l));
        parts.push((format!("ppt/slideLayouts/_rels/slideLayout{}.xml.rels", i + 1), layout_rels));
    }
    Ok(Package::from_parts(parts.into_iter().map(|(n, x)| (n, Arc::new(x.as_bytes().to_vec())))))
}

/// Gives every object on a slide its own number, which is how edits find it.
pub fn prepare(pkg: Package) -> Result<Package> {
    let mut deck = Deck::open(pkg)?;
    for s in &mut deck.slides {
        let mut seen = std::collections::HashSet::new();
        let mut top = 1;
        s.doc.root.walk(&mut |e| {
            if e.name == "p:cNvPr" {
                top = top.max(e.num("id").unwrap_or(0.0) as u32)
            }
        });
        s.doc.root.walk_mut(&mut |e| {
            if e.name == "p:cNvPr" && !seen.insert(e.attr("id").unwrap_or_default().to_string()) {
                top += 1;
                e.set("id", top);
                s.dirty = true;
            }
        });
    }
    deck.finish()
}

struct Slide {
    id: String,
    rid: String,
    part: String,
    hidden: bool,
    doc: Doc,
    base: Arc<Base>,
    dirty: bool,
}

/// The parts a slide builds on.
struct Base {
    layout: Doc,
    layout_part: String,
    master: Doc,
    master_part: String,
    colors: HashMap<String, String>,
    major: String,
    minor: String,
}

pub struct Deck {
    pkg: Package,
    part: String,
    pres: Doc,
    slides: Vec<Slide>,
}

// ------------------------------------------------------------------------------------------ view

#[derive(Debug, Clone, Serialize)]
pub struct DeckView {
    /// Points.
    pub width: f64,
    pub height: f64,
    pub slides: Vec<SlideView>,
    pub layouts: Vec<LayoutView>,
    pub colors: Vec<String>,
    pub fonts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutView {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SlideView {
    pub id: String,
    pub title: String,
    pub hidden: bool,
    pub layout: String,
    pub background: Fill,
    pub shapes: Vec<ShapeView>,
    pub notes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    pub steps: Vec<Step>,
    /// Some of the animations are of a kind that only PowerPoint can change.
    pub steps_fixed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Fill {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f64>,
    /// Angle in degrees, then position, colour and opacity of each stop.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<(f64, Vec<(f64, String, f64)>)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ShapeView {
    pub id: String,
    pub hash: String,
    pub name: String,
    /// `shape`, `picture`, `table`, `chart`, `line` or `other`.
    pub kind: String,
    /// Office's name for the outline, such as `rect` or `rightArrow`.
    pub geometry: String,
    /// Where the outline differs from its usual proportions, in Office's own numbers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adjust: Vec<f64>,
    /// Outline of a free-form shape: width, height and SVG path data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<(f64, f64, String)>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotation: f64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flip_h: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flip_v: bool,
    pub fill: Fill,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<LineView>,
    /// `title`, `body` and so on, for objects that follow the layout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Drawn by the layout or master, so not editable on the slide.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Left, top, right and bottom, as shares of the picture that are cut away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<[f64; 4]>,
    pub alt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<TableView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<Chart>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineView {
    pub color: String,
    pub width: f64,
    pub dash: bool,
    pub head: bool,
    pub tail: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TextBody {
    /// `top`, `middle` or `bottom`.
    pub anchor: String,
    /// Left, top, right and bottom, in points.
    pub inset: [f64; 4],
    pub wrap: bool,
    /// How far text has been shrunk to fit, and how much closer together its lines are.
    pub scale: f64,
    pub tight: f64,
    /// `shrink` when text gets smaller to stay inside, `grow` when the box follows the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    pub paragraphs: Vec<ParagraphView>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ParagraphView {
    pub align: String,
    pub level: u8,
    /// An empty paragraph has the bullet it would get. Office only draws it once there is text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub numbered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet_color: Option<String>,
    pub margin: f64,
    pub indent: f64,
    pub line: f64,
    pub before: f64,
    pub after: f64,
    /// Size of an empty line, and how text typed there will look.
    pub size: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<SlideRun>,
    pub runs: Vec<SlideRun>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableView {
    pub columns: Vec<f64>,
    pub rows: Vec<TableRowView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableRowView {
    pub height: f64,
    pub cells: Vec<TableCellView>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TableCellView {
    pub text: TextBody,
    pub fill: Fill,
    pub line: String,
    pub span: u32,
    pub rows: u32,
    /// Covered by a merged neighbour.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub covered: bool,
}

/// Where a group places its members: scale, then shift, in EMU.
#[derive(Clone, Copy)]
struct Frame {
    sx: f64,
    sy: f64,
    dx: f64,
    dy: f64,
}
const WHOLE: Frame = Frame { sx: 1.0, sy: 1.0, dx: 0.0, dy: 0.0 };

/// What a paragraph or run falls back on, most specific first.
struct Styles<'a> {
    levels: Vec<&'a El>,
    /// Text colour given by the shape's own style.
    color: Option<String>,
    bold: bool,
}

fn is_on(v: Option<&str>) -> bool {
    matches!(v, Some("1" | "true" | "on"))
}
fn props(sp: &El) -> Option<&El> {
    sp.els().find(|e| e.name.starts_with("p:nv")).and_then(|n| n.child("p:cNvPr"))
}
fn shape_id(sp: &El) -> Option<&str> {
    props(sp)?.attr("id")
}
fn placeholder(sp: &El) -> Option<&El> {
    sp.els().find(|e| e.name.starts_with("p:nv"))?.path(&["p:nvPr", "p:ph"])
}
fn ph_type(ph: &El) -> &str {
    ph.attr("type").unwrap_or("obj")
}
/// Master placeholders come in five kinds; layouts have more.
fn ph_family(t: &str) -> &str {
    match t {
        "title" | "ctrTitle" => "title",
        "dt" | "ftr" | "sldNum" => t,
        _ => "body",
    }
}
fn tree(doc: &Doc) -> Option<&El> {
    doc.root.path(&["p:cSld", "p:spTree"])
}
fn is_shape(e: &El) -> bool {
    matches!(e.name.as_str(), "p:sp" | "p:pic" | "p:cxnSp" | "p:graphicFrame" | "p:grpSp" | "p:contentPart" | "mc:AlternateContent")
}

impl Base {
    fn load(pkg: &Package, layout_part: &str) -> Result<Base> {
        let layout = pkg.xml(layout_part)?;
        let master_part = pkg.rel_of_kind(layout_part, "/slideMaster").ok_or_else(|| bad("A slide layout has no master"))?.target;
        let master = pkg.xml(&master_part)?;
        let theme = pkg.rel_of_kind(&master_part, "/theme").and_then(|r| pkg.xml(&r.target).ok());
        let mut raw: HashMap<&str, String> = HashMap::new();
        let mut font = [String::from("Calibri"), String::from("Calibri")];
        if let Some(t) = &theme {
            for (n, c) in
                ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"]
                    .into_iter()
                    .zip(xlsx::theme_colors(&t.root))
            {
                raw.insert(n, c);
            }
            for (i, n) in ["a:majorFont", "a:minorFont"].iter().enumerate() {
                if let Some(f) = t.root.find(n).and_then(|f| f.child("a:latin")).and_then(|l| l.attr("typeface")).filter(|f| !f.is_empty())
                {
                    font[i] = f.into();
                }
            }
        }
        let mut colors: HashMap<String, String> = raw.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        for (name, target) in master.root.child("p:clrMap").map(|m| m.attrs().to_vec()).unwrap_or_default() {
            if let Some(c) = raw.get(target.as_str()) {
                colors.insert(name, c.clone());
            }
        }
        let [major, minor] = font;
        Ok(Base { layout, layout_part: layout_part.into(), master, master_part, colors, major, minor })
    }

    fn name(&self) -> &str {
        self.layout.root.child("p:cSld").and_then(|c| c.attr("name")).unwrap_or("Layout")
    }
    fn font(&self, face: &str) -> String {
        match face {
            "+mj-lt" => self.major.clone(),
            "+mn-lt" => self.minor.clone(),
            f => f.into(),
        }
    }

    /// The colour inside `holder` and how opaque it is.
    fn color(&self, holder: Option<&El>, inherit: Option<&str>) -> Option<(String, f64)> {
        let c = holder?.els().find(|e| e.name.ends_with("Clr"))?;
        let mut out = match c.name.as_str() {
            "a:srgbClr" => c.attr("val")?.to_uppercase(),
            "a:schemeClr" => match c.attr("val")? {
                "phClr" => inherit?.to_string(),
                n => self.colors.get(n)?.clone(),
            },
            "a:sysClr" => c.attr("lastClr").unwrap_or("000000").to_uppercase(),
            "a:prstClr" => match c.attr("val")? {
                "white" => "FFFFFF",
                "red" => "FF0000",
                "green" => "008000",
                "blue" => "0000FF",
                "yellow" => "FFFF00",
                "gray" => "808080",
                "orange" => "FFA500",
                _ => "000000",
            }
            .into(),
            _ => return None,
        };
        let mut alpha = 1.0;
        let (mut scale, mut shift) = (1.0, 0.0);
        for m in c.els() {
            let v = m.num("val").unwrap_or(100_000.0) / 100_000.0;
            match m.name.as_str() {
                "a:lumMod" => scale = v,
                "a:lumOff" => shift = v,
                "a:shade" => out = color::blend(&out, v - 1.0),
                "a:tint" => out = color::blend(&out, 1.0 - v),
                "a:alpha" => alpha = v,
                _ => {}
            }
        }
        if (scale, shift) != (1.0, 0.0) {
            out = color::luminance(&out, scale, shift);
        }
        Some((out, alpha))
    }

    /// The fill described by `el`, if it says anything about fill at all.
    fn fill(&self, el: &El, part: &str, pkg: &Package, inherit: Option<&str>) -> Option<Fill> {
        let f = el.els().find(|e| FILLS.contains(&e.name.as_str()))?;
        Some(match f.name.as_str() {
            "a:solidFill" => match self.color(Some(f), inherit) {
                Some((c, a)) => Fill { color: Some(c), alpha: Some(a).filter(|a| *a < 1.0), ..Default::default() },
                None => Fill::default(),
            },
            "a:gradFill" => {
                let mut stops: Vec<_> = f
                    .child("a:gsLst")
                    .map(|l| {
                        l.els()
                            .filter_map(|g| self.color(Some(g), inherit).map(|(c, a)| (g.num("pos").unwrap_or(0.0) / 100_000.0, c, a)))
                            .collect()
                    })
                    .unwrap_or_default();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                Fill {
                    gradient: Some((f.child("a:lin").and_then(|l| l.num("ang")).unwrap_or(5_400_000.0) / 60_000.0, stops)),
                    ..Default::default()
                }
            }
            "a:pattFill" => Fill { color: self.color(f.child("a:bgClr"), inherit).map(|c| c.0), ..Default::default() },
            "a:blipFill" => Fill {
                image: f
                    .child("a:blip")
                    .and_then(|b| b.attr("r:embed"))
                    .and_then(|r| pkg.rel(part, r))
                    .filter(|r| !r.external)
                    .map(|r| r.target),
                ..Default::default()
            },
            _ => Fill::default(),
        })
    }

    fn background(&self, slide: &Doc, part: &str, pkg: &Package) -> Fill {
        for (doc, part) in [(slide, part), (&self.layout, self.layout_part.as_str()), (&self.master, self.master_part.as_str())] {
            let Some(bg) = doc.root.path(&["p:cSld", "p:bg"]) else { continue };
            if let Some(f) = bg.child("p:bgPr").and_then(|b| self.fill(b, part, pkg, None)) {
                return f;
            }
            if let Some((c, _)) = self.color(bg.child("p:bgRef"), None) {
                return Fill { color: Some(c), ..Default::default() };
            }
        }
        Fill { color: Some("FFFFFF".into()), ..Default::default() }
    }

    /// The layout's and master's version of a placeholder.
    fn parents(&self, sp: &El) -> Vec<&El> {
        let Some(ph) = placeholder(sp) else { return Vec::new() };
        let (t, idx) = (ph_type(ph), ph.attr("idx"));
        let find = |doc| -> Vec<(&El, &El)> {
            tree(doc).map(|t: &El| t.els().filter_map(|e| placeholder(e).map(|p| (e, p))).collect()).unwrap_or_default()
        };
        let in_layout = find(&self.layout);
        let hit = in_layout
            .iter()
            .find(|(_, p)| idx.is_some() && p.attr("idx") == idx)
            .or_else(|| in_layout.iter().find(|(_, p)| ph_type(p) == t))
            .or_else(|| in_layout.iter().find(|(_, p)| ph_family(ph_type(p)) == ph_family(t) && ph_family(t) != "body"));
        let family = ph_family(hit.map_or(t, |(_, p)| ph_type(p)));
        let in_master = find(&self.master).into_iter().find(|(_, p)| ph_family(ph_type(p)) == family).map(|h| h.0);
        hit.map(|h| h.0).into_iter().chain(in_master).collect()
    }

    fn styles<'a>(&'a self, sp: &'a El, parents: &[&'a El], pres: &'a Doc) -> Styles<'a> {
        let body = |e: &'a El| e.child("p:txBody").and_then(|b| b.child("a:lstStyle"));
        let mut levels: Vec<&El> = body(sp).into_iter().chain(parents.iter().filter_map(|p| body(p))).collect();
        let family = placeholder(sp).map(|p| ph_family(ph_type(p)));
        let own = match family {
            Some("title") => "p:titleStyle",
            Some("body") => "p:bodyStyle",
            _ => "p:otherStyle",
        };
        levels.extend(self.master.root.child("p:txStyles").and_then(|t| t.child(own)));
        levels.extend(pres.root.child("p:defaultTextStyle"));
        let style = sp.path(&["p:style", "a:fontRef"]);
        Styles { levels, color: self.color(style, None).map(|c| c.0), bold: false }
    }

    /// How a run looks once everything it inherits is taken into account.
    fn look(&self, rpr: Option<&El>, st: &Styles, level: u8) -> SlideRun {
        let name = format!("a:lvl{}pPr", level + 1);
        let chain = || rpr.into_iter().chain(st.levels.iter().filter_map(|l| l.child(&name)).filter_map(|l| l.child("a:defRPr")));
        let attr = |n: &str| chain().find_map(|e| e.attr(n));
        // A colour from the shape's style wins over the presentation's defaults, not over the run.
        let own = rpr.and_then(|r| self.color(r.child("a:solidFill"), None)).map(|c| c.0);
        let color = own
            .or_else(|| st.color.clone())
            .or_else(|| chain().find_map(|e| self.color(e.child("a:solidFill"), None)).map(|c| c.0))
            .unwrap_or_else(|| self.colors.get("tx1").cloned().unwrap_or_else(|| "000000".into()));
        SlideRun {
            bold: attr("b").map_or(st.bold, |v| is_on(Some(v))),
            italic: is_on(attr("i")),
            underline: attr("u").is_some_and(|u| u != "none"),
            strike: attr("strike").is_some_and(|u| u != "noStrike"),
            size: Some(attr("sz").and_then(|s| s.parse::<f64>().ok()).unwrap_or(1800.0) / 100.0),
            color: Some(color),
            font: Some(self.font(chain().find_map(|e| e.child("a:latin").and_then(|l| l.attr("typeface"))).unwrap_or("+mn-lt"))),
            ..Default::default()
        }
    }

    fn text(&self, body: &El, st: &Styles, inherited: &[&El], links: &dyn Fn(&str) -> Option<String>) -> TextBody {
        let bodies: Vec<&El> =
            body.child("a:bodyPr").into_iter().chain(inherited.iter().filter_map(|p| p.path(&["p:txBody", "a:bodyPr"]))).collect();
        let attr = |n: &str| bodies.iter().find_map(|b| b.attr(n));
        let inset = |n: &str, d: f64| attr(n).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d) / PT;
        let mut counters = [0u32; 9];
        let paragraphs = body
            .named("a:p")
            .map(|p| {
                let ppr = p.child("a:pPr");
                let level = ppr.and_then(|e| e.num("lvl")).unwrap_or(0.0).clamp(0.0, 8.0) as u8;
                let name = format!("a:lvl{}pPr", level + 1);
                let chain: Vec<&El> = ppr.into_iter().chain(st.levels.iter().filter_map(|l| l.child(&name))).collect();
                let attr = |n: &str| chain.iter().find_map(|e| e.attr(n));
                let num = |n: &str| attr(n).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / PT;
                let mut runs = self.runs(p, st, level, links);
                // An empty cell often holds a run with nothing in it, which says how text there will look.
                let bare = runs.iter().all(|r| r.text.is_empty() && r.figure.is_none()).then(|| runs.drain(..).next()).flatten();
                let size = bare
                    .as_ref()
                    .or(runs.first())
                    .and_then(|r| r.size)
                    .or_else(|| self.look(p.child("a:endParaRPr"), st, level).size)
                    .unwrap_or(18.0);
                let space = |n: &str, d: f64| {
                    let Some(s) = chain.iter().find_map(|e| e.child(n)) else { return d };
                    match (s.child("a:spcPct"), s.child("a:spcPts")) {
                        (Some(p), _) => (p.num("val").unwrap_or(0.0) / 100_000.0, true),
                        (_, Some(p)) => (p.num("val").unwrap_or(0.0) / 100.0, false),
                        _ => (d, true),
                    }
                    .into_points(size, n == "a:lnSpc")
                };
                let mark = chain.iter().find_map(|e| e.els().find(|b| matches!(b.name.as_str(), "a:buNone" | "a:buChar" | "a:buAutoNum")));
                let bullet = match mark.map(|m| (m.name.as_str(), m)) {
                    Some(("a:buChar", m)) => Some(match m.attr("char").unwrap_or("\u{2022}") {
                        // Symbol-font bullets have no meaning outside their font.
                        "\u{f0a7}" | "\u{a7}" => "\u{25aa}".into(),
                        "\u{f0d8}" | "\u{d8}" => "\u{203a}".into(),
                        "\u{f0fc}" | "\u{fc}" => "\u{2713}".into(),
                        c if c.starts_with(|c: char| ('\u{f000}'..='\u{f0ff}').contains(&c)) => "\u{2022}".into(),
                        c => c.to_string(),
                    }),
                    Some(("a:buAutoNum", m)) => {
                        let n = &mut counters[level as usize];
                        let next = if *n == 0 { m.num("startAt").unwrap_or(1.0) as u32 } else { *n + 1 };
                        // Office passes over empty paragraphs when it counts.
                        if !runs.is_empty() {
                            *n = next;
                        }
                        Some(number_text(m.attr("type").unwrap_or("arabicPeriod"), next))
                    }
                    _ => {
                        counters[level as usize] = 0;
                        None
                    }
                };
                counters[level as usize + 1..].fill(0);
                ParagraphView {
                    align: match attr("algn") {
                        Some("ctr") => "center",
                        Some("r") => "right",
                        Some("just" | "dist") => "justify",
                        _ => "left",
                    }
                    .into(),
                    level,
                    numbered: mark.is_some_and(|m| m.name == "a:buAutoNum"),
                    bullet_color: bullet.as_ref().and(chain.iter().find_map(|e| self.color(e.child("a:buClr"), None))).map(|c| c.0),
                    bullet,
                    margin: num("marL"),
                    indent: num("indent"),
                    line: space("a:lnSpc", 1.0),
                    before: space("a:spcBef", 0.0),
                    after: space("a:spcAft", 0.0),
                    size,
                    look: runs.is_empty().then(|| bare.unwrap_or_else(|| self.look(p.child("a:endParaRPr"), st, level))),
                    runs,
                }
            })
            .collect();
        TextBody {
            anchor: match attr("anchor") {
                Some("ctr") => "middle",
                Some("b") => "bottom",
                _ => "top",
            }
            .into(),
            inset: [inset("lIns", 91_440.0), inset("tIns", 45_720.0), inset("rIns", 91_440.0), inset("bIns", 45_720.0)],
            wrap: attr("wrap") != Some("none"),
            scale: body.path(&["a:bodyPr", "a:normAutofit"]).and_then(|a| a.num("fontScale")).unwrap_or(100_000.0) / 100_000.0,
            tight: body.path(&["a:bodyPr", "a:normAutofit"]).and_then(|a| a.num("lnSpcReduction")).unwrap_or(0.0) / 100_000.0,
            fit: bodies
                .iter()
                .find_map(|b| b.els().find(|e| matches!(e.name.as_str(), "a:normAutofit" | "a:spAutoFit" | "a:noAutofit")))
                .and_then(|e| match e.name.as_str() {
                    "a:normAutofit" => Some("shrink".into()),
                    "a:spAutoFit" => Some("grow".into()),
                    _ => None,
                }),
            paragraphs,
        }
    }

    fn runs(&self, p: &El, st: &Styles, level: u8, links: &dyn Fn(&str) -> Option<String>) -> Vec<SlideRun> {
        let mut out: Vec<SlideRun> = Vec::new();
        for r in p.els() {
            let (text, figure) = match r.name.as_str() {
                "a:r" => (r.child("a:t").map(El::text).unwrap_or_default(), None),
                "a:br" => ("\n".to_string(), None),
                "a:fld" => (
                    r.child("a:t").map(El::text).unwrap_or_default(),
                    r.attr("type").and_then(|t| t.strip_prefix(FIGURE_TAG)).map(String::from),
                ),
                _ => continue,
            };
            let rpr = r.child("a:rPr");
            let mut look = self.look(rpr, st, level);
            look.link = rpr.and_then(|r| r.child("a:hlinkClick")).and_then(|h| h.attr("r:id")).and_then(links);
            look.text = text;
            look.figure = figure;
            match out.last_mut() {
                Some(last)
                    if last.figure.is_none()
                        && look.figure.is_none()
                        && SlideRun { text: String::new(), ..last.clone() } == SlideRun { text: String::new(), ..look.clone() } =>
                {
                    last.text.push_str(&look.text)
                }
                _ => out.push(look),
            }
        }
        out
    }
}

trait Spacing {
    fn into_points(self, size: f64, line: bool) -> f64;
}
impl Spacing for (f64, bool) {
    /// Line spacing is a multiple of the line; space around paragraphs is in points.
    fn into_points(self, size: f64, line: bool) -> f64 {
        match (self.1, line) {
            (true, true) | (false, false) => self.0,
            (true, false) => self.0 * size * 1.2,
            (false, true) => self.0 / (size * 1.2),
        }
    }
}

fn number_text(kind: &str, n: u32) -> String {
    let letters = || refs::col_name(n);
    let roman = || {
        let mut n = n;
        [
            (1000, "m"),
            (900, "cm"),
            (500, "d"),
            (400, "cd"),
            (100, "c"),
            (90, "xc"),
            (50, "l"),
            (40, "xl"),
            (10, "x"),
            (9, "ix"),
            (5, "v"),
            (4, "iv"),
            (1, "i"),
        ]
        .iter()
        .fold(String::new(), |mut s, (v, t)| {
            while n >= *v {
                s.push_str(t);
                n -= v;
            }
            s
        })
    };
    let body = if kind.starts_with("alphaLc") {
        letters().to_lowercase()
    } else if kind.starts_with("alphaUc") {
        letters()
    } else if kind.starts_with("romanLc") {
        roman()
    } else if kind.starts_with("romanUc") {
        roman().to_uppercase()
    } else {
        n.to_string()
    };
    if kind.ends_with("ParenBoth") {
        format!("({body})")
    } else if kind.ends_with("ParenR") {
        format!("{body})")
    } else if kind.ends_with("Plain") {
        body
    } else {
        format!("{body}.")
    }
}

impl Deck {
    pub fn open(pkg: Package) -> Result<Deck> {
        let part = pkg.main_part()?;
        let pres = pkg.xml(&part)?;
        let rels: HashMap<String, String> =
            pkg.rels(&part).into_iter().filter(|r| r.kind.ends_with("/slide")).map(|r| (r.id, r.target)).collect();
        let mut bases: HashMap<String, Arc<Base>> = HashMap::new();
        let mut slides = Vec::new();
        for s in pres.root.child("p:sldIdLst").map(|l| l.els().collect::<Vec<_>>()).unwrap_or_default() {
            let (Some(id), Some(rid)) = (s.attr("id"), s.attr("r:id")) else { continue };
            let Some(target) = rels.get(rid) else { continue };
            let doc = pkg.xml(target)?;
            let layout = pkg.rel_of_kind(target, "/slideLayout").ok_or_else(|| bad("A slide has no layout"))?.target;
            let base = match bases.get(&layout) {
                Some(b) => b.clone(),
                None => {
                    let b = Arc::new(Base::load(&pkg, &layout)?);
                    bases.insert(layout, b.clone());
                    b
                }
            };
            slides.push(Slide {
                id: id.into(),
                rid: rid.into(),
                part: target.clone(),
                hidden: doc.root.attr("show").is_some_and(|v| !is_on(Some(v))),
                doc,
                base,
                dirty: false,
            });
        }
        Ok(Deck { pkg, part, pres, slides })
    }

    pub fn finish(mut self) -> Result<Package> {
        self.flush();
        Ok(self.pkg)
    }
    /// The file as it is now. The deck stays open.
    pub fn package(&mut self) -> Package {
        self.flush();
        self.pkg.clone()
    }
    fn flush(&mut self) {
        for s in self.slides.iter_mut().filter(|s| s.dirty) {
            s.dirty = false;
            self.pkg.set(&s.part, s.doc.to_bytes());
        }
        self.pkg.set(&self.part, self.pres.to_bytes());
    }

    fn slide(&self, id: &str) -> Result<usize> {
        self.slides.iter().position(|s| s.id == id).ok_or_else(|| missing("That slide is no longer in the presentation"))
    }
    fn size(&self) -> (f64, f64) {
        let s = self.pres.root.child("p:sldSz");
        let n = |k: &str, d: f64| s.and_then(|s| s.num(k)).unwrap_or(d) / PT;
        (n("cx", 12_192_000.0), n("cy", 6_858_000.0))
    }

    /// All layouts, in the order the masters list them.
    fn layouts(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for m in self.pkg.rels(&self.part).into_iter().filter(|r| r.kind.ends_with("/slideMaster")) {
            let Ok(doc) = self.pkg.xml(&m.target) else { continue };
            for l in doc.root.child("p:sldLayoutIdLst").map(|l| l.els().collect::<Vec<_>>()).unwrap_or_default() {
                let Some(r) = l.attr("r:id").and_then(|r| self.pkg.rel(&m.target, r)) else { continue };
                let name = self
                    .pkg
                    .xml(&r.target)
                    .ok()
                    .and_then(|d| d.root.child("p:cSld")?.attr("name").map(String::from))
                    .unwrap_or_else(|| "Layout".into());
                out.push((r.target, name));
            }
        }
        out
    }

    pub fn view(&self) -> DeckView {
        let (width, height) = self.size();
        let first = self.slides.first().map(|s| &s.base);
        let mut fonts: Vec<String> = Vec::new();
        let slides: Vec<SlideView> = (0..self.slides.len()).map(|i| self.slide_view(i)).collect();
        let texts = slides
            .iter()
            .flat_map(|s| &s.shapes)
            .flat_map(|s| s.text.iter().chain(s.table.iter().flat_map(|t| &t.rows).flat_map(|r| &r.cells).map(|c| &c.text)));
        for r in texts.flat_map(|t| &t.paragraphs).flat_map(|p| p.runs.iter().chain(&p.look)) {
            if let Some(f) = r.font.as_ref().filter(|f| !fonts.contains(f)) {
                fonts.push(f.clone());
            }
        }
        DeckView {
            width,
            height,
            slides,
            layouts: self.layouts().into_iter().map(|(id, name)| LayoutView { id, name }).collect(),
            colors: first
                .map(|b| {
                    ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"]
                        .iter()
                        .filter_map(|n| b.colors.get(*n).cloned())
                        .collect()
                })
                .unwrap_or_default(),
            fonts,
        }
    }

    /// Swaps the colours and fonts that everything in the presentation refers to by role.
    fn set_theme(&mut self, name: &str, colors: &[String], fonts: [&String; 2]) -> Result<String> {
        let hex = |c: &String| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit());
        if colors.len() != 10 || !colors.iter().all(hex) {
            return Err(invalid("A theme needs ten colours, written like 1F5FAE"));
        }
        if name.trim().is_empty()
            || fonts.iter().any(|f| f.trim().is_empty())
            || [name, fonts[0], fonts[1]].iter().any(|t| t.chars().count() > 60)
        {
            return Err(invalid("A theme needs a name and two fonts"));
        }
        let masters: Vec<String> =
            self.pkg.rels(&self.part).into_iter().filter(|r| r.kind.ends_with("/slideMaster")).map(|r| r.target).collect();
        let themes: std::collections::BTreeSet<String> =
            masters.iter().filter_map(|m| self.pkg.rel_of_kind(m, "/theme")).map(|r| r.target).collect();
        let mut before = String::new();
        for part in &themes {
            let mut t = self.pkg.xml(part)?;
            before = t.root.attr("name").map(|n| format!("Theme: {n}")).unwrap_or_default();
            t.root.set("name", name);
            let scheme = t.root.find_mut("a:clrScheme").ok_or_else(|| bad("The theme has no colours"))?;
            scheme.set("name", name);
            let roles = ["a:dk1", "a:lt1", "a:dk2", "a:lt2", "a:accent1", "a:accent2", "a:accent3", "a:accent4", "a:accent5", "a:accent6"];
            for (role, c) in roles.iter().zip(colors).chain([(&"a:hlink", &colors[4]), (&"a:folHlink", &colors[6])]) {
                if let Some(e) = scheme.child_mut(role) {
                    e.children = vec![El::new("a:srgbClr").with("val", c.to_uppercase()).into()];
                }
            }
            for (holder, font) in ["a:majorFont", "a:minorFont"].iter().zip(fonts) {
                if let Some(l) = t.root.find_mut(holder).and_then(|f| f.child_mut("a:latin")) {
                    l.unset("panose");
                    l.set("typeface", font);
                }
            }
            self.pkg.set(part, t.to_bytes());
        }
        if themes.is_empty() {
            return Err(bad("This presentation has no theme"));
        }
        let mut bases: HashMap<String, Arc<Base>> = HashMap::new();
        for s in &mut self.slides {
            let part = &s.base.layout_part;
            let b = match bases.get(part) {
                Some(b) => b.clone(),
                None => bases.entry(part.clone()).or_insert(Arc::new(Base::load(&self.pkg, part)?)).clone(),
            };
            s.base = b;
        }
        Ok(before)
    }

    /// The text or background colour, whichever can be read on this slide. Empty means as usual.
    fn readable(&self, i: usize) -> &'static str {
        let (back, colors) = (self.slide_view(i).background, &self.slides[i].base.colors);
        let of = |n: &str| back.color.as_ref().zip(colors.get(n)).map_or(0.0, |(b, c)| crate::color::contrast(b, c));
        if of("bg1") > of("tx1") { "<a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill>" } else { "" }
    }

    fn slide_view(&self, i: usize) -> SlideView {
        let s = &self.slides[i];
        let mut shapes = Vec::new();
        let show_master = |d: &Doc| d.root.attr("showMasterSp").is_none_or(|v| is_on(Some(v)));
        let mut under: Vec<(&Doc, &str)> = Vec::new();
        if show_master(&s.doc) {
            if show_master(&s.base.layout) {
                under.push((&s.base.master, &s.base.master_part));
            }
            under.push((&s.base.layout, &s.base.layout_part));
        }
        for (doc, part) in under {
            for e in tree(doc).map(|t| t.els().filter(|e| is_shape(e) && placeholder(e).is_none()).collect::<Vec<_>>()).unwrap_or_default()
            {
                self.collect(e, &s.base, part, WHOLE, true, &mut shapes);
            }
        }
        for e in tree(&s.doc).map(|t| t.els().filter(|e| is_shape(e)).collect::<Vec<_>>()).unwrap_or_default() {
            self.collect(e, &s.base, &s.part, WHOLE, false, &mut shapes);
        }
        let number = (i + 1).to_string();
        // Slide numbers are stored as they were when last saved.
        if let Some(t) = tree(&s.doc) {
            for e in t.els().filter(|e| placeholder(e).is_some_and(|p| ph_type(p) == "sldNum")) {
                if let Some(v) = shapes.iter_mut().find(|v| !v.fixed && Some(v.id.as_str()) == shape_id(e))
                    && let Some(r) = v.text.as_mut().and_then(|t| t.paragraphs.first_mut()).and_then(|p| p.runs.first_mut())
                {
                    r.text = number.clone();
                }
            }
        }
        let (mut steps, whole) = motion::steps(&s.doc.root);
        // Groups are taken apart for drawing, so an animated group can be kept but not shown.
        let all = steps.len();
        steps.retain(|x| shapes.iter().any(|v: &ShapeView| !v.fixed && v.id == x.shape));
        SlideView {
            transition: motion::transition(&s.doc.root),
            steps_fixed: !whole || steps.len() < all,
            steps,
            id: s.id.clone(),
            title: title_of(&s.doc),
            hidden: s.hidden,
            layout: s.base.name().into(),
            background: s.base.background(&s.doc, &s.part, &self.pkg),
            shapes,
            notes: self.notes(i),
        }
    }

    fn collect(&self, e: &El, base: &Base, part: &str, frame: Frame, fixed: bool, out: &mut Vec<ShapeView>) {
        if e.name == "mc:AlternateContent" {
            // Newer content with a stand-in for programs that don't know it. Show the stand-in.
            let start = out.len();
            for c in e.child("mc:Fallback").map(|f| f.els().filter(|e| is_shape(e)).collect::<Vec<_>>()).unwrap_or_default() {
                self.collect(c, base, part, frame, true, out);
            }
            if let Some(c) = e.child("mc:Choice").and_then(|c| c.els().find(|e| is_shape(e))).filter(|_| out.len() == start) {
                self.collect(c, base, part, frame, true, out);
            }
            return;
        }
        if e.name == "p:grpSp" {
            let x = e.path(&["p:grpSpPr", "a:xfrm"]);
            let n = |c: &str, a: &str| x.and_then(|x| x.child(c)).and_then(|c| c.num(a)).unwrap_or(0.0);
            let ratio = |a: f64, b: f64| if b == 0.0 { 1.0 } else { a / b };
            let (sx, sy) = (ratio(n("a:ext", "cx"), n("a:chExt", "cx")), ratio(n("a:ext", "cy"), n("a:chExt", "cy")));
            let inner = Frame {
                sx: frame.sx * sx,
                sy: frame.sy * sy,
                dx: frame.dx + frame.sx * (n("a:off", "x") - n("a:chOff", "x") * sx),
                dy: frame.dy + frame.sy * (n("a:off", "y") - n("a:chOff", "y") * sy),
            };
            for c in e.els().filter(|e| is_shape(e)) {
                self.collect(c, base, part, inner, fixed, out);
            }
            return;
        }
        let Some(p) = props(e) else { return };
        if is_on(p.attr("hidden")) {
            return;
        }
        let parents = base.parents(e);
        let sppr = e.child("p:spPr");
        let xfrm = sppr
            .and_then(|s| s.child("a:xfrm"))
            .or_else(|| e.child("p:xfrm"))
            .or_else(|| parents.iter().find_map(|p| p.path(&["p:spPr", "a:xfrm"])));
        let n = |c: &str, a: &str| xfrm.and_then(|x| x.child(c)).and_then(|c| c.num(a)).unwrap_or(0.0);
        let mut v = ShapeView {
            id: p.attr("id").unwrap_or_default().into(),
            hash: short_hash(&e.xml()),
            name: p.attr("name").unwrap_or_default().into(),
            kind: "shape".into(),
            geometry: "rect".into(),
            x: (n("a:off", "x") * frame.sx + frame.dx) / PT,
            y: (n("a:off", "y") * frame.sy + frame.dy) / PT,
            w: n("a:ext", "cx") * frame.sx / PT,
            h: n("a:ext", "cy") * frame.sy / PT,
            rotation: xfrm.and_then(|x| x.num("rot")).unwrap_or(0.0) / 60_000.0,
            flip_h: xfrm.is_some_and(|x| is_on(x.attr("flipH"))),
            flip_v: xfrm.is_some_and(|x| is_on(x.attr("flipV"))),
            fixed,
            alt: p.attr("descr").unwrap_or_default().into(),
            placeholder: placeholder(e).map(|p| ph_type(p).to_string()),
            ..Default::default()
        };
        let chain: Vec<&El> = sppr.into_iter().chain(parents.iter().filter_map(|p| p.child("p:spPr"))).collect();
        if let Some(g) = chain.iter().find_map(|s| s.child("a:prstGeom")) {
            v.geometry = g.attr("prst").unwrap_or("rect").into();
            v.adjust = g
                .child("a:avLst")
                .map(|l| l.named("a:gd").filter_map(|g| g.attr("fmla")?.strip_prefix("val ")?.trim().parse().ok()).collect())
                .unwrap_or_default();
        }
        v.path = sppr.and_then(|s| s.child("a:custGeom")).and_then(free_form);
        let style = e.child("p:style");
        let refer = |n: &str| {
            style
                .and_then(|s| s.child(n))
                .filter(|r| r.num("idx").unwrap_or(0.0) > 0.0)
                .and_then(|r| base.color(Some(r), None))
                .map(|c| c.0)
        };
        v.fill = chain
            .iter()
            .find_map(|s| base.fill(s, part, &self.pkg, None))
            .or_else(|| refer("a:fillRef").map(|c| Fill { color: Some(c), ..Default::default() }))
            .unwrap_or_default();
        let lines: Vec<&El> = chain.iter().filter_map(|s| s.child("a:ln")).collect();
        let none = lines.iter().find_map(|l| l.els().find(|e| FILLS.contains(&e.name.as_str()))).is_some_and(|f| f.name == "a:noFill");
        if !none {
            v.line = lines.iter().find_map(|l| base.color(l.child("a:solidFill"), None)).map(|c| c.0).or_else(|| refer("a:lnRef")).map(
                |color| LineView {
                    color,
                    width: lines.iter().find_map(|l| l.num("w")).unwrap_or(9_525.0) / PT,
                    dash: lines.iter().find_map(|l| l.child("a:prstDash")).is_some_and(|d| d.attr("val") != Some("solid")),
                    head: lines.iter().find_map(|l| l.child("a:headEnd")).is_some_and(|d| d.attr("type").is_some_and(|t| t != "none")),
                    tail: lines.iter().find_map(|l| l.child("a:tailEnd")).is_some_and(|d| d.attr("type").is_some_and(|t| t != "none")),
                },
            );
        }
        let links = |id: &str| self.pkg.rel(part, id).filter(|r| r.external).map(|r| r.target);
        match e.name.as_str() {
            "p:cxnSp" => v.kind = "line".into(),
            "p:pic" => {
                v.kind = "picture".into();
                let fill = e.child("p:blipFill");
                v.image = fill
                    .and_then(|f| f.child("a:blip"))
                    .and_then(|b| b.attr("r:embed"))
                    .and_then(|r| self.pkg.rel(part, r))
                    .filter(|r| !r.external)
                    .map(|r| r.target);
                v.crop = fill
                    .and_then(|f| f.child("a:srcRect"))
                    .map(|r| ["l", "t", "r", "b"].map(|k| r.num(k).unwrap_or(0.0) / 100_000.0))
                    .filter(|c| c.iter().any(|v| *v != 0.0));
            }
            "p:graphicFrame" => {
                v.kind = "other".into();
                v.fill = Fill::default();
                v.line = None;
                if let Some(t) = e.find("a:tbl") {
                    v.kind = "table".into();
                    let table = self.table(t, base, &links);
                    // The frame around a table is often out of date. Its columns and rows are not.
                    let (w, h) = (table.columns.iter().sum::<f64>(), table.rows.iter().map(|r| r.height).sum::<f64>());
                    if w > 0.0 && h > 0.0 {
                        (v.w, v.h) = (w, h);
                    }
                    v.table = Some(table);
                } else if let Some(c) = e
                    .find("c:chart")
                    .and_then(|c| c.attr("r:id"))
                    .and_then(|r| self.pkg.rel(part, r))
                    .and_then(|r| self.pkg.xml(&r.target).ok())
                {
                    v.kind = "chart".into();
                    v.chart = Some(chart::read(&c, &|f| base.color(Some(f), None).map(|c| c.0)));
                }
            }
            "p:contentPart" => v.kind = "other".into(),
            _ => {
                let st = base.styles(e, &parents, &self.pres);
                if let Some(b) = e.child("p:txBody") {
                    let t = base.text(b, &st, &parents, &links);
                    if v.placeholder.is_some() && t.paragraphs.iter().all(|p| p.runs.is_empty()) {
                        v.prompt = parents
                            .first()
                            .and_then(|p| p.child("p:txBody"))
                            .map(|b| b.named("a:p").next().map(El::text).unwrap_or_default());
                    }
                    v.text = Some(t);
                }
            }
        }
        out.push(v);
    }

    fn table(&self, t: &El, base: &Base, links: &dyn Fn(&str) -> Option<String>) -> TableView {
        let pr = t.child("a:tblPr");
        let flag = |n: &str| pr.is_some_and(|p| is_on(p.attr(n)));
        let (first, banded) = (flag("firstRow"), flag("bandRow"));
        let id = pr.and_then(|p| p.child("a:tableStyleId")).map(El::text).unwrap_or_default();
        // The built-in styles people actually use. Others are drawn as a plain grid.
        let accent = match id.trim() {
            "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" => Some("accent1"),
            "{21E4AEA4-8DFA-4A89-87EB-49C32662AFE0}" => Some("accent2"),
            "{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}" => Some("accent3"),
            "{00A15C55-8517-42AA-B614-E9B94910E393}" => Some("accent4"),
            "{7DF18680-E054-41AD-8BC1-D1AEF772440D}" => Some("accent5"),
            "{93296810-A885-4BE3-A3E7-6D5BEEA58F35}" => Some("accent6"),
            _ => None,
        }
        .and_then(|a| base.colors.get(a));
        let bare = id.trim() == "{2D5ABB26-0587-4C30-8999-92F81FD0307C}";
        let white = base.colors.get("lt1").cloned().unwrap_or_else(|| "FFFFFF".into());
        let mut levels: Vec<&El> = Vec::new();
        levels.extend(base.master.root.child("p:txStyles").and_then(|t| t.child("p:otherStyle")));
        levels.extend(self.pres.root.child("p:defaultTextStyle"));
        let rows = t
            .named("a:tr")
            .enumerate()
            .map(|(r, row)| {
                let header = first && r == 0;
                TableRowView {
                    height: row.num("h").unwrap_or(0.0) / PT,
                    cells: row
                        .named("a:tc")
                        .map(|c| {
                            let tc = c.child("a:tcPr");
                            let st =
                                Styles { levels: levels.clone(), color: accent.filter(|_| header).map(|_| white.clone()), bold: header };
                            let mut text = c.child("a:txBody").map(|b| base.text(b, &st, &[], links)).unwrap_or_default();
                            let m = |n: &str, d: f64| tc.and_then(|t| t.num(n)).unwrap_or(d) / PT;
                            text.inset = [m("marL", 91_440.0), m("marT", 45_720.0), m("marR", 91_440.0), m("marB", 45_720.0)];
                            text.anchor = match tc.and_then(|t| t.attr("anchor")) {
                                Some("ctr") => "middle",
                                Some("b") => "bottom",
                                _ => "top",
                            }
                            .into();
                            let own = tc.and_then(|t| base.fill(t, "", &self.pkg, None));
                            let styled = accent.map(|a| {
                                if header {
                                    a.clone()
                                } else {
                                    color::blend(a, if banded && (r + first as usize).is_multiple_of(2) { 0.6 } else { 0.8 })
                                }
                            });
                            let edge = tc
                                .and_then(|t| t.child("a:lnB"))
                                .map(|l| base.color(l.child("a:solidFill"), None).map(|c| c.0).unwrap_or_default());
                            TableCellView {
                                text,
                                fill: own.unwrap_or(Fill { color: styled, ..Default::default() }),
                                line: edge.unwrap_or_else(|| {
                                    if bare {
                                        String::new()
                                    } else if accent.is_some() {
                                        white.clone()
                                    } else {
                                        "BFC5CE".into()
                                    }
                                }),
                                span: c.num("gridSpan").unwrap_or(1.0) as u32,
                                rows: c.num("rowSpan").unwrap_or(1.0) as u32,
                                covered: is_on(c.attr("hMerge")) || is_on(c.attr("vMerge")),
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        TableView {
            columns: t.child("a:tblGrid").map(|g| g.els().map(|c| c.num("w").unwrap_or(0.0) / PT).collect()).unwrap_or_default(),
            rows,
        }
    }

    fn notes(&self, i: usize) -> String {
        self.pkg
            .rel_of_kind(&self.slides[i].part, "/notesSlide")
            .and_then(|r| self.pkg.xml(&r.target).ok())
            .and_then(|d| Some(paragraphs_text(notes_body(&d)?)))
            .unwrap_or_default()
    }

    /// Every piece of text with its address, `slide/shape` or `slide/shape/row,column`.
    pub fn text(&self) -> Vec<TextBlock> {
        let mut out = Vec::new();
        for (i, s) in self.slides.iter().enumerate() {
            let mut push = |id: String, hash: &str, name: &str, text: String, title: bool| {
                if !text.trim().is_empty() {
                    out.push(TextBlock {
                        id,
                        hash: hash.into(),
                        style: name.into(),
                        place: format!("Slide {}, {name}", i + 1),
                        text,
                        heading: title.then_some(1),
                        locked: None,
                    });
                }
            };
            s.doc.root.walk(&mut |e| {
                let Some(p) = props(e) else { return };
                let (id, name) = (p.attr("id").unwrap_or_default(), p.attr("name").unwrap_or("Object"));
                let hash = short_hash(&e.xml());
                if let Some(b) = e.child("p:txBody") {
                    push(
                        format!("{}/{id}", s.id),
                        &hash,
                        name,
                        paragraphs_text(b),
                        placeholder(e).is_some_and(|p| ph_family(ph_type(p)) == "title"),
                    );
                } else if e.name == "p:graphicFrame"
                    && let Some(t) = e.find("a:tbl")
                {
                    for (r, row) in t.named("a:tr").enumerate() {
                        for (c, cell) in row.named("a:tc").enumerate() {
                            push(
                                format!("{}/{id}/{r},{c}", s.id),
                                &hash,
                                name,
                                cell.child("a:txBody").map(paragraphs_text).unwrap_or_default(),
                                false,
                            );
                        }
                    }
                }
            });
            push(format!("{}/notes", s.id), "", "Notes", self.notes(i), false);
        }
        out
    }

    /// Linked figures: figure, the shape that shows it, and the text shown.
    pub fn figures(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        for s in &self.slides {
            s.doc.root.walk(&mut |e| {
                if !matches!(e.name.as_str(), "p:sp" | "p:graphicFrame") {
                    return;
                }
                let Some(id) = shape_id(e) else { return };
                e.walk(&mut |f| {
                    if let Some(fig) = f.attr("type").filter(|_| f.name == "a:fld").and_then(|t| t.strip_prefix(FIGURE_TAG)) {
                        out.push((fig.to_string(), format!("{}/{id}", s.id), f.child("a:t").map(El::text).unwrap_or_default()));
                    }
                });
            });
        }
        out
    }

    pub fn rename_figures(&mut self, ids: &HashMap<String, String>) {
        for s in &mut self.slides {
            let mut hit = false;
            s.doc.root.walk_mut(&mut |e| {
                if e.name == "a:fld"
                    && let Some(new) = e.attr("type").and_then(|v| v.strip_prefix(FIGURE_TAG)).and_then(|id| ids.get(id))
                {
                    e.set("type", format!("{FIGURE_TAG}{new}"));
                    hit = true;
                }
            });
            s.dirty |= hit;
        }
    }

    /// The fingerprint of an object, given as `slide/shape`.
    pub fn hash(&self, target: &str) -> Option<String> {
        let (slide, shape) = target.split_once('/')?;
        let s = &self.slides[self.slide(slide).ok()?];
        let mut found = None;
        s.doc.root.walk(&mut |e| {
            if found.is_none() && props(e).is_some() && shape_id(e) == Some(shape) {
                found = Some(short_hash(&e.xml()));
            }
        });
        found
    }

    /// Where an object is, in words.
    pub fn place(&self, target: &str) -> String {
        let mut it = target.split('/');
        let Ok(i) = self.slide(it.next().unwrap_or_default()) else { return "A removed slide".into() };
        let name = it
            .next()
            .and_then(|id| self.find(i, id))
            .and_then(|p| self.slides[i].doc.root.at(&p))
            .and_then(props)
            .and_then(|p| p.attr("name"))
            .unwrap_or_default()
            .to_string();
        if name.is_empty() { format!("Slide {}", i + 1) } else { format!("Slide {}, {name}", i + 1) }
    }

    // -------------------------------------------------------------------------------- editing

    fn find(&self, slide: usize, shape: &str) -> Option<Vec<usize>> {
        self.slides[slide].doc.root.path_to(&|e: &El| is_shape(e) && e.name != "mc:AlternateContent" && shape_id(e) == Some(shape))
    }
    fn target(&self, slide: &str, shape: &str) -> Result<(usize, Vec<usize>)> {
        let i = self.slide(slide)?;
        let path = self.find(i, shape).ok_or_else(|| missing(format!("That object is no longer on slide {}", i + 1)))?;
        Ok((i, path))
    }
    fn shape(&mut self, i: usize, path: &[usize]) -> Result<&mut El> {
        let s = &mut self.slides[i];
        s.dirty = true;
        s.doc.root.at_mut(path).ok_or_else(|| missing("That object is no longer on the slide"))
    }
    fn check(&self, i: usize, path: &[usize], base: &Option<String>) -> Result<()> {
        let e = self.slides[i].doc.root.at(path).ok_or_else(|| missing("That object is no longer on the slide"))?;
        if base.as_ref().is_some_and(|b| *b != short_hash(&e.xml())) {
            return Err(Error::Conflict {
                what: format!("Slide {}, {}", i + 1, props(e).and_then(|p| p.attr("name")).unwrap_or("object")),
            });
        }
        Ok(())
    }
    /// How the groups around an object place it.
    fn frame(&self, i: usize, path: &[usize]) -> Frame {
        let mut f = WHOLE;
        for n in 1..path.len() {
            let Some(x) =
                self.slides[i].doc.root.at(&path[..n]).filter(|e| e.name == "p:grpSp").and_then(|e| e.path(&["p:grpSpPr", "a:xfrm"]))
            else {
                continue;
            };
            let v = |c: &str, a: &str| x.child(c).and_then(|c| c.num(a)).unwrap_or(0.0);
            let ratio = |a: f64, b: f64| if b == 0.0 { 1.0 } else { a / b };
            let (sx, sy) = (ratio(v("a:ext", "cx"), v("a:chExt", "cx")), ratio(v("a:ext", "cy"), v("a:chExt", "cy")));
            f = Frame {
                sx: f.sx * sx,
                sy: f.sy * sy,
                dx: f.dx + f.sx * (v("a:off", "x") - v("a:chOff", "x") * sx),
                dy: f.dy + f.sy * (v("a:off", "y") - v("a:chOff", "y") * sy),
            };
        }
        f
    }

    /// An edit that turns part of a text into a linked figure.
    pub fn link_op(&self, target: &str, from: usize, len: usize, figure: &str, text: &str) -> Result<Op> {
        let mut it = target.split('/');
        let (slide, shape, cell) = (it.next().unwrap_or_default(), it.next().unwrap_or_default(), it.next());
        let cell = cell.and_then(|c| c.split_once(',')).and_then(|(r, c)| Some((r.parse().ok()?, c.parse().ok()?)));
        let view = self.slide_view(self.slide(slide)?);
        let v =
            view.shapes.into_iter().find(|s| !s.fixed && s.id == shape).ok_or_else(|| missing("That object is no longer on the slide"))?;
        let body = match (cell, v.table) {
            (Some((r, c)), Some(t)) => {
                t.rows.into_iter().nth(r).and_then(|r: TableRowView| r.cells.into_iter().nth(c)).map(|c: TableCellView| c.text)
            }
            _ => v.text,
        }
        .ok_or_else(|| invalid("That object has no text"))?;
        let (mut at, mut done) = (0, false);
        let paragraphs = body
            .paragraphs
            .into_iter()
            .map(|p| {
                let runs = p.runs.into_iter().flat_map(|r| {
                    let n = r.text.chars().count();
                    let start = at;
                    at += n;
                    if done || r.figure.is_some() || from < start || from + len > start + n {
                        return vec![r];
                    }
                    done = true;
                    let piece = |a: usize, z: usize| SlideRun { text: r.text.chars().skip(a).take(z - a).collect(), ..r.clone() };
                    let k = from - start;
                    [piece(0, k), SlideRun { text: text.into(), figure: Some(figure.into()), ..r.clone() }, piece(k + len, n)]
                        .into_iter()
                        .filter(|r| !r.text.is_empty())
                        .collect()
                });
                let out = SlideParagraph {
                    text: None,
                    align: Some(p.align),
                    level: p.level,
                    bullet: Some(p.bullet.is_some()),
                    numbered: None,
                    runs: runs.collect(),
                };
                at += 1;
                out
            })
            .collect();
        if !done {
            return Err(invalid("Choose a number inside one piece of text"));
        }
        Ok(Op::SetShapeText { slide: slide.into(), shape: shape.into(), base: Some(v.hash), cell, paragraphs, scale: Some(body.scale) })
    }

    fn next_id(&self, i: usize) -> u32 {
        let mut top = 1;
        self.slides[i].doc.root.walk(&mut |e| {
            if e.name == "p:cNvPr" {
                top = top.max(e.num("id").unwrap_or(0.0) as u32)
            }
        });
        top + 1
    }

    fn insert(&mut self, i: usize, xml: &str) -> Result<()> {
        // The namespaces are already declared on the slide, so parse inside a shell that has them.
        let shell = El::parse(&format!("<p:x {NS}>{xml}</p:x>"))?;
        let s = &mut self.slides[i];
        for (n, v) in shell.attrs() {
            if s.doc.root.attr(n).is_none() {
                s.doc.root.set(n, v);
            }
        }
        shell.els().cloned().collect::<Vec<_>>().into_iter().try_for_each(|e| self.place_el(i, e))
    }
    /// Puts an object on top of everything else on a slide.
    fn place_el(&mut self, i: usize, e: El) -> Result<()> {
        let s = &mut self.slides[i];
        s.dirty = true;
        let tree = s.doc.root.path_mut(&["p:cSld", "p:spTree"]).ok_or_else(|| bad("The slide has no content"))?;
        // An extension list, if there is one, has to stay last.
        let at = tree.children.iter().position(|n| n.el().is_some_and(|e| e.name == "p:extLst")).unwrap_or(tree.children.len());
        tree.children.insert(at, e.into());
        Ok(())
    }

    fn one(&self, i: usize, id: impl std::fmt::Display, before: String, after: String) -> Vec<Change> {
        let target = format!("{}/{id}", self.slides[i].id);
        vec![Change { place: self.place(&target), target, before, after }]
    }

    pub fn apply(&mut self, op: &Op) -> Result<Vec<Change>> {
        let area = |x: &f64, y: &f64, w: &f64, h: &f64| -> Result<String> {
            if [x, y, w, h].iter().any(|v| !v.is_finite() || v.abs() > 20_000.0) || *w < 0.0 || *h < 0.0 {
                return Err(invalid("That position or size is out of range"));
            }
            let e = |v: &f64| (v * PT).round() as i64;
            Ok(format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", e(x), e(y), e(w), e(h)))
        };
        match op {
            Op::SetShapeText { slide, shape, base, cell, paragraphs, scale } => {
                let (i, path) = self.target(slide, shape)?;
                self.check(i, &path, base)?;
                let changes = self.set_text(i, &path, *cell, paragraphs, scale.filter(|s| (0.1..1.0).contains(s)))?;
                self.tidy_motion(i, shape, paragraphs.len().max(1))?;
                Ok(changes)
            }
            Op::MoveShape { slide, shape, x, y, w, h, rotation, flip_h, flip_v } => {
                let (i, path) = self.target(slide, shape)?;
                area(x, y, w, h)?;
                let f = self.frame(i, &path);
                let e = self.shape(i, &path)?;
                let holder = if e.name == "p:graphicFrame" {
                    e.ensure("p:xfrm", &["p:nvGraphicFramePr", "p:xfrm", "a:graphic"])
                } else {
                    e.ensure("p:spPr", &["p:nvSpPr", "p:nvPicPr", "p:nvCxnSpPr", "p:blipFill", "p:spPr", "p:style", "p:txBody"])
                        .ensure("a:xfrm", SPPR)
                };
                let r = (rotation.rem_euclid(360.0) * 60_000.0).round();
                if r == 0.0 {
                    holder.unset("rot")
                } else {
                    holder.set("rot", r)
                }
                for (name, flip) in [("flipH", flip_h), ("flipV", flip_v)] {
                    match flip {
                        Some(true) => holder.set(name, "1"),
                        Some(false) => holder.unset(name),
                        None => {}
                    }
                }
                let off = holder.ensure("a:off", &["a:off", "a:ext"]);
                off.set("x", ((x * PT - f.dx) / f.sx).round());
                off.set("y", ((y * PT - f.dy) / f.sy).round());
                let ext = holder.ensure("a:ext", &["a:off", "a:ext"]);
                let (cx, cy) = ((w * PT / f.sx).round(), (h * PT / f.sy).round());
                ext.set("cx", cx);
                ext.set("cy", cy);
                // A table is as large as its columns and rows, whatever the frame around it says.
                if let Some(t) = e.path_mut(TABLE) {
                    let (w, h) = table_size(t);
                    if let Some(g) = t.child_mut("a:tblGrid") {
                        stretch(g, "a:gridCol", "w", cx / w);
                    }
                    stretch(t, "a:tr", "h", cy / h);
                }
                Ok(self.one(i, shape, String::new(), "Moved or resized".into()))
            }
            Op::SizeTable { slide, shape, columns, rows } => {
                let (i, path) = self.target(slide, shape)?;
                let e = self.shape(i, &path)?;
                let wrong = || invalid("Those sizes don\u{2019}t fit that table");
                if columns.iter().chain(rows).any(|v| !(4.0..=4000.0).contains(v)) {
                    return Err(wrong());
                }
                let t = e.path_mut(TABLE).ok_or_else(|| invalid("That is not a table"))?;
                let set = |holder: Option<&mut El>, name: &str, attr: &str, sizes: &[f64]| -> Result<()> {
                    let Some(holder) = holder.filter(|_| !sizes.is_empty()) else { return Ok(()) };
                    let mut parts: Vec<&mut El> = holder.els_mut().filter(|e| e.name == name).collect();
                    if parts.len() != sizes.len() {
                        return Err(wrong());
                    }
                    parts.iter_mut().zip(sizes).for_each(|(e, v)| e.set(attr, (v * PT).round()));
                    Ok(())
                };
                set(t.child_mut("a:tblGrid"), "a:gridCol", "w", columns)?;
                set(Some(t), "a:tr", "h", rows)?;
                frame_table(e);
                Ok(self.one(i, shape, String::new(), "Table resized".into()))
            }
            Op::StyleShape { slide, shape, style } => {
                let (i, path) = self.target(slide, shape)?;
                let before =
                    self.slides[i].doc.root.at(&path).and_then(props).and_then(|p| p.attr("descr")).unwrap_or_default().to_string();
                let e = self.shape(i, &path)?;
                let mut said = Vec::new();
                if let Some(alt) = &style.alt {
                    if let Some(p) = e.els_mut().find(|c| c.name.starts_with("p:nv")).and_then(|n| n.child_mut("p:cNvPr")) {
                        p.set("descr", alt);
                    }
                    said.push(format!("description \u{201c}{alt}\u{201d}"));
                }
                if style.fill.is_some() || style.line.is_some() || style.line_width.is_some() {
                    if e.name == "p:graphicFrame" {
                        return Err(invalid("Tables and charts don't have a fill or outline of their own"));
                    }
                    let sp = e.ensure("p:spPr", &["p:nvSpPr", "p:nvPicPr", "p:nvCxnSpPr", "p:blipFill", "p:spPr", "p:style", "p:txBody"]);
                    if let Some(c) = &style.fill {
                        FILLS.iter().for_each(|f| sp.remove(f));
                        sp.place(solid(c)?, SPPR);
                        said.push(format!("fill {c}"));
                    }
                    if style.line.is_some() || style.line_width.is_some() {
                        let ln = sp.ensure("a:ln", SPPR);
                        if let Some(w) = style.line_width {
                            ln.set("w", (w.clamp(0.0, 100.0) * PT).round());
                            said.push(format!("outline {w} pt"));
                        }
                        if let Some(c) = &style.line {
                            FILLS.iter().for_each(|f| ln.remove(f));
                            ln.children.insert(0, solid(c)?.into());
                            said.push(format!("outline {c}"));
                        }
                    }
                }
                if let Some(a) = &style.anchor {
                    let v = match a.as_str() {
                        "top" => "t",
                        "middle" => "ctr",
                        "bottom" => "b",
                        _ => return Err(invalid("Text position must be top, middle or bottom")),
                    };
                    let body = e.child_mut("p:txBody").ok_or_else(|| invalid("That object has no text"))?;
                    body.ensure("a:bodyPr", &["a:bodyPr", "a:lstStyle", "a:p"]).set("anchor", v);
                    said.push(format!("text at the {a}"));
                }
                Ok(self.one(i, shape, if style.alt.is_some() { before } else { String::new() }, said.join(", ")))
            }
            Op::AddShape { slide, kind, x, y, w, h, text } => {
                let i = self.slide(slide)?;
                let id = self.next_id(i);
                let at = area(x, y, w, h)?;
                let xml = match kind.as_str() {
                    "line" | "arrow" => format!(
                        "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"{id}\" name=\"Line {id}\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm>{at}</a:xfrm><a:prstGeom prst=\"line\"><a:avLst/></a:prstGeom><a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"tx2\"/></a:solidFill>{}</a:ln></p:spPr></p:cxnSp>",
                        if kind == "arrow" { "<a:tailEnd type=\"triangle\"/>" } else { "" }
                    ),
                    "text" => format!(
                        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>{at}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\"><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\">{}</a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody></p:sp>",
                        self.readable(i),
                        escape(text)
                    ),
                    "rect" | "roundRect" | "ellipse" | "triangle" | "diamond" | "rightArrow" | "chevron" | "hexagon" | "star5"
                    | "wedgeRectCallout" => {
                        format!(
                            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Shape {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>{at}</a:xfrm><a:prstGeom prst=\"{kind}\"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/>{}</a:p></p:txBody></p:sp>",
                            if text.is_empty() {
                                "<a:endParaRPr lang=\"en-US\"><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill></a:endParaRPr>".into()
                            } else {
                                format!(
                                    "<a:r><a:rPr lang=\"en-US\"><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r>",
                                    escape(text)
                                )
                            }
                        )
                    }
                    k => return Err(invalid(format!("TALO can't draw a \u{201c}{k}\u{201d}"))),
                };
                self.insert(i, &xml)?;
                Ok(self.one(i, id, String::new(), if text.is_empty() { format!("New {kind}") } else { text.clone() }))
            }
            Op::AddPicture { slide, data, x, y, w, h, alt } => {
                let i = self.slide(slide)?;
                let id = self.next_id(i);
                let bytes = crate::base64_decode(data).ok_or_else(|| invalid("The image data is not valid"))?;
                // Zero size means "as it comes", within the slide.
                let (sw, sh) = self.size();
                let (iw, ih) = image_size(&bytes).map(|(a, b)| (a as f64 * 0.75, b as f64 * 0.75)).unwrap_or((240.0, 180.0));
                let fit = (sw * 0.6 / iw).min(sh * 0.6 / ih).min(1.0);
                let (w, h) = if *w == 0.0 || *h == 0.0 { (iw * fit, ih * fit) } else { (*w, *h) };
                let at = area(x, y, &w, &h)?;
                let part = self.pkg.add_media("ppt/media", bytes)?;
                let rid = self.pkg.add_rel(&self.slides[i].part.clone(), &format!("{REL}/image"), &part, false)?;
                self.insert(i, &format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\" descr=\"{}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>{at}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>", escape(alt)))?;
                Ok(self.one(i, id, String::new(), if alt.is_empty() { "New picture".into() } else { format!("New picture: {alt}") }))
            }
            Op::AddTable { slide, rows, x, y, w, h } => {
                let i = self.slide(slide)?;
                let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
                if cols == 0 || cols > 50 || rows.len() > 200 {
                    return Err(invalid("A table on a slide needs 1 to 50 columns and 1 to 200 rows"));
                }
                let id = self.next_id(i);
                let at = area(x, y, w, h)?;
                let grid = format!("<a:gridCol w=\"{}\"/>", (w * PT / cols as f64).round()).repeat(cols);
                let body: String = rows
                    .iter()
                    .map(|r| {
                        let cells: String = (0..cols).map(|c| format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\" sz=\"1400\"/><a:t>{}</a:t></a:r></a:p></a:txBody><a:tcPr anchor=\"ctr\"/></a:tc>", escape(r.get(c).map_or("", String::as_str)))).collect();
                        format!("<a:tr h=\"{}\">{cells}</a:tr>", (h * PT / rows.len() as f64).round())
                    })
                    .collect();
                self.insert(i, &format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{at}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\" bandRow=\"1\"><a:tableStyleId>{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}</a:tableStyleId></a:tblPr><a:tblGrid>{grid}</a:tblGrid>{body}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"))?;
                Ok(self.one(i, id, String::new(), format!("New table, {} by {cols}", rows.len())))
            }
            Op::AddSlideChart { slide, kind, title, labels, series, x, y, w, h } => {
                let i = self.slide(slide)?;
                if series.is_empty() || series.len() > 30 || labels.len() > 2000 || series.iter().any(|s| s.values.len() != labels.len()) {
                    return Err(invalid("Each series in a chart needs one value for every label"));
                }
                let id = self.next_id(i);
                let at = area(x, y, w, h)?;
                let rid = self.add_chart(i, *kind, title, labels, series)?;
                self.insert(i, &format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Chart {id}\" descr=\"{}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{at}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{rid}\"/></a:graphicData></a:graphic></p:graphicFrame>", escape(title)))?;
                Ok(self.one(i, id, String::new(), if title.is_empty() { "New chart".into() } else { format!("New chart: {title}") }))
            }
            Op::EditTable { block, base, action, at } => {
                let (slide, shape) = block.split_once('/').ok_or_else(|| invalid("Name the table as slide/shape"))?;
                let (i, path) = self.target(slide, shape)?;
                self.check(i, &path, base)?;
                let e = self.shape(i, &path)?;
                let t = e.path_mut(TABLE).ok_or_else(|| invalid("That object is not a table"))?;
                let before = table_size(t).0;
                edit_table(t, *action, *at)?;
                // A new column takes its room from the others, so the table stays on the slide.
                let after = table_size(t).0;
                if matches!(action, TableAction::InsertColumn)
                    && let Some(g) = t.child_mut("a:tblGrid")
                {
                    stretch(g, "a:gridCol", "w", before / after);
                }
                frame_table(e);
                Ok(self.one(
                    i,
                    shape,
                    String::new(),
                    match action {
                        TableAction::InsertRow => format!("New row {}", at + 1),
                        TableAction::DeleteRow => format!("Row {} deleted", at + 1),
                        TableAction::InsertColumn => format!("New column {}", at + 1),
                        TableAction::DeleteColumn => format!("Column {} deleted", at + 1),
                    },
                ))
            }
            Op::DuplicateShape { slide, shape, to } => {
                let clip = self.clip(slide, shape)?;
                let i = self.slide(to.as_ref().unwrap_or(slide))?;
                let id = self.paste(i, &clip, if to.as_ref().is_none_or(|t| t == slide) { 12.0 } else { 0.0 })?;
                Ok(self.one(i, id, String::new(), "Copy".into()))
            }
            Op::PasteShape { slide, clip } => {
                let i = self.slide(slide)?;
                // Pasted where it came from, a copy would hide the original.
                let over = self.slide_view(i).shapes.iter().any(|s| !s.fixed && (s.x - clip.x).abs() < 1.0 && (s.y - clip.y).abs() < 1.0);
                let id = self.paste(i, clip, if over { 12.0 } else { 0.0 })?;
                Ok(self.one(i, id, String::new(), "Pasted".into()))
            }
            Op::DeleteShape { slide, shape, base } => {
                let (i, path) = self.target(slide, shape)?;
                self.check(i, &path, base)?;
                let target = format!("{slide}/{shape}");
                let place = self.place(&target);
                let before = self.slides[i]
                    .doc
                    .root
                    .at(&path)
                    .map(|e| {
                        e.child("p:txBody")
                            .map(paragraphs_text)
                            .filter(|t| !t.is_empty())
                            .unwrap_or_else(|| props(e).and_then(|p| p.attr("name")).unwrap_or("Object").to_string())
                    })
                    .unwrap_or_default();
                let (last, parent) = path.split_last().ok_or_else(|| missing("Object not found"))?;
                self.shape(i, parent)?.children.remove(*last);
                self.slides[i].dirty = true;
                self.tidy_motion(i, shape, 0)?;
                Ok(vec![Change { target, place, before, after: String::new() }])
            }
            Op::OrderShape { slide, shape, to } => {
                let (i, path) = self.target(slide, shape)?;
                let (last, parent) = path.split_last().ok_or_else(|| missing("Object not found"))?;
                let list = &mut self.shape(i, parent)?.children;
                let slots: Vec<usize> = list.iter().enumerate().filter(|(_, n)| n.el().is_some_and(is_shape)).map(|(k, _)| k).collect();
                let at = slots.iter().position(|k| k == last).ok_or_else(|| missing("Object not found"))?;
                let to_at = match to {
                    Order::Front => slots.len() - 1,
                    Order::Forward => (at + 1).min(slots.len() - 1),
                    Order::Backward => at.saturating_sub(1),
                    Order::Back => 0,
                };
                let el = list.remove(*last);
                list.insert(slots[to_at], el);
                Ok(self.one(
                    i,
                    shape,
                    String::new(),
                    match to {
                        Order::Front => "Brought to front",
                        Order::Forward => "Brought forward",
                        Order::Backward => "Sent backward",
                        Order::Back => "Sent to back",
                    }
                    .into(),
                ))
            }
            Op::AddSlide { after, layout } => {
                let at = match after {
                    Some(a) => self.slide(a)? + 1,
                    None => self.slides.len(),
                };
                let all = self.layouts();
                let part = match layout {
                    Some(l) => all
                        .iter()
                        .find(|(p, n)| p == l || n.eq_ignore_ascii_case(l))
                        .ok_or_else(|| missing(format!("There is no layout called \u{201c}{l}\u{201d}")))?
                        .0
                        .clone(),
                    None => all
                        .iter()
                        .find(|(_, n)| n.to_lowercase().contains("content"))
                        .or(all.first())
                        .ok_or_else(|| bad("This presentation has no layouts"))?
                        .0
                        .clone(),
                };
                let base = Arc::new(Base::load(&self.pkg, &part)?);
                let mut body = String::new();
                let mut n = 2;
                for e in tree(&base.layout).map(|t| t.els().collect::<Vec<_>>()).unwrap_or_default() {
                    let Some(ph) = placeholder(e).filter(|p| !matches!(ph_type(p), "dt" | "ftr" | "sldNum" | "hdr")) else { continue };
                    let name = props(e).and_then(|p| p.attr("name")).unwrap_or("Content");
                    body.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{n}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>{}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp>", escape(name), ph.xml()));
                    n += 1;
                }
                let doc = Doc::parse(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{body}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>").as_bytes())?;
                let name = self.pkg.free_name("ppt/slides/slide", ".xml");
                self.pkg.add_part(&name, &format!("{CT}slide+xml"), doc.to_bytes())?;
                self.pkg.add_rel(&name, &format!("{REL}/slideLayout"), &part, false)?;
                let layout_name = base.name().to_string();
                let id = self.list_slide(at, name, doc, base)?;
                Ok(vec![Change {
                    target: id,
                    place: format!("Slide {}", at + 1),
                    before: String::new(),
                    after: format!("New slide, {layout_name}"),
                }])
            }
            Op::DuplicateSlide { slide } => {
                let i = self.slide(slide)?;
                self.flush();
                let (from, base) = (self.slides[i].part.clone(), self.slides[i].base.clone());
                let name = self.copy_part(&from, &mut HashMap::new())?;
                let doc = self.pkg.xml(&name)?;
                let id = self.list_slide(i + 1, name, doc, base)?;
                Ok(vec![Change {
                    target: id,
                    place: format!("Slide {}", i + 2),
                    before: String::new(),
                    after: format!("Copy of slide {}", i + 1),
                }])
            }
            Op::DeleteSlide { slide } => {
                let i = self.slide(slide)?;
                if self.slides.len() == 1 {
                    return Err(invalid("A presentation needs at least one slide"));
                }
                let s = self.slides.remove(i);
                let title = title_of(&s.doc);
                self.pres.root.walk_mut(&mut |e| {
                    e.children.retain(|n| {
                        n.el().is_none_or(|c| {
                            !((c.name == "p:sldId" || c.name == "p14:sldId") && c.attr("id") == Some(&s.id)
                                || c.name == "p:sld" && c.attr("r:id") == Some(&s.rid))
                        })
                    });
                });
                for r in self.pkg.rels(&s.part).into_iter().filter(|r| r.kind.ends_with("/notesSlide")) {
                    self.pkg.remove_part(&r.target)?;
                }
                self.pkg.remove_rel(&self.part, &s.rid)?;
                self.pkg.remove_part(&s.part)?;
                Ok(vec![Change {
                    target: s.id,
                    place: format!("Slide {}", i + 1),
                    before: if title.is_empty() { format!("Slide {}", i + 1) } else { title },
                    after: String::new(),
                }])
            }
            Op::MoveSlide { slide, to } => {
                let i = self.slide(slide)?;
                let to = (*to).min(self.slides.len() - 1);
                let list = self.pres.root.child_mut("p:sldIdLst").ok_or_else(|| bad("This presentation has no slide list"))?;
                list.children.retain(|n| n.el().is_some());
                let el = list.children.remove(i);
                list.children.insert(to, el);
                let s = self.slides.remove(i);
                self.slides.insert(to, s);
                // Sections list slides too, and have to agree with the running order.
                let (id, after) = (slide.clone(), to.checked_sub(1).map(|n| self.slides[n].id.clone()));
                self.move_in_sections(&id, after.as_deref());
                Ok(vec![Change {
                    target: id,
                    place: format!("Slide {}", to + 1),
                    before: format!("Position {}", i + 1),
                    after: format!("Position {}", to + 1),
                }])
            }
            Op::HideSlide { slide, hidden } => {
                let i = self.slide(slide)?;
                let s = &mut self.slides[i];
                if *hidden {
                    s.doc.root.set("show", 0)
                } else {
                    s.doc.root.unset("show")
                }
                (s.hidden, s.dirty) = (*hidden, true);
                Ok(vec![Change {
                    target: slide.clone(),
                    place: format!("Slide {}", i + 1),
                    before: String::new(),
                    after: if *hidden { "Hidden in the slide show" } else { "Shown in the slide show" }.into(),
                }])
            }
            Op::SetTheme { name, colors, heading, body } => {
                let before = self.set_theme(name, colors, [heading, body])?;
                Ok(vec![Change {
                    target: self.slides.first().map(|s| s.id.clone()).unwrap_or_default(),
                    place: "Every slide".into(),
                    before,
                    after: format!("Theme: {name}"),
                }])
            }
            Op::SetTransition { slides, transition } => self.set_transition(slides, transition.as_ref()),
            Op::SetAnimations { slide, steps } => self.set_animations(slide, steps),
            Op::SetNotes { slide, text } => {
                let i = self.slide(slide)?;
                let before = self.notes(i);
                let part = self.notes_part(i)?;
                let mut doc = self.pkg.xml(&part)?;
                let path = doc
                    .root
                    .path_to(&|e: &El| e.name == "p:sp" && placeholder(e).is_some_and(|p| ph_type(p) == "body"))
                    .ok_or_else(|| bad("The notes page has no text box"))?;
                let body =
                    doc.root.at_mut(&path).and_then(|e| e.child_mut("p:txBody")).ok_or_else(|| bad("The notes page has no text box"))?;
                body.children.retain(|n| n.el().is_none_or(|e| e.name != "a:p"));
                for l in text.split('\n') {
                    body.children.push(
                        El::parse(&if l.is_empty() {
                            "<a:p/>".to_string()
                        } else {
                            format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p>", escape(l))
                        })?
                        .into(),
                    );
                }
                self.pkg.set(&part, doc.to_bytes());
                Ok(vec![Change { target: format!("{slide}/notes"), place: format!("Slide {}, Notes", i + 1), before, after: text.clone() }])
            }
            Op::SetFigure { figure, text } => {
                let tag = format!("{FIGURE_TAG}{figure}");
                let mut found = Vec::new();
                for i in 0..self.slides.len() {
                    let s = &mut self.slides[i];
                    let mut holder = String::new();
                    s.doc.root.walk_mut(&mut |e| {
                        if let Some(id) = shape_id(e) {
                            holder = id.to_string();
                        }
                        if e.name == "a:fld" && e.attr("type") == Some(&tag) {
                            let t = e.ensure("a:t", &["a:rPr", "a:pPr", "a:t"]);
                            let old = t.text();
                            if old != *text {
                                t.children = vec![Node::Text(escape(text))];
                                s.dirty = true;
                            }
                            found.push((i, holder.clone(), old));
                        }
                    });
                }
                if found.is_empty() {
                    return Err(missing("That linked figure is no longer in the presentation"));
                }
                Ok(found.into_iter().filter(|f| f.2 != *text).flat_map(|(i, id, old)| self.one(i, id, old, text.clone())).collect())
            }
            _ => Err(invalid("That edit does not apply to a presentation")),
        }
    }

    fn set_text(
        &mut self,
        i: usize,
        path: &[usize],
        cell: Option<(usize, usize)>,
        wanted: &[SlideParagraph],
        scale: Option<f64>,
    ) -> Result<Vec<Change>> {
        let part = self.slides[i].part.clone();
        // Links are kept beside the slide, so add those first.
        let mut links: HashMap<String, String> =
            self.pkg.rels(&part).into_iter().filter(|r| r.external && r.kind.ends_with("/hyperlink")).map(|r| (r.target, r.id)).collect();
        for l in wanted.iter().flat_map(|p| &p.runs).filter_map(|r| r.link.as_ref()) {
            if !["https://", "http://", "mailto:"].iter().any(|s| l.starts_with(s)) {
                return Err(invalid("Links must start with https://, http:// or mailto:"));
            }
            if !links.contains_key(l) {
                links.insert(l.clone(), self.pkg.add_rel(&part, &format!("{REL}/hyperlink"), l, true)?);
            }
        }
        let base = self.slides[i].base.clone();
        let el = self.slides[i].doc.root.at(path).cloned().ok_or_else(|| missing("That object is no longer on the slide"))?;
        let parents = base.parents(&el);
        let gone = || missing("That table cell is no longer there");
        let (old, st) = match cell {
            None => (
                el.child("p:txBody")
                    .cloned()
                    .unwrap_or_else(|| El::new("p:txBody").child_of(El::new("a:bodyPr")).child_of(El::new("a:lstStyle"))),
                base.styles(&el, &parents, &self.pres),
            ),
            Some((r, c)) => {
                let t = el.find("a:tbl").ok_or_else(|| invalid("That object is not a table"))?;
                let body = t
                    .named("a:tr")
                    .nth(r)
                    .and_then(|r| r.named("a:tc").nth(c))
                    .and_then(|c| c.child("a:txBody"))
                    .cloned()
                    .ok_or_else(gone)?;
                let mut levels: Vec<&El> = Vec::new();
                levels.extend(base.master.root.child("p:txStyles").and_then(|t| t.child("p:otherStyle")));
                levels.extend(self.pres.root.child("p:defaultTextStyle"));
                let header = r == 0 && t.child("a:tblPr").is_some_and(|p| is_on(p.attr("firstRow")));
                let styled = header
                    && t.child("a:tblPr").and_then(|p| p.child("a:tableStyleId")).is_some_and(|s| {
                        s.text().trim() != "{2D5ABB26-0587-4C30-8999-92F81FD0307C}"
                            && s.text().trim() != "{5940675A-B579-460E-94D1-54222C63F5DA}"
                    });
                (
                    body,
                    Styles {
                        levels,
                        color: styled.then(|| base.colors.get("lt1").cloned().unwrap_or_else(|| "FFFFFF".into())),
                        bold: header,
                    },
                )
            }
        };
        if el.name != "p:sp" && cell.is_none() {
            return Err(invalid("That object has no text"));
        }
        let before = paragraphs_text(&old);
        let mut new = merge_text(&base, &st, &old, wanted, &links)?;
        if let Some(s) = scale.filter(|_| cell.is_none()) {
            let fit = new
                .ensure("a:bodyPr", &["a:bodyPr", "a:lstStyle", "a:p"])
                .ensure("a:normAutofit", &["a:prstTxWarp", "a:normAutofit", "a:scene3d", "a:sp3d", "a:flatTx", "a:extLst"]);
            fit.set("fontScale", (s * 100_000.0).round());
            fit.set("lnSpcReduction", if s < 0.9 { 20_000 } else { 10_000 });
        }
        let after = paragraphs_text(&new);
        let shape = self.shape(i, path)?;
        let id = shape_id(shape).unwrap_or_default().to_string();
        match cell {
            None => {
                shape.remove("p:txBody");
                shape.place(new, &["p:nvSpPr", "p:spPr", "p:style", "p:txBody", "p:extLst"]);
            }
            Some((r, c)) => {
                let slot = shape
                    .find_mut("a:tbl")
                    .and_then(|t| t.els_mut().filter(|e| e.name == "a:tr").nth(r))
                    .and_then(|r| r.els_mut().filter(|e| e.name == "a:tc").nth(c))
                    .and_then(|c| c.child_mut("a:txBody"))
                    .ok_or_else(gone)?;
                *slot = new;
            }
        }
        if before == after {
            return Ok(self.one(i, id, String::new(), "Formatting".into()));
        }
        Ok(self.one(i, id, before, after))
    }

    /// Puts a new slide part into the running order and returns its number.
    fn list_slide(&mut self, at: usize, part: String, doc: Doc, base: Arc<Base>) -> Result<String> {
        let rid = self.pkg.add_rel(&self.part, &format!("{REL}/slide"), &part, false)?;
        let mut top = 255;
        self.pres.root.walk(&mut |e| {
            if e.name == "p:sldId" {
                top = top.max(e.num("id").unwrap_or(0.0) as u32)
            }
        });
        let id = (top + 1).to_string();
        const ORDER: &[&str] = &["p:sldMasterIdLst", "p:notesMasterIdLst", "p:handoutMasterIdLst", "p:sldIdLst", "p:sldSz", "p:notesSz"];
        let list = self.pres.root.ensure("p:sldIdLst", ORDER);
        list.children.retain(|n| n.el().is_some());
        list.children.insert(at, El::new("p:sldId").with("id", &id).with("r:id", &rid).into());
        self.slides.insert(at, Slide { id: id.clone(), rid, part, hidden: false, doc, base, dirty: false });
        let after = at.checked_sub(1).map(|n| self.slides[n].id.clone());
        self.move_in_sections(&id, after.as_deref());
        Ok(id)
    }

    fn move_in_sections(&mut self, id: &str, after: Option<&str>) {
        let Some(list) = self.pres.root.find_mut("p14:sectionLst") else { return };
        list.walk_mut(&mut |e| e.children.retain(|n| n.el().is_none_or(|c| c.name != "p14:sldId" || c.attr("id") != Some(id))));
        let mut placed = false;
        list.walk_mut(&mut |e| {
            if e.name != "p14:sldIdLst" || placed {
                return;
            }
            let at = match after {
                Some(a) => e.children.iter().position(|n| n.el().is_some_and(|c| c.attr("id") == Some(a))).map(|p| p + 1),
                None => Some(0),
            };
            if let Some(at) = at {
                e.children.insert(at, El::new("p14:sldId").with("id", id).into());
                placed = true;
            }
        });
    }

    /// Copies a part with everything that belongs to it alone. Images, layouts and masters are shared.
    fn copy_part(&mut self, from: &str, done: &mut HashMap<String, String>) -> Result<String> {
        let (stem, ext) = from.rsplit_once('.').unwrap_or((from, "xml"));
        let to = self.pkg.free_name(stem.trim_end_matches(|c: char| c.is_ascii_digit()), &format!(".{ext}"));
        let data = self.pkg.get(from).ok_or_else(|| missing("Part of the slide is missing"))?.to_vec();
        match self.pkg.content_type(from) {
            Some(t) => self.pkg.add_part(&to, &t, data)?,
            None => self.pkg.set(&to, data),
        }
        done.insert(from.into(), to.clone());
        let mut swap = HashMap::new();
        for r in self.pkg.rels(from) {
            let own = OWN_PARTS.iter().any(|k| r.kind.ends_with(k));
            let target = if r.external {
                r.target.clone()
            } else if let Some(t) = done.get(&r.target) {
                t.clone()
            } else if own {
                self.copy_part(&r.target, done)?
            } else if ["/comments", "/slideUpdateInfo", "/tags"].iter().any(|k| r.kind.ends_with(k)) {
                continue;
            } else {
                r.target.clone()
            };
            swap.insert(r.id, self.pkg.add_rel(&to, &r.kind, &target, r.external)?);
        }
        // New relationship numbers may differ from the old ones.
        if to.ends_with(".xml") && swap.iter().any(|(a, b)| a != b) {
            let mut doc = self.pkg.xml(&to)?;
            clip::rename_links(&mut doc.root, &swap);
            self.pkg.set(&to, doc.to_bytes());
        }
        Ok(to)
    }

    fn notes_part(&mut self, i: usize) -> Result<String> {
        let slide = self.slides[i].part.clone();
        if let Some(r) = self.pkg.rel_of_kind(&slide, "/notesSlide") {
            return Ok(r.target);
        }
        let master = match self.pkg.rel_of_kind(&self.part, "/notesMaster") {
            Some(r) => r.target,
            None => {
                let name = self.pkg.free_name("ppt/notesMasters/notesMaster", ".xml");
                self.pkg.add_part(&name, &format!("{CT}notesMaster+xml"), include_bytes!("../templates/pptx/notes_master.xml").to_vec())?;
                let theme = self.pkg.free_name("ppt/theme/theme", ".xml");
                self.pkg.add_part(
                    &theme,
                    "application/vnd.openxmlformats-officedocument.theme+xml",
                    include_bytes!("../templates/pptx/theme.xml").to_vec(),
                )?;
                self.pkg.add_rel(&name, &format!("{REL}/theme"), &theme, false)?;
                let rid = self.pkg.add_rel(&self.part, &format!("{REL}/notesMaster"), &name, false)?;
                self.pres
                    .root
                    .ensure(
                        "p:notesMasterIdLst",
                        &["p:sldMasterIdLst", "p:notesMasterIdLst", "p:handoutMasterIdLst", "p:sldIdLst", "p:sldSz", "p:notesSz"],
                    )
                    .children
                    .push(El::new("p:notesMasterId").with("r:id", rid).into());
                name
            }
        };
        let name = self.pkg.free_name("ppt/notesSlides/notesSlide", ".xml");
        self.pkg.add_part(&name, &format!("{CT}notesSlide+xml"), include_bytes!("../templates/pptx/notes.xml").to_vec())?;
        self.pkg.add_rel(&name, &format!("{REL}/notesMaster"), &master, false)?;
        self.pkg.add_rel(&name, &format!("{REL}/slide"), &slide, false)?;
        self.pkg.add_rel(&slide, &format!("{REL}/notesSlide"), &name, false)?;
        Ok(name)
    }

    /// A chart on a slide carries its numbers in a small workbook of its own.
    fn add_chart(&mut self, i: usize, kind: ChartKind, title: &str, labels: &[String], series: &[ChartSeries]) -> Result<String> {
        let text = |v: &str| if v.is_empty() { String::new() } else { format!("'{v}") };
        let mut cells = Vec::new();
        let mut put = |r: usize, c: usize, value: String| {
            if !value.is_empty() {
                cells.push(CellInput { cell: refs::cell_name(r as u32, c as u32), base: None, value });
            }
        };
        labels.iter().enumerate().for_each(|(r, l)| put(r + 2, 1, text(l)));
        for (c, s) in series.iter().enumerate() {
            put(1, c + 2, text(&s.name));
            s.values.iter().enumerate().for_each(|(r, v)| put(r + 2, c + 2, v.map(|v| v.to_string()).unwrap_or_default()));
        }
        let mut book = xlsx::Book::open(xlsx::blank()?)?;
        book.apply(&Op::SetCells { sheet: "Sheet1".into(), cells })?;
        let last = labels.len() + 1;
        let list: Vec<chart::Series> = series
            .iter()
            .enumerate()
            .map(|(c, s)| {
                let col = refs::col_name(c as u32 + 2);
                chart::Series {
                    name: s.name.clone(),
                    values: s.values.clone(),
                    name_ref: Some(format!("Sheet1!${col}$1")),
                    values_ref: Some(format!("Sheet1!${col}$2:${col}${last}")),
                    ..Default::default()
                }
            })
            .collect();
        let xml = chart::write(kind, title, labels, &list, Some(&format!("Sheet1!$A$2:$A${last}")), true);
        let part = self.pkg.free_name("ppt/charts/chart", ".xml");
        self.pkg.add_part(&part, "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", Vec::new())?;
        let data = self.pkg.free_name("ppt/embeddings/Microsoft_Excel_Sheet", ".xlsx");
        self.pkg.add_part(&data, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", book.finish()?.write()?)?;
        let rid = self.pkg.add_rel(&part, &format!("{REL}/package"), &data, false)?;
        self.pkg.set(
            &part,
            xml.replace(
                "</c:chartSpace>",
                &format!("<c:externalData r:id=\"{rid}\"><c:autoUpdate val=\"0\"/></c:externalData></c:chartSpace>"),
            )
            .into_bytes(),
        );
        self.pkg.add_rel(&self.slides[i].part.clone(), &format!("{REL}/chart"), &part, false)
    }
}

// --------------------------------------------------------------------------------------- helpers

fn solid(c: &str) -> Result<El> {
    match c {
        "" | "none" => Ok(El::new("a:noFill")),
        c if c.len() == 6 && c.chars().all(|c| c.is_ascii_hexdigit()) => {
            Ok(El::new("a:solidFill").child_of(El::new("a:srgbClr").with("val", c.to_uppercase())))
        }
        _ => Err(invalid("Colours are written as six hexadecimal digits, such as 1F6FEB")),
    }
}

fn title_of(doc: &Doc) -> String {
    tree(doc)
        .and_then(|t| t.els().find(|e| placeholder(e).is_some_and(|p| ph_family(ph_type(p)) == "title")))
        .and_then(|e| e.child("p:txBody"))
        .map(|b| paragraphs_text(b).replace('\n', " "))
        .unwrap_or_default()
}

fn notes_body(doc: &Doc) -> Option<&El> {
    tree(doc)?.els().find(|e| placeholder(e).is_some_and(|p| ph_type(p) == "body"))?.child("p:txBody")
}

fn paragraph_text(p: &El) -> String {
    p.els()
        .map(|r| match r.name.as_str() {
            "a:r" | "a:fld" => r.child("a:t").map(El::text).unwrap_or_default(),
            "a:br" => "\n".into(),
            _ => String::new(),
        })
        .collect()
}
fn paragraphs_text(body: &El) -> String {
    body.named("a:p").map(paragraph_text).collect::<Vec<_>>().join("\n")
}

/// SVG path data for a free-form outline, when it is given in plain numbers.
fn free_form(g: &El) -> Option<(f64, f64, String)> {
    let p = g.child("a:pathLst")?.els().next()?;
    let mut d = String::new();
    let mut last = (0.0, 0.0);
    for c in p.els() {
        let pts: Vec<(f64, f64)> = c.named("a:pt").map(|p| Some((p.num("x")?, p.num("y")?))).collect::<Option<_>>()?;
        let letter = match c.name.as_str() {
            "a:moveTo" => "M",
            "a:lnTo" => "L",
            "a:cubicBezTo" => "C",
            "a:quadBezTo" => "Q",
            "a:close" => "Z",
            "a:arcTo" => {
                let (w, h) = (c.num("wR")?, c.num("hR")?);
                let (a, s) = (c.num("stAng")? / 60_000.0, c.num("swAng")? / 60_000.0);
                let at = |deg: f64| (w * deg.to_radians().cos(), h * deg.to_radians().sin());
                let end = (last.0 - at(a).0 + at(a + s).0, last.1 - at(a).1 + at(a + s).1);
                d.push_str(&format!("A{w} {h} 0 {} {} {} {}", (s.abs() > 180.0) as u8, (s > 0.0) as u8, end.0, end.1));
                last = end;
                continue;
            }
            _ => return None,
        };
        d.push_str(letter);
        d.push_str(&pts.iter().map(|(x, y)| format!("{x} {y}")).collect::<Vec<_>>().join(" "));
        last = pts.last().copied().unwrap_or(last);
    }
    Some((p.num("w")?, p.num("h")?, d)).filter(|p| p.0 > 0.0 && p.1 > 0.0)
}

fn edit_table(t: &mut El, action: TableAction, at: usize) -> Result<()> {
    let mut merged = false;
    t.walk(&mut |e| merged |= e.name == "a:tc" && ["gridSpan", "rowSpan", "hMerge", "vMerge"].iter().any(|a| e.attr(a).is_some()));
    if merged {
        return Err(Error::Unsupported("This table has merged cells. Add or remove rows and columns in PowerPoint.".into()));
    }
    let clear = |c: &mut El| {
        if let Some(b) = c.child_mut("a:txBody") {
            let first = b.child("a:p").and_then(|p| p.child("a:r")).and_then(|r| r.child("a:rPr")).cloned();
            b.children.retain(|n| n.el().is_none_or(|e| e.name != "a:p"));
            let mut p = El::new("a:p");
            if let Some(r) = first {
                let mut end = El::new("a:endParaRPr");
                r.attrs().iter().for_each(|(n, v)| end.set(n, v));
                end.children = r.children;
                p.children.push(end.into());
            }
            b.children.push(p.into());
        }
    };
    let rows: Vec<usize> =
        t.children.iter().enumerate().filter(|(_, n)| n.el().is_some_and(|e| e.name == "a:tr")).map(|(i, _)| i).collect();
    let outside = || invalid("That row or column is not in the table");
    match action {
        TableAction::InsertRow => {
            let like = *rows.get(at.min(rows.len().saturating_sub(1))).filter(|_| at <= rows.len()).ok_or_else(outside)?;
            // A row above the heading should not look like the heading, and copies carry no identity.
            let mut new = t.children[like].el().cloned().ok_or_else(outside)?;
            new.remove("a:extLst");
            new.els_mut().filter(|e| e.name == "a:tc").for_each(clear);
            t.children.insert(rows.get(at).copied().unwrap_or(rows[rows.len() - 1] + 1), new.into());
        }
        TableAction::DeleteRow => {
            if rows.len() < 2 {
                return Err(invalid("A table needs at least one row. Delete the table instead."));
            }
            t.children.remove(*rows.get(at).ok_or_else(outside)?);
        }
        TableAction::InsertColumn | TableAction::DeleteColumn => {
            let add = action == TableAction::InsertColumn;
            let grid = t.child_mut("a:tblGrid").ok_or_else(outside)?;
            grid.children.retain(|n| n.el().is_some());
            let n = grid.children.len();
            if at > n || (!add && at >= n) {
                return Err(outside());
            }
            if !add && n < 2 {
                return Err(invalid("A table needs at least one column. Delete the table instead."));
            }
            let total: f64 = grid.els().filter_map(|c| c.num("w")).sum();
            if add {
                let mut c = El::new("a:gridCol");
                c.set("w", (total / n as f64).round());
                grid.children.insert(at, c.into());
            } else {
                grid.children.remove(at);
            }
            // Keep the table as wide as it was.
            let now: f64 = grid.els().filter_map(|c| c.num("w")).sum();
            grid.els_mut().for_each(|c| {
                let w = c.num("w").unwrap_or(0.0) * total / now.max(1.0);
                c.set("w", w.round());
            });
            for row in t.els_mut().filter(|e| e.name == "a:tr") {
                let cells: Vec<usize> =
                    row.children.iter().enumerate().filter(|(_, n)| n.el().is_some_and(|e| e.name == "a:tc")).map(|(i, _)| i).collect();
                if add {
                    let like = cells.get(at.min(cells.len().saturating_sub(1))).copied().ok_or_else(outside)?;
                    let mut new = row.children[like].el().cloned().ok_or_else(outside)?;
                    clear(&mut new);
                    row.children.insert(cells.get(at).copied().unwrap_or(cells[cells.len() - 1] + 1), new.into());
                } else {
                    row.children.remove(*cells.get(at).ok_or_else(outside)?);
                }
            }
        }
    }
    Ok(())
}

/// Builds the new text of a box out of the old one. Each letter keeps the formatting it had, and
/// only what the edit actually changes about its look is written.
fn merge_text(base: &Base, st: &Styles, old: &El, wanted: &[SlideParagraph], links: &HashMap<String, String>) -> Result<El> {
    let old_ps: Vec<&El> = old.named("a:p").collect();
    let old_text: Vec<String> = old_ps.iter().map(|p| paragraph_text(p)).collect();
    let filled: Vec<SlideParagraph> = wanted
        .iter()
        .map(|p| match &p.text {
            Some(t) => SlideParagraph { runs: vec![SlideRun { text: t.clone(), ..Default::default() }], ..p.clone() },
            None => p.clone(),
        })
        .collect();
    let wanted = &filled;
    let new_text: Vec<String> = wanted.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect()).collect();
    let mut from: Vec<Option<usize>> = vec![None; wanted.len()];
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &old_text, &new_text) {
        let (o, n) = (op.old_range(), op.new_range());
        for (a, b) in o.zip(n) {
            from[b] = Some(a);
        }
    }
    let mut out = old.clone();
    out.children.retain(|n| n.el().is_none_or(|e| e.name != "a:p"));
    if let Some(b) = out.child_mut("a:bodyPr").and_then(|b| b.child_mut("a:normAutofit")) {
        // The stored shrink factor belongs to the old text. Programs work out a new one.
        b.unset("fontScale");
        b.unset("lnSpcReduction");
    }
    for (i, want) in wanted.iter().enumerate() {
        let near = from[i]
            .or_else(|| if i > 0 { Some((i - 1).min(old_ps.len().saturating_sub(1))) } else { Some(0) })
            .and_then(|a| old_ps.get(a))
            .copied();
        out.children.push(merge_paragraph(base, st, near, want, links)?.into());
    }
    if wanted.is_empty() {
        out.children.push(El::new("a:p").into());
    }
    Ok(out)
}

fn merge_paragraph(base: &Base, st: &Styles, old: Option<&El>, want: &SlideParagraph, links: &HashMap<String, String>) -> Result<El> {
    let mut p = El::new("a:p");
    let level = want.level.min(8);
    let mut ppr = old.and_then(|o| o.child("a:pPr")).cloned().unwrap_or_else(|| El::new("a:pPr"));
    let old_level = ppr.num("lvl").unwrap_or(0.0) as u8;
    if old_level != level {
        if level == 0 {
            ppr.unset("lvl")
        } else {
            ppr.set("lvl", level)
        }
        // Indents written for the old level would hide the change.
        ppr.unset("marL");
        ppr.unset("indent");
    }
    let name = format!("a:lvl{}pPr", level + 1);
    let inherited = |n: &str| st.levels.iter().filter_map(|l| l.child(&name)).find_map(|e| e.attr(n)).map(String::from);
    if let Some(a) = &want.align {
        let v = match a.as_str() {
            "left" => "l",
            "center" => "ctr",
            "right" => "r",
            "justify" => "just",
            _ => return Err(invalid("Alignment must be left, center, right or justify")),
        };
        if ppr.attr("algn").map(String::from).or_else(|| inherited("algn")).unwrap_or_else(|| "l".into()) != v {
            ppr.set("algn", v);
        }
    }
    if let Some(b) = want.bullet {
        let marks = ["a:buNone", "a:buChar", "a:buAutoNum"];
        let own = ppr.els().find(|e| marks.contains(&e.name.as_str())).map(|e| e.name.clone());
        let above = st
            .levels
            .iter()
            .filter_map(|l| l.child(&name))
            .find_map(|e| e.els().find(|b| marks.contains(&b.name.as_str())))
            .map(|e| e.name.clone());
        let now = own.or(above.clone()).filter(|n| n != "a:buNone");
        let kind = |numbered: bool| if numbered { "a:buAutoNum" } else { "a:buChar" };
        if now.is_some() != b || (b && want.numbered.is_some_and(|n| now.as_deref() != Some(kind(n)))) {
            marks.iter().for_each(|m| ppr.remove(m));
            let wish = want.numbered.map(kind);
            if b && above.as_deref().filter(|n| *n != "a:buNone").is_none_or(|n| wish.is_some_and(|w| w != n)) {
                ppr.place(
                    if wish == Some("a:buAutoNum") {
                        El::new("a:buAutoNum").with("type", "arabicPeriod")
                    } else {
                        El::new("a:buChar").with("char", "\u{2022}")
                    },
                    PPR,
                );
                if ppr.attr("marL").is_none() {
                    ppr.set("marL", 228_600 + level as u32 * 342_900);
                    ppr.set("indent", -228_600);
                }
            } else if !b {
                ppr.place(El::new("a:buNone"), PPR);
                ppr.set("marL", 0);
                ppr.set("indent", 0);
            }
        }
    }
    if !ppr.attrs().is_empty() || !ppr.children.is_empty() {
        p.children.push(ppr.into());
    }
    // Which old run each new letter came from.
    let old_runs: Vec<&El> =
        old.map(|o| o.els().filter(|e| matches!(e.name.as_str(), "a:r" | "a:fld" | "a:br")).collect()).unwrap_or_default();
    let mut old_chars: Vec<(char, usize)> = Vec::new();
    for (i, r) in old_runs.iter().enumerate() {
        let t = if r.name == "a:br" { "\n".to_string() } else { r.child("a:t").map(El::text).unwrap_or_default() };
        old_chars.extend(t.chars().map(|c| (c, i)));
    }
    let new_chars: Vec<char> = want.runs.iter().flat_map(|r| r.text.chars()).collect();
    let mut source: Vec<Option<usize>> = vec![None; new_chars.len()];
    let letters: Vec<char> = old_chars.iter().map(|c| c.0).collect();
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &letters, &new_chars) {
        if let similar::DiffOp::Equal { old_index, new_index, len } = op {
            (0..len).for_each(|k| source[new_index + k] = Some(old_chars[old_index + k].1));
        }
    }
    // New letters take after the letter before them, or the one after at the start.
    let first = source.iter().flatten().next().copied().or(if old_runs.is_empty() { None } else { Some(0) });
    let mut last = first;
    for s in &mut source {
        match s {
            Some(v) => last = Some(*v),
            None => *s = last,
        }
    }
    let end = old.and_then(|o| o.child("a:endParaRPr"));
    let rpr_of = |s: Option<usize>| -> El {
        match s.and_then(|i| old_runs.get(i)).and_then(|r| r.child("a:rPr")).or(end) {
            Some(e) => {
                let mut r = El::new("a:rPr");
                e.attrs().iter().for_each(|(n, v)| r.set(n, v));
                r.children = e.children.clone();
                r
            }
            None => El::new("a:rPr").with("lang", "en-US"),
        }
    };
    let mut at = 0;
    for run in &want.runs {
        let chars: Vec<char> = run.text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let src = source[at + i];
            let mut j = i;
            while j < chars.len() && source[at + j] == src && (chars[j] == '\n') == (chars[i] == '\n') && (chars[i] != '\n' || j == i) {
                j += 1;
            }
            // A figure is one unit even if it took over formatting from several runs.
            if run.figure.is_some() {
                j = chars.len();
            }
            let mut rpr = rpr_of(src);
            if want.text.is_none() {
                restyle(base, st, level, &mut rpr, run, links)?;
            }
            let text: String = chars[i..j].iter().collect();
            p.children.push(
                if let Some(fig) = &run.figure {
                    if !fig.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || fig.is_empty() {
                        return Err(invalid("That is not a figure's name"));
                    }
                    let h = hex(&sha2::Sha256::digest(format!("{fig}{at}").as_bytes())[..16]).to_uppercase();
                    El::new("a:fld")
                        .with("id", format!("{{{}-{}-{}-{}-{}}}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]))
                        .with("type", format!("{FIGURE_TAG}{fig}"))
                        .child_of(rpr)
                        .child_of(El::new("a:t").text_node(&text))
                } else if chars[i] == '\n' {
                    El::new("a:br").child_of(rpr)
                } else {
                    El::new("a:r").child_of(rpr).child_of(El::new("a:t").text_node(&text))
                }
                .into(),
            );
            i = j;
        }
        at += chars.len();
    }
    if let Some(e) = end {
        p.children.push(e.clone().into());
    } else if new_chars.is_empty() {
        let mut e = rpr_of(first);
        let mut done = El::new("a:endParaRPr");
        e.attrs().iter().for_each(|(n, v)| done.set(n, v));
        done.children = std::mem::take(&mut e.children);
        p.children.push(done.into());
    }
    Ok(p)
}

/// Changes run properties so that the run looks as wanted, writing only the differences.
fn restyle(base: &Base, st: &Styles, level: u8, rpr: &mut El, want: &SlideRun, links: &HashMap<String, String>) -> Result<()> {
    let now = base.look(Some(rpr), st, level);
    for (n, have, wish, on, off) in [
        ("b", now.bold, want.bold, "1", "0"),
        ("i", now.italic, want.italic, "1", "0"),
        ("u", now.underline, want.underline, "sng", "none"),
        ("strike", now.strike, want.strike, "sngStrike", "noStrike"),
    ] {
        if have != wish {
            rpr.set(n, if wish { on } else { off });
        }
    }
    if let Some(s) = want.size.filter(|s| Some(*s) != now.size) {
        if !(1.0..=400.0).contains(&s) {
            return Err(invalid("Text size must be between 1 and 400 points"));
        }
        rpr.set("sz", (s * 100.0).round());
    }
    if let Some(c) = want.color.as_ref().filter(|c| now.color.as_ref() != Some(c)) {
        FILLS.iter().for_each(|f| rpr.remove(f));
        rpr.place(solid(c)?, RPR);
    }
    if let Some(f) = want.font.as_ref().filter(|f| now.font.as_ref() != Some(f)) {
        rpr.remove("a:latin");
        rpr.place(El::new("a:latin").with("typeface", f), RPR);
    }
    rpr.remove("a:hlinkClick");
    if let Some(id) = want.link.as_ref().and_then(|l| links.get(l)) {
        rpr.place(El::new("a:hlinkClick").with("r:id", id), RPR);
    }
    ["dirty", "err"].iter().for_each(|a| rpr.unset(a));
    Ok(())
}

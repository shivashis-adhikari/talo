//! Excel workbooks.
//!
//! The original file stays the source of truth. IronCalc is used to work out results; edits are
//! written into the existing XML so that charts, pivots, macros and anything else TALO does not
//! model are left exactly as they were.

use crate::chart::{self, Chart};
use crate::color;
use crate::error::{Error, Result, bad, invalid, missing};
use crate::ops::*;
use crate::package::{Package, REL, Rel};
use crate::refs::{self, MAX_COL, MAX_ROW, Range, Shift, cell_name, col_name, parse_cell};
use crate::xml::{Doc, El, Node};
use ironcalc_base::expressions::parser::{Node as Expr, new_parser_english, stringify};
use ironcalc_base::expressions::types::CellReferenceRC;
use ironcalc_base::types::{ArrayKind, Cell, FormulaValue, SpillValue};
use ironcalc_base::{Model, number_format::format_number};
use serde::Serialize;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

mod rules;
pub use rules::{FilterView, ListRule, Paint, RuleView};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const SHEET: &[&str] = &[
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];
const WORKBOOK: &[&str] = &[
    "fileVersion",
    "fileSharing",
    "workbookPr",
    "workbookProtection",
    "bookViews",
    "sheets",
    "functionGroups",
    "externalReferences",
    "definedNames",
    "calcPr",
    "oleSize",
    "customWorkbookViews",
    "pivotCaches",
    "smartTagPr",
    "smartTagTypes",
    "webPublishing",
    "fileRecoveryPr",
    "webPublishObjects",
    "extLst",
];
const FONT: &[&str] = &[
    "b",
    "i",
    "strike",
    "condense",
    "extend",
    "outline",
    "shadow",
    "u",
    "vertAlign",
    "sz",
    "color",
    "name",
    "family",
    "charset",
    "scheme",
];
const STYLES: &[&str] =
    &["numFmts", "fonts", "fills", "borders", "cellStyleXfs", "cellXfs", "cellStyles", "dxfs", "tableStyles", "colors", "extLst"];
/// Edits larger than this are refused rather than left to run for minutes.
const MAX_EDIT: u64 = 200_000;

pub fn blank() -> Result<Package> {
    let parts = [
        ("[Content_Types].xml", include_str!("../templates/xlsx/content_types.xml")),
        ("_rels/.rels", include_str!("../templates/xlsx/rels.xml")),
        ("xl/workbook.xml", include_str!("../templates/xlsx/workbook.xml")),
        ("xl/_rels/workbook.xml.rels", include_str!("../templates/xlsx/workbook_rels.xml")),
        ("xl/worksheets/sheet1.xml", include_str!("../templates/xlsx/sheet.xml")),
        ("xl/styles.xml", include_str!("../templates/xlsx/styles.xml")),
    ];
    Ok(Package::from_parts(parts.map(|(n, x)| (n.to_string(), std::sync::Arc::new(x.as_bytes().to_vec())))))
}

/// A workbook with one sheet holding the rows of a CSV file.
pub fn from_csv(text: &str) -> Result<Package> {
    let first = text.lines().next().unwrap_or_default();
    let sep = [',', ';', '\t'].into_iter().max_by_key(|s| first.matches(*s).count()).unwrap_or(',');
    let mut cells = Vec::new();
    let (mut row, mut col, mut value, mut quoted) = (1u32, 1u32, String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let push = |row: u32, col: u32, value: &mut String, cells: &mut Vec<CellInput>| {
        let v = std::mem::take(value);
        if !v.is_empty() && row <= MAX_ROW && col <= MAX_COL {
            // Text that starts like a formula stays text: a CSV file must not be able to run anything.
            let risky = v.starts_with(['=', '+', '-', '@']) && v.parse::<f64>().is_err();
            cells.push(CellInput { cell: cell_name(row, col), base: None, value: if risky { format!("'{v}") } else { v } });
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                value.push('"');
            }
            '"' if quoted || value.is_empty() => quoted = !quoted,
            c if c == sep && !quoted => {
                push(row, col, &mut value, &mut cells);
                col += 1;
            }
            '\r' if !quoted => {}
            '\n' if !quoted => {
                push(row, col, &mut value, &mut cells);
                (row, col) = (row + 1, 1);
            }
            c => value.push(c),
        }
    }
    push(row, col, &mut value, &mut cells);
    if cells.len() as u64 > MAX_EDIT {
        return Err(Error::Unsupported("This CSV file has more than 200,000 filled cells. Split it, or save it as .xlsx first.".into()));
    }
    let mut book = Book::open(blank()?)?;
    book.apply(&Op::SetCells { sheet: "Sheet1".into(), cells })?;
    book.finish()
}

/// Brings a workbook into the shape the rest of this module expects, and works out results when the
/// program that made the file did not.
pub fn prepare(mut pkg: Package) -> Result<Package> {
    let wb = pkg.main_part()?;
    let mut parts = vec![wb.clone()];
    parts.extend(
        pkg.rels(&wb)
            .into_iter()
            .filter(|r| !r.external && ["/worksheet", "/sharedStrings", "/styles"].iter().any(|k| r.kind.ends_with(k)))
            .map(|r| r.target),
    );
    for part in parts {
        if !pkg.has(&part) {
            continue;
        }
        let mut doc = pkg.xml(&part)?;
        let mut changed = false;
        if doc.root.attr("xmlns") != Some(MAIN) {
            return Err(bad(
                "This workbook uses an uncommon variant of the Excel format. Open it in Excel, save it as .xlsx and try again.",
            ));
        }
        if let Some(data) = doc.root.child_mut("sheetData") {
            changed |= number_cells(data);
        }
        if changed {
            pkg.set(&part, doc.to_bytes());
        }
    }
    let mut book = Book::open(pkg)?;
    if book.wb.root.child("workbookPr").and_then(|p| p.attr("date1904")).is_some_and(|v| v == "1" || v == "true") {
        return Err(Error::Unsupported(
            "This workbook counts dates from 1904, an old Mac setting. Turn it off in Excel under Options, Advanced, then try again."
                .into(),
        ));
    }
    let mut unsolved = false;
    for i in 0..book.sheets.len() {
        for_cells(book.doc(i)?, |_, _, c| {
            unsolved |= c.child("f").is_some() && c.attr("t") != Some("str") && c.child("v").is_none_or(|v| v.children.is_empty())
        });
    }
    if unsolved {
        let mut model = book.model()?;
        evaluate(&mut model)?;
        book.write_results(&model, &HashSet::new())?;
    }
    book.finish()
}

/// Rows and cells may leave out their address, meaning "the next one". Write it in.
fn number_cells(data: &mut El) -> bool {
    let mut changed = false;
    data.children.retain(|n| n.el().is_some());
    let mut r = 0;
    for row in data.els_mut() {
        r = row.num("r").map(|v| v as u32).unwrap_or_else(|| {
            changed = true;
            r + 1
        });
        row.set("r", r);
        row.children.retain(|n| n.el().is_some());
        let mut c = 0;
        for cell in row.els_mut().filter(|e| e.name == "c") {
            c = cell.attr("r").and_then(parse_cell).map(|p| p.1).unwrap_or_else(|| {
                changed = true;
                c + 1
            });
            cell.set("r", cell_name(r, c));
        }
    }
    changed
}

fn for_cells<'a>(doc: &'a Doc, mut f: impl FnMut(u32, u32, &'a El)) {
    let Some(data) = doc.root.child("sheetData") else { return };
    for row in data.els() {
        for c in row.els() {
            if let Some((r, col)) = c.attr("r").and_then(parse_cell) {
                f(r, col, c);
            }
        }
    }
}

fn row_pos(data: &El, r: u32) -> std::result::Result<usize, usize> {
    data.children.binary_search_by_key(&r, |n| n.el().and_then(|e| e.num("r")).unwrap_or(0.0) as u32)
}
fn cell_pos(row: &El, c: u32) -> std::result::Result<usize, usize> {
    row.children.binary_search_by_key(&c, |n| n.el().and_then(|e| e.attr("r")).and_then(parse_cell).map_or(0, |p| p.1))
}
fn get_cell(doc: &Doc, r: u32, c: u32) -> Option<&El> {
    let data = doc.root.child("sheetData")?;
    let row = data.children[row_pos(data, r).ok()?].el()?;
    row.children[cell_pos(row, c).ok()?].el()
}
fn get_row_mut(doc: &mut Doc, r: u32) -> &mut El {
    let data = doc.root.ensure("sheetData", SHEET);
    let at = row_pos(data, r).unwrap_or_else(|at| {
        data.children.insert(at, El::new("row").with("r", r).into());
        at
    });
    match &mut data.children[at] {
        Node::El(e) => {
            // `spans` is only a hint, and a wrong one is worse than none.
            e.unset("spans");
            e
        }
        _ => unreachable!("rows are elements"),
    }
}
/// The cell element, created with its row's or column's style if it was not there.
fn get_cell_mut(doc: &mut Doc, r: u32, c: u32) -> &mut El {
    let col_style = doc
        .root
        .child("cols")
        .and_then(|cols| cols.els().find(|e| e.num("min").unwrap_or(0.0) as u32 <= c && e.num("max").unwrap_or(0.0) as u32 >= c))
        .and_then(|e| e.attr("style"))
        .map(String::from);
    let row = get_row_mut(doc, r);
    let row_style = row.attr("s").filter(|_| row.attr("customFormat") == Some("1")).map(String::from);
    let at = cell_pos(row, c).unwrap_or_else(|at| {
        let mut cell = El::new("c").with("r", cell_name(r, c));
        if let Some(s) = row_style.or(col_style).filter(|s| s != "0") {
            cell.set("s", s);
        }
        row.children.insert(at, cell.into());
        at
    });
    match &mut row.children[at] {
        Node::El(e) => e,
        _ => unreachable!("cells are elements"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(String),
}

struct Sheet {
    name: String,
    part: String,
    hidden: bool,
    doc: OnceCell<Doc>,
    dirty: bool,
}

pub struct Book {
    pkg: Package,
    wb_part: String,
    wb: Doc,
    sheets: Vec<Sheet>,
    strings: OnceCell<Strings>,
    styles: OnceCell<StyleBook>,
}

#[derive(Default)]
struct Strings {
    text: Vec<String>,
    index: HashMap<String, usize>,
    new: Vec<String>,
}

// ------------------------------------------------------------------------------------------ view

#[derive(Debug, Clone, Serialize)]
pub struct SheetTab {
    pub name: String,
    pub hidden: bool,
    pub color: Option<String>,
}

/// One cell as shown: row, column, style, kind (`n`, `s`, `b` or `e`), text, and what the formula
/// bar shows when that differs from the text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CellView(pub u32, pub u32, pub u32, pub char, pub String, #[serde(skip_serializing_if = "Option::is_none")] pub Option<String>);

#[derive(Debug, Clone, Serialize)]
pub struct SheetView {
    pub name: String,
    pub cells: Vec<CellView>,
    /// First column, last column, width in pixels.
    pub widths: Vec<(u32, u32, f64)>,
    /// Row and height in pixels.
    pub heights: Vec<(u32, f64)>,
    pub default_width: f64,
    pub default_height: f64,
    pub merges: Vec<String>,
    pub freeze: (u32, u32),
    pub gridlines: bool,
    pub charts: Vec<ChartView>,
    pub images: Vec<ImageView>,
    pub lists: Vec<ListRule>,
    pub filter: Option<FilterView>,
    pub rules: Vec<RuleView>,
    /// What the colour rules do to each cell they apply to: row, column, look.
    pub paints: Vec<(u32, u32, Paint)>,
    /// Cells whose formula uses something TALO cannot work out. They show the last saved result.
    pub unsolved: Vec<String>,
}

/// What a selection adds up to.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub filled: usize,
    pub numbers: usize,
    pub sum: String,
    pub average: String,
    pub low: String,
    pub high: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Anchor {
    /// Column, offset in pixels, row, offset in pixels.
    pub from: (u32, f64, u32, f64),
    pub to: Option<(u32, f64, u32, f64)>,
    pub size: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChartView {
    pub id: String,
    pub anchor: Anchor,
    pub chart: Chart,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImageView {
    pub src: String,
    pub anchor: Anchor,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CellLook {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    pub font: String,
    pub size: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wrap: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<f64>,
    pub format: String,
    /// Top, right, bottom, left: width and colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<[Option<(f64, String)>; 4]>,
}

// ---------------------------------------------------------------------------------------- styles

struct StyleBook {
    doc: Doc,
    part: String,
    theme: Vec<String>,
    dirty: bool,
}

const INDEXED: [&str; 64] = [
    "000000", "FFFFFF", "FF0000", "00FF00", "0000FF", "FFFF00", "FF00FF", "00FFFF", "000000", "FFFFFF", "FF0000", "00FF00", "0000FF",
    "FFFF00", "FF00FF", "00FFFF", "800000", "008000", "000080", "808000", "800080", "008080", "C0C0C0", "808080", "9999FF", "993366",
    "FFFFCC", "CCFFFF", "660066", "FF8080", "0066CC", "CCCCFF", "000080", "FF00FF", "FFFF00", "00FFFF", "800080", "800000", "008080",
    "0000FF", "00CCFF", "CCFFFF", "CCFFCC", "FFFF99", "99CCFF", "FF99CC", "CC99FF", "FFCC99", "3366FF", "33CCCC", "99CC00", "FFCC00",
    "FF9900", "FF6600", "666699", "969696", "003366", "339966", "003300", "333300", "993300", "993366", "333399", "333333",
];

impl StyleBook {
    fn load(pkg: &Package, wb: &str) -> Result<StyleBook> {
        let part = pkg.rel_of_kind(wb, "/styles").map(|r| r.target);
        let doc = match &part {
            Some(p) => pkg.xml(p)?,
            None => Doc::parse(include_bytes!("../templates/xlsx/styles.xml"))?,
        };
        let theme = pkg.rel_of_kind(wb, "/theme").and_then(|r| pkg.xml(&r.target).ok()).map(|t| theme_colors(&t.root)).unwrap_or_default();
        Ok(StyleBook { doc, part: part.unwrap_or_else(|| "xl/styles.xml".into()), theme, dirty: false })
    }

    fn color(&self, el: Option<&El>) -> Option<String> {
        let e = el?;
        let base = if let Some(rgb) = e.attr("rgb") {
            rgb.get(rgb.len().checked_sub(6)?..)?.to_uppercase()
        } else if let Some(t) = e.num("theme") {
            self.theme.get(t as usize)?.clone()
        } else {
            INDEXED.get(e.num("indexed")? as usize)?.to_string()
        };
        Some(match e.num("tint") {
            Some(t) if t != 0.0 => color::tint(&base, t),
            _ => base,
        })
    }
    fn item(&self, group: &str, i: f64) -> Option<&El> {
        self.doc.root.child(group)?.els().nth(i as usize)
    }
    fn xf(&self, i: u32) -> Option<&El> {
        self.item("cellXfs", i as f64)
    }
    fn count(&self) -> u32 {
        self.doc.root.child("cellXfs").map_or(1, |x| x.els().count() as u32)
    }
    fn format_code(&self, i: u32) -> String {
        let id = self.xf(i).and_then(|x| x.num("numFmtId")).unwrap_or(0.0);
        let own =
            self.doc.root.child("numFmts").and_then(|n| n.els().find(|e| e.num("numFmtId") == Some(id))).and_then(|e| e.attr("formatCode"));
        match own {
            Some(c) => c.to_string(),
            None => match ironcalc_base::number_format::get_num_fmt(id as i32, &[]) {
                g if g == "general" => "General".into(),
                g => g,
            },
        }
    }
    fn look(&self, i: u32) -> CellLook {
        let mut l = CellLook { font: "Calibri".into(), size: 11.0, format: self.format_code(i), ..Default::default() };
        let Some(xf) = self.xf(i) else { return l };
        if let Some(f) = xf.num("fontId").and_then(|n| self.item("fonts", n)) {
            let on = |n: &str| f.child(n).is_some_and(|e| !matches!(e.attr("val"), Some("0" | "false" | "none")));
            (l.bold, l.italic, l.underline, l.strike) = (on("b"), on("i"), on("u"), on("strike"));
            l.color = self.color(f.child("color")).filter(|c| c != "000000");
            l.font = f.child("name").and_then(|n| n.attr("val")).unwrap_or("Calibri").into();
            l.size = f.child("sz").and_then(|n| n.num("val")).unwrap_or(11.0);
        }
        if let Some(p) = xf.num("fillId").and_then(|n| self.item("fills", n)).and_then(|f| f.child("patternFill")) {
            l.fill = match p.attr("patternType") {
                None | Some("none") => None,
                Some("gray125") => Some("F2F2F2".into()),
                _ => self.color(p.child("fgColor")).or_else(|| self.color(p.child("bgColor"))),
            };
        }
        if let Some(b) = xf.num("borderId").and_then(|n| self.item("borders", n)) {
            let side = |n: &str| {
                let e = b.child(n)?;
                let w = match e.attr("style")? {
                    "none" => return None,
                    "medium" | "mediumDashed" | "double" => 2.0,
                    "thick" => 3.0,
                    "hair" => 0.5,
                    _ => 1.0,
                };
                Some((w, self.color(e.child("color")).unwrap_or_else(|| "000000".into())))
            };
            let all = [side("top"), side("right"), side("bottom"), side("left")];
            l.borders = all.iter().any(Option::is_some).then_some(all);
        }
        if let Some(a) = xf.child("alignment") {
            l.align = a.attr("horizontal").and_then(|h| match h {
                "center" | "centerContinuous" => Some("center".into()),
                "right" => Some("right".into()),
                "left" | "justify" => Some("left".into()),
                _ => None,
            });
            l.valign = a.attr("vertical").and_then(|v| match v {
                "center" => Some("middle".into()),
                "top" => Some("top".into()),
                _ => None,
            });
            l.wrap = a.attr("wrapText").is_some_and(|w| w == "1" || w == "true");
            l.indent = a.num("indent").filter(|n| *n > 0.0);
        }
        l
    }

    /// Adds an entry at the end of a group, or finds an identical one. Existing entries never move,
    /// because every cell refers to them by position.
    fn add(&mut self, group: &str, el: El) -> usize {
        self.dirty = true;
        let g = self.doc.root.ensure(group, STYLES);
        let wanted = el.xml();
        if let Some(i) = g.els().position(|e| e.xml() == wanted) {
            return i;
        }
        g.children.retain(|n| n.el().is_some());
        g.children.push(el.into());
        let n = g.children.len();
        g.set("count", n);
        n - 1
    }

    fn format_id(&mut self, code: &str) -> u32 {
        if code.is_empty() || code.eq_ignore_ascii_case("general") {
            return 0;
        }
        let own = self
            .doc
            .root
            .child("numFmts")
            .and_then(|n| n.els().find(|e| e.attr("formatCode") == Some(code)))
            .and_then(|e| e.num("numFmtId"));
        if let Some(id) = own {
            return id as u32;
        }
        if let Some(id) = (1..50).filter(|i| !(23..37).contains(i)).find(|i| ironcalc_base::number_format::get_num_fmt(*i, &[]) == code) {
            return id as u32;
        }
        let next = self.doc.root.child("numFmts").map_or(163.0, |n| n.els().filter_map(|e| e.num("numFmtId")).fold(163.0, f64::max)) + 1.0;
        self.add("numFmts", El::new("numFmt").with("numFmtId", next).with("formatCode", code));
        next as u32
    }

    /// `edges` says which sides of the formatted range this cell sits on: top, right, bottom, left.
    fn derive(&mut self, from: u32, f: &CellFormat, edges: [bool; 4]) -> Result<u32> {
        let mut xf = if f.clear {
            El::new("xf").with("numFmtId", 0).with("fontId", 0).with("fillId", 0).with("borderId", 0).with("xfId", 0)
        } else {
            self.xf(from).cloned().unwrap_or_else(|| {
                El::new("xf").with("numFmtId", 0).with("fontId", 0).with("fillId", 0).with("borderId", 0).with("xfId", 0)
            })
        };
        let color = |c: &str| -> Result<Option<El>> {
            match c {
                "" | "none" => Ok(None),
                c if c.len() == 6 && c.chars().all(|c| c.is_ascii_hexdigit()) => {
                    Ok(Some(El::new("color").with("rgb", format!("FF{}", c.to_uppercase()))))
                }
                _ => Err(invalid("Colours are written as six hexadecimal digits, such as 1F6FEB")),
            }
        };
        if f.bold.is_some()
            || f.italic.is_some()
            || f.underline.is_some()
            || f.strike.is_some()
            || f.color.is_some()
            || f.font.is_some()
            || f.size.is_some()
        {
            let mut font = xf.num("fontId").and_then(|n| self.item("fonts", n)).cloned().unwrap_or_else(|| El::new("font"));
            for (name, on) in [("b", f.bold), ("i", f.italic), ("u", f.underline), ("strike", f.strike)] {
                match on {
                    Some(true) => font.ensure(name, FONT).unset("val"),
                    Some(false) => font.remove(name),
                    None => {}
                }
            }
            if let Some(c) = &f.color {
                font.remove("color");
                if let Some(c) = color(c)? {
                    font.place(c, FONT);
                }
            }
            if let Some(n) = &f.font {
                font.remove("scheme");
                font.ensure("name", FONT).set("val", n);
            }
            if let Some(s) = f.size {
                font.ensure("sz", FONT).set("val", s.clamp(1.0, 409.0));
            }
            xf.set("fontId", self.add("fonts", font));
            xf.set("applyFont", 1);
        }
        if let Some(c) = &f.fill {
            let fill = match color(c)? {
                None => 0,
                Some(mut c) => {
                    c.name = "fgColor".into();
                    self.add(
                        "fills",
                        El::new("fill").child_of(
                            El::new("patternFill")
                                .with("patternType", "solid")
                                .child_of(c)
                                .child_of(El::new("bgColor").with("indexed", 64)),
                        ),
                    )
                }
            };
            xf.set("fillId", fill);
            xf.set("applyFill", 1);
        }
        if let Some(b) = &f.border {
            let sides = match b.as_str() {
                "all" => [Some(true); 4],
                "none" => [Some(false); 4],
                "outside" => edges.map(|e| e.then_some(true)),
                "top" => [edges[0].then_some(true), None, None, None],
                "bottom" => [None, None, edges[2].then_some(true), None],
                _ => return Err(invalid("Border must be all, outside, top, bottom or none")),
            };
            let mut border = xf.num("borderId").and_then(|n| self.item("borders", n)).cloned().unwrap_or_else(|| El::new("border"));
            const ORDER: &[&str] = &["left", "right", "top", "bottom", "diagonal"];
            for (name, on) in ["top", "right", "bottom", "left"].iter().zip(sides) {
                let Some(on) = on else { continue };
                let mut side = El::new(name);
                if on {
                    side = side.with("style", "thin").child_of(El::new("color").with("rgb", "FF8A93A0"));
                }
                border.place(side, ORDER);
            }
            xf.set("borderId", self.add("borders", border));
            xf.set("applyBorder", 1);
        }
        if let Some(code) = &f.number_format {
            xf.set("numFmtId", self.format_id(code));
            xf.set("applyNumberFormat", 1);
        }
        if f.align.is_some() || f.valign.is_some() || f.wrap.is_some() {
            let a = xf.ensure("alignment", &["alignment", "protection", "extLst"]);
            match f.align.as_deref() {
                Some("") => a.unset("horizontal"),
                Some(v @ ("left" | "center" | "right")) => a.set("horizontal", v),
                Some(_) => return Err(invalid("Alignment must be left, center or right")),
                None => {}
            }
            match f.valign.as_deref() {
                Some("middle") => a.set("vertical", "center"),
                Some("top") => a.set("vertical", "top"),
                Some("bottom" | "") => a.unset("vertical"),
                Some(_) => return Err(invalid("Vertical alignment must be top, middle or bottom")),
                None => {}
            }
            match f.wrap {
                Some(true) => a.set("wrapText", 1),
                Some(false) => a.unset("wrapText"),
                None => {}
            }
            xf.set("applyAlignment", 1);
        }
        Ok(self.add("cellXfs", xf) as u32)
    }
}

/// Theme colours in the order spreadsheets number them.
pub(crate) fn theme_colors(theme: &El) -> Vec<String> {
    let Some(s) = theme.find("a:clrScheme") else { return Vec::new() };
    [
        "a:lt1",
        "a:dk1",
        "a:lt2",
        "a:dk2",
        "a:accent1",
        "a:accent2",
        "a:accent3",
        "a:accent4",
        "a:accent5",
        "a:accent6",
        "a:hlink",
        "a:folHlink",
    ]
    .iter()
    .map(|n| {
        s.child(n).and_then(|c| c.els().next()).and_then(|c| c.attr("lastClr").or_else(|| c.attr("val"))).unwrap_or("000000").to_uppercase()
    })
    .collect()
}

// ------------------------------------------------------------------------------------ formatting

/// Whether a number format shows a date, a time or both.
fn date_parts(code: &str) -> (bool, bool) {
    let section = code.split(';').next().unwrap_or_default();
    let mut plain = String::new();
    let mut chars = section.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => while chars.next().is_some_and(|c| c != '"') {},
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => while chars.next().is_some_and(|c| c != ']') {},
            c => plain.push(c.to_ascii_lowercase()),
        }
    }
    if plain.contains("general") || plain.contains('#') || plain.contains('0') && !plain.contains(['y', 'd', 'h']) {
        return (false, false);
    }
    (plain.contains(['y', 'd']) || plain.contains("mmm"), plain.contains(['h', 's']))
}

/// A number as the General format shows it.
pub fn general(v: f64) -> String {
    let a = v.abs();
    if v == 0.0 {
        return "0".into();
    }
    if !(1e-9..1e11).contains(&a) {
        let s = format!("{v:.5E}");
        let (m, e) = s.split_once('E').unwrap_or((&s, "0"));
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        let e: i32 = e.parse().unwrap_or(0);
        return format!("{m}E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    let digits = (a.log10().floor() as i32 + 1).max(1);
    let s = format!("{v:.*}", (10 - digits).max(0) as usize);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

/// Rounds halves away from zero, as spreadsheets do, to the places a format shows. IronCalc's own
/// formatting rounds halves to the nearest even digit.
fn round_for(n: f64, code: &str) -> f64 {
    let sections: Vec<&str> = code.split(';').collect();
    let section = if n < 0.0 { sections.get(1).copied().filter(|s| !s.is_empty()).unwrap_or(sections[0]) } else { sections[0] };
    let mut plain = String::new();
    let mut chars = section.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => while chars.next().is_some_and(|c| c != '"') {},
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => while chars.next().is_some_and(|c| c != ']') {},
            c => plain.push(c),
        }
    }
    if plain.contains(['E', 'e', '/', 'y', 'd', 'h', 's', 'm', 'G']) || !plain.contains(['0', '#', '?']) {
        return n;
    }
    let places = plain.split_once('.').map_or(0, |(_, d)| d.chars().filter(|c| matches!(c, '0' | '#' | '?')).count()) as i32;
    let last = plain.rfind(['0', '#', '?']).unwrap_or(0);
    let thousands = plain[last..].matches(',').count() as i32;
    let shift = places + 2 * plain.matches('%').count() as i32 - 3 * thousands;
    let Ok(v) = format!("{n:.14e}").parse::<f64>() else { return n };
    let scaled = v * 10f64.powi(shift);
    if scaled.abs() > 1e15 || !scaled.is_finite() {
        return n;
    }
    // A hair above the tie, to undo binary error such as 1.005 being stored as 1.00499999.
    let r = (scaled.abs() * (1.0 + 4.0 * f64::EPSILON) + 0.5).floor().copysign(n);
    if shift >= 0 { format!("{r}e-{shift}").parse().unwrap_or(n) } else { r * 10f64.powi(-shift) }
}

const FORMAT_COLORS: [&str; 8] = ["000000", "FFFFFF", "C00000", "008000", "0000FF", "B8860B", "FF00FF", "008B8B"];

pub fn display(value: &Value, code: &str) -> (String, Option<String>) {
    match value {
        Value::Empty => (String::new(), None),
        Value::Text(t) | Value::Error(t) => (t.clone(), None),
        Value::Bool(b) => (if *b { "TRUE" } else { "FALSE" }.into(), None),
        Value::Number(n) if code.eq_ignore_ascii_case("general") || code == "@" => (general(*n), None),
        Value::Number(n) => {
            let f = format_number(round_for(*n, code), code, "en");
            if f.error.is_some() {
                (general(*n), None)
            } else {
                (f.text.trim_end().to_string(), f.color.and_then(|c| FORMAT_COLORS.get(c as usize)).map(|c| c.to_string()))
            }
        }
    }
}

/// What someone would type to get this value in a cell with this format.
fn typed(value: &Value, code: &str) -> String {
    match value {
        Value::Number(n) => {
            if code.contains('%') {
                return format!("{}%", ironcalc_base::number_format::to_excel_precision_str(n * 100.0));
            }
            match date_parts(code) {
                (true, false) if n.fract() == 0.0 && *n >= 1.0 => format_number(*n, "yyyy-mm-dd", "en").text,
                _ => ironcalc_base::number_format::to_excel_precision_str(*n),
            }
        }
        Value::Text(t)
            if t.starts_with(['=', '\'', '+', '@'])
                || t.trim().parse::<f64>().is_ok()
                || matches!(t.to_uppercase().as_str(), "TRUE" | "FALSE") =>
        {
            format!("'{t}")
        }
        v => display(v, "General").0,
    }
}

fn shown_formula(f: &str) -> String {
    f.replace("_xlfn._xlws.", "").replace("_xlfn.", "").replace("_xlws.", "").replace("_xlpm.", "")
}

/// Names of the functions a formula calls.
fn calls(formula: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    for c in formula.chars() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                continue;
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        if c.is_alphanumeric() || c == '.' || c == '_' {
            word.push(c);
        } else {
            if c == '(' && !word.is_empty() {
                out.push(shown_formula(&word).to_uppercase());
            }
            word.clear();
        }
    }
    out
}

/// What a cell counts, for carrying a series on.
#[derive(Clone, PartialEq)]
enum Count {
    Number,
    Date,
    Name(&'static [&'static str], Case),
    /// Text with a number at its end, and how many digits that number is padded to.
    Numbered(String, usize),
}
#[derive(Clone, Copy, PartialEq)]
enum Case {
    AsIs,
    Upper,
    Lower,
}
// English names only. Add the user's own language when TALO is translated.
const NAMES: [&[&str]; 4] = [
    &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    &["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
];
fn count_of(input: &str) -> Option<(f64, Count)> {
    if input.is_empty() || input.starts_with('=') {
        return None;
    }
    for list in NAMES {
        if let Some(i) = list.iter().position(|n| n.eq_ignore_ascii_case(input)) {
            let case = if input == input.to_uppercase() {
                Case::Upper
            } else if input == input.to_lowercase() {
                Case::Lower
            } else {
                Case::AsIs
            };
            return Some((i as f64, Count::Name(list, case)));
        }
    }
    let before = input.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &input[before.len()..];
    if before.is_empty() || digits.is_empty() || digits.len() > 9 {
        return None;
    }
    let width = if digits.starts_with('0') { digits.len() } else { 0 };
    Some((digits.parse().ok()?, Count::Numbered(before.into(), width)))
}
fn case_of(name: &str, case: Case) -> String {
    match case {
        Case::AsIs => name.into(),
        Case::Upper => name.to_uppercase(),
        Case::Lower => name.to_lowercase(),
    }
}

fn known_function(name: &str) -> bool {
    thread_local!(static SEEN: std::cell::RefCell<HashMap<String, bool>> = std::cell::RefCell::new(HashMap::new()));
    if let Some(k) = SEEN.with(|s| s.borrow().get(name).copied()) {
        return k;
    }
    let at = CellReferenceRC { sheet: "S".into(), row: 1, column: 1 };
    let mut p = new_parser_english(vec!["S".into()], Vec::new(), HashMap::new());
    // Different functions insist on different argument counts, so try a few.
    let known = (0..5).any(|n| {
        !matches!(
            p.parse(&format!("{name}({})", vec!["1"; n].join(",")), &at),
            Expr::ParseErrorKind { .. } | Expr::NamedFunctionKind { .. }
        )
    });
    SEEN.with(|s| s.borrow_mut().insert(name.to_string(), known));
    known
}

fn evaluate(model: &mut Model) -> Result<()> {
    catch_unwind(AssertUnwindSafe(|| model.evaluate()))
        .map_err(|_| Error::Unsupported("TALO could not work out the formulas in this workbook, so nothing was changed.".into()))
}

type Address = (usize, u32, u32);

impl Book {
    pub fn open(pkg: Package) -> Result<Book> {
        let wb_part = pkg.main_part()?;
        let wb = pkg.xml(&wb_part)?;
        let rels: HashMap<String, Rel> = pkg.rels(&wb_part).into_iter().map(|r| (r.id.clone(), r)).collect();
        let mut sheets = Vec::new();
        for s in wb.root.child("sheets").map(|s| s.els().collect::<Vec<_>>()).unwrap_or_default() {
            let Some(rel) = s.attr("r:id").and_then(|id| rels.get(id)).filter(|r| r.kind.ends_with("/worksheet")) else { continue };
            sheets.push(Sheet {
                name: s.attr("name").unwrap_or("Sheet").into(),
                part: rel.target.clone(),
                hidden: s.attr("state").is_some_and(|v| v != "visible"),
                doc: OnceCell::new(),
                dirty: false,
            });
        }
        if sheets.is_empty() {
            return Err(bad("This workbook has no worksheets"));
        }
        Ok(Book { pkg, wb_part, wb, sheets, strings: OnceCell::new(), styles: OnceCell::new() })
    }

    /// Writes changed sheets, strings and styles back into the package.
    fn flush(&mut self) -> Result<()> {
        for s in &mut self.sheets {
            if s.dirty
                && let Some(d) = s.doc.get()
            {
                self.pkg.set(&s.part, d.to_bytes());
                s.dirty = false;
            }
        }
        if let Some(st) = self.styles.get_mut().filter(|s| s.dirty) {
            st.dirty = false;
            let (part, bytes) = (st.part.clone(), st.doc.to_bytes());
            if self.pkg.has(&part) {
                self.pkg.set(&part, bytes);
            } else {
                self.pkg.add_part(&part, "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml", bytes)?;
                self.pkg.add_rel(&self.wb_part, &format!("{REL}/styles"), &part, false)?;
            }
        }
        let fresh = self.strings.get_mut().map(|s| std::mem::take(&mut s.new)).unwrap_or_default();
        if !fresh.is_empty() {
            let part = match self.pkg.rel_of_kind(&self.wb_part, "/sharedStrings") {
                Some(r) => r.target,
                None => {
                    let empty = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"{MAIN}\"/>");
                    self.pkg.add_part(
                        "xl/sharedStrings.xml",
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
                        empty.into_bytes(),
                    )?;
                    self.pkg.add_rel(&self.wb_part, &format!("{REL}/sharedStrings"), "xl/sharedStrings.xml", false)?;
                    "xl/sharedStrings.xml".into()
                }
            };
            let mut doc = self.pkg.xml(&part)?;
            for t in fresh {
                doc.root.children.push(El::new("si").child_of(El::new("t").with("xml:space", "preserve").text_node(&t)).into());
            }
            let n = doc.root.els().count();
            doc.root.set("uniqueCount", n);
            // `count` is the number of uses. It is optional, and wrong counts upset some readers.
            doc.root.unset("count");
            self.pkg.set(&part, doc.to_bytes());
        }
        self.pkg.set(&self.wb_part, self.wb.to_bytes());
        Ok(())
    }

    pub fn finish(mut self) -> Result<Package> {
        self.flush()?;
        Ok(self.pkg)
    }
    /// The file as it is now. The workbook stays open.
    pub fn package(&mut self) -> Result<Package> {
        self.flush()?;
        Ok(self.pkg.clone())
    }

    fn doc(&self, i: usize) -> Result<&Doc> {
        let s = &self.sheets[i];
        if s.doc.get().is_none() {
            let mut d = self.pkg.xml(&s.part)?;
            if let Some(data) = d.root.child_mut("sheetData") {
                data.children.retain(|n| n.el().is_some());
                data.els_mut().for_each(|r| r.children.retain(|n| n.el().is_some()));
            }
            let _ = s.doc.set(d);
        }
        s.doc.get().ok_or_else(|| bad("A sheet could not be read"))
    }
    fn doc_mut(&mut self, i: usize) -> Result<&mut Doc> {
        self.doc(i)?;
        let s = &mut self.sheets[i];
        s.dirty = true;
        s.doc.get_mut().ok_or_else(|| bad("A sheet could not be read"))
    }
    fn strings(&self) -> Result<&Strings> {
        if self.strings.get().is_none() {
            let mut s = Strings::default();
            if let Some(rel) = self.pkg.rel_of_kind(&self.wb_part, "/sharedStrings").filter(|r| self.pkg.has(&r.target)) {
                for si in self.pkg.xml(&rel.target)?.root.named("si") {
                    s.text.push(rich_text(si));
                }
            }
            for (i, t) in s.text.iter().enumerate() {
                s.index.entry(t.clone()).or_insert(i);
            }
            let _ = self.strings.set(s);
        }
        self.strings.get().ok_or_else(|| bad("The workbook's text could not be read"))
    }
    fn add_string(&mut self, t: &str) -> Result<usize> {
        self.strings()?;
        let s = self.strings.get_mut().ok_or_else(|| bad("The workbook's text could not be read"))?;
        if let Some(i) = s.index.get(t) {
            return Ok(*i);
        }
        s.text.push(t.into());
        s.new.push(t.into());
        s.index.insert(t.into(), s.text.len() - 1);
        Ok(s.text.len() - 1)
    }
    fn styles(&self) -> Result<&StyleBook> {
        if self.styles.get().is_none() {
            let _ = self.styles.set(StyleBook::load(&self.pkg, &self.wb_part)?);
        }
        self.styles.get().ok_or_else(|| bad("The workbook's styles could not be read"))
    }
    fn styles_mut(&mut self) -> Result<&mut StyleBook> {
        self.styles()?;
        self.styles.get_mut().ok_or_else(|| bad("The workbook's styles could not be read"))
    }

    pub fn sheet_index(&self, name: &str) -> Result<usize> {
        self.sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| missing(format!("There is no sheet called \u{201c}{name}\u{201d}")))
    }

    fn cell_value(&self, c: &El) -> Value {
        let v = c.child("v").map(El::text);
        match (c.attr("t"), v) {
            (Some("inlineStr"), _) => Value::Text(c.child("is").map(rich_text).unwrap_or_default()),
            (_, None) => Value::Empty,
            (None | Some("n"), Some(v)) if v.trim().is_empty() => Value::Empty,
            (Some("s"), Some(v)) => self
                .strings()
                .ok()
                .and_then(|s| s.text.get(v.trim().parse::<usize>().ok()?))
                .map(|t| Value::Text(t.clone()))
                .unwrap_or(Value::Empty),
            (Some("str" | "d"), Some(v)) => Value::Text(v),
            (Some("b"), Some(v)) => Value::Bool(v.trim() == "1" || v.trim() == "true"),
            (Some("e"), Some(v)) => Value::Error(v),
            (_, Some(v)) => v.trim().parse().map(Value::Number).unwrap_or(Value::Text(v)),
        }
    }

    pub fn value(&self, sheet: usize, r: u32, c: u32) -> Result<Value> {
        Ok(get_cell(self.doc(sheet)?, r, c).map(|c| self.cell_value(c)).unwrap_or(Value::Empty))
    }

    /// Adds up a range from the full values, not the rounded ones on the sheet. Rows that are hidden
    /// don't count. The answers are
    /// written the way the first number in the range is.
    pub fn totals(&self, sheet: usize, range: &str) -> Result<Totals> {
        let range = self.range(range)?;
        let styles = self.styles()?;
        let mut t = Totals::default();
        let mut sum = 0.0;
        // The smallest and largest number, each with the look of the cell it is in.
        let mut ends: Option<[(f64, u32); 2]> = None;
        let mut code = None;
        let hidden = self.hidden_rows(sheet)?;
        for_cells(self.doc(sheet)?, |r, c, el| {
            if !range.contains(r, c) || hidden.contains(&r) {
                return;
            }
            match self.cell_value(el) {
                Value::Empty => return,
                Value::Number(n) => {
                    let style = el.num("s").unwrap_or(0.0) as u32;
                    code.get_or_insert_with(|| styles.format_code(style));
                    t.numbers += 1;
                    sum += n;
                    let e = ends.get_or_insert([(n, style); 2]);
                    if n < e[0].0 {
                        e[0] = (n, style);
                    }
                    if n > e[1].0 {
                        e[1] = (n, style);
                    }
                }
                _ => {}
            }
            t.filled += 1;
        });
        if let (Some(code), Some([low, high])) = (code, ends) {
            let show = |n: f64, code: &str| display(&Value::Number(if n.abs() < 1e15 { (n * 1e10).round() / 1e10 } else { n }), code).0;
            t.sum = show(sum, &code);
            t.average = show(sum / t.numbers as f64, &code);
            t.low = show(low.0, &styles.format_code(low.1));
            t.high = show(high.0, &styles.format_code(high.1));
        }
        Ok(t)
    }

    /// The cell's text as shown on the sheet.
    pub fn shown(&self, sheet: usize, r: u32, c: u32) -> Result<String> {
        let Some(el) = get_cell(self.doc(sheet)?, r, c) else { return Ok(String::new()) };
        let code = self.styles()?.format_code(el.num("s").unwrap_or(0.0) as u32);
        Ok(display(&self.cell_value(el), &code).0)
    }

    /// What the formula bar shows: the formula, or the value as it would be typed.
    pub fn input(&self, sheet: usize, r: u32, c: u32) -> Result<String> {
        let doc = self.doc(sheet)?;
        let Some(el) = get_cell(doc, r, c) else { return Ok(String::new()) };
        if let Some(f) = el.child("f") {
            let text = match (f.attr("t"), f.text()) {
                (Some("shared"), t) if t.is_empty() => masters(doc)
                    .get(f.attr("si").unwrap_or_default())
                    .map(|(mr, mc, t)| refs::offset(t, r as i64 - *mr as i64, c as i64 - *mc as i64))
                    .unwrap_or_default(),
                (_, t) => t,
            };
            return Ok(format!("={}", shown_formula(&text)));
        }
        let code = self.styles()?.format_code(el.num("s").unwrap_or(0.0) as u32);
        Ok(typed(&self.cell_value(el), &code))
    }

    /// Words that say what a cell is about: the nearest text to its left and above it.
    pub fn label(&self, sheet: usize, r: u32, c: u32) -> String {
        let Ok(doc) = self.doc(sheet) else { return String::new() };
        let text = |r, c| match get_cell(doc, r, c).map(|e| (e.child("f").is_some(), self.cell_value(e))) {
            Some((_, Value::Text(t))) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        };
        let row = (1..c).rev().take(30).find_map(|c| text(r, c));
        // Years are often numbers, so a number above the first text also counts as a heading.
        let col = (1..r).rev().take(200).find_map(|r| text(r, c));
        match (row, col) {
            (Some(a), Some(b)) => format!("{a}, {b}"),
            (Some(a), None) | (None, Some(a)) => a,
            _ => String::new(),
        }
    }

    pub fn tabs(&self) -> Vec<SheetTab> {
        self.sheets
            .iter()
            .enumerate()
            .map(|(i, s)| SheetTab {
                name: s.name.clone(),
                hidden: s.hidden,
                color: self.doc(i).ok().and_then(|d| self.styles().ok()?.color(d.root.path(&["sheetPr", "tabColor"]))),
            })
            .collect()
    }

    pub fn looks(&self) -> Result<Vec<CellLook>> {
        let s = self.styles()?;
        Ok((0..s.count()).map(|i| s.look(i)).collect())
    }

    /// Every filled cell of a sheet: address, value, text as shown, and whether it holds a formula.
    pub fn filled(&self, sheet: usize) -> Result<Vec<(u32, u32, Value, String, bool)>> {
        let styles = self.styles()?;
        let mut codes: HashMap<u32, String> = HashMap::new();
        let mut out = Vec::new();
        for_cells(self.doc(sheet)?, |r, c, el| {
            let v = self.cell_value(el);
            if v != Value::Empty || el.child("f").is_some() {
                let s = el.num("s").unwrap_or(0.0) as u32;
                let code = codes.entry(s).or_insert_with(|| styles.format_code(s));
                let text = display(&v, code).0;
                out.push((r, c, v, text, el.child("f").is_some()));
            }
        });
        Ok(out)
    }

    pub fn view(&self, sheet: usize) -> Result<SheetView> {
        let doc = self.doc(sheet)?;
        let styles = self.styles()?;
        let codes: Vec<String> = (0..styles.count()).map(|i| styles.format_code(i)).collect();
        let masters = masters(doc);
        let mut cells = Vec::new();
        let mut unsolved = Vec::new();
        for_cells(doc, |r, c, el| {
            let v = self.cell_value(el);
            let s = el.num("s").unwrap_or(0.0) as u32;
            if v == Value::Empty && s == 0 && el.child("f").is_none() {
                return;
            }
            let code = codes.get(s as usize).map_or("General", String::as_str);
            let (text, _) = display(&v, code);
            let input = match el.child("f") {
                Some(f) => {
                    let t = f.text();
                    let t = if t.is_empty() && f.attr("t") == Some("shared") {
                        masters
                            .get(f.attr("si").unwrap_or_default())
                            .map(|(mr, mc, t)| refs::offset(t, r as i64 - *mr as i64, c as i64 - *mc as i64))
                            .unwrap_or_default()
                    } else {
                        t
                    };
                    if calls(&t).iter().any(|n| !known_function(n)) {
                        unsolved.push(cell_name(r, c));
                    }
                    Some(format!("={}", shown_formula(&t)))
                }
                None => Some(typed(&v, code)).filter(|t| *t != text),
            };
            let kind = match v {
                Value::Number(_) => 'n',
                Value::Bool(_) => 'b',
                Value::Error(_) => 'e',
                _ => 's',
            };
            cells.push(CellView(r, c, s, kind, text, input));
        });
        let root = &doc.root;
        let fmt = root.child("sheetFormatPr");
        let view = root.child("sheetViews").and_then(|v| v.els().next());
        let pane = view.and_then(|v| v.child("pane")).filter(|p| matches!(p.attr("state"), Some("frozen" | "frozenSplit")));
        let hidden = |e: &El| e.attr("hidden").is_some_and(|h| h == "1" || h == "true");
        let (charts, images) = self.drawings(sheet)?;
        let (rules, paints) = self.color_rules(sheet)?;
        Ok(SheetView {
            name: self.sheets[sheet].name.clone(),
            cells,
            widths: root
                .child("cols")
                .map(|c| {
                    c.els()
                        .filter_map(|e| {
                            Some((
                                e.num("min")? as u32,
                                (e.num("max")? as u32).min(MAX_COL),
                                if hidden(e) { 0.0 } else { (e.num("width")? * 7.0).round() },
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            heights: root
                .child("sheetData")
                .map(|d| {
                    d.els()
                        .filter(|e| hidden(e) || e.attr("ht").is_some())
                        .filter_map(|e| Some((e.num("r")? as u32, if hidden(e) { 0.0 } else { (e.num("ht")? * 4.0 / 3.0).round() })))
                        .collect()
                })
                .unwrap_or_default(),
            default_width: fmt.and_then(|f| f.num("defaultColWidth")).map_or(64.0, |w| (w * 7.0).round()),
            default_height: fmt.and_then(|f| f.num("defaultRowHeight")).map_or(20.0, |h| (h * 4.0 / 3.0).round()),
            merges: root.child("mergeCells").map(|m| m.els().filter_map(|e| e.attr("ref").map(String::from)).collect()).unwrap_or_default(),
            freeze: pane.map(|p| (p.num("ySplit").unwrap_or(0.0) as u32, p.num("xSplit").unwrap_or(0.0) as u32)).unwrap_or_default(),
            gridlines: view.and_then(|v| v.attr("showGridLines")).is_none_or(|g| g != "0" && g != "false"),
            charts,
            images,
            lists: self.list_rules(sheet)?,
            filter: self.filter_view(sheet)?,
            rules,
            paints,
            unsolved,
        })
    }

    fn range_text(&self, home: usize, reference: &str) -> Vec<(Value, String)> {
        let reference = reference.trim_start_matches('=');
        let (sheet, range) = match reference.rsplit_once('!') {
            Some((s, r)) => (self.sheet_index(s.trim_matches('\'').replace("''", "'").as_str()).ok(), r),
            None => (Some(home), reference),
        };
        let (Some(sheet), Some(range)) = (sheet, Range::parse(range)) else { return Vec::new() };
        let last = self.doc(sheet).ok().and_then(|d| d.root.child("sheetData")?.els().next_back()?.num("r")).unwrap_or(1.0) as u32;
        let range = Range { r2: range.r2.min(last.max(range.r1)), ..range };
        if range.len() > 20_000 {
            return Vec::new();
        }
        range.cells().map(|(r, c)| (self.value(sheet, r, c).unwrap_or(Value::Empty), self.shown(sheet, r, c).unwrap_or_default())).collect()
    }

    fn drawings(&self, sheet: usize) -> Result<(Vec<ChartView>, Vec<ImageView>)> {
        let (mut charts, mut images) = (Vec::new(), Vec::new());
        let Some(rel) = self.pkg.rel_of_kind(&self.sheets[sheet].part, "/drawing") else { return Ok((charts, images)) };
        let Ok(doc) = self.pkg.xml(&rel.target) else { return Ok((charts, images)) };
        let styles = self.styles()?;
        let theme = |fill: &El| {
            let c = fill.els().next()?;
            match c.name.as_str() {
                "a:srgbClr" => c.attr("val").map(str::to_uppercase),
                "a:schemeClr" => {
                    let i = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"]
                        .iter()
                        .position(|n| Some(*n) == c.attr("val"))?;
                    let m = |n: &str| c.child(n).and_then(|e| e.num("val")).map(|v| v / 100_000.0);
                    styles.theme.get(i).map(|b| color::luminance(b, m("a:lumMod").unwrap_or(1.0), m("a:lumOff").unwrap_or(0.0)))
                }
                _ => None,
            }
        };
        for a in doc.root.els().filter(|e| e.name.ends_with("Anchor")) {
            let Some(anchor) = read_anchor(a) else { continue };
            if let Some(frame) = a.find("xdr:graphicFrame") {
                let id = frame.find("xdr:cNvPr").and_then(|c| c.attr("id")).unwrap_or_default().to_string();
                let Some(part) = frame.find("c:chart").and_then(|c| c.attr("r:id")).and_then(|r| self.pkg.rel(&rel.target, r)) else {
                    continue;
                };
                let Ok(bytes) = self.pkg.xml(&part.target) else { continue };
                let mut chart = chart::read(&bytes, &theme);
                // The numbers stored inside the chart may be older than the sheet.
                for s in &mut chart.series {
                    if let Some(r) = &s.values_ref {
                        let v = self.range_text(sheet, r);
                        if !v.is_empty() {
                            s.values = v.iter().map(|(v, _)| if let Value::Number(n) = v { Some(*n) } else { None }).collect();
                        }
                    }
                    if let Some(t) = s.name_ref.as_ref().and_then(|r| self.range_text(sheet, r).into_iter().next()) {
                        s.name = t.1;
                    }
                }
                if let Some(r) = chart.series.first().and_then(|s| s.labels_ref.clone()) {
                    let l = self.range_text(sheet, &r);
                    if !l.is_empty() {
                        chart.labels = l.into_iter().map(|v| v.1).collect();
                    }
                }
                charts.push(ChartView { id, anchor, chart });
            } else if let Some(src) =
                a.find("a:blip").and_then(|b| b.attr("r:embed")).and_then(|r| self.pkg.rel(&rel.target, r)).filter(|r| !r.external)
            {
                images.push(ImageView { src: src.target, anchor });
            }
        }
        Ok((charts, images))
    }

    // ---------------------------------------------------------------------------- calculation

    /// The workbook as IronCalc sees it. It gets a plain copy with only what affects results, so
    /// that unusual charts, comments or styles can't stop a workbook from being calculated.
    fn model(&self) -> Result<Model<'static>> {
        let cannot =
            |e: String| Error::Unsupported(format!("TALO can show this workbook but can't calculate it, so it can't be edited here ({e})"));
        let bytes = self.plain_copy().map_err(|e| cannot(e.to_string()))?;
        catch_unwind(AssertUnwindSafe(|| {
            let wb = ironcalc::import::load_from_xlsx_bytes(&bytes, "workbook", "en", "UTC").map_err(|e| cannot(e.to_string()))?;
            Model::from_workbook(wb, "en").map_err(cannot)
        }))
        .unwrap_or_else(|_| Err(cannot("unexpected content".into())))
    }

    fn plain_copy(&self) -> Result<Vec<u8>> {
        use std::io::Write;
        const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
        const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut put = |name: &str, body: &str| -> Result<()> {
            zip.start_file(name, stored).map_err(|e| bad(e.to_string()))?;
            zip.write_all(body.as_bytes()).map_err(|e| bad(e.to_string()))
        };
        let mut sheets = String::new();
        let mut rels = String::new();
        let mut tables = 0;
        // Names limited to one sheet count every entry in the list, including chart sheets.
        let listed: Vec<&str> = self.wb.root.child("sheets").map(|s| s.els().filter_map(|e| e.attr("name")).collect()).unwrap_or_default();
        for (i, s) in self.sheets.iter().enumerate() {
            let n = i + 1;
            sheets.push_str(&format!("<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>", crate::xml::escape(&s.name)));
            rels.push_str(&format!("<Relationship Id=\"rId{n}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"));
            let mut body = format!("{HEAD}<worksheet xmlns=\"{MAIN}\">");
            if let Some(d) = self.doc(i)?.root.child("sheetData") {
                d.write(&mut body);
            }
            body.push_str("</worksheet>");
            put(&format!("xl/worksheets/sheet{n}.xml"), &body)?;
            let mut own = String::new();
            for t in self.pkg.rels(&s.part).into_iter().filter(|r| r.kind.ends_with("/table")) {
                tables += 1;
                own.push_str(&format!("<Relationship Id=\"rId{tables}\" Type=\"{REL}/table\" Target=\"../tables/table{tables}.xml\"/>"));
                put(&format!("xl/tables/table{tables}.xml"), &String::from_utf8_lossy(&self.pkg.xml(&t.target)?.to_bytes()))?;
            }
            if !own.is_empty() {
                put(
                    &format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
                    &format!("{HEAD}<Relationships xmlns=\"{RELS}\">{own}</Relationships>"),
                )?;
            }
        }
        let mut names = String::new();
        for n in self.wb.root.child("definedNames").map(|d| d.els().collect::<Vec<_>>()).unwrap_or_default() {
            let Some(name) = n.attr("name").filter(|n| !n.starts_with("_xlnm")) else { continue };
            let local = match n.num("localSheetId") {
                None => String::new(),
                Some(i) => match listed.get(i as usize).and_then(|s| self.sheets.iter().position(|x| x.name == *s)) {
                    Some(i) => format!(" localSheetId=\"{i}\""),
                    None => continue,
                },
            };
            names.push_str(&format!(
                "<definedName name=\"{}\"{local}>{}</definedName>",
                crate::xml::escape(name),
                crate::xml::escape(&n.text())
            ));
        }
        put(
            "xl/workbook.xml",
            &format!(
                "{HEAD}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{REL}\"><sheets>{sheets}</sheets><definedNames>{names}</definedNames></workbook>"
            ),
        )?;
        put("xl/_rels/workbook.xml.rels", &format!("{HEAD}<Relationships xmlns=\"{RELS}\">{rels}</Relationships>"))?;
        let strings: String =
            self.strings()?.text.iter().map(|t| format!("<si><t xml:space=\"preserve\">{}</t></si>", crate::xml::escape(t))).collect();
        put("xl/sharedStrings.xml", &format!("{HEAD}<sst xmlns=\"{MAIN}\">{strings}</sst>"))?;
        let st = self.styles()?;
        let formats = st.doc.root.child("numFmts").map(El::xml).unwrap_or_default();
        let xfs: String = (0..st.count())
            .map(|i| {
                format!(
                    "<xf numFmtId=\"{}\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>",
                    st.xf(i).and_then(|x| x.num("numFmtId")).unwrap_or(0.0)
                )
            })
            .collect();
        put(
            "xl/styles.xml",
            &format!(
                "{HEAD}<styleSheet xmlns=\"{MAIN}\">{formats}<fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts><fills count=\"1\"><fill><patternFill patternType=\"none\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\">{xfs}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
                st.count()
            ),
        )?;
        Ok(zip.finish().map_err(|e| bad(e.to_string()))?.into_inner())
    }

    /// Cells whose saved results TALO cannot reproduce because the workbook uses a function it does
    /// not have. Their saved results are kept; so are those of everything that depends on them.
    fn distrusted(&self, model: &mut Model) -> Result<HashSet<Address>> {
        let mut unknown = false;
        for i in 0..self.sheets.len() {
            for_cells(self.doc(i)?, |_, _, c| unknown |= c.child("f").is_some_and(|f| calls(&f.text()).iter().any(|n| !known_function(n))));
        }
        let mut out = HashSet::new();
        if !unknown {
            return Ok(out);
        }
        evaluate(model)?;
        for i in 0..self.sheets.len() {
            let Some(ws) = model.workbook.worksheets.iter().find(|w| w.name == self.sheets[i].name) else { continue };
            for_cells(self.doc(i)?, |r, c, el| {
                if el.child("f").is_some() {
                    let saved = self.cell_value(el);
                    let ours = ws.cell(r as i32, c as i32).and_then(|c| result(&c));
                    if ours.is_none_or(|o| !same(&o, &saved)) {
                        out.insert((i, r, c));
                    }
                }
            });
        }
        Ok(out)
    }

    /// Stores calculated results next to their formulas, touching only cells whose result changed.
    fn write_results(&mut self, model: &Model, keep: &HashSet<Address>) -> Result<()> {
        for i in 0..self.sheets.len() {
            let Some(ws) = model.workbook.worksheets.iter().find(|w| w.name == self.sheets[i].name) else { continue };
            let mut updates: Vec<(u32, u32, Value)> = Vec::new();
            let mut spills: Vec<(u32, u32, u32, u32, Range)> = Vec::new();
            for_cells(self.doc(i)?, |r, c, el| {
                let Some(f) = el.child("f") else { return };
                let Some(cell) = ws.cell(r as i32, c as i32) else { return };
                if let Cell::ArrayFormula { r: (w, h), kind, .. } = &*cell {
                    let old = f.attr("ref").and_then(Range::parse).unwrap_or(Range { r1: r, c1: c, r2: r, c2: c });
                    let (w, h) =
                        if *kind == ArrayKind::Dynamic { (*w as u32, *h as u32) } else { (old.c2 - old.c1 + 1, old.r2 - old.r1 + 1) };
                    spills.push((r, c, w.max(1), h.max(1), old));
                }
                if keep.contains(&(i, r, c)) {
                    return;
                }
                if let Some(v) = result(&cell)
                    && !same(&v, &self.cell_value(el))
                {
                    updates.push((r, c, v));
                }
            });
            for (r, c, w, h, old) in spills {
                let new = Range { r1: r, c1: c, r2: r + h - 1, c2: c + w - 1 };
                for (rr, cc) in new.cells().filter(|p| *p != (r, c)) {
                    let v = ws.cell(rr as i32, cc as i32).and_then(|c| result(&c)).unwrap_or(Value::Empty);
                    if !same(&v, &self.value(i, rr, cc)?) {
                        updates.push((rr, cc, v));
                    }
                }
                for (rr, cc) in old.cells().filter(|p| !new.contains(p.0, p.1)) {
                    updates.push((rr, cc, Value::Empty));
                }
                if new != old
                    && let Some(f) = get_cell_mut(self.doc_mut(i)?, r, c).child_mut("f")
                {
                    f.set("ref", new.name());
                }
            }
            for (r, c, v) in updates {
                let el = get_cell_mut(self.doc_mut(i)?, r, c);
                put_result(el, &v);
            }
        }
        Ok(())
    }

    /// Excel keeps its own list of calculation order. A stale one makes Excel offer to repair the
    /// file, so drop it and ask for a fresh calculation when the file is opened.
    fn mark_changed(&mut self) -> Result<()> {
        if let Some(r) = self.pkg.rel_of_kind(&self.wb_part, "/calcChain") {
            self.pkg.remove_rel(&self.wb_part, &r.id)?;
            self.pkg.remove_part(&r.target)?;
        }
        self.wb.root.ensure("calcPr", WORKBOOK).set("fullCalcOnLoad", 1);
        Ok(())
    }

    fn recalculate(&mut self, keep: &HashSet<Address>) -> Result<()> {
        self.mark_changed()?;
        let mut model = self.model()?;
        evaluate(&mut model)?;
        self.write_results(&model, keep)
    }

    // -------------------------------------------------------------------------------- editing

    fn refuse_pivots(&self, sheet: usize, area: Range) -> Result<()> {
        for r in self.pkg.rels(&self.sheets[sheet].part).into_iter().filter(|r| r.kind.ends_with("/pivotTable")) {
            let at = self.pkg.xml(&r.target).ok().and_then(|d| d.root.child("location")?.attr("ref").and_then(Range::parse));
            if at.is_none_or(|a| a.meets(&area)) {
                return Err(Error::Unsupported("Those cells belong to a pivot table. Change it in Excel.".into()));
            }
        }
        Ok(())
    }

    fn place(&self, sheet: usize, r: u32, c: u32) -> String {
        match self.label(sheet, r, c) {
            l if l.is_empty() => format!("{} {}", self.sheets[sheet].name, cell_name(r, c)),
            l => format!("{} {}: {l}", self.sheets[sheet].name, cell_name(r, c)),
        }
    }

    /// Makes room for dates and amounts, which would show as ###, in columns nobody has sized.
    fn widen(&mut self, i: usize, cells: &[(u32, u32)]) -> Result<()> {
        let doc = self.doc(i)?;
        let root = &doc.root;
        let normal = root.child("sheetFormatPr").and_then(|e| e.num("defaultColWidth")).unwrap_or(9.140625);
        let sized = |c: u32| {
            let all = root.child("cols").into_iter().flat_map(El::els);
            all.filter(|e| (e.num("min") <= Some(c as f64)) && (e.num("max") >= Some(c as f64)))
                .map(|e| (matches!(e.attr("customWidth"), Some("1" | "true")), e.num("width").unwrap_or(normal)))
                .next()
                .unwrap_or((false, normal))
        };
        let mut wider: HashMap<u32, f64> = HashMap::new();
        for (r, c) in cells {
            let code = get_cell(doc, *r, *c).and_then(|e| e.num("s")).map(|s| Ok::<_, Error>(self.styles()?.format_code(s as u32)));
            if code.transpose()?.is_none_or(|f| f == "General") || !matches!(self.value(i, *r, *c)?, Value::Number(_)) {
                continue;
            }
            let need = self.shown(i, *r, *c)?.chars().count() as f64 + 2.0;
            let (own, now) = sized(*c);
            if !own && need > now && need < 40.0 {
                let w = wider.entry(*c).or_default();
                *w = w.max(need);
            }
        }
        let root = &mut self.doc_mut(i)?.root;
        for (c, w) in wider {
            set_col(root, c, c, |e| {
                e.set("width", w);
                e.set("bestFit", 1);
            });
        }
        Ok(())
    }

    fn set_cells(&mut self, sheet: &str, cells: &[CellInput]) -> Result<Vec<Change>> {
        let i = self.sheet_index(sheet)?;
        if cells.len() as u64 > MAX_EDIT {
            return Err(invalid("That edit covers more than 200,000 cells. Make it in smaller pieces."));
        }
        let mut targets = Vec::new();
        for c in cells {
            let (r, col) = parse_cell(&c.cell).ok_or_else(|| invalid(format!("\u{201c}{}\u{201d} is not a cell address", c.cell)))?;
            if c.value.chars().count() > 32_767 {
                return Err(invalid("A cell can hold at most 32,767 characters"));
            }
            let before = self.input(i, r, col)?;
            if c.base.as_ref().is_some_and(|b| *b != before) {
                return Err(Error::Conflict { what: format!("{}!{}", self.sheets[i].name, cell_name(r, col)) });
            }
            targets.push((r, col, c.value.as_str(), before));
        }
        if let Some(area) = targets.iter().map(|t| Range { r1: t.0, c1: t.1, r2: t.0, c2: t.1 }).reduce(|a, b| Range {
            r1: a.r1.min(b.r1),
            c1: a.c1.min(b.c1),
            r2: a.r2.max(b.r2),
            c2: a.c2.max(b.c2),
        }) {
            self.refuse_pivots(i, area)?;
        }
        if targets.iter().any(|(r, c, ..)| {
            get_cell(self.doc(i).unwrap_or(&self.wb), *r, *c).and_then(|e| e.child("f")).is_some_and(|f| f.attr("t") == Some("shared"))
        }) {
            self.unshare(i)?;
        }
        self.mark_changed()?;
        let mut model = self.model()?;
        let keep = self.distrusted(&mut model)?;
        let at = model
            .workbook
            .worksheets
            .iter()
            .position(|w| w.name == self.sheets[i].name)
            .ok_or_else(|| missing("That sheet can't be calculated"))? as u32;
        for (r, c, value, _) in &targets {
            if let Some(f) = value.strip_prefix('=') {
                check_formula(&model, &self.sheets[i].name, *r, *c, f)?;
            }
            model.set_user_input(at, *r as i32, *c as i32, value.to_string()).map_err(Error::Unsupported)?;
        }
        evaluate(&mut model)?;
        // Excel takes a workbook with a formula like =IF() in it for damaged.
        for (r, c, value, _) in targets.iter().filter(|t| t.2.starts_with('=')) {
            let sheet = model.workbook.worksheets.get(at as usize);
            if let Some(
                Cell::CellFormula { v: FormulaValue::Error { d, .. }, .. } | Cell::ArrayFormula { v: FormulaValue::Error { d, .. }, .. },
            ) = sheet.and_then(|w| w.cell(*r as i32, *c as i32)).as_deref()
                && d.m == "Wrong number of arguments"
                && d.o.rsplit('!').next() == Some(&cell_name(*r, *c))
            {
                return Err(invalid(format!("A function in \u{201c}{value}\u{201d} has too few or too many values between its brackets")));
            }
        }
        let mut changes = Vec::new();
        for (r, c, value, before) in &targets {
            self.write_input(i, *r, *c, value, &model, at)?;
            if *before != *value {
                changes.push((*r, *c, before.clone()));
            }
        }
        let keep = keep.into_iter().filter(|k| !targets.iter().any(|t| *k == (i, t.0, t.1))).collect();
        self.write_results(&model, &keep)?;
        self.widen(i, &changes.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>())?;
        changes
            .into_iter()
            .map(|(r, c, before)| {
                Ok(Change {
                    target: format!("{}!{}", self.sheets[i].name, cell_name(r, c)),
                    place: self.place(i, r, c),
                    before,
                    after: self.input(i, r, c)?,
                })
            })
            .collect()
    }

    /// Writes one typed value into the sheet, using IronCalc's reading of it.
    fn write_input(&mut self, i: usize, r: u32, c: u32, value: &str, model: &Model, at: u32) -> Result<()> {
        let ws = model.workbook.worksheets.get(at as usize).ok_or_else(|| missing("Sheet not found"))?;
        let cell = ws.cell(r as i32, c as i32).map(|c| c.into_owned());
        // Typing "12%" or "$5" also sets the number format, but only on a cell that has none.
        let model_code = model.get_style_for_cell(at, r as i32, c as i32).map(|s| s.num_fmt).unwrap_or_default();
        let style = get_cell(self.doc(i)?, r, c).and_then(|e| e.num("s")).unwrap_or(0.0) as u32;
        let cur = self.styles()?.format_code(style);
        let restyle = !value.is_empty()
            && !model_code.eq_ignore_ascii_case(&cur)
            && !model_code.eq_ignore_ascii_case("general")
            && cur.eq_ignore_ascii_case("general");
        let new_style = if restyle {
            Some(self.styles_mut()?.derive(style, &CellFormat { number_format: Some(model_code), ..Default::default() }, [false; 4])?)
        } else {
            None
        };
        let text_index = match (&cell, value.starts_with('=')) {
            (Some(Cell::SharedString { si, .. }), false) => {
                let t = model.workbook.shared_strings.get(*si as usize).cloned().unwrap_or_default();
                Some(self.add_string(&t)?)
            }
            _ => None,
        };
        let sheet_name = self.sheets[i].name.clone();
        let el = get_cell_mut(self.doc_mut(i)?, r, c);
        if let Some(s) = new_style {
            el.set("s", s);
        }
        el.children.clear();
        ["t", "cm", "vm"].iter().for_each(|a| el.unset(a));
        let mut dynamic = false;
        match cell {
            None | Some(Cell::EmptyCell { .. }) => {}
            Some(Cell::NumberCell { v, .. }) => put_result(el, &Value::Number(v)),
            Some(Cell::BooleanCell { v, .. }) => put_result(el, &Value::Bool(v)),
            Some(Cell::ErrorCell { ei, .. }) => put_result(el, &Value::Error(ei.to_string())),
            Some(Cell::SharedString { .. }) => {
                if let Some(n) = text_index {
                    el.set("t", "s");
                    el.children.push(El::new("v").text_node(&n.to_string()).into());
                }
            }
            Some(ref cell @ (Cell::CellFormula { f, .. } | Cell::ArrayFormula { f, .. })) => {
                let node = model
                    .parsed_formulas
                    .get(at as usize)
                    .and_then(|s| s.get(f as usize))
                    .ok_or_else(|| invalid("The formula could not be read"))?;
                let here = CellReferenceRC { sheet: sheet_name, row: r as i32, column: c as i32 };
                let mut fx = El::new("f");
                if let Cell::ArrayFormula { r: (w, h), .. } = cell {
                    dynamic = true;
                    fx.set("t", "array");
                    fx.set("ref", Range { r1: r, c1: c, r2: r + (*h as u32).max(1) - 1, c2: c + (*w as u32).max(1) - 1 }.name());
                    fx = fx.text_node(&stringify::to_excel_array_formula_string(&node.0, &here));
                } else {
                    fx = fx.text_node(&stringify::to_excel_string(&node.0, &here));
                }
                el.children.push(fx.into());
                if let Some(v) = result(cell) {
                    put_result(el, &v);
                }
            }
            Some(Cell::SpillCell { .. }) => {
                return Err(Error::Unsupported("That cell is filled by the formula next to it. Change the formula instead.".into()));
            }
        }
        if dynamic {
            let index = self.dynamic_metadata()?;
            get_cell_mut(self.doc_mut(i)?, r, c).set("cm", index);
        }
        Ok(())
    }

    /// The marker Excel needs on formulas that fill several cells. Without it Excel shows only the
    /// first result.
    fn dynamic_metadata(&mut self) -> Result<u32> {
        match self.pkg.rel_of_kind(&self.wb_part, "/sheetMetadata") {
            None => {
                self.pkg.add_part(
                    "xl/metadata.xml",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml",
                    include_bytes!("../templates/xlsx/metadata.xml").to_vec(),
                )?;
                self.pkg.add_rel(&self.wb_part, &format!("{REL}/sheetMetadata"), "xl/metadata.xml", false)?;
                Ok(1)
            }
            Some(r) => {
                let doc = self.pkg.xml(&r.target)?;
                let kind = doc
                    .root
                    .child("metadataTypes")
                    .and_then(|t| t.els().position(|e| e.attr("name") == Some("XLDAPR")))
                    .map(|i| (i + 1).to_string());
                let at = kind.and_then(|k| {
                    doc.root.child("cellMetadata")?.els().position(|b| b.child("rc").is_some_and(|rc| rc.attr("t") == Some(&k)))
                });
                at.map(|i| i as u32 + 1).ok_or_else(|| {
                    Error::Unsupported(
                        "This workbook holds special cell data that TALO can't add to. Use a formula that gives one result.".into(),
                    )
                })
            }
        }
    }

    /// Replaces formulas stored as "same as that one, shifted" with their full text, so that each can
    /// be changed on its own.
    fn unshare(&mut self, i: usize) -> Result<()> {
        let map = masters(self.doc(i)?);
        if map.is_empty() {
            return Ok(());
        }
        let Some(data) = self.doc_mut(i)?.root.child_mut("sheetData") else { return Ok(()) };
        for row in data.els_mut() {
            for cell in row.els_mut() {
                let Some((r, c)) = cell.attr("r").and_then(parse_cell) else { continue };
                let Some(f) = cell.child_mut("f").filter(|f| f.attr("t") == Some("shared")) else { continue };
                if let Some((mr, mc, text)) = map.get(f.attr("si").unwrap_or_default()) {
                    *f = El::new("f").text_node(&refs::offset(text, r as i64 - *mr as i64, c as i64 - *mc as i64));
                }
            }
        }
        Ok(())
    }

    /// Runs `f` over every formula in the workbook: cells, names, rules, charts and tables. `f` gets
    /// the text and the sheet it belongs to.
    fn rewrite_formulas(&mut self, f: &dyn Fn(&str, &str) -> String) -> Result<()> {
        for i in 0..self.sheets.len() {
            self.unshare(i)?;
            let home = self.sheets[i].name.clone();
            let mut any = false;
            self.doc(i)?.root.walk(&mut |e| any |= is_formula(e));
            if any {
                self.doc_mut(i)?.root.walk_mut(&mut |e| rewrite(e, &home, f));
            }
        }
        if let Some(names) = self.wb.root.child_mut("definedNames") {
            let order: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
            for n in names.els_mut() {
                let home = n.num("localSheetId").and_then(|i| order.get(i as usize)).cloned().unwrap_or_default();
                let old = n.text();
                let new = f(&old, &home);
                if new != old {
                    n.children = vec![Node::Text(crate::xml::escape(&new))];
                }
            }
        }
        let charts: Vec<String> = self
            .pkg
            .parts()
            .map(|(n, _)| n.clone())
            .filter(|n| n.starts_with("xl/charts/") && n.ends_with(".xml") && !n.contains("_rels"))
            .collect();
        for part in charts {
            let mut doc = self.pkg.xml(&part)?;
            doc.root.walk_mut(&mut |e| {
                if e.name == "c:f" {
                    let old = e.text();
                    let new = f(&old, "");
                    if new != old {
                        e.children = vec![Node::Text(crate::xml::escape(&new))];
                    }
                }
            });
            self.pkg.set(&part, doc.to_bytes());
        }
        Ok(())
    }

    fn edit_lines(&mut self, sheet: &str, axis: Axis, action: LineAction, at: u32, count: u32) -> Result<Vec<Change>> {
        let i = self.sheet_index(sheet)?;
        let name = self.sheets[i].name.clone();
        let rows = axis == Axis::Rows;
        let max = if rows { MAX_ROW } else { MAX_COL };
        if at == 0 || at > max || count == 0 || count > 10_000 || (action == LineAction::Delete && at + count - 1 > max) {
            return Err(invalid("Those rows or columns are outside the sheet"));
        }
        let shift = Shift { rows, at, count: if action == LineAction::Insert { count as i64 } else { -(count as i64) } };
        let part = self.sheets[i].part.clone();
        let rels = self.pkg.rels(&part);
        let after =
            if rows { Range { r1: at, c1: 1, r2: MAX_ROW, c2: MAX_COL } } else { Range { r1: 1, c1: at, r2: MAX_ROW, c2: MAX_COL } };
        self.refuse_pivots(i, after)?;
        let arrays = {
            let mut bad = false;
            for_cells(self.doc(i)?, |_, _, c| {
                // Formulas that spill (marked with `cm`) refill their cells; old-style arrays can't.
                if let Some(a) = c
                    .child("f")
                    .filter(|f| f.attr("t") == Some("array") && c.attr("cm").is_none())
                    .and_then(|f| f.attr("ref"))
                    .and_then(Range::parse)
                {
                    let (lo, hi) = if rows { (a.r1, a.r2) } else { (a.c1, a.c2) };
                    bad |= hi > lo && at <= hi && at + count > lo && !(action == LineAction::Insert && at <= lo);
                }
            });
            bad
        };
        if arrays {
            return Err(Error::Unsupported("A formula fills several cells there. Move or clear it first.".into()));
        }
        // Tables carry their own copy of their address.
        let mut tables = Vec::new();
        for t in rels.iter().filter(|r| r.kind.ends_with("/table")) {
            let mut doc = self.pkg.xml(&t.target)?;
            let area = doc.root.attr("ref").and_then(Range::parse).ok_or_else(|| bad("A table in this sheet has no address"))?;
            let (lo, hi) = if rows { (area.r1, area.r2) } else { (area.c1, area.c2) };
            let inside = at <= hi && at + count > lo;
            let header_hit = rows && action == LineAction::Delete && at <= area.r1 && at + count > area.r1;
            if header_hit || (!rows && inside && !(action == LineAction::Insert && at <= lo)) {
                return Err(Error::Unsupported("That would change the columns or heading row of an Excel table. Do it in Excel.".into()));
            }
            for holder in ["", "autoFilter"] {
                let el = if holder.is_empty() { Some(&mut doc.root) } else { doc.root.child_mut(holder) };
                if let Some(el) = el
                    && let Some(r) = el.attr("ref").and_then(Range::parse).and_then(|r| shift.range(r))
                {
                    el.set("ref", r.name());
                }
            }
            tables.push((t.target.clone(), doc.to_bytes()));
        }
        // Old-style notes keep their position in a second place, in a drawing language of its own.
        if rels.iter().any(|r| r.kind.ends_with("/comments")) {
            self.shift_notes(&rels, shift)?;
        }
        for (part, bytes) in tables {
            self.pkg.set(&part, bytes);
        }
        let mut model = self.model()?;
        let keep: HashSet<Address> = self
            .distrusted(&mut model)?
            .into_iter()
            .filter_map(|(s, r, c)| if s == i { shift.cell(r, c).map(|(r, c)| (s, r, c)) } else { Some((s, r, c)) })
            .collect();
        drop(model);
        self.rewrite_formulas(&|f, home| shift.formula(f, home, &name))?;
        let doc = self.doc_mut(i)?;
        if let Some(data) = doc.root.child_mut("sheetData") {
            for row in std::mem::take(&mut data.children) {
                let Node::El(mut row) = row else { continue };
                let r = row.num("r").unwrap_or(0.0) as u32;
                let Some(nr) = (if rows { shift.line(r) } else { Some(r) }) else { continue };
                row.set("r", nr);
                if !rows {
                    row.unset("spans");
                }
                row.children.retain_mut(|n| {
                    let Some(c) = n.el_mut() else { return false };
                    let Some((_, col)) = c.attr("r").and_then(parse_cell) else { return false };
                    let Some(nc) = (if rows { Some(col) } else { shift.line(col) }) else { return false };
                    c.set("r", cell_name(nr, nc));
                    true
                });
                data.children.push(row.into());
            }
        }
        if !rows && let Some(cols) = doc.root.child_mut("cols") {
            cols.children.retain_mut(|n| {
                let Some(c) = n.el_mut() else { return false };
                match shift.span(c.num("min").unwrap_or(1.0) as u32, c.num("max").unwrap_or(1.0) as u32) {
                    Some((a, z)) => {
                        c.set("min", a);
                        c.set("max", z.min(MAX_COL));
                        true
                    }
                    None => false,
                }
            });
            if cols.children.is_empty() {
                doc.root.remove("cols");
            }
        }
        rules::shift_filter(&mut doc.root, shift);
        shift_areas(&mut doc.root, shift);
        self.name_filter(i)?;
        if let Some(d) = rels.iter().find(|r| r.kind.ends_with("/drawing")) {
            let mut doc = self.pkg.xml(&d.target)?;
            doc.root.walk_mut(&mut |e| {
                if matches!(e.name.as_str(), "xdr:from" | "xdr:to")
                    && let Some(n) = e.child_mut(if rows { "xdr:row" } else { "xdr:col" })
                {
                    let old: u32 = n.text().trim().parse().unwrap_or(0);
                    let new = shift.line(old + 1).unwrap_or(at).saturating_sub(1);
                    n.children = vec![Node::Text(new.to_string())];
                }
            });
            self.pkg.set(&d.target, doc.to_bytes());
        }
        self.fix_dimension(i)?;
        self.recalculate(&keep)?;
        let what = if rows {
            format!("{}{}", at, if count > 1 { format!("\u{2013}{}", at + count - 1) } else { String::new() })
        } else {
            format!("{}{}", col_name(at), if count > 1 { format!("\u{2013}{}", col_name(at + count - 1)) } else { String::new() })
        };
        let unit = match (rows, count) {
            (true, 1) => "row",
            (true, _) => "rows",
            (false, 1) => "column",
            _ => "columns",
        };
        let insert = action == LineAction::Insert;
        Ok(vec![Change {
            target: format!("{name}!{unit} {what}"),
            place: name,
            before: if insert { String::new() } else { format!("{unit} {what}") },
            after: if insert { format!("New {unit} {what}") } else { String::new() },
        }])
    }

    fn shift_notes(&mut self, rels: &[Rel], shift: Shift) -> Result<()> {
        let refuse =
            || Error::Unsupported("This sheet has cell notes that TALO can't move safely. Insert or delete there in Excel.".into());
        let mut out = Vec::new();
        for r in rels.iter().filter(|r| r.kind.ends_with("/comments") || r.kind.ends_with("/vmlDrawing")) {
            let mut doc = self.pkg.xml(&r.target).map_err(|_| refuse())?;
            let mut lost = false;
            doc.root.walk_mut(&mut |e| {
                if e.name == "comment"
                    && let Some((row, col)) = e.attr("ref").and_then(parse_cell)
                {
                    match shift.cell(row, col) {
                        Some((r, c)) => e.set("ref", cell_name(r, c)),
                        None => lost = true,
                    }
                }
                if e.name == (if shift.rows { "x:Row" } else { "x:Column" }) {
                    let old: u32 = e.text().trim().parse().unwrap_or(0);
                    match shift.line(old + 1) {
                        Some(n) => e.children = vec![Node::Text((n - 1).to_string())],
                        None => lost = true,
                    }
                }
            });
            if lost {
                return Err(Error::Unsupported("One of those rows or columns has a cell note. Delete the note in Excel first.".into()));
            }
            out.push((r.target.clone(), doc.to_bytes()));
        }
        out.into_iter().for_each(|(p, b)| self.pkg.set(&p, b));
        Ok(())
    }

    fn fix_dimension(&mut self, i: usize) -> Result<()> {
        let mut area: Option<Range> = None;
        for_cells(self.doc(i)?, |r, c, _| {
            let a = area.unwrap_or(Range { r1: r, c1: c, r2: r, c2: c });
            area = Some(Range { r1: a.r1.min(r), c1: a.c1.min(c), r2: a.r2.max(r), c2: a.c2.max(c) });
        });
        let name = area.map_or("A1".into(), |a| a.name());
        if self.doc(i)?.root.child("dimension").is_some_and(|d| d.attr("ref") != Some(&name)) {
            self.doc_mut(i)?.root.ensure("dimension", SHEET).set("ref", name);
        }
        Ok(())
    }

    fn merges(&self, i: usize) -> Result<Vec<Range>> {
        Ok(self
            .doc(i)?
            .root
            .child("mergeCells")
            .map(|m| m.els().filter_map(|e| Range::parse(e.attr("ref")?)).collect())
            .unwrap_or_default())
    }

    fn used(&self, i: usize, r: Range) -> Result<Range> {
        // Formatting a whole row or column should not write a million cells.
        let (mut mr, mut mc) = (1, 1);
        for_cells(self.doc(i)?, |r, c, _| (mr, mc) = (mr.max(r), mc.max(c)));
        Ok(Range { r2: if r.r2 == MAX_ROW { mr.max(r.r1) } else { r.r2 }, c2: if r.c2 == MAX_COL { mc.max(r.c1) } else { r.c2 }, ..r })
    }

    fn range(&self, s: &str) -> Result<Range> {
        Range::parse(s).ok_or_else(|| invalid(format!("\u{201c}{s}\u{201d} is not a range")))
    }

    fn format(&mut self, i: usize, range: Range, f: &CellFormat) -> Result<()> {
        let whole_cols = range.r1 == 1 && range.r2 == MAX_ROW;
        let area = self.used(i, range)?;
        if area.len() > MAX_EDIT {
            return Err(invalid("That range is too large to format at once"));
        }
        let mut made: HashMap<(u32, [bool; 4]), u32> = HashMap::new();
        for (r, c) in area.cells() {
            let old = get_cell_mut(self.doc_mut(i)?, r, c).num("s").unwrap_or(0.0) as u32;
            let edges = if f.border.is_some() { [r == area.r1, c == area.c2, r == area.r2, c == area.c1] } else { [false; 4] };
            let new = match made.get(&(old, edges)) {
                Some(n) => *n,
                None => {
                    let n = self.styles_mut()?.derive(old, f, edges)?;
                    made.insert((old, edges), n);
                    n
                }
            };
            get_cell_mut(self.doc_mut(i)?, r, c).set("s", new);
        }
        if whole_cols && f.border.is_none() {
            for c in range.c1..=range.c2.min(area.c2) {
                let old = self
                    .doc(i)?
                    .root
                    .child("cols")
                    .and_then(|cols| {
                        cols.els().find(|e| (e.num("min").unwrap_or(0.0) as u32..=e.num("max").unwrap_or(0.0) as u32).contains(&c))
                    })
                    .and_then(|e| e.num("style"))
                    .unwrap_or(0.0) as u32;
                let new = self.styles_mut()?.derive(old, f, [false; 4])?;
                set_col(&mut self.doc_mut(i)?.root, c, c, |e| e.set("style", new));
            }
        }
        Ok(())
    }

    fn copy(&mut self, op: &Op) -> Result<Vec<Change>> {
        let Op::CopyCells { sheet, from, to_sheet, to, what, series } = op else { return Ok(Vec::new()) };
        let i = self.sheet_index(sheet)?;
        let j = match to_sheet {
            Some(s) => self.sheet_index(s)?,
            None => i,
        };
        let from = self.range(from)?;
        let from = self.used(i, from)?;
        let to = self.range(to)?;
        // Pasting onto one cell pastes the whole block; a larger target is filled with copies.
        let (fh, fw) = (from.r2 - from.r1 + 1, from.c2 - from.c1 + 1);
        let to = Range {
            r2: to.r2.min(MAX_ROW).max(to.r1 + if (to.r2 - to.r1 + 1).is_multiple_of(fh) || *series { 0 } else { fh - 1 }),
            c2: to.c2.max(to.c1 + if (to.c2 - to.c1 + 1).is_multiple_of(fw) || *series { 0 } else { fw - 1 }),
            ..to
        };
        if to.len() > MAX_EDIT || to.r2 > MAX_ROW || to.c2 > MAX_COL {
            return Err(invalid("The copied cells don't fit there"));
        }
        self.refuse_pivots(j, to)?;
        let mut source: HashMap<(u32, u32), (String, Option<f64>, u32)> = HashMap::new();
        for (r, c) in from.cells() {
            let style = get_cell(self.doc(i)?, r, c).and_then(|e| e.num("s")).unwrap_or(0.0) as u32;
            let input = if *what == CopyWhat::Values {
                let code = self.styles()?.format_code(style);
                typed(&self.value(i, r, c)?, &code)
            } else {
                self.input(i, r, c)?
            };
            let number = match self.value(i, r, c)? {
                Value::Number(n) if !input.starts_with('=') => Some(n),
                _ => None,
            };
            source.insert((r, c), (input, number, style));
        }
        // What the source counts carries on: 1, 2 becomes 3, 4 and Mon becomes Tue.
        let mut counted = HashMap::new();
        if *series {
            for (at, (input, number, style)) in &source {
                if let Some(n) = number {
                    counted.insert(*at, (*n, if date_parts(&self.styles()?.format_code(*style)).0 { Count::Date } else { Count::Number }));
                } else if let Some(x) = count_of(input) {
                    counted.insert(*at, x);
                }
            }
        }
        let down = to.r2 - to.r1 >= to.c2 - to.c1 && (from.c1, from.c2) == (to.c1, to.c2);
        let step = |line: u32| -> Option<(f64, f64, Count)> {
            let v: Vec<&(f64, Count)> = if down {
                (from.r1..=from.r2).map(|r| counted.get(&(r, line))).collect::<Option<_>>()?
            } else {
                (from.c1..=from.c2).map(|c| counted.get(&(line, c))).collect::<Option<_>>()?
            };
            let (first, kind) = v.first()?;
            let d = match v.get(1) {
                Some(n) => n.0 - first,
                // A single number is copied. A date, a weekday or "Week 1" goes on to the next one.
                None if *kind == Count::Number => return None,
                None => 1.0,
            };
            v.windows(2)
                .all(|w| w[0].1 == w[1].1 && (w[1].0 - w[0].0 - d).abs() < 1e-9 * d.abs().max(1.0))
                .then(|| (*first, d, kind.clone()))
        };
        let mut cells = Vec::new();
        let mut styles = Vec::new();
        for (r, c) in to.cells() {
            let (sr, sc) = if *series {
                (
                    from.r1 + (r as i64 - from.r1 as i64).rem_euclid(fh as i64) as u32,
                    from.c1 + (c as i64 - from.c1 as i64).rem_euclid(fw as i64) as u32,
                )
            } else {
                (from.r1 + (r - to.r1) % fh, from.c1 + (c - to.c1) % fw)
            };
            let Some((input, _, style)) = source.get(&(sr, sc)) else { continue };
            styles.push((r, c, *style));
            let mut value = match input.strip_prefix('=') {
                Some(f) => format!("={}", refs::offset(f, r as i64 - sr as i64, c as i64 - sc as i64)),
                None => input.clone(),
            };
            if *series && let Some((start, d, kind)) = step(if down { sc } else { sr }) {
                let n = start + d * if down { r as i64 - from.r1 as i64 } else { c as i64 - from.c1 as i64 } as f64;
                value = match kind {
                    Count::Number | Count::Date => typed(&Value::Number(n), &self.styles()?.format_code(*style)),
                    Count::Name(list, case) => case_of(list[(n as i64).rem_euclid(list.len() as i64) as usize], case),
                    Count::Numbered(before, width) => format!("{before}{:0width$}", (n as i64).abs()),
                };
            }
            cells.push(CellInput { cell: cell_name(r, c), base: None, value });
        }
        let to_name = self.sheets[j].name.clone();
        if *what != CopyWhat::Values {
            for (r, c, s) in styles {
                let el = get_cell_mut(self.doc_mut(j)?, r, c);
                if s == 0 { el.unset("s") } else { el.set("s", s) }
            }
        }
        if *what == CopyWhat::Formats {
            return Ok(vec![Change {
                target: format!("{to_name}!{}", to.name()),
                place: format!("{to_name} {}", to.name()),
                before: String::new(),
                after: "Formatting copied".into(),
            }]);
        }
        self.set_cells(&to_name, &cells)
    }

    fn sort(&mut self, i: usize, area: Range, col: u32, descending: bool, header: bool) -> Result<()> {
        let area = self.used(i, area)?;
        let area = Range { r1: area.r1 + header as u32, ..area };
        if area.r1 >= area.r2 {
            return Ok(());
        }
        if area.len() > MAX_EDIT {
            return Err(invalid("That range is too large to sort at once"));
        }
        if self.merges(i)?.iter().any(|m| m.meets(&area)) {
            return Err(Error::Unsupported("Merged cells can't be sorted. Unmerge them first.".into()));
        }
        self.refuse_pivots(i, area)?;
        self.unshare(i)?;
        let mut arrays = false;
        for_cells(self.doc(i)?, |_, _, c| {
            arrays |= c.child("f").and_then(|f| f.attr("ref")).and_then(Range::parse).is_some_and(|a| a.meets(&area))
        });
        if arrays {
            return Err(Error::Unsupported("A formula fills several cells in that range, so it can't be sorted.".into()));
        }
        let mut order: Vec<(u32, Value)> = (area.r1..=area.r2).map(|r| Ok((r, self.value(i, r, col)?))).collect::<Result<_>>()?;
        let rank = |v: &Value| match v {
            Value::Number(_) => 0,
            Value::Text(_) => 1,
            Value::Bool(_) => 2,
            Value::Error(_) => 3,
            Value::Empty => 4,
        };
        order.sort_by(|(_, a), (_, b)| {
            use std::cmp::Ordering;
            // Blanks go last either way.
            match (a, b) {
                (Value::Empty, Value::Empty) => return Ordering::Equal,
                (Value::Empty, _) => return Ordering::Greater,
                (_, Value::Empty) => return Ordering::Less,
                _ => {}
            }
            let o = rank(a).cmp(&rank(b)).then_with(|| match (a, b) {
                (Value::Number(x), Value::Number(y)) => x.total_cmp(y),
                (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
                (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
                _ => Ordering::Equal,
            });
            if descending { o.reverse() } else { o }
        });
        let old: HashMap<(u32, u32), El> =
            area.cells().filter_map(|(r, c)| Some(((r, c), get_cell(self.doc(i).ok()?, r, c)?.clone()))).collect();
        let doc = self.doc_mut(i)?;
        for (n, (from, _)) in order.iter().enumerate() {
            let r = area.r1 + n as u32;
            for c in area.c1..=area.c2 {
                match old.get(&(*from, c)) {
                    Some(el) => {
                        let mut el = el.clone();
                        el.set("r", cell_name(r, c));
                        if let Some(f) = el.child_mut("f") {
                            let text = refs::offset(&f.text(), r as i64 - *from as i64, 0);
                            f.children = vec![Node::Text(crate::xml::escape(&text))];
                        }
                        *get_cell_mut(doc, r, c) = el;
                    }
                    None if old.contains_key(&(r, c)) => {
                        let el = get_cell_mut(doc, r, c);
                        *el = El::new("c").with("r", cell_name(r, c));
                    }
                    None => {}
                }
            }
        }
        self.recalculate(&HashSet::new())?;
        self.filter_again(i)
    }

    fn add_chart(&mut self, i: usize, kind: ChartKind, range: Range, title: &str, at: (u32, u32)) -> Result<()> {
        let range = self.used(i, range)?;
        if range.len() > 20_000 || range.c2 - range.c1 > 50 {
            return Err(invalid("Choose a smaller range for the chart"));
        }
        let quoted = refs::quote_sheet(&self.sheets[i].name);
        let is_text = |v: &Value| matches!(v, Value::Text(_));
        let head = (range.c1..=range.c2).skip(1).any(|c| self.value(i, range.r1, c).is_ok_and(|v| is_text(&v)))
            || (range.c1 == range.c2 && self.value(i, range.r1, range.c1).is_ok_and(|v| is_text(&v)));
        // A blank corner or text down the side means the first column names the rows.
        let side = range.c2 > range.c1
            && ((range.r1 + head as u32..=range.r2).any(|r| self.value(i, r, range.c1).is_ok_and(|v| is_text(&v)))
                || head && self.value(i, range.r1, range.c1).is_ok_and(|v| v == Value::Empty));
        let (r1, c1) = (range.r1 + head as u32, range.c1 + side as u32);
        if r1 > range.r2 {
            return Err(invalid("The chart needs at least one row of numbers"));
        }
        let abs = |a: (u32, u32), z: (u32, u32)| {
            if a == z {
                format!("{quoted}!${}${}", col_name(a.1), a.0)
            } else {
                format!("{quoted}!${}${}:${}${}", col_name(a.1), a.0, col_name(z.1), z.0)
            }
        };
        let labels: Vec<String> = if side {
            (r1..=range.r2).map(|r| self.shown(i, r, range.c1)).collect::<Result<_>>()?
        } else {
            (r1..=range.r2).map(|r| (r - r1 + 1).to_string()).collect()
        };
        let mut series = Vec::new();
        for c in c1..=range.c2 {
            let values: Vec<Option<f64>> = (r1..=range.r2)
                .map(|r| Ok(if let Value::Number(n) = self.value(i, r, c)? { Some(n) } else { None }))
                .collect::<Result<_>>()?;
            if values.iter().any(Option::is_some) {
                series.push(chart::Series {
                    kind: String::new(),
                    name: if head { self.shown(i, range.r1, c)? } else { String::new() },
                    color: None,
                    values,
                    name_ref: head.then(|| abs((range.r1, c), (range.r1, c))),
                    labels_ref: None,
                    values_ref: Some(abs((r1, c), (range.r2, c))),
                });
            }
        }
        if series.is_empty() {
            return Err(invalid("There are no numbers in that range to chart"));
        }
        if kind == ChartKind::Pie {
            series.truncate(1);
        }
        let labels_ref = side.then(|| abs((r1, range.c1), (range.r2, range.c1)));
        let xml = chart::write(kind, title, &labels, &series, labels_ref.as_deref(), false);
        let chart_part = self.pkg.free_name("xl/charts/chart", ".xml");
        self.pkg.add_part(&chart_part, "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", xml.into_bytes())?;
        let sheet_part = self.sheets[i].part.clone();
        let drawing = match self.pkg.rel_of_kind(&sheet_part, "/drawing") {
            Some(r) => r.target,
            None => {
                let name = self.pkg.free_name("xl/drawings/drawing", ".xml");
                let empty = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/>";
                self.pkg.add_part(&name, "application/vnd.openxmlformats-officedocument.drawing+xml", empty.as_bytes().to_vec())?;
                let rid = self.pkg.add_rel(&sheet_part, &format!("{REL}/drawing"), &name, false)?;
                let root = &mut self.doc_mut(i)?.root;
                if root.attr("xmlns:r").is_none() {
                    root.set("xmlns:r", REL);
                }
                root.place(El::new("drawing").with("r:id", rid), SHEET);
                name
            }
        };
        let rid = self.pkg.add_rel(&drawing, &format!("{REL}/chart"), &chart_part, false)?;
        let mut doc = self.pkg.xml(&drawing)?;
        let mut id = 1;
        doc.root.walk(&mut |e| {
            if e.name == "xdr:cNvPr" {
                id = id.max(e.num("id").unwrap_or(0.0) as u32)
            }
        });
        let id = id + 1;
        doc.root.children.push(El::parse(&format!(
            "<xdr:oneCellAnchor xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx=\"4953000\" cy=\"2857500\"/><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"Chart {id}\" descr=\"{}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" x=\"0\" y=\"0\"/><a:ext xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"{REL}\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:oneCellAnchor>",
            at.1 - 1, at.0 - 1, crate::xml::escape(title)
        ))?.into());
        self.pkg.set(&drawing, doc.to_bytes());
        Ok(())
    }

    fn with_chart(&mut self, i: usize, id: &str, f: impl FnOnce(&mut El, usize) -> Result<()>) -> Result<()> {
        let gone = || missing("That chart is no longer on the sheet");
        let part = self.pkg.rel_of_kind(&self.sheets[i].part, "/drawing").ok_or_else(gone)?.target;
        let mut doc = self.pkg.xml(&part)?;
        let at = doc
            .root
            .children
            .iter()
            .position(|n| {
                n.el().and_then(|a| a.find("xdr:graphicFrame")).and_then(|g| g.find("xdr:cNvPr")).is_some_and(|c| c.attr("id") == Some(id))
            })
            .ok_or_else(gone)?;
        f(&mut doc.root, at)?;
        self.pkg.set(&part, doc.to_bytes());
        Ok(())
    }

    pub fn apply(&mut self, op: &Op) -> Result<Vec<Change>> {
        let note =
            |target: String, before: String, after: String| Ok(vec![Change { place: target.replace('!', " "), target, before, after }]);
        match op {
            Op::SetCells { sheet, cells } => self.set_cells(sheet, cells),
            Op::CopyCells { .. } => self.copy(op),
            Op::FormatCells { sheet, range, format } => {
                let i = self.sheet_index(sheet)?;
                let r = self.range(range)?;
                self.format(i, r, format)?;
                note(format!("{}!{}", self.sheets[i].name, r.name()), String::new(), describe_format(format))
            }
            Op::EditLines { sheet, axis, action, at, count } => self.edit_lines(sheet, *axis, *action, *at, *count),
            Op::SizeLines { sheet, axis, from, to, size } => {
                let i = self.sheet_index(sheet)?;
                let (a, z) = ((*from).min(*to), (*from).max(*to));
                if a == 0 || z > if *axis == Axis::Rows { MAX_ROW } else { MAX_COL } || z - a > 10_000 || !(0.0..=2000.0).contains(size) {
                    return Err(invalid("Those rows or columns can't be resized to that"));
                }
                let doc = self.doc_mut(i)?;
                if *axis == Axis::Rows {
                    for r in a..=z {
                        let row = get_row_mut(doc, r);
                        row.set("ht", size * 0.75);
                        row.set("customHeight", 1);
                    }
                } else {
                    set_col(&mut doc.root, a, z, |e| {
                        e.set("width", size / 7.0);
                        e.set("customWidth", 1);
                        e.unset("bestFit");
                    });
                }
                note(
                    format!(
                        "{}!{}",
                        self.sheets[i].name,
                        if *axis == Axis::Rows { format!("{a}:{z}") } else { format!("{}:{}", col_name(a), col_name(z)) }
                    ),
                    String::new(),
                    "Resized".into(),
                )
            }
            Op::MergeCells { sheet, range, merge } => {
                let i = self.sheet_index(sheet)?;
                let r = self.range(range)?;
                let mut all = self.merges(i)?;
                let before = all.len();
                all.retain(|m| !m.meets(&r));
                if *merge {
                    if r.len() < 2 || r.len() > MAX_EDIT {
                        return Err(invalid("Choose two or more cells to merge"));
                    }
                    let filled: Vec<CellInput> = r
                        .cells()
                        .skip(1)
                        .filter(|(a, b)| self.value(i, *a, *b).is_ok_and(|v| v != Value::Empty))
                        .map(|(a, b)| CellInput { cell: cell_name(a, b), base: None, value: String::new() })
                        .collect();
                    if !filled.is_empty() {
                        self.set_cells(sheet, &filled)?;
                    }
                    all.push(r);
                } else if all.len() == before {
                    return Err(invalid("Those cells are not merged"));
                }
                let doc = self.doc_mut(i)?;
                if all.is_empty() {
                    doc.root.remove("mergeCells");
                } else {
                    let m = doc.root.ensure("mergeCells", SHEET);
                    m.set("count", all.len());
                    m.children = all.iter().map(|a| El::new("mergeCell").with("ref", a.name()).into()).collect();
                }
                note(
                    format!("{}!{}", self.sheets[i].name, r.name()),
                    String::new(),
                    if *merge { "Merged".into() } else { "Unmerged".into() },
                )
            }
            Op::Freeze { sheet, rows, columns } => {
                let i = self.sheet_index(sheet)?;
                if *rows > 1000 || *columns > 200 {
                    return Err(invalid("That is too many rows or columns to freeze"));
                }
                let doc = self.doc_mut(i)?;
                let views = doc.root.ensure("sheetViews", SHEET);
                if views.child("sheetView").is_none() {
                    views.children.push(El::new("sheetView").with("workbookViewId", 0).into());
                }
                if let Some(v) = views.child_mut("sheetView") {
                    v.remove("pane");
                    v.remove("selection");
                    if *rows > 0 || *columns > 0 {
                        let mut p = El::new("pane");
                        if *columns > 0 {
                            p.set("xSplit", columns);
                        }
                        if *rows > 0 {
                            p.set("ySplit", rows);
                        }
                        p.set("topLeftCell", cell_name(rows + 1, columns + 1));
                        p.set(
                            "activePane",
                            match (*rows > 0, *columns > 0) {
                                (true, true) => "bottomRight",
                                (true, false) => "bottomLeft",
                                _ => "topRight",
                            },
                        );
                        p.set("state", "frozen");
                        v.children.insert(0, p.into());
                    }
                }
                note(
                    self.sheets[i].name.clone(),
                    String::new(),
                    if rows + columns == 0 { "Unfrozen".into() } else { format!("Frozen at {}", cell_name(rows + 1, columns + 1)) },
                )
            }
            Op::AddSheet { name } => {
                self.check_name(name, None)?;
                let part = self.pkg.free_name("xl/worksheets/sheet", ".xml");
                self.pkg.add_part(
                    &part,
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
                    include_bytes!("../templates/xlsx/sheet.xml").to_vec(),
                )?;
                let rid = self.pkg.add_rel(&self.wb_part, &format!("{REL}/worksheet"), &part, false)?;
                let sheets = self.wb.root.child_mut("sheets").ok_or_else(|| bad("This workbook has no sheet list"))?;
                let id = sheets.els().filter_map(|s| s.num("sheetId")).fold(0.0, f64::max) + 1.0;
                sheets.children.push(El::new("sheet").with("name", name).with("sheetId", id).with("r:id", rid).into());
                self.sheets.push(Sheet { name: name.clone(), part, hidden: false, doc: OnceCell::new(), dirty: false });
                note(name.clone(), String::new(), "New sheet".into())
            }
            Op::RenameSheet { sheet, name } => {
                let i = self.sheet_index(sheet)?;
                self.check_name(name, Some(i))?;
                let old = self.sheets[i].name.clone();
                self.rewrite_formulas(&|f, _| refs::rename_sheet(f, &old, name))?;
                if let Some(s) = self.wb.root.child_mut("sheets").and_then(|s| s.els_mut().find(|s| s.attr("name") == Some(&old))) {
                    s.set("name", name);
                }
                self.sheets[i].name = name.clone();
                self.mark_changed()?;
                note(name.clone(), old, name.clone())
            }
            Op::DeleteSheet { sheet } => {
                let i = self.sheet_index(sheet)?;
                let name = self.sheets[i].name.clone();
                if self.sheets.iter().filter(|s| !s.hidden).count() < 2 && !self.sheets[i].hidden {
                    return Err(invalid("A workbook needs at least one visible sheet"));
                }
                let mut users = 0;
                for j in (0..self.sheets.len()).filter(|j| *j != i) {
                    let home = &self.sheets[j].name;
                    self.doc(j)?.root.walk(&mut |e| {
                        if is_formula(e) && refs::rename_sheet(&e.text(), &name, "\u{1}") != e.text() && home != &name {
                            users += 1
                        }
                    });
                }
                if users > 0 {
                    return Err(Error::Unsupported(format!(
                        "{users} {} on other sheets use \u{201c}{name}\u{201d}. Change them before deleting it.",
                        if users == 1 { "formula" } else { "formulas" }
                    )));
                }
                let list = self.wb.root.child_mut("sheets").ok_or_else(|| bad("This workbook has no sheet list"))?;
                let pos = list.els().position(|s| s.attr("name") == Some(&name)).ok_or_else(|| missing("Sheet not found"))?;
                let rid = list.els().nth(pos).and_then(|s| s.attr("r:id")).map(String::from).unwrap_or_default();
                list.children.retain(|n| n.el().is_none_or(|s| s.attr("name") != Some(&name)));
                self.renumber(|n| if n == pos { None } else { Some(n - (n > pos) as usize) });
                self.pkg.remove_rel(&self.wb_part, &rid)?;
                let gone = self.sheets.remove(i);
                self.pkg.remove_part(&gone.part)?;
                self.mark_changed()?;
                note(name.clone(), name, String::new())
            }
            Op::MoveSheet { sheet, to } => {
                let i = self.sheet_index(sheet)?;
                let name = self.sheets[i].name.clone();
                let list = self.wb.root.child_mut("sheets").ok_or_else(|| bad("This workbook has no sheet list"))?;
                list.children.retain(|n| n.el().is_some());
                let from = list.els().position(|s| s.attr("name") == Some(&name)).ok_or_else(|| missing("Sheet not found"))?;
                let to = (*to).min(list.children.len() - 1);
                let el = list.children.remove(from);
                list.children.insert(to, el);
                self.renumber(|n| {
                    Some(if n == from {
                        to
                    } else if from < n && n <= to {
                        n - 1
                    } else if to <= n && n < from {
                        n + 1
                    } else {
                        n
                    })
                });
                let s = self.sheets.remove(i);
                self.sheets.insert(to.min(self.sheets.len()), s);
                note(name, format!("Position {}", from + 1), format!("Position {}", to + 1))
            }
            Op::SortRange { sheet, range, column, descending, header } => {
                let i = self.sheet_index(sheet)?;
                let r = self.range(range)?;
                let col = refs::parse_col(column)
                    .filter(|c| r.c1 <= *c && *c <= r.c2)
                    .ok_or_else(|| invalid("Sort by a column inside the range"))?;
                self.sort(i, r, col, *descending, *header)?;
                note(
                    format!("{}!{}", self.sheets[i].name, r.name()),
                    String::new(),
                    format!("Sorted by column {}, {}", col_name(col), if *descending { "largest first" } else { "smallest first" }),
                )
            }
            Op::AddChart { sheet, kind, range, title, at } => {
                let i = self.sheet_index(sheet)?;
                let r = self.range(range)?;
                let at = parse_cell(at).ok_or_else(|| invalid("The chart needs a cell to sit at"))?;
                self.add_chart(i, *kind, r, title, at)?;
                note(
                    format!("{}!{}", self.sheets[i].name, cell_name(at.0, at.1)),
                    String::new(),
                    format!("Chart of {}{}", r.name(), if title.is_empty() { String::new() } else { format!(": {title}") }),
                )
            }
            Op::MoveChart { sheet, chart, at, width, height } => {
                let i = self.sheet_index(sheet)?;
                let (r, c) = parse_cell(at).ok_or_else(|| invalid("The chart needs a cell to sit at"))?;
                let (w, h) = (width.clamp(80.0, 4000.0) * 9525.0, height.clamp(60.0, 4000.0) * 9525.0);
                self.with_chart(i, chart, |root, n| {
                    let Some(old) = root.children[n].el().cloned() else { return Ok(()) };
                    let mut new = El::new("xdr:oneCellAnchor");
                    new.children.push(El::parse(&format!("<xdr:from><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>", c - 1, r - 1))?.into());
                    new.children.push(El::new("xdr:ext").with("cx", w.round()).with("cy", h.round()).into());
                    new.children.extend(old.els().filter(|e| !matches!(e.name.as_str(), "xdr:from" | "xdr:to" | "xdr:ext" | "xdr:pos")).cloned().map(Node::from));
                    root.children[n] = new.into();
                    Ok(())
                })?;
                note(format!("{}!{at}", self.sheets[i].name), String::new(), "Chart moved".into())
            }
            Op::DeleteChart { sheet, chart } => {
                let i = self.sheet_index(sheet)?;
                self.with_chart(i, chart, |root, n| {
                    root.children.remove(n);
                    Ok(())
                })?;
                note(self.sheets[i].name.clone(), "Chart".into(), String::new())
            }
            Op::SetFilter { .. } | Op::FilterColumn { .. } | Op::SetList { .. } | Op::AddRule { .. } | Op::DeleteRules { .. } => {
                self.apply_rule(op)
            }
            _ => Err(invalid("That edit does not apply to a spreadsheet")),
        }
    }

    fn check_name(&self, name: &str, except: Option<usize>) -> Result<()> {
        if name.trim().is_empty()
            || name.chars().count() > 31
            || name.contains(['\\', '/', '?', '*', '[', ']', ':'])
            || name.starts_with('\'')
            || name.ends_with('\'')
        {
            return Err(invalid("Sheet names can have up to 31 characters and can't contain \\ / ? * [ ] or :"));
        }
        if self.sheets.iter().enumerate().any(|(i, s)| Some(i) != except && s.name.eq_ignore_ascii_case(name)) {
            return Err(invalid("Another sheet already has that name"));
        }
        Ok(())
    }

    /// Names limited to one sheet, and the sheet shown first, refer to sheets by position.
    fn renumber(&mut self, f: impl Fn(usize) -> Option<usize>) {
        if let Some(names) = self.wb.root.child_mut("definedNames") {
            names.children.retain_mut(|n| {
                let Some(e) = n.el_mut() else { return true };
                match e.num("localSheetId") {
                    None => true,
                    Some(i) => match f(i as usize) {
                        Some(j) => {
                            e.set("localSheetId", j);
                            true
                        }
                        None => false,
                    },
                }
            });
            if names.els().next().is_none() {
                self.wb.root.remove("definedNames");
            }
        }
        if let Some(v) = self.wb.root.path_mut(&["bookViews", "workbookView"]) {
            for a in ["activeTab", "firstSheet"] {
                if let Some(i) = v.num(a) {
                    v.set(a, f(i as usize).unwrap_or(0));
                }
            }
        }
    }
}

// --------------------------------------------------------------------------------------- helpers

fn rich_text(si: &El) -> String {
    si.els()
        .map(|e| match e.name.as_str() {
            "t" => e.text(),
            "r" => e.child("t").map(El::text).unwrap_or_default(),
            _ => String::new(),
        })
        .collect()
}

/// Shared formulas by number: where the first one sits, and its text.
fn masters(doc: &Doc) -> HashMap<String, (u32, u32, String)> {
    let mut out = HashMap::new();
    for_cells(doc, |r, c, el| {
        if let Some(f) = el.child("f").filter(|f| f.attr("t") == Some("shared")) {
            let t = f.text();
            if !t.is_empty() {
                out.insert(f.attr("si").unwrap_or_default().to_string(), (r, c, t));
            }
        }
    });
    out
}

fn result(cell: &Cell) -> Option<Value> {
    Some(match cell {
        Cell::CellFormula { v, .. } | Cell::ArrayFormula { v, .. } => match v {
            FormulaValue::Unevaluated => return None,
            FormulaValue::Boolean(b) => Value::Bool(*b),
            FormulaValue::Number(n) => Value::Number(*n),
            FormulaValue::Text(t) => Value::Text(t.clone()),
            FormulaValue::Error { ei, .. } => Value::Error(ei.to_string()),
        },
        Cell::SpillCell { v, .. } => match v {
            SpillValue::Boolean(b) => Value::Bool(*b),
            SpillValue::Number(n) => Value::Number(*n),
            SpillValue::Text(t) => Value::Text(t.clone()),
            SpillValue::Error(e) => Value::Error(e.to_string()),
        },
        _ => return None,
    })
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || (x - y).abs() <= 1e-12 * x.abs().max(y.abs()),
        (Value::Text(t), Value::Empty) | (Value::Empty, Value::Text(t)) => t.is_empty(),
        _ => a == b,
    }
}

fn put_result(el: &mut El, v: &Value) {
    el.remove("v");
    el.remove("is");
    let (t, text) = match v {
        Value::Empty => {
            el.unset("t");
            return;
        }
        Value::Number(n) => (None, n.to_string()),
        Value::Text(t) => (Some("str"), t.clone()),
        Value::Bool(b) => (Some("b"), (*b as u8).to_string()),
        Value::Error(e) => (Some("e"), e.clone()),
    };
    match t {
        Some(t) => el.set("t", t),
        None => el.unset("t"),
    }
    let mut node = El::new("v").text_node(&text);
    if text.trim() != text {
        node.set("xml:space", "preserve");
    }
    el.children.push(node.into());
}

fn is_formula(e: &El) -> bool {
    matches!(e.name.as_str(), "f" | "formula" | "formula1" | "formula2" | "xm:f")
}

fn rewrite(e: &mut El, home: &str, f: &dyn Fn(&str, &str) -> String) {
    if is_formula(e) {
        let old = e.text();
        let new = f(&old, home);
        if new != old {
            e.children = vec![Node::Text(crate::xml::escape(&new))];
        }
    }
}

/// Moves every address in a sheet that is not inside a formula: merges, rules, links and filters.
fn shift_areas(root: &mut El, shift: Shift) {
    let list = |s: &str| {
        s.split_whitespace().filter_map(|r| Range::parse(r).and_then(|r| shift.range(r)).map(|r| r.name())).collect::<Vec<_>>().join(" ")
    };
    fn go(e: &mut El, shift: Shift, list: &dyn Fn(&str) -> String) {
        e.children.retain_mut(|n| {
            let Some(c) = n.el_mut() else { return true };
            match c.name.as_str() {
                "sheetData" | "dimension" | "sheetViews" => return true,
                // Array formulas keep their area on the formula itself.
                "mergeCell"
                | "hyperlink"
                | "autoFilter"
                | "protectedRange"
                | "conditionalFormatting"
                | "dataValidation"
                | "ignoredError" => {
                    let attr = if c.attr("sqref").is_some() { "sqref" } else { "ref" };
                    if let Some(old) = c.attr(attr) {
                        let new = list(old);
                        if new.is_empty() || (c.name == "mergeCell" && !new.contains(':')) {
                            return false;
                        }
                        c.set(attr, new);
                    }
                }
                "xm:sqref" => {
                    let new = list(&c.text());
                    c.children = vec![Node::Text(new)];
                }
                "brk" => {
                    if let Some(id) = c.num("id") {
                        match shift.line(id as u32) {
                            Some(n) => c.set("id", n),
                            None => return false,
                        }
                    }
                }
                _ => {}
            }
            go(c, shift, list);
            true
        });
    }
    go(root, shift, &list);
    if let Some(data) = root.child_mut("sheetData") {
        for f in data.els_mut().flat_map(|r| r.els_mut()).filter_map(|c| c.child_mut("f")) {
            if let Some(r) = f.attr("ref").and_then(Range::parse).and_then(|r| shift.range(r)) {
                f.set("ref", r.name());
            }
        }
    }
    for name in ["mergeCells", "hyperlinks", "dataValidations"] {
        let n = root.child(name).map(|e| e.els().count());
        match n {
            Some(0) => root.remove(name),
            Some(n) => {
                if let Some(e) = root.child_mut(name).filter(|e| e.attr("count").is_some()) {
                    e.set("count", n);
                }
            }
            None => {}
        }
    }
}

/// Applies a change to a span of columns, splitting existing column groups where needed.
fn set_col(root: &mut El, a: u32, z: u32, f: impl Fn(&mut El)) {
    let default = root.child("sheetFormatPr").and_then(|e| e.num("defaultColWidth")).unwrap_or(9.140625);
    let cols = root.ensure("cols", SHEET);
    let mut out: Vec<El> = Vec::new();
    let mut next = a;
    let fresh = |lo: u32, hi: u32| {
        let mut e = El::new("col").with("min", lo).with("max", hi).with("width", default);
        f(&mut e);
        e
    };
    let mut old: Vec<El> =
        std::mem::take(&mut cols.children).into_iter().filter_map(|n| if let Node::El(e) = n { Some(e) } else { None }).collect();
    old.sort_by_key(|e| e.num("min").unwrap_or(0.0) as u32);
    for e in old {
        let (lo, hi) = (e.num("min").unwrap_or(1.0) as u32, e.num("max").unwrap_or(1.0) as u32);
        if hi < a || lo > z {
            if lo > z && next <= z {
                out.push(fresh(next, z));
                next = z + 1;
            }
            out.push(e);
            continue;
        }
        if lo < a {
            out.push(e.clone().with("max", a - 1));
        }
        if lo > next {
            out.push(fresh(next, lo - 1));
        }
        let mut mid = e.clone().with("min", lo.max(a)).with("max", hi.min(z));
        f(&mut mid);
        out.push(mid);
        next = hi.min(z) + 1;
        if hi > z {
            out.push(e.with("min", z + 1));
        }
    }
    if next <= z {
        out.push(fresh(next, z));
    }
    cols.children = out.into_iter().map(Node::from).collect();
}

fn read_anchor(a: &El) -> Option<Anchor> {
    let px = |v: f64| v / 9525.0;
    let corner = |e: &El| {
        let n = |k: &str| e.child(k).and_then(|x| x.text().trim().parse::<f64>().ok()).unwrap_or(0.0);
        (n("xdr:col") as u32 + 1, px(n("xdr:colOff")), n("xdr:row") as u32 + 1, px(n("xdr:rowOff")))
    };
    let size = a.child("xdr:ext").and_then(|e| Some((px(e.num("cx")?), px(e.num("cy")?))));
    let from = match (a.child("xdr:from"), a.child("xdr:pos")) {
        (Some(f), _) => corner(f),
        (_, Some(p)) => (1, px(p.num("x")?), 1, px(p.num("y")?)),
        _ => return None,
    };
    Some(Anchor { from, to: a.child("xdr:to").map(corner), size })
}

fn check_formula(model: &Model, sheet: &str, r: u32, c: u32, formula: &str) -> Result<()> {
    let wb = &model.workbook;
    let mut p = new_parser_english(wb.get_worksheet_names(), wb.get_defined_names_with_scope(), wb.tables.clone());
    match p.parse(formula, &CellReferenceRC { sheet: sheet.into(), row: r as i32, column: c as i32 }) {
        Expr::ParseErrorKind { message, .. } => Err(invalid(format!("This formula can't be read: {}", message.trim_end_matches('.')))),
        _ => Ok(()),
    }
}

fn describe_format(f: &CellFormat) -> String {
    let mut out: Vec<String> = Vec::new();
    if f.clear {
        out.push("formatting cleared".into());
    }
    for (name, v) in
        [("bold", f.bold), ("italic", f.italic), ("underline", f.underline), ("strikethrough", f.strike), ("wrap text", f.wrap)]
    {
        out.extend(v.map(|v| format!("{name} {}", if v { "on" } else { "off" })));
    }
    for (name, v) in [
        ("text colour", &f.color),
        ("fill", &f.fill),
        ("font", &f.font),
        ("number format", &f.number_format),
        ("alignment", &f.align),
        ("vertical alignment", &f.valign),
        ("borders", &f.border),
    ] {
        out.extend(v.as_ref().map(|v| format!("{name} {}", if v.is_empty() { "automatic" } else { v })));
    }
    out.extend(f.size.map(|s| format!("size {s}")));
    let mut s = out.join(", ");
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_shown_as_a_spreadsheet_shows_them() {
        let show = |n: f64, code: &str| display(&Value::Number(n), code).0;
        for (n, code, want) in [
            (1350.5, "$#,##0", "$1,351"),
            (2.5, "0", "3"),
            (-2.5, "0", "-3"),
            (1.005, "0.00", "1.01"),
            (0.125, "0.0%", "12.5%"),
            (0.12345, "0.0%", "12.3%"),
            (4_250_000.0, "0.0,,", "4.3"),
            (1204.0, "#,##0;(#,##0)", "1,204"),
            (-1204.0, "#,##0;(#,##0)", "(1,204)"),
            (0.1 + 0.2, "General", "0.3"),
            (1234567890123.0, "General", "1.23457E+12"),
            (1.0 / 3.0, "General", "0.333333333"),
            (0.00001, "General", "0.00001"),
            (46295.0, "d mmm yyyy", "30 Sep 2026"),
        ] {
            assert_eq!(show(n, code), want, "{n} as {code}");
        }
    }
}

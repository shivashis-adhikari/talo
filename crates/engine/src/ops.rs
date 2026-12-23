//! Every edit TALO can make, in one list. The editors and assistants both send these.

use crate::refs::{self, Range, Shift};
use serde::{Deserialize, Serialize};

fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// A heading, how deep it is, from 1, and the page it is on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContentsLine {
    pub text: String,
    pub level: u8,
    pub page: u32,
}

/// `base` is the fingerprint of the item the edit was written against. When it is given and the item
/// has changed since, the edit is refused instead of overwriting someone else's work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    // Documents
    ReplaceParagraph {
        block: String,
        #[serde(default)]
        base: Option<String>,
        paragraph: Paragraph,
    },
    SetText {
        block: String,
        #[serde(default)]
        base: Option<String>,
        text: String,
    },
    /// `after` is a block's id, or `start`. Left out, the new block goes at the end.
    InsertParagraph {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        id: Option<String>,
        paragraph: Paragraph,
    },
    DeleteBlock {
        block: String,
        #[serde(default)]
        base: Option<String>,
    },
    InsertTable {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        id: Option<String>,
        rows: Vec<Vec<String>>,
    },
    /// Writes the table of contents, or takes it away when there are no lines.
    Contents {
        #[serde(default)]
        after: Option<String>,
        lines: Vec<ContentsLine>,
    },
    /// `block` is a table in a document, or `slide/shape` in a presentation.
    EditTable {
        block: String,
        #[serde(default)]
        base: Option<String>,
        action: TableAction,
        at: usize,
    },
    InsertImage {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        id: Option<String>,
        data: String,
        #[serde(default)]
        alt: String,
    },
    ResolveTracked {
        block: String,
        accept: bool,
    },
    PageSetup {
        width: f64,
        height: f64,
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
    },
    HeaderFooter {
        header: String,
        footer: String,
        #[serde(default)]
        page_numbers: bool,
    },

    // Documents and presentations
    SetFigure {
        figure: String,
        text: String,
    },

    // Spreadsheets
    SetCells {
        sheet: String,
        cells: Vec<CellInput>,
    },
    FormatCells {
        sheet: String,
        range: String,
        format: CellFormat,
    },
    EditLines {
        sheet: String,
        axis: Axis,
        action: LineAction,
        at: u32,
        #[serde(default = "one")]
        count: u32,
    },
    SizeLines {
        sheet: String,
        axis: Axis,
        from: u32,
        to: u32,
        size: f64,
    },
    MergeCells {
        sheet: String,
        range: String,
        #[serde(default = "yes")]
        merge: bool,
    },
    Freeze {
        sheet: String,
        rows: u32,
        columns: u32,
    },
    AddSheet {
        name: String,
    },
    RenameSheet {
        sheet: String,
        name: String,
    },
    DeleteSheet {
        sheet: String,
    },
    MoveSheet {
        sheet: String,
        to: usize,
    },
    SortRange {
        sheet: String,
        range: String,
        column: String,
        #[serde(default)]
        descending: bool,
        #[serde(default)]
        header: bool,
    },
    AddChart {
        sheet: String,
        kind: ChartKind,
        range: String,
        #[serde(default)]
        title: String,
        at: String,
    },
    MoveChart {
        sheet: String,
        chart: String,
        at: String,
        width: f64,
        height: f64,
    },
    DeleteChart {
        sheet: String,
        chart: String,
    },
    /// Puts filter buttons on the first row of a range. Without a range, takes them away and shows
    /// every row again.
    SetFilter {
        sheet: String,
        #[serde(default)]
        range: Option<String>,
    },
    /// Shows only the rows whose cell in a column reads as one of `show`. Left out, all of them.
    FilterColumn {
        sheet: String,
        column: String,
        #[serde(default)]
        show: Option<Vec<String>>,
    },
    /// Offers a choice in each cell of a range: the words in `options`, or what is in the cells
    /// `from`. With neither, the choice is taken away.
    SetList {
        sheet: String,
        range: String,
        #[serde(default)]
        options: Vec<String>,
        #[serde(default)]
        from: Option<String>,
        /// Lets people type something that isn't in the list.
        #[serde(default)]
        open: bool,
    },
    AddRule {
        sheet: String,
        range: String,
        rule: ColorRule,
    },
    /// Takes away one colour rule, or all of them from a range, or all on the sheet.
    DeleteRules {
        sheet: String,
        #[serde(default)]
        rule: Option<String>,
        #[serde(default)]
        range: Option<String>,
    },
    /// Copies cells the way a spreadsheet does: formulas shift, and a larger target repeats the
    /// source. With `series`, numbers carry on their pattern instead of repeating.
    CopyCells {
        sheet: String,
        from: String,
        #[serde(default)]
        to_sheet: Option<String>,
        to: String,
        #[serde(default)]
        what: CopyWhat,
        #[serde(default)]
        series: bool,
    },

    // Presentations
    SetShapeText {
        slide: String,
        shape: String,
        #[serde(default)]
        base: Option<String>,
        #[serde(default)]
        cell: Option<(usize, usize)>,
        paragraphs: Vec<SlideParagraph>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<f64>,
    },
    MoveShape {
        slide: String,
        shape: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default)]
        rotation: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flip_h: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flip_v: Option<bool>,
    },
    StyleShape {
        slide: String,
        shape: String,
        style: ShapeStyle,
    },
    AddShape {
        slide: String,
        kind: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default)]
        text: String,
    },
    AddPicture {
        slide: String,
        data: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default)]
        alt: String,
    },
    AddTable {
        slide: String,
        rows: Vec<Vec<String>>,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    AddSlideChart {
        slide: String,
        kind: ChartKind,
        #[serde(default)]
        title: String,
        labels: Vec<String>,
        series: Vec<ChartSeries>,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    /// Sets the width of every column and the height of every row of a table. An empty list leaves them.
    SizeTable {
        slide: String,
        shape: String,
        #[serde(default)]
        columns: Vec<f64>,
        #[serde(default)]
        rows: Vec<f64>,
    },
    /// Copies an object, to another slide if `to` names one.
    DuplicateShape {
        slide: String,
        shape: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    /// Adds an object taken from any presentation with `Deck::clip`.
    PasteShape {
        slide: String,
        clip: Box<crate::pptx::Clip>,
    },
    DeleteShape {
        slide: String,
        shape: String,
        #[serde(default)]
        base: Option<String>,
    },
    OrderShape {
        slide: String,
        shape: String,
        to: Order,
    },
    AddSlide {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        layout: Option<String>,
    },
    DuplicateSlide {
        slide: String,
    },
    DeleteSlide {
        slide: String,
    },
    MoveSlide {
        slide: String,
        to: usize,
    },
    HideSlide {
        slide: String,
        hidden: bool,
    },
    SetNotes {
        slide: String,
        text: String,
    },
    /// How slides arrive in the slide show. Without slides it is all of them, and without a
    /// transition they just appear.
    SetTransition {
        #[serde(default)]
        slides: Vec<String>,
        #[serde(default)]
        transition: Option<Transition>,
    },
    /// Everything that comes and goes on a slide, in order. This replaces what was there.
    SetAnimations {
        slide: String,
        steps: Vec<Step>,
    },
    /// Colours and fonts of the whole presentation. The colours go in this order: text,
    /// background, second text, second background, and six for shapes and charts.
    SetTheme {
        name: String,
        colors: Vec<String>,
        heading: String,
        body: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arrival {
    None,
    Fade,
    Push,
    Wipe,
    Cover,
    /// One of PowerPoint's many others. It is kept, and shown as a fade.
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub effect: Arrival,
    /// The side the slide comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Side>,
    #[serde(default = "half")]
    pub seconds: f64,
    /// Seconds after which the show moves on by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<f64>,
    /// Whether a click moves on as well.
    #[serde(default = "yes")]
    pub click: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Appear,
    Fade,
    Fly,
    Wipe,
    Zoom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    Click,
    With,
    After,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub shape: String,
    /// One line of the object's text, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraph: Option<u32>,
    pub effect: Effect,
    /// The object leaves instead of arriving.
    #[serde(default, skip_serializing_if = "is_false")]
    pub out: bool,
    #[serde(default = "on_click")]
    pub start: Start,
    #[serde(default = "half")]
    pub seconds: f64,
    #[serde(default)]
    pub delay: f64,
    /// The side it comes from or goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Side>,
}
fn half() -> f64 {
    0.5
}
fn on_click() -> Start {
    Start::Click
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paragraph {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<ListRef>,
    /// Left indent in points, beyond what the style and list give.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<f64>,
    /// Line spacing as a multiple of single.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<f64>,
    #[serde(skip_serializing_if = "is_false")]
    pub page_break: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inlines: Vec<Inline>,
    /// Shorthand for a paragraph of plain text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListRef {
    /// A list already in the document, or `bullet` or `number` to start one.
    pub num: String,
    #[serde(default)]
    pub level: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: String,
        #[serde(flatten)]
        marks: Marks,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tracked: Option<Tracked>,
    },
    /// Something inside a paragraph that TALO shows but does not take apart, such as an image, a
    /// footnote mark or an equation.
    Object {
        id: String,
        kind: String,
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        src: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
    },
    /// A number linked to a spreadsheet cell.
    Figure {
        id: String,
        text: String,
        #[serde(flatten)]
        marks: Marks,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tracked {
    pub kind: String,
    pub author: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableAction {
    InsertRow,
    DeleteRow,
    InsertColumn,
    DeleteColumn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Rows,
    Columns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineAction {
    Insert,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellInput {
    pub cell: String,
    /// What was in the cell when the edit was written, exactly as it would be typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// What to type into the cell. Formulas start with `=`. Empty clears the cell.
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CellFormat {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// `RRGGBB`, or empty to go back to automatic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// An Excel number format such as `#,##0.00`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// `all`, `outside`, `top`, `bottom` or `none`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    /// Drop all formatting before applying the rest.
    #[serde(skip_serializing_if = "is_false")]
    pub clear: bool,
}

/// Colours cells by what is in them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorRule {
    pub when: When,
    /// What to compare with: numbers, text, or a formula starting with `=`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    /// Two or three for a scale, one for bars.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Greater,
    Less,
    AtLeast,
    AtMost,
    Between,
    NotBetween,
    Equal,
    NotEqual,
    Contains,
    NotContains,
    Starts,
    Ends,
    Empty,
    Filled,
    Error,
    Duplicate,
    Unique,
    Top,
    Bottom,
    AboveAverage,
    BelowAverage,
    Formula,
    Scale,
    Bars,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyWhat {
    #[default]
    All,
    Values,
    Formats,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    Column,
    Bar,
    Line,
    Area,
    Pie,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SlideParagraph {
    /// Shorthand for a line of plain text that keeps the formatting already there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    pub level: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<bool>,
    /// With `bullet`: numbers instead of dots, or dots instead of numbers. Left out, either will do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub numbered: Option<bool>,
    pub runs: Vec<SlideRun>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SlideRun {
    pub text: String,
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The linked figure this run shows, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub figure: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShapeStyle {
    /// `RRGGBB`, or `none`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
    /// `top`, `middle` or `bottom`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Front,
    Forward,
    Backward,
    Back,
}

impl Op {
    fn sheet_mut(&mut self) -> Option<&mut String> {
        match self {
            Op::SetCells { sheet, .. }
            | Op::FormatCells { sheet, .. }
            | Op::EditLines { sheet, .. }
            | Op::SizeLines { sheet, .. }
            | Op::MergeCells { sheet, .. }
            | Op::Freeze { sheet, .. }
            | Op::RenameSheet { sheet, .. }
            | Op::DeleteSheet { sheet }
            | Op::MoveSheet { sheet, .. }
            | Op::SortRange { sheet, .. }
            | Op::AddChart { sheet, .. }
            | Op::MoveChart { sheet, .. }
            | Op::DeleteChart { sheet, .. }
            | Op::SetFilter { sheet, .. }
            | Op::FilterColumn { sheet, .. }
            | Op::SetList { sheet, .. }
            | Op::AddRule { sheet, .. }
            | Op::DeleteRules { sheet, .. }
            | Op::CopyCells { sheet, .. } => Some(sheet),
            _ => None,
        }
    }

    pub fn sheet(&self) -> Option<&str> {
        match self {
            Op::SetCells { sheet, .. }
            | Op::FormatCells { sheet, .. }
            | Op::EditLines { sheet, .. }
            | Op::SizeLines { sheet, .. }
            | Op::MergeCells { sheet, .. }
            | Op::Freeze { sheet, .. }
            | Op::RenameSheet { sheet, .. }
            | Op::DeleteSheet { sheet }
            | Op::MoveSheet { sheet, .. }
            | Op::SortRange { sheet, .. }
            | Op::AddChart { sheet, .. }
            | Op::MoveChart { sheet, .. }
            | Op::DeleteChart { sheet, .. }
            | Op::SetFilter { sheet, .. }
            | Op::FilterColumn { sheet, .. }
            | Op::SetList { sheet, .. }
            | Op::AddRule { sheet, .. }
            | Op::DeleteRules { sheet, .. }
            | Op::CopyCells { sheet, .. } => Some(sheet),
            _ => None,
        }
    }

    /// Follows a sheet to its new name.
    pub fn rename_sheet(&mut self, old: &str, new: &str) {
        if let Some(s) = self.sheet_mut().filter(|s| s.eq_ignore_ascii_case(old)) {
            *s = new.into();
        }
        match self {
            Op::CopyCells { to_sheet: Some(s), .. } if s.eq_ignore_ascii_case(old) => *s = new.into(),
            Op::SetCells { cells, .. } => cells.iter_mut().for_each(|c| {
                if let Some(f) = c.value.strip_prefix('=') {
                    c.value = format!("={}", refs::rename_sheet(f, old, new));
                }
                if let Some(f) = c.base.as_ref().and_then(|b| b.strip_prefix('=')) {
                    c.base = Some(format!("={}", refs::rename_sheet(f, old, new)));
                }
            }),
            Op::SetList { from: Some(f), .. } => *f = refs::rename_sheet(f, old, new),
            Op::AddRule { rule, .. } => {
                rule.values.iter_mut().filter(|v| v.starts_with('=')).for_each(|v| *v = refs::rename_sheet(v, old, new))
            }
            _ => {}
        }
    }

    /// Keeps a waiting edit pointed at the same cells after rows or columns moved on `sheet`.
    /// Returns false if the cells it was about are gone.
    pub fn shift(&mut self, sheet: &str, by: &Shift) -> bool {
        let here = self.sheet().is_some_and(|s| s.eq_ignore_ascii_case(sheet));
        let range = |r: &mut String| match Range::parse(r).and_then(|x| by.range(x)) {
            Some(x) => {
                *r = x.name();
                true
            }
            None => false,
        };
        let cell = |r: &mut String| match refs::parse_cell(r).and_then(|(a, b)| by.cell(a, b)) {
            Some((a, b)) => {
                *r = refs::cell_name(a, b);
                true
            }
            None => false,
        };
        if let Op::SetCells { sheet: home, cells } = self {
            let formula = |v: &mut String| {
                if let Some(f) = v.strip_prefix('=') {
                    *v = format!("={}", by.formula(f, home, sheet));
                }
            };
            cells.iter_mut().for_each(|c| {
                formula(&mut c.value);
                c.base.iter_mut().for_each(formula);
            });
        }
        if let Op::CopyCells { sheet: from_sheet, from, to_sheet, to, .. } = self {
            let to_here = to_sheet.as_ref().unwrap_or(from_sheet).eq_ignore_ascii_case(sheet);
            return (!here || range(from)) && (!to_here || range(to));
        }
        let home = self.sheet().unwrap_or_default().to_string();
        match self {
            Op::SetList { from: Some(f), .. } => *f = by.formula(f, &home, sheet),
            Op::AddRule { rule, .. } => {
                rule.values.iter_mut().filter(|v| v.starts_with('=')).for_each(|v| *v = by.formula(v, &home, sheet))
            }
            _ => {}
        }
        if !here {
            return true;
        }
        match self {
            Op::SetCells { cells, .. } => {
                cells.retain_mut(|c| cell(&mut c.cell));
                !cells.is_empty()
            }
            Op::FormatCells { range: r, .. }
            | Op::MergeCells { range: r, .. }
            | Op::SetFilter { range: Some(r), .. }
            | Op::SetList { range: r, .. }
            | Op::AddRule { range: r, .. }
            | Op::DeleteRules { range: Some(r), .. } => range(r),
            Op::FilterColumn { column, .. } if !by.rows => match refs::parse_col(column).and_then(|c| by.line(c)) {
                Some(c) => {
                    *column = refs::col_name(c);
                    true
                }
                None => false,
            },
            Op::SortRange { range: r, column, .. } => {
                let col = refs::parse_col(column).filter(|_| !by.rows);
                if let Some(c) = col {
                    match by.line(c) {
                        Some(c) => *column = refs::col_name(c),
                        None => return false,
                    }
                }
                range(r)
            }
            Op::AddChart { range: r, at, .. } => {
                cell(at);
                range(r)
            }
            Op::MoveChart { at, .. } => cell(at),
            Op::EditLines { axis, at, .. } if (*axis == Axis::Rows) == by.rows => match by.line(*at) {
                Some(n) => {
                    *at = n;
                    true
                }
                None => false,
            },
            Op::SizeLines { axis, from, to, .. } if (*axis == Axis::Rows) == by.rows => match by.span(*from, *to) {
                Some((a, z)) => {
                    (*from, *to) = (a, z);
                    true
                }
                None => false,
            },
            _ => true,
        }
    }

    /// The move this edit makes to the rows or columns of a sheet, if it makes one.
    pub fn moves(&self) -> Option<(&str, Shift)> {
        match self {
            Op::EditLines { sheet, axis, action, at, count } => {
                let n = *count as i64;
                Some((sheet, Shift { rows: *axis == Axis::Rows, at: *at, count: if *action == LineAction::Insert { n } else { -n } }))
            }
            _ => None,
        }
    }

    /// Whether this edit makes something that later edits can point at.
    pub fn creates(&self) -> bool {
        matches!(
            self,
            Op::InsertParagraph { .. }
                | Op::InsertTable { .. }
                | Op::InsertImage { .. }
                | Op::AddSheet { .. }
                | Op::RenameSheet { .. }
                | Op::AddShape { .. }
                | Op::AddPicture { .. }
                | Op::AddTable { .. }
                | Op::AddSlideChart { .. }
                | Op::DuplicateShape { .. }
                | Op::PasteShape { .. }
                | Op::AddSlide { .. }
                | Op::DuplicateSlide { .. }
        )
    }
}

/// One thing an edit would change, as shown to a reviewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// Address of the item: a block id, `Sheet!A1`, or `slide/shape`.
    pub target: String,
    /// Where it is, in words.
    pub place: String,
    pub before: String,
    pub after: String,
}

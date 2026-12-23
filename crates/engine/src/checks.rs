//! Looks for the mistakes people make in finished files: broken formulas, text that runs off a
//! slide, pictures without a description, headings that skip a level.

use crate::Result;
use crate::color::contrast;
use crate::docx::{Block, View};
use crate::ops::Inline;
use crate::pptx::{DeckView, Fill, ShapeView, TextBody};
use crate::refs;
use crate::xlsx::{Book, Value};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Issue {
    pub target: String,
    pub place: String,
    /// `error` for things that are wrong, `advice` for things worth a look.
    pub level: &'static str,
    pub message: String,
}

fn issue(level: &'static str, target: impl Into<String>, place: impl Into<String>, message: impl Into<String>) -> Issue {
    Issue { target: target.into(), place: place.into(), level, message: message.into() }
}

fn clip(t: &str) -> String {
    let t = t.trim();
    if t.chars().count() > 50 { format!("{}\u{2026}", t.chars().take(49).collect::<String>()) } else { t.into() }
}

pub fn document(view: &View) -> Vec<Issue> {
    let mut out = Vec::new();
    let outline: HashMap<&str, u8> = view.styles.iter().filter_map(|s| Some((s.id.as_str(), s.outline?))).collect();
    let mut last = 0u8;
    fn go(blocks: &[Block], outline: &HashMap<&str, u8>, last: &mut u8, out: &mut Vec<Issue>) {
        for b in blocks {
            match b {
                Block::Paragraph(p) => {
                    let text: String = p
                        .content
                        .inlines
                        .iter()
                        .map(|i| if let Inline::Text { text, .. } | Inline::Figure { text, .. } = i { text.as_str() } else { "" })
                        .collect();
                    if let Some(level) = p.content.style.as_deref().and_then(|s| outline.get(s)).map(|l| l + 1) {
                        if text.trim().is_empty() {
                            out.push(issue(
                                "advice",
                                &p.id,
                                "Empty heading",
                                "This heading has no text. It will show as a blank line in a table of contents.",
                            ));
                            continue;
                        }
                        if level > *last + 1 && *last > 0 {
                            out.push(issue("advice", &p.id, clip(&text), format!("This is a level {level} heading, but the one before it is level {last}. Screen readers and tables of contents expect level {}.", *last + 1)));
                        }
                        *last = level;
                    }
                    for i in &p.content.inlines {
                        if let Inline::Object { kind, alt, .. } = i
                            && kind == "image"
                            && alt.as_ref().is_none_or(|a| a.trim().is_empty())
                        {
                            out.push(issue("advice", &p.id, "Picture", "This picture has no description for people who can't see it."));
                        }
                    }
                    if p.tracked {
                        out.push(issue(
                            "advice",
                            &p.id,
                            clip(&text),
                            "There are tracked changes here that nobody has accepted or declined.",
                        ));
                    }
                }
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| go(&c.blocks, outline, &mut 0, out)),
                Block::Other { .. } => {}
            }
        }
    }
    go(&view.blocks, &outline, &mut last, &mut out);
    out
}

fn explain(error: &str) -> &'static str {
    match error {
        "#REF!" => "This formula points at a cell that was deleted.",
        "#DIV/0!" => "This formula divides by zero or by an empty cell.",
        "#NAME?" => "This formula uses a name or function that isn't recognised. Check the spelling.",
        "#VALUE!" => "This formula expects a number but found text.",
        "#N/A" => "This lookup didn't find a match.",
        "#NUM!" => "This formula's result is not a valid number.",
        "#CIRC!" => "This formula depends on its own result.",
        "#SPILL!" => "This formula needs more empty cells next to it.",
        _ => "This formula has an error.",
    }
}

pub fn workbook(book: &Book) -> Result<Vec<Issue>> {
    let mut out = Vec::new();
    for (s, tab) in book.tabs().iter().enumerate() {
        let cells = book.filled(s)?;
        let at = |r, c| format!("{}!{}", tab.name, refs::cell_name(r, c));
        let place = |r, c| format!("{} {}", tab.name, refs::cell_name(r, c));
        // Formulas as they would read in the first row, so that copies of one formula look alike.
        let mut shape: HashMap<(u32, u32), String> = HashMap::new();
        let mut numbers: HashMap<(u32, u32), bool> = HashMap::new();
        for (r, c, v, _, is_formula) in &cells {
            if *is_formula {
                let f = book.input(s, *r, *c)?;
                shape.insert((*r, *c), refs::relative(f.trim_start_matches('='), *r, *c));
            }
            numbers.insert((*r, *c), matches!(v, Value::Number(_)));
        }
        for (r, c, v, _, is_formula) in &cells {
            let (r, c) = (*r, *c);
            if let Value::Error(e) = v {
                out.push(issue("error", at(r, c), place(r, c), format!("{e}: {}", explain(e))));
                continue;
            }
            if let Value::Text(t) = v
                && !is_formula
                && t.trim().replace(',', "").parse::<f64>().is_ok()
                && [(r.wrapping_sub(1), c), (r + 1, c)].iter().any(|p| numbers.get(p) == Some(&true))
            {
                out.push(issue(
                    "error",
                    at(r, c),
                    place(r, c),
                    format!("\u{201c}{t}\u{201d} is stored as text, so sums skip it. Type it again as a number."),
                ));
            }
            for (a, b) in [((r.wrapping_sub(1), c), (r + 1, c)), ((r, c.wrapping_sub(1)), (r, c + 1))] {
                if let (Some(x), Some(y)) = (shape.get(&a), shape.get(&b))
                    && x == y
                    && shape.get(&(r, c)) != Some(x)
                {
                    if !is_formula && matches!(v, Value::Number(_)) {
                        out.push(issue(
                            "error",
                            at(r, c),
                            place(r, c),
                            "This is a typed number, but the cells on both sides use a formula. It won't change when they do.",
                        ));
                    } else if *is_formula {
                        out.push(issue("advice", at(r, c), place(r, c), "This formula differs from the matching ones on both sides."));
                    }
                    break;
                }
            }
        }
    }
    Ok(out)
}

/// A rough width of text in points. Good to about a tenth, which is enough to spot text that runs
/// over by a line.
fn width(t: &str, size: f64) -> f64 {
    t.chars()
        .map(|c| match c {
            'i' | 'l' | 'j' | '.' | ',' | '\'' | '|' | '!' | 'I' | ':' | ';' => 0.25,
            'f' | 't' | 'r' | ' ' | '(' | ')' | '-' => 0.33,
            'm' | 'w' | 'M' | 'W' => 0.8,
            c if c.is_uppercase() => 0.6,
            c if (c as u32) > 0x2e80 => 1.0,
            _ => 0.5,
        })
        .sum::<f64>()
        * size
}

fn text_height(t: &TextBody, box_width: f64) -> f64 {
    let room = (box_width - t.inset[0] - t.inset[2]).max(1.0);
    t.paragraphs
        .iter()
        .map(|p| {
            let size = p.runs.iter().filter_map(|r| r.size).fold(p.size, f64::max) * t.scale;
            let text: String = p.runs.iter().map(|r| r.text.as_str()).collect();
            let lines: f64 =
                text.split('\n').map(|l| if t.wrap { (width(l, size) / (room - p.margin).max(1.0)).ceil().max(1.0) } else { 1.0 }).sum();
            lines * size * 1.2 * p.line + p.before + p.after
        })
        .sum::<f64>()
        + t.inset[1]
        + t.inset[3]
}

fn is_filled(f: &Fill) -> bool {
    f.color.is_some() || f.gradient.is_some() || f.image.is_some()
}

pub fn deck(view: &DeckView) -> Vec<Issue> {
    let mut out = Vec::new();
    for (i, s) in view.slides.iter().enumerate() {
        let n = i + 1;
        let place = |x: &ShapeView| format!("Slide {n}, {}", x.name);
        let target = |x: &ShapeView| format!("{}/{}", s.id, x.id);
        let own: Vec<&ShapeView> = s.shapes.iter().filter(|x| !x.fixed).collect();
        let has_text =
            |x: &ShapeView| x.text.as_ref().is_some_and(|t| t.paragraphs.iter().any(|p| p.runs.iter().any(|r| !r.text.trim().is_empty())));
        if s.title.trim().is_empty() && !own.is_empty() {
            out.push(issue(
                "advice",
                &s.id,
                format!("Slide {n}"),
                "This slide has no title. Titles help people find their way, and screen readers read them first.",
            ));
        }
        for x in &own {
            if matches!(x.placeholder.as_deref(), Some("dt" | "ftr" | "sldNum")) {
                continue;
            }
            if x.x < -1.0 || x.y < -1.0 || x.x + x.w > view.width + 1.0 || x.y + x.h > view.height + 1.0 {
                out.push(issue("error", target(x), place(x), "Part of this is outside the slide, so it won't be shown."));
            }
            if x.kind == "picture" && x.alt.trim().is_empty() {
                out.push(issue("advice", target(x), place(x), "This picture has no description for people who can't see it."));
            }
            let Some(t) = x.text.as_ref().filter(|_| has_text(x)) else { continue };
            let need = text_height(t, x.w);
            if need > x.h * 1.08 + 2.0 && x.h > 0.0 {
                out.push(issue("error", target(x), place(x), "There is more text here than fits in the box."));
            }
            let runs = || t.paragraphs.iter().flat_map(|p| &p.runs).filter(|r| !r.text.trim().is_empty());
            if let Some(small) = runs().filter_map(|r| r.size).map(|v| v * t.scale).reduce(f64::min).filter(|v| *v < 11.5) {
                out.push(issue(
                    "advice",
                    target(x),
                    place(x),
                    format!("The text is {} points. People at the back of a room will struggle below 12.", (small * 10.0).round() / 10.0),
                ));
            }
            // What is behind the text: its own fill, else a filled shape under it, else the slide.
            let behind = own
                .iter()
                .take_while(|o| o.id != x.id)
                .filter(|o| {
                    is_filled(&o.fill)
                        && o.x <= x.x + 1.0
                        && o.y <= x.y + 1.0
                        && o.x + o.w >= x.x + x.w - 1.0
                        && o.y + o.h >= x.y + x.h - 1.0
                })
                .last();
            let fill = if is_filled(&x.fill) { &x.fill } else { behind.map_or(&s.background, |b| &b.fill) };
            if let Some(bg) = fill.color.as_ref().filter(|_| fill.alpha.is_none()) {
                let poor = runs().any(|r| {
                    let big = r.size.unwrap_or(18.0) * t.scale >= if r.bold { 14.0 } else { 18.0 };
                    r.color.as_ref().is_some_and(|c| contrast(c, bg) < if big { 3.0 } else { 4.5 })
                });
                if poor {
                    out.push(issue("advice", target(x), place(x), "The text and its background are too close in colour to read easily."));
                }
            }
        }
        for (a, x) in own.iter().enumerate().filter(|(_, x)| has_text(x) && x.rotation == 0.0) {
            for y in own
                .iter()
                .skip(a + 1)
                .filter(|y| (has_text(y) || matches!(y.kind.as_str(), "picture" | "table" | "chart")) && y.rotation == 0.0)
            {
                // Compare where the text actually sits, not the empty part of a tall box.
                let used = |v: &ShapeView| {
                    let h = v.text.as_ref().map_or(v.h, |t| text_height(t, v.w).min(v.h));
                    let top = match v.text.as_ref().map(|t| t.anchor.as_str()) {
                        Some("middle") => v.y + (v.h - h) / 2.0,
                        Some("bottom") => v.y + v.h - h,
                        _ => v.y,
                    };
                    (v.x, top, v.x + v.w, top + h)
                };
                let (p, q) = (used(x), used(y));
                let (w, h) = (p.2.min(q.2) - p.0.max(q.0), p.3.min(q.3) - p.1.max(q.1));
                let inside = x.x >= y.x && x.y >= y.y && x.x + x.w <= y.x + y.w && x.y + x.h <= y.y + y.h
                    || y.x >= x.x && y.y >= x.y && y.x + y.w <= x.x + x.w && y.y + y.h <= x.y + x.h;
                if w > 6.0 && h > 6.0 && !(inside && is_filled(&x.fill)) {
                    out.push(issue("error", target(y), place(y), format!("This overlaps \u{201c}{}\u{201d}.", x.name)));
                }
            }
        }
    }
    out
}

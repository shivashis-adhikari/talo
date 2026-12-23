//! One way in for all three kinds of file.

use crate::checks::{self, Issue};
use crate::docx::{self, Document, FindObject, TextBlock};
use crate::error::{Result, invalid};
use crate::ops::{Change, Op};
use crate::package::{Kind, Package};
use crate::pptx::{self, Deck};
use crate::xlsx::{self, Book};

pub enum File {
    Document(Box<Document>),
    Workbook(Box<Book>),
    Deck(Box<Deck>),
}

/// Makes a file ready for use the first time it comes in: checks that it can be read, and gives
/// every item the address that edits and links need.
pub fn prepare(pkg: Package) -> Result<Package> {
    match pkg.kind()? {
        Kind::Docx => docx::prepare(pkg),
        Kind::Xlsx => xlsx::prepare(pkg),
        Kind::Pptx => pptx::prepare(pkg),
    }
}

pub fn blank(kind: Kind) -> Result<Package> {
    prepare(match kind {
        Kind::Docx => docx::blank()?,
        Kind::Xlsx => xlsx::blank()?,
        Kind::Pptx => pptx::blank()?,
    })
}

impl File {
    pub fn open(pkg: Package) -> Result<File> {
        Ok(match pkg.kind()? {
            Kind::Docx => File::Document(Box::new(Document::open(pkg)?)),
            Kind::Xlsx => File::Workbook(Box::new(Book::open(pkg)?)),
            Kind::Pptx => File::Deck(Box::new(Deck::open(pkg)?)),
        })
    }

    pub fn apply(&mut self, op: &Op, older: FindObject) -> Result<Vec<Change>> {
        match self {
            File::Document(d) => d.apply(op, older),
            File::Workbook(b) => b.apply(op),
            File::Deck(d) => d.apply(op),
        }
    }

    pub fn finish(self) -> Result<Package> {
        match self {
            File::Document(d) => Ok(d.finish()),
            File::Workbook(b) => b.finish(),
            File::Deck(d) => d.finish(),
        }
    }

    /// The file as it is now. The file stays open.
    pub fn package(&mut self) -> Result<Package> {
        match self {
            File::Document(d) => Ok(d.package()),
            File::Workbook(b) => b.package(),
            File::Deck(d) => Ok(d.package()),
        }
    }

    /// Notes what an edit was written against, so that it can be refused if that has changed by the
    /// time it is applied.
    pub fn pin(&self, op: &mut Op) -> Result<()> {
        let hash = |block: &str| match self {
            File::Document(d) => d.block(block).and_then(|b| match b {
                docx::Block::Paragraph(p) => Some(p.hash),
                docx::Block::Table(t) => Some(t.hash),
                docx::Block::Other { .. } => None,
            }),
            File::Deck(d) => d.hash(block),
            File::Workbook(_) => None,
        };
        match op {
            Op::ReplaceParagraph { block, base, .. }
            | Op::SetText { block, base, .. }
            | Op::DeleteBlock { block, base }
            | Op::EditTable { block, base, .. }
                if base.is_none() =>
            {
                *base = hash(block)
            }
            Op::SetShapeText { slide, shape, base, .. } | Op::DeleteShape { slide, shape, base } if base.is_none() => {
                *base = hash(&format!("{slide}/{shape}"))
            }
            Op::SetCells { sheet, cells } => {
                let b = self.workbook()?;
                let i = b.sheet_index(sheet)?;
                for c in cells.iter_mut().filter(|c| c.base.is_none()) {
                    let (r, col) = crate::refs::parse_cell(&c.cell)
                        .ok_or_else(|| invalid(format!("\u{201c}{}\u{201d} is not a cell address", c.cell)))?;
                    c.base = Some(b.input(i, r, col)?);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// An edit that turns part of a text into a linked figure. Positions count characters.
    pub fn link_op(&self, target: &str, from: usize, len: usize, figure: &str, text: &str) -> Result<Op> {
        match self {
            File::Document(d) => d.link_op(target, from, len, figure, text),
            File::Deck(d) => d.link_op(target, from, len, figure, text),
            File::Workbook(_) => Err(invalid("Numbers in a spreadsheet are linked with a formula")),
        }
    }

    /// Gives linked figures new ids, for a copy of a file.
    pub fn rename_figures(&mut self, ids: &std::collections::HashMap<String, String>) -> Result<()> {
        match self {
            File::Document(d) => d.rename_figures(ids),
            File::Deck(d) => d.rename_figures(ids),
            File::Workbook(_) => {}
        }
        Ok(())
    }

    /// The source of an embedded object, for undoing its deletion.
    pub fn object_xml(&self, id: &str) -> Option<String> {
        match self {
            File::Document(d) => d.object_xml(id),
            _ => None,
        }
    }

    /// Text with addresses, for search and for reading aloud to an assistant.
    pub fn text(&self) -> Result<Vec<TextBlock>> {
        Ok(match self {
            File::Document(d) => d.text(),
            File::Deck(d) => d.text(),
            File::Workbook(b) => {
                let mut out = Vec::new();
                for (i, t) in b.tabs().iter().enumerate() {
                    for (r, c, _, text, _) in b.filled(i)? {
                        if !text.is_empty() {
                            let cell = crate::refs::cell_name(r, c);
                            out.push(TextBlock {
                                id: format!("{}!{cell}", t.name),
                                hash: String::new(),
                                style: String::new(),
                                place: format!("{} {cell}", t.name),
                                text,
                                heading: None,
                                locked: None,
                            });
                        }
                    }
                }
                out
            }
        })
    }

    /// Linked figures: figure, where it is shown, and the text shown.
    pub fn figures(&self) -> Vec<(String, String, String)> {
        match self {
            File::Document(d) => d.figures(),
            File::Deck(d) => d.figures(),
            File::Workbook(_) => Vec::new(),
        }
    }

    pub fn check(&self) -> Result<Vec<Issue>> {
        match self {
            File::Document(d) => Ok(checks::document(&d.view())),
            File::Workbook(b) => checks::workbook(b),
            File::Deck(d) => Ok(checks::deck(&d.view())),
        }
    }

    pub fn workbook(&self) -> Result<&Book> {
        match self {
            File::Workbook(b) => Ok(b),
            _ => Err(invalid("That file is not a spreadsheet")),
        }
    }
}

/// What differs between two versions of a file, in words.
pub fn diff(old: &File, new: &File) -> Result<Vec<Change>> {
    let mut out = Vec::new();
    if let (File::Workbook(a), File::Workbook(b)) = (old, new) {
        let cells = |b: &Book| -> Result<indexmap::IndexMap<(String, u32, u32), String>> {
            let mut out = indexmap::IndexMap::new();
            for (i, t) in b.tabs().iter().enumerate() {
                for (r, c, ..) in b.filled(i)? {
                    out.insert((t.name.clone(), r, c), b.input(i, r, c)?);
                }
            }
            Ok(out)
        };
        let (a, b) = (cells(a)?, cells(b)?);
        let mut push = |(s, r, c): &(String, u32, u32), before: &str, after: &str| {
            if before != after {
                let cell = crate::refs::cell_name(*r, *c);
                out.push(Change {
                    target: format!("{s}!{cell}"),
                    place: format!("{s} {cell}"),
                    before: before.into(),
                    after: after.into(),
                });
            }
        };
        b.iter().for_each(|(k, v)| push(k, a.get(k).map_or("", String::as_str), v));
        a.iter().filter(|(k, _)| !b.contains_key(*k)).for_each(|(k, v)| push(k, v, ""));
        return Ok(out);
    }
    let (a, b) = (old.text()?, new.text()?);
    let index = |v: &[TextBlock]| v.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect::<std::collections::HashMap<_, _>>();
    let (ia, ib) = (index(&a), index(&b));
    for t in &b {
        let before = ia.get(&t.id).map(|i| &a[*i]);
        let text = before.map_or("", |x| x.text.as_str());
        if text != t.text {
            out.push(Change { target: t.id.clone(), place: t.place.clone(), before: text.into(), after: t.text.clone() });
        } else if before.is_some_and(|x| x.hash != t.hash) {
            out.push(Change { target: t.id.clone(), place: t.place.clone(), before: t.text.clone(), after: t.text.clone() });
        }
    }
    out.extend(a.iter().filter(|t| !ib.contains_key(&t.id) && !t.text.is_empty()).map(|t| Change {
        target: t.id.clone(),
        place: t.place.clone(),
        before: t.text.clone(),
        after: String::new(),
    }));
    Ok(out)
}

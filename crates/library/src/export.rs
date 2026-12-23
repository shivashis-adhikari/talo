//! Saving a file as something simpler: plain text, Markdown or CSV.

use crate::error::{Fail, Result};
use std::collections::HashMap;
use talo_engine::docx::{Block, View};
use talo_engine::ops::Inline;
use talo_engine::{File, Kind};

fn inline(i: &Inline, md: bool, heading: bool) -> String {
    let (text, marks) = match i {
        Inline::Text { tracked: Some(t), .. } if t.kind == "delete" => return String::new(),
        Inline::Text { text, marks, .. } | Inline::Figure { text, marks, .. } => (text, marks),
        Inline::Object { text, alt, kind, .. } => {
            return if kind == "image" {
                format!("[{}]", alt.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| "Picture".into()))
            } else {
                text.clone()
            };
        }
    };
    if !md || text.trim().is_empty() {
        return text.clone();
    }
    let core = text.trim();
    let mut out = core.replace('\\', "\\\\").replace('*', "\\*").replace('_', "\\_").replace('[', "\\[");
    if marks.bold && !heading {
        out = format!("**{out}**");
    }
    if marks.italic {
        out = format!("*{out}*");
    }
    if let Some(l) = marks.link.as_ref().filter(|l| !l.starts_with('#')) {
        out = format!("[{out}]({l})");
    }
    text.replacen(core, &out, 1)
}

fn document(v: &View, md: bool) -> String {
    let level: HashMap<&str, u8> = v.styles.iter().filter_map(|s| Some((s.id.as_str(), s.outline?))).collect();
    let mut counts: HashMap<(String, u8), u32> = HashMap::new();
    let mut out = String::new();
    let is_title = |b: &Block| matches!(b, Block::Paragraph(p) if p.content.style.as_deref() == Some("Title"));
    let titled = v.blocks.iter().any(is_title);
    let line = |b: &Block, counts: &mut HashMap<(String, u8), u32>, head: bool| -> String {
        let Block::Paragraph(p) = b else { return String::new() };
        let depth = if is_title(b) {
            Some(1)
        } else {
            p.content.style.as_deref().and_then(|s| level.get(s)).map(|l| (*l as usize + 1 + titled as usize).min(6))
        };
        let text: String = p.content.inlines.iter().map(|i| inline(i, md, head || depth.is_some())).collect();
        if let Some(d) = depth.filter(|_| md && !text.trim().is_empty()) {
            return format!("{} {}", "#".repeat(d), text.trim());
        }
        if let Some(l) = &p.content.list {
            let format = v.lists.get(&l.num).and_then(|x| x.get(l.level as usize)).map_or("bullet", |x| x.format.as_str());
            counts.retain(|k, _| k.0 != l.num || k.1 <= l.level);
            let n = counts.entry((l.num.clone(), l.level)).or_insert(0);
            *n += 1;
            let mark = if format == "bullet" { "-".to_string() } else { format!("{n}.") };
            return format!("{}{mark} {text}", "   ".repeat(l.level as usize));
        }
        text
    };
    let mut in_list = false;
    for b in &v.blocks {
        match b {
            Block::Paragraph(p) => {
                let list = p.content.list.is_some();
                let text = line(b, &mut counts, false);
                // Markdown separates paragraphs with an empty line, so empty ones mean nothing.
                if md && text.trim().is_empty() {
                    continue;
                }
                if md && !out.is_empty() && !(list && in_list) {
                    out.push('\n');
                }
                in_list = list;
                out.push_str(text.trim_end());
                out.push('\n');
            }
            Block::Table(t) => {
                in_list = false;
                if md {
                    out.push('\n');
                }
                for (i, r) in t.rows.iter().enumerate() {
                    let cells: Vec<String> = r
                        .cells
                        .iter()
                        .map(|c| c.blocks.iter().map(|b| line(b, &mut counts, i == 0)).collect::<Vec<_>>().join(" ").replace('|', "\\|"))
                        .collect();
                    out.push_str(&if md { format!("| {} |\n", cells.join(" | ")) } else { format!("{}\n", cells.join("\t")) });
                    if md && i == 0 {
                        out.push_str(&format!("|{}\n", " --- |".repeat(cells.len())));
                    }
                }
            }
            Block::Other { .. } => {}
        }
    }
    out
}

fn csv(file: &File, sheet: usize) -> Result<String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for (r, c, _, text, _) in file.workbook()?.filled(sheet)? {
        let (r, c) = (r as usize, c as usize);
        // One stray cell at the bottom of the sheet must not turn into millions of empty lines.
        if r > 200_000 || c > 2_000 {
            return Err(Fail::invalid("This sheet is too large to save as CSV."));
        }
        if rows.len() < r {
            rows.resize(r, vec![]);
        }
        let row = &mut rows[r - 1];
        if row.len() < c {
            row.resize(c, String::new());
        }
        row[c - 1] = text.trim().to_string();
    }
    let quote = |t: &String| {
        // A leading sign would run as a formula when the file is opened in a spreadsheet.
        let t = if t.starts_with(['=', '@', '\t']) || (t.starts_with(['+', '-']) && t.replace([',', '%', '$'], "").parse::<f64>().is_err())
        {
            format!("'{t}")
        } else {
            t.clone()
        };
        if t.contains([',', '"', '\n', '\r']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t }
    };
    Ok(rows.iter().map(|r| r.iter().map(quote).collect::<Vec<_>>().join(",") + "\r\n").collect())
}

pub fn save_as(file: &File, format: &str, sheet: usize) -> Result<String> {
    match (file, format) {
        (File::Document(d), "md") => Ok(document(&d.view(), true)),
        (File::Document(d), "txt") => Ok(document(&d.view(), false)),
        (File::Workbook(_), "csv") => csv(file, sheet),
        (File::Deck(d), "txt") => {
            let mut out = String::new();
            for (i, s) in d.view().slides.iter().enumerate() {
                out.push_str(&format!("Slide {}\n", i + 1));
                for t in d.text().iter().filter(|t| t.id.split('/').next() == Some(&s.id)) {
                    out.push_str(&format!("{}{}\n", if t.id.ends_with("/notes") { "Notes: " } else { "" }, t.text));
                }
                out.push('\n');
            }
            Ok(out)
        }
        _ => Err(Fail::invalid("That format isn't available for this file.")),
    }
}

/// Files that are not Office files but can become one.
pub fn import(name: &str, bytes: &[u8]) -> Result<talo_engine::Package> {
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        "csv" | "tsv" => Ok(talo_engine::prepare(talo_engine::xlsx::from_csv(text(bytes)?)?)?),
        "txt" => {
            let lines: Vec<_> = text(bytes)?
                .lines()
                .take(20_000)
                .map(|l| serde_json::json!({"op": "insert_paragraph", "paragraph": {"text": l}}))
                .collect();
            crate::templates::apply(talo_engine::blank(Kind::Docx)?, &serde_json::from_value::<Vec<_>>(lines.into())?)
        }
        "doc" | "xls" | "ppt" => Err(Fail::invalid(format!(
            "\u{201c}{name}\u{201d} is in the older .{ending} format. Open it in the program that made it, save it as .{ending}x, and open that file."
        ))),
        "docx" | "docm" | "xlsx" | "xlsm" | "pptx" | "pptm" => Ok(talo_engine::prepare(talo_engine::Package::read(bytes)?)?),
        _ => Err(Fail::invalid(format!(
            "TALO can't open \u{201c}{name}\u{201d}. It opens Word, Excel and PowerPoint files (.docx, .xlsx and .pptx), CSV and plain text."
        ))),
    }
}

fn text(bytes: &[u8]) -> Result<&str> {
    let t = std::str::from_utf8(bytes)
        .map_err(|_| Fail::invalid("This text file uses an encoding TALO can't read. Save it as UTF-8 and try again."))?;
    Ok(t.strip_prefix('\u{feff}').unwrap_or(t))
}

//! Word tracked changes: writing the difference between two versions, and settling changes that are
//! already in a file.

use crate::docx::{Document, PPR, Piece, Unit, para_id, plain, runs, table_id};
use crate::error::{Error, Result};
use crate::package::Package;
use crate::xml::{El, Node};
use similar::{Algorithm, DiffOp, capture_diff_slices};

struct Pen<'a> {
    author: &'a str,
    date: &'a str,
    next: u32,
    old: &'a Document,
    new: &'a Document,
}

/// The newer version of a document, with everything that differs from the older one as tracked
/// changes. Word shows them like any other reviewer's.
pub fn redline(old: &Package, new: &Package, author: &str, date: &str) -> Result<Package> {
    let (old, new) = (Document::open(old.clone())?, Document::open(new.clone())?);
    let mut body = new.doc.root.child("w:body").cloned().unwrap_or_else(|| El::new("w:body"));
    let empty = El::new("w:body");
    let mut pen = Pen { author, date, next: 900_000, old: &old, new: &new };
    pen.container(old.doc.root.child("w:body").unwrap_or(&empty), &mut body);
    let mut out = new.doc.clone();
    if let Some(b) = out.root.child_mut("w:body") {
        *b = body;
    }
    let mut pkg = new.pkg.clone();
    pkg.set(&new.part, out.to_bytes());
    Ok(pkg)
}

fn key(n: &Node) -> Option<String> {
    let e = n.el()?;
    match e.name.as_str() {
        "w:p" => Some(para_id(e).to_string()),
        "w:tbl" => Some(table_id(e)),
        "w:sdt" => Some(format!("s{}", e.find("w:p").map(para_id).unwrap_or_default())),
        _ => None,
    }
}

impl Pen<'_> {
    fn mark(&mut self, name: &str) -> El {
        self.next += 1;
        El::new(name).with("w:id", self.next).with("w:author", self.author).with("w:date", self.date)
    }

    fn container(&mut self, old: &El, new: &mut El) {
        let (o, n): (Vec<_>, Vec<_>) =
            (old.children.iter().filter(|c| key(c).is_some()).collect(), new.children.iter().filter(|c| key(c).is_some()).collect());
        let (ok, nk): (Vec<_>, Vec<_>) = (o.iter().filter_map(|c| key(c)).collect(), n.iter().filter_map(|c| key(c)).collect());
        let old_nodes: Vec<Node> = o.into_iter().cloned().collect();
        let diff = capture_diff_slices(Algorithm::Myers, &ok, &nk);
        let mut out = Vec::new();
        let mut rest = std::mem::take(&mut new.children).into_iter().peekable();
        for d in diff {
            let (or, nr) = (d.old_range(), d.new_range());
            if !matches!(d, DiffOp::Equal { .. }) {
                for i in or.clone() {
                    if let Some(gone) = old_nodes[i].el().filter(|e| e.name != "w:sdt") {
                        out.push(self.whole(gone, false).into());
                    }
                }
            }
            for k in 0..nr.len() {
                while rest.peek().is_some_and(|c| key(c).is_none()) {
                    out.extend(rest.next());
                }
                let Some(Node::El(mut el)) = rest.next() else { continue };
                match &d {
                    DiffOp::Equal { .. } => {
                        if let Some(before) = old_nodes[or.start + k].el().filter(|b| b.xml() != el.xml()) {
                            match el.name.as_str() {
                                "w:p" => el = self.paragraph(before, &el),
                                "w:tbl" => self.table(before, &mut el),
                                _ => {
                                    if let (Some(b), Some(a)) = (before.child("w:sdtContent"), el.child_mut("w:sdtContent")) {
                                        self.container(b, a);
                                    }
                                }
                            }
                        }
                        out.push(el.into());
                    }
                    _ => out.push(self.whole(&el, true).into()),
                }
            }
        }
        out.extend(rest);
        new.children = out;
    }

    /// Marks a paragraph or table as entirely added or entirely removed.
    fn whole(&mut self, el: &El, added: bool) -> El {
        let mut el = el.clone();
        match el.name.as_str() {
            "w:p" => {
                let doc = if added { self.new } else { self.old };
                let (units, locked) = doc.units(&el);
                if locked.is_none() {
                    let ppr = el.child("w:pPr").cloned();
                    el.children = ppr.into_iter().map(Node::from).collect();
                    let mark = self.wrap(&units, added);
                    el.children.extend(mark);
                }
                let mark = self.mark(if added { "w:ins" } else { "w:del" });
                el.ensure("w:pPr", &["w:pPr", "w:r", "w:ins", "w:del"]).ensure("w:rPr", PPR).children.insert(0, mark.into());
                if let Some(i) = el.children.iter().position(|c| c.el().is_some_and(|e| e.name == "w:pPr")) {
                    let ppr = el.children.remove(i);
                    el.children.insert(0, ppr);
                }
            }
            "w:tbl" => {
                for tr in el.els_mut().filter(|e| e.name == "w:tr") {
                    *tr = self.row(tr, added);
                }
            }
            _ => {}
        }
        el
    }

    fn row(&mut self, tr: &El, added: bool) -> El {
        let mut tr = tr.clone();
        for tc in tr.els_mut().filter(|e| e.name == "w:tc") {
            for p in tc.els_mut().filter(|e| e.name == "w:p") {
                *p = self.whole(p, added);
            }
        }
        let mark = self.mark(if added { "w:ins" } else { "w:del" });
        if tr.child("w:trPr").is_none() {
            let at = tr.children.iter().position(|c| c.el().is_some_and(|e| e.name == "w:tc")).unwrap_or(0);
            tr.children.insert(at, El::new("w:trPr").into());
        }
        if let Some(p) = tr.child_mut("w:trPr") {
            p.children.push(mark.into());
        }
        tr
    }

    fn table(&mut self, old: &El, new: &mut El) {
        let first = |tr: &El| tr.find("w:p").map(para_id).unwrap_or_default().to_string();
        let old_rows: Vec<&El> = old.named("w:tr").collect();
        let mut out = Vec::new();
        let mut done = 0;
        for node in std::mem::take(&mut new.children) {
            let Node::El(mut tr) = node else {
                out.push(node);
                continue;
            };
            if tr.name != "w:tr" {
                out.push(tr.into());
                continue;
            }
            match old_rows.iter().skip(done).position(|o| first(o) == first(&tr)) {
                Some(skip) => {
                    for gone in &old_rows[done..done + skip] {
                        out.push(self.row(gone, false).into());
                    }
                    let before = old_rows[done + skip];
                    done += skip + 1;
                    let cells: Vec<&El> = before.named("w:tc").collect();
                    // Word cannot track a changed number of columns, so those rows are left as they are.
                    if cells.len() == tr.named("w:tc").count() {
                        for (b, a) in cells.into_iter().zip(tr.els_mut().filter(|e| e.name == "w:tc")) {
                            self.container(b, a);
                        }
                    }
                    out.push(tr.into());
                }
                None => out.push(self.row(&tr, true).into()),
            }
        }
        for gone in &old_rows[done..] {
            out.push(self.row(gone, false).into());
        }
        new.children = out;
    }

    fn wrap(&mut self, units: &[Unit], added: bool) -> Vec<Node> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < units.len() {
            // Bookmarks stay outside; so do hyperlinks, which hold the change rather than sit in it.
            if matches!(units[i].piece, Piece::Marker(_)) {
                out.extend(runs(&units[i..=i]).into_iter().filter(|_| added));
                i += 1;
                continue;
            }
            let wrap = units[i].wrap.clone();
            let end = units[i..].iter().position(|u| matches!(u.piece, Piece::Marker(_)) || u.wrap != wrap).map_or(units.len(), |n| i + n);
            let mut inner: Vec<Unit> = units[i..end].to_vec();
            inner.iter_mut().for_each(|u| u.wrap = None);
            let mut nodes = runs(&inner);
            if !added {
                nodes.iter_mut().filter_map(Node::el_mut).for_each(|r| {
                    r.walk_mut(&mut |e| match e.name.as_str() {
                        "w:t" => e.name = "w:delText".into(),
                        "w:instrText" => e.name = "w:delInstrText".into(),
                        _ => {}
                    })
                });
                nodes.iter_mut().filter_map(Node::el_mut).for_each(retag);
            }
            let mut mark = self.mark(if added { "w:ins" } else { "w:del" });
            mark.children = nodes;
            match wrap {
                Some(w) => {
                    let mut el = (*w).clone();
                    el.children = vec![mark.into()];
                    out.push(el.into());
                }
                None => out.push(mark.into()),
            }
            i = end;
        }
        out
    }

    fn paragraph(&mut self, old: &El, new: &El) -> El {
        let ((ou, ol), (nu, nl)) = (self.old.units(old), self.new.units(new));
        if ol.is_some() || nl.is_some() {
            return new.clone();
        }
        let mut out = new.clone();
        out.children = new.child("w:pPr").cloned().into_iter().map(Node::from).collect();
        let strip = |p: Option<&El>| {
            let mut p = p.cloned().unwrap_or_else(|| El::new("w:pPr"));
            ["w:rPr", "w:sectPr", "w:pPrChange"].iter().for_each(|n| p.remove(n));
            p
        };
        let (op, np) = (strip(old.child("w:pPr")), strip(new.child("w:pPr")));
        if op.children != np.children {
            let mut before = El::new("w:pPr");
            before.children = op.children;
            let change = self.mark("w:pPrChange").child_of(before);
            if out.child("w:pPr").is_none() {
                out.children.insert(0, El::new("w:pPr").into());
            }
            if let Some(p) = out.child_mut("w:pPr") {
                p.place(change, PPR);
            }
        }
        // Compare word by word: people read changed words, not changed letters.
        let (ow, nw) = (words(&ou), words(&nu));
        let texts = |w: &[std::ops::Range<usize>], u: &[Unit]| w.iter().map(|r| word_key(&u[r.clone()])).collect::<Vec<_>>();
        for d in capture_diff_slices(Algorithm::Myers, &texts(&ow, &ou), &texts(&nw, &nu)) {
            let (or, nr) = (d.old_range(), d.new_range());
            if let DiffOp::Equal { .. } = d {
                for (a, b) in or.zip(nr) {
                    let (before, after) = (&ou[ow[a].clone()], &nu[nw[b].clone()]);
                    let changed = before.iter().zip(after).any(|(x, y)| x.rpr != y.rpr);
                    let mut kept = after.to_vec();
                    if changed {
                        for (x, y) in before.iter().zip(kept.iter_mut()) {
                            if x.rpr != y.rpr && matches!(y.piece, Piece::Char(_)) {
                                let mut old_rpr = El::new("w:rPr");
                                old_rpr.children = x.rpr.as_ref().map(|r| r.children.clone()).unwrap_or_default();
                                let mut rpr = y.rpr.as_deref().cloned().unwrap_or_else(|| El::new("w:rPr"));
                                // Runs are joined by equal formatting, so the mark must be the same for each letter.
                                let mark = El::new("w:rPrChange")
                                    .with("w:id", self.next)
                                    .with("w:author", self.author)
                                    .with("w:date", self.date)
                                    .child_of(old_rpr);
                                rpr.children.push(mark.into());
                                y.rpr = Some(std::rc::Rc::new(rpr));
                            }
                        }
                        self.next += 1;
                    }
                    out.children.extend(runs(&kept));
                }
            } else {
                if !or.is_empty() {
                    let gone = self.wrap(&ou[ow[or.start].start..ow[or.end - 1].end], false);
                    out.children.extend(gone);
                }
                if !nr.is_empty() {
                    let came = self.wrap(&nu[nw[nr.start].start..nw[nr.end - 1].end], true);
                    out.children.extend(came);
                }
            }
        }
        out
    }
}

/// `walk_mut` renames without touching the stored source of a tag; this forces it to be rewritten.
fn retag(el: &mut El) {
    el.walk_mut(&mut |e| {
        if matches!(e.name.as_str(), "w:delText" | "w:delInstrText") {
            let name = e.name.clone();
            let children = std::mem::take(&mut e.children);
            *e = El::new(&name).with("xml:space", "preserve");
            e.children = children;
        }
    });
}

fn words(units: &[Unit]) -> Vec<std::ops::Range<usize>> {
    let class = |u: &Unit| match &u.piece {
        Piece::Char(c) if c.is_alphanumeric() || matches!(c, '.' | ',' | '\'' | '’' | '%' | '$' | '€' | '£') => 1,
        Piece::Char(c) if c.is_whitespace() => 2,
        Piece::Char(_) => 3,
        _ => 4,
    };
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, u) in units.iter().enumerate() {
        match out.last_mut() {
            Some(r) if class(u) < 3 && class(&units[i - 1]) == class(u) => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

fn word_key(units: &[Unit]) -> String {
    match &units[0].piece {
        Piece::Object { id, .. } => format!("\u{1}{id}"),
        Piece::Figure { id, text, .. } => format!("\u{2}{id}{text}"),
        Piece::Marker(el) => format!("\u{3}{}", el.xml()),
        Piece::Char(_) => plain(units),
    }
}

/// Accepts or declines every tracked change in one paragraph. Returns true when nothing of the
/// paragraph is left.
pub(crate) fn resolve(p: &mut El, accept: bool) -> Result<bool> {
    let (keep, drop): (&[&str], &[&str]) =
        if accept { (&["w:ins", "w:moveTo"], &["w:del", "w:moveFrom"]) } else { (&["w:del", "w:moveFrom"], &["w:ins", "w:moveTo"]) };
    let mark = p
        .path(&["w:pPr", "w:rPr"])
        .map(|m| (keep.iter().any(|k| m.child(k).is_some()), drop.iter().any(|d| m.child(d).is_some())))
        .unwrap_or_default();
    settle(p, keep, drop, accept);
    let empty = !p.els().any(|e| e.name != "w:pPr");
    if mark.1 && !empty {
        return Err(Error::Unsupported("This change joins two paragraphs. Settle it in Word.".into()));
    }
    Ok(mark.1 && empty)
}

fn settle(el: &mut El, keep: &[&str], drop: &[&str], accept: bool) {
    let mut out = Vec::new();
    for node in std::mem::take(&mut el.children) {
        let Node::El(mut e) = node else {
            out.push(node);
            continue;
        };
        let name = e.name.as_str();
        if drop.contains(&name) {
            continue;
        }
        if keep.contains(&name) {
            settle(&mut e, keep, drop, accept);
            out.append(&mut e.children);
            continue;
        }
        if matches!(name, "w:rPrChange" | "w:pPrChange") {
            if !accept {
                // Put back the formatting recorded in the change.
                let before = e.els().next().map(|b| b.children.clone()).unwrap_or_default();
                let mark = if name == "w:pPrChange" {
                    out.iter().find(|n: &&Node| n.el().is_some_and(|x| x.name == "w:rPr")).cloned()
                } else {
                    None
                };
                out = before;
                out.extend(mark);
            }
            continue;
        }
        if matches!(name, "w:moveFromRangeStart" | "w:moveFromRangeEnd" | "w:moveToRangeStart" | "w:moveToRangeEnd") {
            continue;
        }
        if matches!(name, "w:delText" | "w:delInstrText") {
            let children = std::mem::take(&mut e.children);
            e = El::new(if name == "w:delText" { "w:t" } else { "w:instrText" }).with("xml:space", "preserve");
            e.children = children;
        }
        settle(&mut e, keep, drop, accept);
        out.push(e.into());
    }
    el.children = out;
}

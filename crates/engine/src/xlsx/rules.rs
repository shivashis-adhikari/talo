//! Filters, drop-down lists and colour rules.

use super::*;
use std::cmp::Ordering;

/// A choice offered in some cells.
#[derive(Debug, Clone, Serialize)]
pub struct ListRule {
    pub ranges: Vec<String>,
    pub options: Vec<String>,
    /// The cells the options are read from, if they aren't written out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Whether anything outside the list is turned away.
    pub strict: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FilterView {
    pub range: String,
    /// The columns that hide something, with what they still show. Nothing means a kind of filter
    /// TALO can only take away.
    pub columns: Vec<(u32, Option<Vec<String>>)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleView {
    pub id: String,
    pub ranges: Vec<String>,
    /// Nothing for a kind of rule that TALO shows but can't make.
    pub when: Option<When>,
    pub values: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<String>,
    pub look: Paint,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Paint {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// How much of the cell a bar fills, from 0 to 1, and its colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar: Option<(f64, String)>,
    /// The kind of icons, which one counted from the lowest, and how many there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<(String, u32, u32)>,
}

impl Paint {
    /// Adds what an earlier rule left open.
    fn under(&mut self, o: &Paint) {
        self.fill = self.fill.take().or_else(|| o.fill.clone());
        self.color = self.color.take().or_else(|| o.color.clone());
        self.bold = self.bold.or(o.bold);
        self.italic = self.italic.or(o.italic);
        self.underline = self.underline.or(o.underline);
        self.strike = self.strike.or(o.strike);
        self.bar = self.bar.take().or_else(|| o.bar.clone());
        self.icon = self.icon.take().or_else(|| o.icon.clone());
    }
}

/// Rules are worked out for this many cells at most, and formulas in rules for fewer.
const MOST: u64 = 200_000;
const MOST_FORMULAS: usize = 20_000;
const FILTER_NAME: &str = "_xlnm._FilterDatabase";

const OPERATORS: [(When, &str, &str); 8] = [
    (When::Greater, "greaterThan", ">"),
    (When::Less, "lessThan", "<"),
    (When::AtLeast, "greaterThanOrEqual", ">="),
    (When::AtMost, "lessThanOrEqual", "<="),
    (When::Equal, "equal", "="),
    (When::NotEqual, "notEqual", "<>"),
    (When::Between, "between", ""),
    (When::NotBetween, "notBetween", ""),
];

fn areas(sqref: &str) -> Vec<Range> {
    sqref.split_whitespace().filter_map(Range::parse).collect()
}
fn names(all: &[Range]) -> String {
    all.iter().map(Range::name).collect::<Vec<_>>().join(" ")
}
/// The cell that a rule's formulas are written for.
fn corner(all: &[Range]) -> Option<(u32, u32)> {
    Some((all.iter().map(|r| r.r1).min()?, all.iter().map(|r| r.c1).min()?))
}
/// What is left of a range without another.
fn without(r: Range, hole: Range) -> Vec<Range> {
    if !r.meets(&hole) {
        return vec![r];
    }
    let mut out = Vec::new();
    if r.r1 < hole.r1 {
        out.push(Range { r2: hole.r1 - 1, ..r });
    }
    if r.r2 > hole.r2 {
        out.push(Range { r1: hole.r2 + 1, ..r });
    }
    let (r1, r2) = (r.r1.max(hole.r1), r.r2.min(hole.r2));
    if r.c1 < hole.c1 {
        out.push(Range { r1, r2, c1: r.c1, c2: hole.c1 - 1 });
    }
    if r.c2 > hole.c2 {
        out.push(Range { r1, r2, c1: hole.c2 + 1, c2: r.c2 });
    }
    out
}
/// Takes a range out of a rule. Its formulas are rewritten if the cell they were written for goes.
/// Returns false once no cells are left.
fn carve(e: &mut El, hole: Range) -> bool {
    let inner = e.attr("sqref").is_none();
    let old =
        areas(&if inner { e.child("xm:sqref").map(El::text).unwrap_or_default() } else { e.attr("sqref").unwrap_or_default().into() });
    if old.is_empty() || !old.iter().any(|r| r.meets(&hole)) {
        return true;
    }
    let new: Vec<Range> = old.iter().flat_map(|r| without(*r, hole)).collect();
    let (Some(a), Some(b)) = (corner(&old), corner(&new)) else { return false };
    if a != b {
        e.walk_mut(&mut |f| {
            if is_formula(f) {
                let text = refs::offset(&f.text(), b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
                f.children = vec![Node::Text(crate::xml::escape(&text))];
            }
        });
    }
    if inner {
        if let Some(s) = e.child_mut("xm:sqref") {
            s.children = vec![Node::Text(names(&new))];
        }
    } else {
        e.set("sqref", names(&new));
    }
    true
}

/// A number, a word in quotes, TRUE or FALSE. Anything else in a rule has to be worked out.
fn literal(f: &str) -> Option<Value> {
    let f = f.trim();
    if let Ok(n) = f.parse::<f64>() {
        return n.is_finite().then_some(Value::Number(n));
    }
    if f.eq_ignore_ascii_case("true") || f.eq_ignore_ascii_case("false") {
        return Some(Value::Bool(f.eq_ignore_ascii_case("true")));
    }
    let inner = f.strip_prefix('"')?.strip_suffix('"')?;
    (!inner.replace("\"\"", "").contains('"')).then(|| Value::Text(inner.replace("\"\"", "\"")))
}
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// The order Excel puts values in: numbers, then text, then TRUE and FALSE. An empty cell counts as
/// nothing of the kind it is compared with.
fn order(a: &Value, b: &Value) -> Option<Ordering> {
    let fill = |v: &Value, o: &Value| match (v, o) {
        (Value::Empty, Value::Text(_)) => Value::Text(String::new()),
        (Value::Empty, Value::Bool(_)) => Value::Bool(false),
        (Value::Empty, _) => Value::Number(0.0),
        _ => v.clone(),
    };
    let rank = |v: &Value| match v {
        Value::Number(_) => Some(0),
        Value::Text(_) => Some(1),
        Value::Bool(_) => Some(2),
        _ => None,
    };
    let (a, b) = (fill(a, b), fill(b, a));
    Some(match (&a, &b) {
        (Value::Number(x), Value::Number(y)) => x.total_cmp(y),
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(&a)?.cmp(&rank(&b)?),
    })
}
fn holds(op: &str, v: &Value, a: &Value, b: Option<&Value>) -> bool {
    let Some(o) = order(v, a) else { return false };
    let inside = || b.and_then(|b| order(v, b)).map(|x| o.is_ge() && x.is_le());
    match op {
        "greaterThan" => o.is_gt(),
        "lessThan" => o.is_lt(),
        "greaterThanOrEqual" => o.is_ge(),
        "lessThanOrEqual" => o.is_le(),
        "equal" => o.is_eq(),
        "notEqual" => o.is_ne(),
        "between" => inside().unwrap_or(false),
        "notBetween" => inside().is_some_and(|x| !x),
        _ => false,
    }
}
fn plain(v: &Value) -> String {
    match v {
        Value::Empty => String::new(),
        Value::Number(n) => general(*n),
        Value::Text(t) | Value::Error(t) => t.clone(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
    }
}
/// Whether text fits a pattern where `*` stands for anything and `?` for one character.
fn fits(text: &str, pattern: &str) -> bool {
    let (t, p): (Vec<char>, Vec<char>) = (text.to_lowercase().chars().collect(), pattern.to_lowercase().chars().collect());
    let (mut i, mut j, mut star) = (0, 0, None);
    while i < t.len() {
        if p.get(j) == Some(&'*') {
            star = Some((j, i));
            j += 1;
        } else if p.get(j) == Some(&'?') || p.get(j) == Some(&t[i]) {
            (i, j) = (i + 1, j + 1);
        } else if let Some((sj, si)) = star {
            star = Some((sj, si + 1));
            (i, j) = (si + 1, sj + 1);
        } else {
            return false;
        }
    }
    p[j..].iter().all(|c| *c == '*')
}

fn mix(a: &str, b: &str, t: f64) -> String {
    let part = |s: &str, i: usize| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0) as f64;
    [0, 2, 4].map(|i| format!("{:02X}", (part(a, i) + (part(b, i) - part(a, i)) * t.clamp(0.0, 1.0)).round() as u8)).concat()
}

/// The numbers a rule looks at, in order.
struct Numbers(Vec<f64>);
impl Numbers {
    fn low(&self) -> f64 {
        self.0.first().copied().unwrap_or(0.0)
    }
    fn high(&self) -> f64 {
        self.0.last().copied().unwrap_or(0.0)
    }
    fn mean(&self) -> f64 {
        self.0.iter().sum::<f64>() / self.0.len().max(1) as f64
    }
    fn at(&self, percentile: f64) -> f64 {
        let at = (percentile / 100.0).clamp(0.0, 1.0) * self.0.len().saturating_sub(1) as f64;
        let (a, b) = (self.0.get(at.floor() as usize).copied().unwrap_or(0.0), self.0.get(at.ceil() as usize).copied().unwrap_or(0.0));
        a + (b - a) * at.fract()
    }
    /// Where a scale, a bar or a set of icons changes.
    fn stop(&self, e: &El) -> f64 {
        let v = e.num("val").unwrap_or(0.0);
        match e.attr("type") {
            Some("min") => self.low(),
            Some("max") => self.high(),
            Some("percent") => self.low() + (self.high() - self.low()) * v / 100.0,
            Some("percentile") => self.at(v),
            _ => v,
        }
    }
}

type Test<'a> = Box<dyn Fn(u32, u32, &Value) -> Option<Paint> + 'a>;

struct Rule<'a> {
    id: String,
    ranges: Vec<Range>,
    el: &'a El,
}

fn rule_id(sqref: &str, rule: &El) -> String {
    let mut e = rule.clone();
    e.unset("priority");
    crate::package::short_hash(&format!("{sqref}{}", e.xml()))
}

pub(super) fn shift_filter(root: &mut El, shift: Shift) {
    if shift.rows {
        return;
    }
    let Some(f) = root.child_mut("autoFilter") else { return };
    let Some(old) = f.attr("ref").and_then(Range::parse) else { return };
    let Some(new) = shift.range(old) else { return };
    f.children.retain_mut(|n| {
        let Some(e) = n.el_mut().filter(|e| e.name == "filterColumn") else { return true };
        match e.num("colId").and_then(|k| shift.line(old.c1 + k as u32)) {
            Some(c) => {
                e.set("colId", c - new.c1);
                true
            }
            None => false,
        }
    });
}

impl Book {
    // ------------------------------------------------------------------------------- lists

    pub(super) fn list_rules(&self, sheet: usize) -> Result<Vec<ListRule>> {
        let mut out = Vec::new();
        let mut found: Vec<(&El, String, String)> = Vec::new();
        self.doc(sheet)?.root.walk(&mut |v| match v.name.as_str() {
            "dataValidation" => {
                found.push((v, v.attr("sqref").unwrap_or_default().into(), v.child("formula1").map(El::text).unwrap_or_default()))
            }
            // Excel keeps lists that are read from another sheet here.
            "x14:dataValidation" => found.push((
                v,
                v.child("xm:sqref").map(El::text).unwrap_or_default(),
                v.path(&["x14:formula1", "xm:f"]).map(El::text).unwrap_or_default(),
            )),
            _ => {}
        });
        for (v, sqref, source) in found {
            if v.attr("type") != Some("list") || matches!(v.attr("showDropDown"), Some("1" | "true")) {
                continue;
            }
            let written = source.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
            let options: Vec<String> = match written {
                Some(l) => l.replace("\"\"", "\"").split(',').map(|s| s.trim().to_string()).collect(),
                None => {
                    let named = self
                        .wb
                        .root
                        .child("definedNames")
                        .and_then(|d| d.els().find(|n| n.attr("name") == Some(source.as_str())))
                        .map(El::text);
                    self.range_text(sheet, &named.as_deref().unwrap_or(&source).replace('$', ""))
                        .into_iter()
                        .map(|v| v.1)
                        .filter(|t| !t.is_empty())
                        .collect()
                }
            };
            if !options.is_empty() {
                out.push(ListRule {
                    ranges: sqref.split_whitespace().map(String::from).collect(),
                    options,
                    from: written.is_none().then_some(source),
                    strict: matches!(v.attr("showErrorMessage"), Some("1" | "true")) && matches!(v.attr("errorStyle"), None | Some("stop")),
                });
            }
        }
        Ok(out)
    }

    fn set_list(&mut self, i: usize, range: Range, options: &[String], from: Option<&str>, open: bool) -> Result<String> {
        let mut words: Vec<&str> = Vec::new();
        for w in options.iter().map(|o| o.trim()).filter(|o| !o.is_empty()) {
            if !words.contains(&w) {
                words.push(w);
            }
        }
        let source = match from.map(|f| f.trim().trim_start_matches('=')).filter(|f| !f.is_empty()) {
            Some(f) => {
                let (home, area) = f.rsplit_once('!').map_or((None, f), |(s, r)| (Some(s.trim_matches('\'').replace("''", "'")), r));
                let r = self.range(&area.replace('$', ""))?;
                if r.r1 != r.r2 && r.c1 != r.c2 {
                    return Err(invalid("The choices have to be in one row or one column"));
                }
                let home = match home {
                    Some(h) => self.sheet_index(&h)?,
                    None => i,
                };
                let fixed = r.name().split(':').map(absolute).collect::<Vec<_>>().join(":");
                Some(if home == i { fixed } else { format!("{}!{fixed}", refs::quote_sheet(&self.sheets[home].name)) })
            }
            None if words.is_empty() => None,
            None => {
                if words.iter().any(|w| w.contains(',')) {
                    return Err(invalid("A choice can't have a comma in it. Put the choices in cells and use those instead."));
                }
                let all = words.join(",");
                if all.encode_utf16().count() > 255 {
                    return Err(invalid("That is too much text for a list. Put the choices in cells and use those instead."));
                }
                Some(quoted(&all))
            }
        };
        let only_lists = source.is_none();
        let root = &mut self.doc_mut(i)?.root;
        root.walk_mut(&mut |e| {
            if e.name == "dataValidations" || e.name == "x14:dataValidations" {
                e.children.retain_mut(|n| n.el_mut().is_none_or(|v| (only_lists && v.attr("type") != Some("list")) || carve(v, range)));
            }
        });
        if let Some(source) = &source {
            let mut v = El::new("dataValidation").with("type", "list").with("allowBlank", 1).with("showInputMessage", 1);
            if !open {
                v.set("showErrorMessage", 1);
            }
            v = v.with("sqref", range.name()).child_of(El::new("formula1").text_node(source));
            root.ensure("dataValidations", SHEET).children.push(v.into());
        }
        let left = root.child("dataValidations").map(|d| d.els().count());
        match left {
            Some(0) => root.remove("dataValidations"),
            Some(n) => {
                if let Some(d) = root.child_mut("dataValidations") {
                    d.set("count", n);
                }
            }
            None => {}
        }
        tidy_ext(root);
        Ok(match (&source, from) {
            (None, _) => "No list".into(),
            (Some(_), Some(f)) if !f.trim().is_empty() => format!("List from {}", f.trim_start_matches('=')),
            _ => format!("List: {}", words.join(", ")),
        })
    }

    // ------------------------------------------------------------------------------ filters

    pub(super) fn hidden_rows(&self, sheet: usize) -> Result<HashSet<u32>> {
        let rows = self.doc(sheet)?.root.child("sheetData").into_iter().flat_map(El::els);
        Ok(rows.filter(|r| matches!(r.attr("hidden"), Some("1" | "true"))).filter_map(|r| Some(r.num("r")? as u32)).collect())
    }

    pub(super) fn filter_view(&self, sheet: usize) -> Result<Option<FilterView>> {
        let Some(f) = self.doc(sheet)?.root.child("autoFilter") else { return Ok(None) };
        let Some(range) = f.attr("ref").and_then(Range::parse) else { return Ok(None) };
        let mut columns = Vec::new();
        for c in f.els().filter(|c| c.name == "filterColumn") {
            let Some(kind) = c.els().next() else { continue };
            let at = range.c1 + c.num("colId").unwrap_or(0.0) as u32;
            let words = (kind.name == "filters" && kind.els().all(|e| e.name == "filter")).then(|| {
                let mut all: Vec<String> = kind.els().filter_map(|e| e.attr("val").map(String::from)).collect();
                if matches!(kind.attr("blank"), Some("1" | "true")) {
                    all.push(String::new());
                }
                all
            });
            columns.push((at, words));
        }
        Ok(Some(FilterView { range: range.name(), columns }))
    }

    /// Excel looks for this name to know what a filter covers.
    pub(super) fn name_filter(&mut self, i: usize) -> Result<()> {
        let sheet = self.sheets[i].name.clone();
        let at = self.wb.root.child("sheets").and_then(|s| s.els().position(|e| e.attr("name") == Some(&sheet)));
        let range = self.doc(i)?.root.child("autoFilter").and_then(|f| f.attr("ref")).and_then(Range::parse);
        let Some(at) = at else { return Ok(()) };
        let mine = |n: &Node| {
            n.el().is_some_and(|e| {
                e.attr("name").is_some_and(|x| x.eq_ignore_ascii_case(FILTER_NAME)) && e.num("localSheetId") == Some(at as f64)
            })
        };
        if range.is_none() && !self.wb.root.child("definedNames").is_some_and(|d| d.children.iter().any(mine)) {
            return Ok(());
        }
        let list = self.wb.root.ensure("definedNames", WORKBOOK);
        list.children.retain(|n| !mine(n));
        if let Some(r) = range {
            let text = format!("{}!{}", refs::quote_sheet(&sheet), r.name().split(':').map(absolute).collect::<Vec<_>>().join(":"));
            list.children
                .push(El::new("definedName").with("name", FILTER_NAME).with("localSheetId", at).with("hidden", 1).text_node(&text).into());
        }
        if list.els().next().is_none() {
            self.wb.root.remove("definedNames");
        }
        Ok(())
    }

    fn set_filter(&mut self, i: usize, range: Option<Range>) -> Result<String> {
        let old = self.doc(i)?.root.child("autoFilter").cloned();
        let range = range.map(|r| self.used(i, r)).transpose()?;
        if let Some(r) = range {
            if r.r1 >= r.r2 {
                return Err(invalid("A filter needs a row of headings with at least one row under it"));
            }
            for t in self.pkg.rels(&self.sheets[i].part).into_iter().filter(|t| t.kind.ends_with("/table")) {
                let at = self.pkg.xml(&t.target).ok().and_then(|d| d.root.attr("ref").and_then(Range::parse));
                if at.is_none_or(|a| a.meets(&r)) {
                    return Err(Error::Unsupported("Those cells belong to an Excel table, which has a filter of its own.".into()));
                }
            }
        }
        if let Some(r) =
            old.as_ref().filter(|f| f.els().any(|c| c.name == "filterColumn")).and_then(|f| f.attr("ref")).and_then(Range::parse)
        {
            self.hide_rows(i, r, &|_| false)?;
        }
        let root = &mut self.doc_mut(i)?.root;
        match range {
            Some(r) => {
                root.place(El::new("autoFilter").with("ref", r.name()), SHEET);
            }
            None => root.remove("autoFilter"),
        }
        self.name_filter(i)?;
        Ok(if range.is_some() { "Filter buttons".into() } else { "No filter".into() })
    }

    fn hide_rows(&mut self, i: usize, range: Range, hide: &dyn Fn(u32) -> bool) -> Result<()> {
        let was = self.hidden_rows(i)?;
        let change: Vec<(u32, bool)> = (range.r1 + 1..=range.r2).map(|r| (r, hide(r))).filter(|(r, h)| was.contains(r) != *h).collect();
        let doc = self.doc_mut(i)?;
        for (r, h) in change {
            let row = get_row_mut(doc, r);
            if h { row.set("hidden", 1) } else { row.unset("hidden") }
        }
        Ok(())
    }

    /// Hides and shows rows again after something about a filtered table changed.
    pub(super) fn filter_again(&mut self, i: usize) -> Result<()> {
        let Some(f) = self.doc(i)?.root.child("autoFilter").cloned() else { return Ok(()) };
        let Some(range) = f.attr("ref").and_then(Range::parse) else { return Ok(()) };
        let columns: Vec<(u32, El)> = f
            .els()
            .filter(|c| c.name == "filterColumn")
            .filter_map(|c| Some((range.c1 + c.num("colId")? as u32, c.els().next()?.clone())))
            .collect();
        if columns.is_empty() {
            return Ok(());
        }
        let mut hidden = HashSet::new();
        for r in range.r1 + 1..=range.r2 {
            for (c, how) in &columns {
                match self.passes(how, &self.value(i, r, *c)?, &self.shown(i, r, *c)?) {
                    Some(true) => {}
                    Some(false) => {
                        hidden.insert(r);
                        break;
                    }
                    None => {
                        return Err(Error::Unsupported(format!(
                            "Column {} has a kind of filter that only Excel can use. Clear it first.",
                            col_name(*c)
                        )));
                    }
                }
            }
        }
        self.hide_rows(i, range, &|r| hidden.contains(&r))
    }

    fn passes(&self, how: &El, value: &Value, shown: &str) -> Option<bool> {
        match how.name.as_str() {
            "filters" => {
                if shown.trim().is_empty() {
                    return Some(matches!(how.attr("blank"), Some("1" | "true")));
                }
                Some(how.els().any(|e| {
                    match (e.name.as_str(), value) {
                        ("filter", _) => e.attr("val").is_some_and(|v| v.to_lowercase() == shown.to_lowercase()),
                        // A whole year, month or day that is ticked in Excel's list of dates.
                        ("dateGroupItem", Value::Number(_)) => {
                            [("year", "yyyy"), ("month", "m"), ("day", "d"), ("hour", "h"), ("second", "s")]
                                .iter()
                                .all(|(a, code)| e.num(a).is_none_or(|n| display(value, code).0.parse() == Ok(n)))
                        }
                        _ => false,
                    }
                }))
            }
            "customFilters" => {
                let mut each = how.els().map(|e| {
                    let (op, val) = (e.attr("operator").unwrap_or("equal"), e.attr("val").unwrap_or_default());
                    match (val.parse::<f64>(), op) {
                        (Ok(n), _) => *value != Value::Empty && holds(op, value, &Value::Number(n), None),
                        (_, "equal") => fits(shown, val),
                        (_, "notEqual") => !fits(shown, val.trim()),
                        _ => matches!(value, Value::Text(_)) && holds(op, value, &Value::Text(val.into()), None),
                    }
                });
                Some(if matches!(how.attr("and"), Some("1" | "true")) { each.all(|x| x) } else { each.any(|x| x) })
            }
            _ => None,
        }
    }

    fn filter_column(&mut self, i: usize, c: u32, show: Option<&[String]>) -> Result<String> {
        let Some(mut range) = self.doc(i)?.root.child("autoFilter").and_then(|f| f.attr("ref")).and_then(Range::parse) else {
            return Err(missing("There is no filter on this sheet. Add one first."));
        };
        if c < range.c1 || c > range.c2 {
            return Err(invalid(format!("Column {} isn't part of the filter", col_name(c))));
        }
        if show.is_some_and(<[String]>::is_empty) {
            return Err(invalid("Choose at least one thing to show"));
        }
        // Rows added under the table since the filter was made belong to it too.
        while range.r2 < MAX_ROW && (range.c1..=range.c2).any(|c| self.value(i, range.r2 + 1, c).is_ok_and(|v| v != Value::Empty)) {
            range.r2 += 1;
        }
        let f = self.doc_mut(i)?.root.ensure("autoFilter", SHEET);
        f.set("ref", range.name());
        let id = (c - range.c1) as f64;
        f.children.retain(|n| n.el().is_none_or(|e| e.name != "filterColumn" || e.num("colId") != Some(id)));
        if let Some(show) = show {
            let mut words = El::new("filters");
            if show.iter().any(|s| s.trim().is_empty()) {
                words.set("blank", 1);
            }
            words.children.extend(show.iter().filter(|s| !s.trim().is_empty()).map(|s| Node::El(El::new("filter").with("val", s))));
            let at = f
                .children
                .iter()
                .position(|n| n.el().is_some_and(|e| e.name != "filterColumn" || e.num("colId").is_some_and(|k| k > id)))
                .unwrap_or(f.children.len());
            f.children.insert(at, El::new("filterColumn").with("colId", id).child_of(words).into());
        }
        let any = f.els().any(|e| e.name == "filterColumn");
        self.name_filter(i)?;
        if any {
            self.filter_again(i)?
        } else {
            self.hide_rows(i, range, &|_| false)?
        }
        Ok(match show {
            None => format!("Everything in column {}", col_name(c)),
            Some(s) => {
                let some: Vec<&str> = s.iter().take(5).map(|x| if x.trim().is_empty() { "empty" } else { x.as_str() }).collect();
                let more = if s.len() > 5 { format!(" and {} more", s.len() - 5) } else { String::new() };
                format!("Only {}{more} in column {}", some.join(", "), col_name(c))
            }
        })
    }

    // -------------------------------------------------------------------------- colour rules

    pub(super) fn color_rules(&self, sheet: usize) -> Result<(Vec<RuleView>, Vec<(u32, u32, Paint)>)> {
        let root = &self.doc(sheet)?.root;
        let mut rules: Vec<Rule> = Vec::new();
        for g in root.els().filter(|e| e.name == "conditionalFormatting") {
            let sqref = g.attr("sqref").unwrap_or_default();
            let ranges = areas(sqref);
            if !ranges.is_empty() {
                rules.extend(g.els().filter(|e| e.name == "cfRule").map(|el| Rule { id: rule_id(sqref, el), ranges: ranges.clone(), el }));
            }
        }
        if rules.is_empty() {
            return Ok(Default::default());
        }
        rules.sort_by(|a, b| a.el.num("priority").unwrap_or(f64::MAX).total_cmp(&b.el.num("priority").unwrap_or(f64::MAX)));

        // Whole columns are cut to the rows in use. Smaller ranges are kept, as empty cells can match.
        let last = root.child("sheetData").and_then(|d| d.els().next_back()?.num("r")).unwrap_or(1.0) as u32;
        let mut left = MOST;
        let cells: Vec<Vec<(u32, u32)>> = rules
            .iter()
            .map(|r| {
                let mut out = Vec::new();
                for a in &r.ranges {
                    let a = if a.len() > 5_000 { Range { r2: a.r2.min(last.max(a.r1)), ..*a } } else { *a };
                    if a.len() <= left {
                        left -= a.len();
                        out.extend(a.cells());
                    }
                }
                out
            })
            .collect();
        let mut values: HashMap<(u32, u32), Value> = HashMap::new();
        for at in cells.iter().flatten() {
            if !values.contains_key(at) {
                values.insert(*at, self.value(sheet, at.0, at.1)?);
            }
        }

        // Everything that needs a formula is worked out in one go.
        let mut asks: Vec<(u32, u32, String)> = Vec::new();
        let mut starts: Vec<Option<usize>> = Vec::new();
        for (r, cells) in rules.iter().zip(&cells) {
            let formula = needed(r);
            let home = corner(&r.ranges).unwrap_or((1, 1));
            starts.push(formula.filter(|_| asks.len() + cells.len() <= MOST_FORMULAS).map(|f| {
                let start = asks.len();
                asks.extend(cells.iter().map(|(a, b)| (*a, *b, refs::offset(&f, *a as i64 - home.0 as i64, *b as i64 - home.1 as i64))));
                start
            }));
        }
        let answers = if asks.is_empty() { Vec::new() } else { self.work_out(sheet, &asks).unwrap_or_default() };

        let mut paints: HashMap<(u32, u32), Paint> = HashMap::new();
        let mut stopped: HashSet<(u32, u32)> = HashSet::new();
        let mut views = Vec::new();
        for ((r, cells), start) in rules.iter().zip(&cells).zip(starts) {
            let look = self.rule_look(r.el)?;
            views.push(self.rule_view(sheet, r, look.clone()));
            let test = tester(r.el, cells, &values, look.clone());
            let stop = matches!(r.el.attr("stopIfTrue"), Some("1" | "true"));
            for (n, at) in cells.iter().enumerate() {
                if stopped.contains(at) {
                    continue;
                }
                let hit = match start {
                    Some(s) => match answers.get(s + n) {
                        Some(Value::Bool(true)) => Some(look.clone()),
                        Some(Value::Number(x)) if *x != 0.0 => Some(look.clone()),
                        _ => None,
                    },
                    None => test(at.0, at.1, values.get(at).unwrap_or(&Value::Empty)),
                };
                if let Some(p) = hit {
                    paints.entry(*at).or_default().under(&p);
                    if stop {
                        stopped.insert(*at);
                    }
                }
            }
        }
        let mut paints: Vec<_> = paints.into_iter().filter(|(_, p)| *p != Paint::default()).map(|((r, c), p)| (r, c, p)).collect();
        paints.sort_by_key(|p| (p.0, p.1));
        Ok((views, paints))
    }

    /// Works out formulas as if each was typed in the cell it is for, without touching the sheet.
    fn work_out(&self, sheet: usize, asks: &[(u32, u32, String)]) -> Result<Vec<Value>> {
        let mut model = self.model()?;
        let at = model.workbook.worksheets.iter().position(|w| w.name == self.sheets[sheet].name).ok_or_else(|| missing("no sheet"))?;
        // They go in the same row, far to the right, where nothing is.
        let mut taken: HashMap<u32, u32> = HashMap::new();
        let mut spots = Vec::new();
        for (r, c, f) in asks {
            let n = taken.entry(*r).or_insert(0);
            *n += 1;
            let spot = MAX_COL - *n;
            let f = f.replace("COLUMN()", &c.to_string()).replace("ROW()", &r.to_string());
            let ok = model.set_user_input(at as u32, *r as i32, spot as i32, format!("={f}")).is_ok();
            spots.push((*r, spot, ok));
        }
        evaluate(&mut model)?;
        let ws = &model.workbook.worksheets[at];
        Ok(spots
            .into_iter()
            .map(|(r, c, ok)| if ok { ws.cell(r as i32, c as i32).and_then(|x| result(&x)).unwrap_or(Value::Empty) } else { Value::Empty })
            .collect())
    }

    fn rule_look(&self, rule: &El) -> Result<Paint> {
        let styles = self.styles()?;
        let Some(d) = rule.num("dxfId").and_then(|n| styles.item("dxfs", n)) else { return Ok(Paint::default()) };
        let font = d.child("font");
        let on = |n: &str| Some(!matches!(font?.child(n)?.attr("val"), Some("0" | "false" | "none")));
        let fill = d.path(&["fill", "patternFill"]).filter(|p| p.attr("patternType") != Some("none"));
        Ok(Paint {
            fill: fill.and_then(|p| styles.color(p.child("bgColor")).or_else(|| styles.color(p.child("fgColor")))),
            color: styles.color(font.and_then(|f| f.child("color"))),
            bold: on("b"),
            italic: on("i"),
            underline: on("u"),
            strike: on("strike"),
            bar: None,
            icon: None,
        })
    }

    fn rule_view(&self, sheet: usize, r: &Rule, look: Paint) -> RuleView {
        let el = r.el;
        let code = corner(&r.ranges)
            .and_then(|(a, b)| get_cell(self.doc(sheet).ok()?, a, b)?.num("s"))
            .and_then(|s| Some(self.styles().ok()?.format_code(s as u32)))
            .unwrap_or_else(|| "General".into());
        let formulas: Vec<String> = el.els().filter(|e| e.name == "formula").map(El::text).collect();
        let words = || {
            formulas
                .iter()
                .map(|f| match literal(f) {
                    Some(v @ Value::Number(_)) if date_parts(&code).0 => display(&v, &code).0,
                    Some(v) => plain(&v),
                    None => format!("={f}"),
                })
                .collect::<Vec<_>>()
        };
        let text = || vec![el.attr("text").unwrap_or_default().to_string()];
        let off = |a: &str| matches!(el.attr(a), Some("0" | "false"));
        let on = |a: &str| matches!(el.attr(a), Some("1" | "true"));
        let styles = self.styles().ok();
        let colors = |name: &str| -> Vec<String> {
            let e = el.child(name).into_iter().flat_map(El::els).filter(|c| c.name == "color");
            e.filter_map(|c| styles.and_then(|s| s.color(Some(c)))).collect()
        };
        let (when, values, colors) = match el.attr("type").unwrap_or_default() {
            "cellIs" => (OPERATORS.iter().find(|o| el.attr("operator") == Some(o.1)).map(|o| o.0), words(), vec![]),
            "containsText" => (Some(When::Contains), text(), vec![]),
            "notContainsText" => (Some(When::NotContains), text(), vec![]),
            "beginsWith" => (Some(When::Starts), text(), vec![]),
            "endsWith" => (Some(When::Ends), text(), vec![]),
            "containsBlanks" => (Some(When::Empty), vec![], vec![]),
            "notContainsBlanks" => (Some(When::Filled), vec![], vec![]),
            "containsErrors" => (Some(When::Error), vec![], vec![]),
            "duplicateValues" => (Some(When::Duplicate), vec![], vec![]),
            "uniqueValues" => (Some(When::Unique), vec![], vec![]),
            "top10" => {
                let n = format!("{}{}", el.attr("rank").unwrap_or("10"), if on("percent") { "%" } else { "" });
                (Some(if on("bottom") { When::Bottom } else { When::Top }), vec![n], vec![])
            }
            "aboveAverage" if el.attr("stdDev").is_none() => {
                (Some(if off("aboveAverage") { When::BelowAverage } else { When::AboveAverage }), vec![], vec![])
            }
            "expression" => (Some(When::Formula), formulas.iter().map(|f| format!("={f}")).collect(), vec![]),
            "colorScale" => (Some(When::Scale), vec![], colors("colorScale")),
            "dataBar" => (Some(When::Bars), vec![], colors("dataBar")),
            _ => (None, vec![], vec![]),
        };
        RuleView { id: r.id.clone(), ranges: r.ranges.iter().map(Range::name).collect(), when, values, colors, look }
    }

    /// How a value typed into a rule reads in the file: a number, a word in quotes, or a formula.
    fn rule_value(&self, typed_in: &str) -> Result<String> {
        let t = typed_in.trim();
        if let Some(f) = t.strip_prefix('=') {
            let model = self.model()?;
            let home = self.sheets.first().map(|s| s.name.clone()).unwrap_or_default();
            check_formula(&model, &home, 1, 1, f)?;
            return Ok(f.to_string());
        }
        if t.is_empty() {
            return Err(invalid("The rule needs something to compare with"));
        }
        // Dates and percentages are read the way a cell would read them.
        let mut m = Model::new_empty("rule", "en", "UTC", "en").map_err(Error::Unsupported)?;
        m.set_user_input(0, 1, 1, t.to_string()).map_err(Error::Unsupported)?;
        let sheet = m.workbook.worksheets.first();
        Ok(match sheet.and_then(|w| w.cell(1, 1)).as_deref() {
            Some(Cell::NumberCell { v, .. }) => v.to_string(),
            Some(Cell::BooleanCell { v, .. }) => if *v { "TRUE" } else { "FALSE" }.into(),
            _ => quoted(t),
        })
    }

    fn add_rule(&mut self, i: usize, range: Range, rule: &ColorRule) -> Result<String> {
        let hex = |c: &str| {
            let c = c.trim_start_matches('#').to_uppercase();
            if c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(c) } else { Err(invalid("Colours are written like 1F7A5C")) }
        };
        let home = cell_name(range.r1, range.c1);
        let first = rule.values.first().map(String::as_str).unwrap_or_default();
        let mut e = El::new("cfRule");
        let formula = |e: &mut El, f: String| e.children.push(El::new("formula").text_node(&f).into());
        match rule.when {
            When::Scale => {
                if !(2..=3).contains(&rule.colors.len()) {
                    return Err(invalid("A colour scale needs two or three colours"));
                }
                let mut s = El::new("colorScale");
                s.children.push(El::new("cfvo").with("type", "min").into());
                if rule.colors.len() == 3 {
                    s.children.push(El::new("cfvo").with("type", "percentile").with("val", 50).into());
                }
                s.children.push(El::new("cfvo").with("type", "max").into());
                for c in &rule.colors {
                    s.children.push(El::new("color").with("rgb", format!("FF{}", hex(c)?)).into());
                }
                e = e.with("type", "colorScale").child_of(s);
            }
            When::Bars => {
                let area = self.used(i, range)?;
                let negative =
                    area.cells().take(MOST as usize).any(|(r, c)| matches!(self.value(i, r, c), Ok(Value::Number(n)) if n < 0.0));
                let low = El::new("cfvo").with("type", if negative { "min" } else { "num" });
                let color = hex(rule.colors.first().map_or("7FB8A4", String::as_str))?;
                let s = El::new("dataBar")
                    .with("minLength", 0)
                    .with("maxLength", 100)
                    .child_of(if negative { low } else { low.with("val", 0) })
                    .child_of(El::new("cfvo").with("type", "max"))
                    .child_of(El::new("color").with("rgb", format!("FF{color}")));
                e = e.with("type", "dataBar").child_of(s);
            }
            _ => {
                let mut d = El::new("dxf");
                if rule.bold || rule.color.is_some() {
                    let mut f = El::new("font");
                    if rule.bold {
                        f.children.push(El::new("b").into());
                    }
                    if let Some(c) = &rule.color {
                        f.children.push(El::new("color").with("rgb", format!("FF{}", hex(c)?)).into());
                    }
                    d.children.push(f.into());
                }
                if let Some(c) = &rule.fill {
                    let p = El::new("patternFill").child_of(El::new("bgColor").with("rgb", format!("FF{}", hex(c)?)));
                    d.children.push(El::new("fill").child_of(p).into());
                }
                if d.children.is_empty() {
                    return Err(invalid("Choose a colour or bold for the cells the rule finds"));
                }
                let word = || if first.is_empty() { Err(invalid("The rule needs some text to look for")) } else { Ok(quoted(first)) };
                match rule.when {
                    When::Contains | When::NotContains | When::Starts | When::Ends => {
                        let w = word()?;
                        let (kind, op, f) = match rule.when {
                            When::Contains => ("containsText", "containsText", format!("NOT(ISERROR(SEARCH({w},{home})))")),
                            When::NotContains => ("notContainsText", "notContains", format!("ISERROR(SEARCH({w},{home}))")),
                            When::Starts => ("beginsWith", "beginsWith", format!("LEFT({home},LEN({w}))={w}")),
                            _ => ("endsWith", "endsWith", format!("RIGHT({home},LEN({w}))={w}")),
                        };
                        e = e.with("type", kind).with("operator", op).with("text", first);
                        formula(&mut e, f);
                    }
                    When::Empty => {
                        e.set("type", "containsBlanks");
                        formula(&mut e, format!("LEN(TRIM({home}))=0"));
                    }
                    When::Filled => {
                        e.set("type", "notContainsBlanks");
                        formula(&mut e, format!("LEN(TRIM({home}))>0"));
                    }
                    When::Error => {
                        e.set("type", "containsErrors");
                        formula(&mut e, format!("ISERROR({home})"));
                    }
                    When::Duplicate => e.set("type", "duplicateValues"),
                    When::Unique => e.set("type", "uniqueValues"),
                    When::Top | When::Bottom => {
                        let (n, percent) = first.trim().strip_suffix('%').map_or((first.trim(), false), |n| (n, true));
                        let n: u32 = if n.is_empty() { 10 } else { n.parse().map_err(|_| invalid("How many should be a whole number"))? };
                        if n == 0 || n > if percent { 100 } else { 1000 } {
                            return Err(invalid("Choose a number from 1 to 1,000, or up to 100%"));
                        }
                        e.set("type", "top10");
                        if percent {
                            e.set("percent", 1);
                        }
                        if rule.when == When::Bottom {
                            e.set("bottom", 1);
                        }
                        e.set("rank", n);
                    }
                    When::AboveAverage => e.set("type", "aboveAverage"),
                    When::BelowAverage => e = e.with("type", "aboveAverage").with("aboveAverage", 0),
                    When::Formula => {
                        e.set("type", "expression");
                        let f = first.trim();
                        formula(&mut e, self.rule_value(if f.starts_with('=') { f.to_string() } else { format!("={f}") }.as_str())?);
                    }
                    other => {
                        let op = OPERATORS.iter().find(|o| o.0 == other).ok_or_else(|| invalid("That rule isn't known"))?.1;
                        e = e.with("type", "cellIs").with("operator", op);
                        formula(&mut e, self.rule_value(first)?);
                        if matches!(other, When::Between | When::NotBetween) {
                            let mut two = [self.rule_value(first)?, self.rule_value(rule.values.get(1).map_or("", String::as_str))?];
                            if let [Ok(a), Ok(b)] = [two[0].parse::<f64>(), two[1].parse::<f64>()]
                                && a > b
                            {
                                two.swap(0, 1);
                            }
                            e.children.clear();
                            two.into_iter().for_each(|f| formula(&mut e, f));
                        }
                    }
                }
                e.set("dxfId", self.styles_mut()?.add("dxfs", d));
            }
        }
        e.set("priority", 1);
        let root = &mut self.doc_mut(i)?.root;
        for r in root.els_mut().filter(|g| g.name == "conditionalFormatting").flat_map(El::els_mut) {
            if let Some(p) = r.num("priority") {
                r.set("priority", p + 1.0);
            }
        }
        // There can be many of these, so they go behind the last thing that has to come before them.
        let rank = |n: &str| SHEET.iter().position(|o| *o == n);
        let mine = rank("conditionalFormatting");
        let at = root.children.iter().position(|n| n.el().is_some_and(|e| rank(&e.name) > mine)).unwrap_or(root.children.len());
        root.children.insert(at, El::new("conditionalFormatting").with("sqref", range.name()).child_of(e).into());
        Ok(format!("Colour rule: {}", in_words(rule)))
    }

    fn delete_rules(&mut self, i: usize, rule: Option<&str>, range: Option<Range>) -> Result<String> {
        let root = &mut self.doc_mut(i)?.root;
        let mut gone = Vec::new();
        let mut count = 0;
        let linked = |r: &El, gone: &mut Vec<String>| {
            r.walk(&mut |e| {
                if e.name == "x14:id" {
                    gone.push(e.text())
                }
            })
        };
        root.children.retain_mut(|n| {
            let Some(g) = n.el_mut().filter(|g| g.name == "conditionalFormatting") else { return true };
            if let Some(id) = rule {
                let sqref = g.attr("sqref").unwrap_or_default().to_string();
                g.children.retain(|n| {
                    let hit = n.el().filter(|e| rule_id(&sqref, e) == id);
                    if let Some(e) = hit {
                        count += 1;
                        linked(e, &mut gone);
                    }
                    hit.is_none()
                });
                return g.els().next().is_some();
            }
            let had = areas(g.attr("sqref").unwrap_or_default());
            if range.is_some_and(|h| !had.iter().any(|r| r.meets(&h))) {
                return true;
            }
            count += 1;
            let keep = range.is_some_and(|h| carve(g, h));
            if !keep {
                linked(g, &mut gone);
            }
            keep
        });
        if count == 0 {
            return Err(missing("That colour rule isn't there any more"));
        }
        // Newer details about a bar are kept apart, at the end of the sheet.
        root.walk_mut(&mut |e| {
            if e.name == "x14:conditionalFormattings" {
                e.children.retain_mut(|n| {
                    let Some(g) = n.el_mut() else { return true };
                    g.children.retain(|r| r.el().is_none_or(|r| r.name != "x14:cfRule" || !gone.iter().any(|x| r.attr("id") == Some(x))));
                    g.els().any(|r| r.name == "x14:cfRule")
                });
            }
        });
        tidy_ext(root);
        Ok("No colour rule".into())
    }

    pub(super) fn apply_rule(&mut self, op: &Op) -> Result<Vec<Change>> {
        let (sheet, place, after) = match op {
            Op::SetFilter { sheet, range } => {
                let i = self.sheet_index(sheet)?;
                let r = range.as_deref().map(|r| self.range(r)).transpose()?;
                (i, r.map(|r| r.name()), self.set_filter(i, r)?)
            }
            Op::FilterColumn { sheet, column, show } => {
                let i = self.sheet_index(sheet)?;
                let c = refs::parse_col(column).ok_or_else(|| invalid("Name the column by its letter"))?;
                (i, Some(cell_name(1, c)), self.filter_column(i, c, show.as_deref())?)
            }
            Op::SetList { sheet, range, options, from, open } => {
                let i = self.sheet_index(sheet)?;
                let r = self.range(range)?;
                (i, Some(r.name()), self.set_list(i, r, options, from.as_deref(), *open)?)
            }
            Op::AddRule { sheet, range, rule } => {
                let i = self.sheet_index(sheet)?;
                let r = self.range(range)?;
                (i, Some(r.name()), self.add_rule(i, r, rule)?)
            }
            Op::DeleteRules { sheet, rule, range } => {
                let i = self.sheet_index(sheet)?;
                let r = range.as_deref().map(|r| self.range(r)).transpose()?;
                (i, r.map(|r| r.name()), self.delete_rules(i, rule.as_deref(), r)?)
            }
            _ => return Err(invalid("That edit does not apply to a spreadsheet")),
        };
        let name = &self.sheets[sheet].name;
        let target = place.map_or_else(|| name.clone(), |p| format!("{name}!{p}"));
        Ok(vec![Change { place: target.replace('!', " "), target, before: String::new(), after }])
    }
}

fn absolute(cell: &str) -> String {
    parse_cell(cell).map_or_else(|| cell.into(), |(r, c)| format!("${}${r}", col_name(c)))
}

/// Drops the parts of a sheet's list of extras that have nothing left in them.
fn tidy_ext(root: &mut El) {
    let Some(list) = root.child_mut("extLst") else { return };
    for e in list.els_mut() {
        e.children.retain_mut(|n| {
            let Some(g) = n.el_mut().filter(|g| matches!(g.name.as_str(), "x14:conditionalFormattings" | "x14:dataValidations")) else {
                return true;
            };
            let left = g.els().count();
            if g.attr("count").is_some() {
                g.set("count", left);
            }
            left > 0
        });
    }
    list.children.retain(|n| n.el().is_none_or(|e| e.els().next().is_some()));
    if list.els().next().is_none() {
        root.remove("extLst");
    }
}

fn in_words(r: &ColorRule) -> String {
    let v = |i: usize| r.values.get(i).map(String::as_str).unwrap_or_default();
    match r.when {
        When::Greater => format!("greater than {}", v(0)),
        When::Less => format!("less than {}", v(0)),
        When::AtLeast => format!("{} or more", v(0)),
        When::AtMost => format!("{} or less", v(0)),
        When::Between => format!("between {} and {}", v(0), v(1)),
        When::NotBetween => format!("not between {} and {}", v(0), v(1)),
        When::Equal => format!("equal to {}", v(0)),
        When::NotEqual => format!("not equal to {}", v(0)),
        When::Contains => format!("contains \u{201c}{}\u{201d}", v(0)),
        When::NotContains => format!("doesn't contain \u{201c}{}\u{201d}", v(0)),
        When::Starts => format!("starts with \u{201c}{}\u{201d}", v(0)),
        When::Ends => format!("ends with \u{201c}{}\u{201d}", v(0)),
        When::Empty => "empty".into(),
        When::Filled => "not empty".into(),
        When::Error => "errors".into(),
        When::Duplicate => "values that appear more than once".into(),
        When::Unique => "values that appear once".into(),
        When::Top => format!("highest {}", v(0)),
        When::Bottom => format!("lowest {}", v(0)),
        When::AboveAverage => "above average".into(),
        When::BelowAverage => "below average".into(),
        When::Formula => format!("where {} is true", v(0)),
        When::Scale => "colour scale".into(),
        When::Bars => "bars".into(),
    }
}

/// The formula a rule depends on, if it can't be told from the cell alone.
fn needed(r: &Rule) -> Option<String> {
    let formulas: Vec<String> = r.el.els().filter(|e| e.name == "formula").map(El::text).collect();
    match r.el.attr("type")? {
        "expression" | "timePeriod" => formulas.into_iter().next(),
        "cellIs" if !formulas.iter().all(|f| literal(f).is_some()) => {
            let (row, col) = corner(&r.ranges)?;
            let cell = cell_name(row, col);
            let (a, b) = (formulas.first()?, formulas.get(1));
            match r.el.attr("operator")? {
                "between" => Some(format!("AND({cell}>=({a}),{cell}<=({}))", b?)),
                "notBetween" => Some(format!("OR({cell}<({a}),{cell}>({}))", b?)),
                o => Some(format!("{cell}{}({a})", OPERATORS.iter().find(|x| x.1 == o)?.2)),
            }
        }
        _ => None,
    }
}

/// How a rule treats a cell, for every kind that can be told from the values.
fn tester<'a>(el: &'a El, cells: &[(u32, u32)], values: &HashMap<(u32, u32), Value>, look: Paint) -> Test<'a> {
    let get = |at: &(u32, u32)| values.get(at).unwrap_or(&Value::Empty);
    let numbers = || {
        let mut n: Vec<f64> = cells.iter().filter_map(|at| if let Value::Number(n) = get(at) { Some(*n) } else { None }).collect();
        n.sort_by(f64::total_cmp);
        Numbers(n)
    };
    let on = |a: &str| matches!(el.attr(a), Some("1" | "true"));
    let when = move |hit: bool| hit.then(|| look.clone());
    let word = el.attr("text").unwrap_or_default().to_lowercase();
    match el.attr("type").unwrap_or_default() {
        "cellIs" => {
            let op = el.attr("operator").unwrap_or_default();
            let v: Vec<Value> = el.els().filter(|e| e.name == "formula").filter_map(|f| literal(&f.text())).collect();
            Box::new(move |_, _, x| when(v.first().is_some_and(|a| holds(op, x, a, v.get(1)))))
        }
        "containsText" => Box::new(move |_, _, x| when(!word.is_empty() && plain(x).to_lowercase().contains(&word))),
        "notContainsText" => Box::new(move |_, _, x| when(!plain(x).to_lowercase().contains(&word))),
        "beginsWith" => Box::new(move |_, _, x| when(!word.is_empty() && plain(x).to_lowercase().starts_with(&word))),
        "endsWith" => Box::new(move |_, _, x| when(!word.is_empty() && plain(x).to_lowercase().ends_with(&word))),
        "containsBlanks" => Box::new(move |_, _, x| when(plain(x).trim().is_empty())),
        "notContainsBlanks" => Box::new(move |_, _, x| when(!plain(x).trim().is_empty())),
        "containsErrors" => Box::new(move |_, _, x| when(matches!(x, Value::Error(_)))),
        "notContainsErrors" => Box::new(move |_, _, x| when(!matches!(x, Value::Error(_)))),
        kind @ ("duplicateValues" | "uniqueValues") => {
            let mut seen: HashMap<String, u32> = HashMap::new();
            for at in cells {
                *seen.entry(plain(get(at)).to_lowercase()).or_default() += 1;
            }
            let many = kind == "duplicateValues";
            Box::new(move |_, _, x| when(*x != Value::Empty && (seen.get(&plain(x).to_lowercase()).is_some_and(|n| *n > 1)) == many))
        }
        "top10" => {
            let n = numbers();
            let rank = el.num("rank").unwrap_or(10.0);
            let take = if on("percent") { (n.0.len() as f64 * rank / 100.0).floor().max(1.0) } else { rank } as usize;
            let low = on("bottom");
            let edge = if low {
                n.0.get(take.saturating_sub(1)).copied().or(n.0.last().copied())
            } else {
                n.0.get(n.0.len().saturating_sub(take)).copied()
            };
            Box::new(move |_, _, x| match (x, edge) {
                (Value::Number(x), Some(e)) => when(if low { *x <= e } else { *x >= e }),
                _ => None,
            })
        }
        "aboveAverage" => {
            let n = numbers();
            let mean = n.mean();
            let below = matches!(el.attr("aboveAverage"), Some("0" | "false"));
            let spread = (n.0.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n.0.len().saturating_sub(1).max(1) as f64).sqrt();
            let edge = mean + spread * el.num("stdDev").unwrap_or(0.0) * if below { -1.0 } else { 1.0 };
            let equal = on("equalAverage");
            Box::new(move |_, _, x| match x {
                Value::Number(x) => when(if below { *x < edge } else { *x > edge } || (equal && *x == edge)),
                _ => None,
            })
        }
        kind @ ("colorScale" | "dataBar" | "iconSet") => {
            let n = numbers();
            let inner = el.child(kind);
            let stops: Vec<f64> = inner.into_iter().flat_map(El::els).filter(|e| e.name == "cfvo").map(|e| n.stop(e)).collect();
            Box::new(gauge(kind, inner, stops))
        }
        _ => Box::new(|_, _, _| None),
    }
}

/// Colour scales, bars and icons, which show where a number lies among the others.
fn gauge<'a>(kind: &'a str, inner: Option<&'a El>, stops: Vec<f64>) -> impl Fn(u32, u32, &Value) -> Option<Paint> + 'a {
    let colors: Vec<String> = inner
        .into_iter()
        .flat_map(El::els)
        .filter(|e| e.name == "color")
        .filter_map(|c| Some(c.attr("rgb").and_then(|r| r.get(r.len().checked_sub(6)?..))?.to_uppercase()))
        .collect();
    let size = |a: &str, or: f64| inner.and_then(|e| e.num(a)).unwrap_or(or) / 100.0;
    let (short, long) = (size("minLength", 10.0), size("maxLength", 90.0));
    let back = inner.is_some_and(|e| matches!(e.attr("reverse"), Some("1" | "true")));
    let set = inner.and_then(|e| e.attr("iconSet")).unwrap_or("3TrafficLights1");
    move |_, _, x| {
        let Value::Number(x) = x else { return None };
        let share = |a: f64, b: f64| if b > a { ((x - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
        match kind {
            "colorScale" => {
                if colors.len() != stops.len() || stops.len() < 2 {
                    return None;
                }
                let k = stops[1..stops.len() - 1].iter().filter(|s| x > *s).count();
                Some(Paint { fill: Some(mix(&colors[k], &colors[k + 1], share(stops[k], stops[k + 1]))), ..Default::default() })
            }
            "dataBar" => {
                let (a, b) = (*stops.first()?, *stops.get(1)?);
                let color = colors.first().cloned().unwrap_or_else(|| "638EC6".into());
                Some(Paint { bar: Some((short + (long - short) * share(a, b), color)), ..Default::default() })
            }
            _ => {
                let n = stops.len() as u32;
                let k = stops.iter().skip(1).filter(|s| x >= *s).count() as u32;
                Some(Paint { icon: Some((set.into(), if back { n.saturating_sub(k + 1) } else { k }, n)), ..Default::default() })
            }
        }
    }
}

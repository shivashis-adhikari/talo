//! Cell addresses, and moving them inside formulas without touching anything else in the text.

pub const MAX_ROW: u32 = 1_048_576;
pub const MAX_COL: u32 = 16_384;

pub fn col_name(mut c: u32) -> String {
    let mut out = Vec::new();
    while c > 0 {
        out.push(b'A' + ((c - 1) % 26) as u8);
        c = (c - 1) / 26;
    }
    out.iter().rev().map(|b| *b as char).collect()
}
pub fn cell_name(row: u32, col: u32) -> String {
    format!("{}{row}", col_name(col))
}
pub fn parse_col(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 {
        return None;
    }
    let n = s.bytes().try_fold(0u32, |n, b| b.is_ascii_alphabetic().then(|| n * 26 + (b.to_ascii_uppercase() - b'A' + 1) as u32))?;
    (n <= MAX_COL).then_some(n)
}
/// `B4` or `$B$4` as (row, column), counted from 1.
pub fn parse_cell(s: &str) -> Option<(u32, u32)> {
    let p = Part::parse(s)?;
    Some((p.row?.0, p.col?.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub r1: u32,
    pub c1: u32,
    pub r2: u32,
    pub c2: u32,
}

impl Range {
    /// `A1`, `A1:B4`, `A:B` or `2:5`.
    pub fn parse(s: &str) -> Option<Range> {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        let (a, b) = (Part::parse(a)?, Part::parse(b)?);
        if (a.row.is_none() || a.col.is_none()) && !s.contains(':') {
            return None;
        }
        let pair = |a: Option<(u32, bool)>, b: Option<(u32, bool)>, max| match (a, b) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.0.max(b.0))),
            (None, None) => Some((1, max)),
            _ => None,
        };
        let (r, c) = (pair(a.row, b.row, MAX_ROW)?, pair(a.col, b.col, MAX_COL)?);
        Some(Range { r1: r.0, c1: c.0, r2: r.1, c2: c.1 })
    }
    pub fn name(&self) -> String {
        if (self.r1, self.c1) == (self.r2, self.c2) {
            cell_name(self.r1, self.c1)
        } else {
            format!("{}:{}", cell_name(self.r1, self.c1), cell_name(self.r2, self.c2))
        }
    }
    pub fn contains(&self, r: u32, c: u32) -> bool {
        (self.r1..=self.r2).contains(&r) && (self.c1..=self.c2).contains(&c)
    }
    pub fn meets(&self, o: &Range) -> bool {
        self.r1 <= o.r2 && o.r1 <= self.r2 && self.c1 <= o.c2 && o.c1 <= self.c2
    }
    pub fn cells(&self) -> impl Iterator<Item = (u32, u32)> + use<> {
        let Range { r1, c1, r2, c2 } = *self;
        (r1..=r2).flat_map(move |r| (c1..=c2).map(move |c| (r, c)))
    }
    pub fn len(&self) -> u64 {
        (self.r2 - self.r1 + 1) as u64 * (self.c2 - self.c1 + 1) as u64
    }
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// One end of a reference: a column, a row or both, each with its `$`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub col: Option<(u32, bool)>,
    pub row: Option<(u32, bool)>,
}

impl Part {
    fn parse(s: &str) -> Option<Part> {
        let (col_abs, rest) = s.strip_prefix('$').map_or((false, s), |r| (true, r));
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (l, rest) = rest.split_at(letters);
        let col = if l.is_empty() { None } else { Some((parse_col(l)?, col_abs)) };
        if rest.is_empty() {
            return col.map(|c| Part { col: Some(c), row: None });
        }
        let (row_abs, digits) = match (rest.strip_prefix('$'), col) {
            (Some(d), Some(_)) => (true, d),
            (None, Some(_)) => (false, rest),
            (None, None) => (col_abs, rest),
            _ => return None,
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || digits.starts_with('0') {
            return None;
        }
        let row = digits.parse().ok().filter(|r| *r <= MAX_ROW)?;
        Some(Part { col, row: Some((row, row_abs)) })
    }
    fn write(&self, out: &mut String) {
        let mark = |abs| if abs { "$" } else { "" };
        if let Some((c, abs)) = self.col {
            out.push_str(mark(abs));
            out.push_str(&col_name(c));
        }
        if let Some((r, abs)) = self.row {
            out.push_str(mark(abs));
            out.push_str(&r.to_string());
        }
    }
}

/// Rewrites every reference in a formula. The callback gets the sheet named in front of the
/// reference, if any, and both ends; returning nothing turns the reference into `#REF!`.
pub fn map_refs(
    formula: &str,
    sheet_name: impl Fn(&str) -> Option<String>,
    mut f: impl FnMut(Option<&str>, Part, Option<Part>) -> Option<(Part, Option<Part>)>,
) -> String {
    let b: Vec<char> = formula.chars().collect();
    let text = |a: usize, z: usize| b[a..z].iter().collect::<String>();
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\' | '?');
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    let mut sheet: Option<String> = None;
    while i < b.len() {
        let start = i;
        match b[i] {
            '"' => {
                i += 1;
                while i < b.len() {
                    if b[i] == '"' {
                        i += 1;
                        if b.get(i) != Some(&'"') {
                            break;
                        }
                    }
                    i += 1;
                }
                out.push_str(&text(start, i.min(b.len())));
                sheet = None;
            }
            '\'' => {
                i += 1;
                let mut name = String::new();
                while i < b.len() {
                    if b[i] == '\'' {
                        i += 1;
                        if b.get(i) != Some(&'\'') {
                            break;
                        }
                    }
                    name.push(b[i]);
                    i += 1;
                }
                if b.get(i) == Some(&'!') {
                    i += 1;
                    match sheet_name(&name) {
                        Some(new) => out.push_str(&format!("{}!", quote_sheet(&new))),
                        None => out.push_str(&text(start, i)),
                    }
                    sheet = Some(name);
                } else {
                    out.push_str(&text(start, i.min(b.len())));
                }
            }
            // Table columns and references to other workbooks.
            '[' => {
                let mut depth = 0;
                while i < b.len() {
                    match b[i] {
                        '[' => depth += 1,
                        ']' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                // `[1]Sheet1!A1` points outside this workbook.
                let mut j = i;
                while j < b.len() && word(b[j]) {
                    j += 1;
                }
                if b.get(j) == Some(&'!') {
                    i = j + 1;
                    while i < b.len() && (word(b[i]) || b[i] == ':') {
                        i += 1;
                    }
                }
                out.push_str(&text(start, i));
                sheet = None;
            }
            c if word(c) => {
                while i < b.len() && word(b[i]) {
                    i += 1;
                }
                let w = text(start, i);
                if b.get(i) == Some(&'!') {
                    i += 1;
                    match sheet_name(&w) {
                        Some(new) => out.push_str(&format!("{}!", quote_sheet(&new))),
                        None => out.push_str(&text(start, i)),
                    }
                    sheet = Some(w);
                    continue;
                }
                let is_call = b.get(i) == Some(&'(') || b.get(i) == Some(&'[');
                let first = Part::parse(&w).filter(|_| !is_call);
                // Look for the second half of a range.
                let mut second = None;
                let mut end = i;
                if first.is_some() && b.get(i) == Some(&':') {
                    let mut j = i + 1;
                    while j < b.len() && word(b[j]) {
                        j += 1;
                    }
                    if b.get(j) != Some(&'(') && b.get(j) != Some(&'!') {
                        second = Part::parse(&text(i + 1, j));
                        end = j;
                    }
                }
                match (first, second) {
                    (Some(a), Some(z)) if a.col.is_some() == z.col.is_some() && a.row.is_some() == z.row.is_some() => {
                        i = end;
                        emit(&mut out, f(sheet.as_deref(), a, Some(z)));
                    }
                    (Some(a), _) if a.col.is_some() && a.row.is_some() => emit(&mut out, f(sheet.as_deref(), a, None)),
                    _ => out.push_str(&w),
                }
                sheet = None;
            }
            c => {
                out.push(c);
                i += 1;
                if c != ' ' {
                    sheet = None;
                }
            }
        }
    }
    out
}

fn emit(out: &mut String, r: Option<(Part, Option<Part>)>) {
    match r {
        Some((a, z)) => {
            a.write(out);
            if let Some(z) = z {
                out.push(':');
                z.write(out);
            }
        }
        None => out.push_str("#REF!"),
    }
}

pub fn quote_sheet(name: &str) -> String {
    let simple = name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && Part::parse(name).is_none()
        && !name.is_empty();
    if simple { name.into() } else { format!("'{}'", name.replace('\'', "''")) }
}

/// Rows or columns being inserted (`count` > 0) or deleted (`count` < 0) at `at`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shift {
    pub rows: bool,
    pub at: u32,
    pub count: i64,
}

impl Shift {
    /// Where a single line ends up, or nothing if it is deleted.
    pub fn line(&self, i: u32) -> Option<u32> {
        if i < self.at {
            return Some(i);
        }
        if self.count < 0 && (i as i64) < self.at as i64 - self.count {
            return None;
        }
        u32::try_from(i as i64 + self.count).ok().filter(|n| *n <= if self.rows { MAX_ROW } else { MAX_COL })
    }
    /// Where a span ends up. Deleting part of it shrinks it.
    pub fn span(&self, a: u32, z: u32) -> Option<(u32, u32)> {
        let max = if self.rows { MAX_ROW } else { MAX_COL };
        if (a, z) == (1, max) {
            return Some((a, z));
        }
        if self.count >= 0 {
            return Some((self.line(a)?, self.line(z).unwrap_or(max)));
        }
        let start = self.line(a).unwrap_or(self.at);
        let end = self.line(z).unwrap_or(self.at - 1);
        (start <= end).then_some((start, end))
    }
    pub fn cell(&self, row: u32, col: u32) -> Option<(u32, u32)> {
        if self.rows { Some((self.line(row)?, col)) } else { Some((row, self.line(col)?)) }
    }
    pub fn range(&self, r: Range) -> Option<Range> {
        if self.rows {
            let (r1, r2) = self.span(r.r1, r.r2)?;
            Some(Range { r1, r2, ..r })
        } else {
            let (c1, c2) = self.span(r.c1, r.c2)?;
            Some(Range { c1, c2, ..r })
        }
    }
    /// Applies the move to a formula. `home` is the sheet the formula is on and `target` the one
    /// whose lines move.
    pub fn formula(&self, formula: &str, home: &str, target: &str) -> String {
        map_refs(
            formula,
            |_| None,
            |sheet, a, z| {
                if !sheet.unwrap_or(home).eq_ignore_ascii_case(target) {
                    return Some((a, z));
                }
                let pick = |p: &Part| if self.rows { p.row } else { p.col };
                let put = |mut p: Part, v: u32| {
                    let slot = if self.rows { &mut p.row } else { &mut p.col };
                    if let Some(s) = slot {
                        s.0 = v;
                    }
                    p
                };
                match (pick(&a), z.as_ref().and_then(pick)) {
                    (None, _) => Some((a, z)),
                    (Some(x), Some(y)) => {
                        let (lo, hi) = self.span(x.0.min(y.0), x.0.max(y.0))?;
                        let (na, nz) = if x.0 <= y.0 { (lo, hi) } else { (hi, lo) };
                        Some((put(a, na), z.map(|z| put(z, nz))))
                    }
                    (Some(x), None) => Some((put(a, self.line(x.0)?), z)),
                }
            },
        )
    }
}

/// A formula as it reads after being copied `rows` down and `cols` to the right.
pub fn offset(formula: &str, rows: i64, cols: i64) -> String {
    let go = |v: Option<(u32, bool)>, by: i64, max: u32| match v {
        Some((n, false)) => u32::try_from(n as i64 + by).ok().filter(|n| *n >= 1 && *n <= max).map(|n| Some((n, false))),
        other => Some(other),
    };
    let part = |p: Part| Some(Part { col: go(p.col, cols, MAX_COL)?, row: go(p.row, rows, MAX_ROW)? });
    map_refs(
        formula,
        |_| None,
        |_, a, z| {
            Some((
                part(a)?,
                match z {
                    Some(z) => Some(part(z)?),
                    None => None,
                },
            ))
        },
    )
}

/// A formula with its references written as distances from the cell it is in, so that copies of one
/// formula read the same wherever they are.
pub fn relative(formula: &str, row: u32, col: u32) -> String {
    let mut out = String::new();
    map_refs(
        formula,
        |_| None,
        |sheet, a, z| {
            for p in [Some(a), z].into_iter().flatten() {
                let part = |v: Option<(u32, bool)>, home: u32| match v {
                    Some((n, true)) => format!("${n}"),
                    Some((n, false)) => format!("{}", n as i64 - home as i64),
                    None => String::new(),
                };
                out.push_str(&format!("{}!{},{};", sheet.unwrap_or_default(), part(p.row, row), part(p.col, col)));
            }
            Some((a, z))
        },
    );
    // What is left of the formula once its references are taken out.
    out + &map_refs(formula, |_| None, |_, _, _| None)
}

pub fn rename_sheet(formula: &str, from: &str, to: &str) -> String {
    map_refs(formula, |s| s.eq_ignore_ascii_case(from).then(|| to.to_string()), |_, a, z| Some((a, z)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for c in [1, 26, 27, 702, 703, 16384] {
            assert_eq!(parse_col(&col_name(c)), Some(c));
        }
        assert_eq!(parse_cell("$XFD$1048576"), Some((1048576, 16384)));
        for bad in ["XFE1", "A0", "A1048577", "1A", "", "$", "A$"] {
            assert_eq!(parse_cell(bad), None, "{bad}");
        }
        assert_eq!(Range::parse("B:C").unwrap().r2, MAX_ROW);
    }

    #[test]
    fn inserting_and_deleting_rows_moves_only_real_references() {
        let ins = Shift { rows: true, at: 3, count: 2 };
        let f = |s: &str| ins.formula(s, "Data", "Data");
        assert_eq!(f("SUM(A1:A5)+$B$3+LOG10(C2)"), "SUM(A1:A7)+$B$5+LOG10(C2)");
        assert_eq!(f("\"A5\"&A5&Table1[A5]&[1]Data!A5"), "\"A5\"&A7&Table1[A5]&[1]Data!A5");
        assert_eq!(f("Other!A5+'Data'!A5+data!A5"), "Other!A5+'Data'!A7+data!A7");
        assert_eq!(f("A:A+3:4+TRUE+A5B"), "A:A+5:6+TRUE+A5B");
        let del = Shift { rows: true, at: 3, count: -2 };
        let f = |s: &str| del.formula(s, "Data", "Data");
        assert_eq!(f("SUM(A1:A5)+A3+A5"), "SUM(A1:A3)+#REF!+A3");
        assert_eq!(f("SUM(A3:A4)+SUM(A4:A9)"), "SUM(#REF!)+SUM(A3:A7)");
        let cols = Shift { rows: false, at: 2, count: 1 };
        assert_eq!(cols.formula("B2+$C:D+2:2", "S", "S"), "C2+$D:E+2:2");
    }

    #[test]
    fn copying_and_renaming() {
        assert_eq!(offset("A1+$A1+A$1+$A$1+SUM(B2:B3)", 1, 1), "B2+$A2+B$1+$A$1+SUM(C3:C4)");
        assert_eq!(offset("A1", -1, 0), "#REF!");
        assert_eq!(rename_sheet("Old!A1+'Old'!B2+\"Old!\"&Older!A1", "Old", "New name"), "'New name'!A1+'New name'!B2+\"Old!\"&Older!A1");
    }
}

//! Numbers in running text: finding them, comparing them with a cell, and writing a new value in the
//! same style as the old one.

#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    pub start: usize,
    pub end: usize,
    /// What the digits say, before `million` or `%` is applied.
    pub digits: f64,
    /// What one unit of `digits` is worth: 1,000,000 for "4.2 million", 0.01 for "12%".
    pub unit: f64,
    pub places: usize,
    pub grouped: bool,
    /// Digits that carry information, so 1,200 has two.
    pub precise: usize,
    pub marked: bool,
}

impl Number {
    pub fn value(&self) -> f64 {
        self.digits * self.unit
    }
    /// Whether this is how `value` would be written, given how far the number is rounded.
    pub fn shows(&self, value: f64) -> bool {
        round(value / self.unit, self.places) == round(self.digits, self.places)
    }
}

fn round(v: f64, places: usize) -> f64 {
    let p = 10f64.powi(places as i32);
    ((v.abs() * p * (1.0 + 4.0 * f64::EPSILON) + 0.5).floor() / p).copysign(if v == 0.0 { 1.0 } else { v })
}

const MONEY: [char; 8] = ['$', '€', '£', '¥', '₹', '₩', '₺', '₽'];
const UNITS: [(&str, f64); 15] = [
    ("thousand", 1e3),
    ("million", 1e6),
    ("billion", 1e9),
    ("trillion", 1e12),
    ("percent", 0.01),
    ("per cent", 0.01),
    ("mn", 1e6),
    ("bn", 1e9),
    ("tn", 1e12),
    ("k", 1e3),
    ("K", 1e3),
    ("m", 1e6),
    ("M", 1e6),
    ("B", 1e9),
    ("%", 0.01),
];

/// Every number in a text that could be a figure. Dates, times, versions and phone numbers are left
/// out, as are plain years.
pub fn numbers(text: &str) -> Vec<Number> {
    let c: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| c.get(i).map(|x| x.1);
    let pos = |i: usize| c.get(i).map_or(text.len(), |x| x.0);
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !c[i].1.is_ascii_digit() {
            i += 1;
            continue;
        }
        let first = i;
        // Digits, with commas only where thousands separators belong.
        let mut digits = String::new();
        let mut grouped = false;
        while let Some(ch) = at(i) {
            if ch.is_ascii_digit() {
                digits.push(ch);
            } else if ch == ','
                && (1..=3).all(|k| at(i + k).is_some_and(|d| d.is_ascii_digit()))
                && !at(i + 4).is_some_and(|d| d.is_ascii_digit())
            {
                grouped = true;
            } else {
                break;
            }
            i += 1;
        }
        let mut places = 0;
        if at(i) == Some('.') && at(i + 1).is_some_and(|d| d.is_ascii_digit()) {
            digits.push('.');
            i += 1;
            while let Some(d) = at(i).filter(char::is_ascii_digit) {
                digits.push(d);
                places += 1;
                i += 1;
            }
        }
        let mut start = first;
        let mut before = first.checked_sub(1).and_then(at);
        let mut money = false;
        if before.is_some_and(|b| MONEY.contains(&b)) {
            money = true;
            start -= 1;
            before = start.checked_sub(1).and_then(at);
        }
        let mut negative = false;
        if matches!(before, Some('-' | '\u{2212}')) && start.checked_sub(2).and_then(at).is_none_or(|b| b.is_whitespace() || b == '(') {
            negative = true;
            start -= 1;
            before = start.checked_sub(1).and_then(at);
        }
        // Words glued to digits (A4, Q3), and date, time, version and range punctuation.
        let glued = |b: Option<char>| b.is_some_and(|b| b.is_alphanumeric() || matches!(b, '_' | '#' | '/' | ':' | '.' | '\u{2013}'));
        let mut unit = 1.0;
        let mut end = i;
        let rest: String = c[i.min(c.len())..].iter().take(10).map(|x| x.1).collect();
        for (name, v) in UNITS {
            let Some(r) = rest
                .strip_prefix(name)
                .map(|r| (r, 0))
                .or_else(|| rest.strip_prefix(' ').and_then(|r| r.strip_prefix(name)).filter(|_| name.len() > 1).map(|r| (r, 1)))
            else {
                continue;
            };
            if name == "%" || !r.0.starts_with(|c: char| c.is_alphanumeric()) {
                unit = v;
                end = i + r.1 + name.chars().count();
                break;
            }
        }
        let next = at(end);
        let hyphen = !negative && before == Some('-') && start.checked_sub(2).and_then(at).is_some_and(char::is_alphanumeric);
        let tail = end == i
            && (next.is_some_and(|n| n.is_alphanumeric() || n == '_')
                || (matches!(next, Some('-' | '/' | ':' | '.' | '\u{2013}')) && at(end + 1).is_some_and(|n| n.is_ascii_digit())));
        let wrapped = before == Some('(') && next == Some(')') && !negative;
        if glued(before) || hyphen || tail {
            // Skip the rest of whatever this belongs to.
            while at(i).is_some_and(|n| {
                n.is_alphanumeric() || (matches!(n, '.' | '/' | ':' | '-') && at(i + 1).is_some_and(|d| d.is_ascii_digit()))
            }) {
                i += 1;
            }
            continue;
        }
        i = end;
        let Ok(mut v) = digits.parse::<f64>() else { continue };
        let marked = money || unit != 1.0 || grouped;
        if !marked && places == 0 && digits.len() == 4 && (1900.0..=2100.0).contains(&v) {
            continue;
        }
        if wrapped && marked {
            // Accountants write losses in brackets.
            negative = true;
            start -= 1;
            end += 1;
        }
        if negative {
            v = -v;
        }
        let plain: String = digits.chars().filter(|c| *c != '.').collect();
        let lead = plain.trim_start_matches('0');
        let precise = if places > 0 { lead.len() } else { lead.trim_end_matches('0').len() };
        out.push(Number { start: pos(start), end: pos(end), digits: v, unit, places, grouped, precise, marked });
    }
    out
}

/// Writes `value` the way `old` was written: same currency sign, decimals, unit and brackets.
/// Returns nothing if `old` is not a single number.
pub fn rewrite(old: &str, value: f64) -> Option<String> {
    let found = numbers(old);
    let [n] = found.as_slice() else { return None };
    let token = &old[n.start..n.end];
    let v = round(value / n.unit, n.places);
    let mut digits = format!("{:.*}", n.places, v.abs());
    // Four digits are often written without a comma, so follow the old number only where it shows.
    let whole = digits.split('.').next().unwrap_or_default().len();
    if n.grouped || (n.digits.abs() < 1000.0 && whole > 3) {
        let (w, d) = digits.split_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((digits.clone(), String::new()));
        let mut out = String::new();
        for (i, ch) in w.chars().enumerate() {
            if i > 0 && (w.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        digits = out + &d;
    }
    let first = token.find(|c: char| c.is_ascii_digit())?;
    let last = token.rfind(|c: char| c.is_ascii_digit())? + 1;
    let (mut head, mut tail) = (token[..first].to_string(), token[last..].to_string());
    let brackets = head.starts_with('(') && tail.ends_with(')');
    if brackets {
        head.remove(0);
        tail.pop();
    }
    head = head.trim_start_matches(['-', '\u{2212}']).to_string();
    let body = format!("{head}{digits}{tail}");
    let body = if v < 0.0 { if brackets { format!("({body})") } else { format!("-{body}") } } else { body };
    Some(format!("{}{body}{}", &old[..n.start], &old[n.end..]))
}

/// How sure we can be that a number in a text is a copy of a cell. `label` describes the cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Likeness {
    Possible,
    Likely,
}

pub fn likeness(n: &Number, value: f64, label: &str, text: &str) -> Option<Likeness> {
    if value == 0.0 || !n.shows(value) {
        return None;
    }
    let text = text.to_lowercase();
    let named = label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 3 || w.starts_with('q'))
        .any(|w| !w.is_empty() && text.contains(w));
    match (n.precise, named) {
        (4.., _) | (3, true) => Some(Likeness::Likely),
        (3, false) if n.marked => Some(Likeness::Possible),
        (2, true) if n.marked => Some(Likeness::Possible),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(t: &str) -> Vec<(&str, f64)> {
        numbers(t).iter().map(|n| (&t[n.start..n.end], (n.value() * 1e6).round() / 1e6)).collect()
    }

    #[test]
    fn finds_figures_and_skips_dates_versions_and_codes() {
        assert_eq!(
            found("Sales rose 12.5% to $4.2 million, from €3,750,000 (excluding a loss of (1,204))."),
            [("12.5%", 0.125), ("$4.2 million", 4_200_000.0), ("€3,750,000", 3_750_000.0), ("(1,204)", -1204.0)]
        );
        assert_eq!(found("In 2026, on 30/09/2026 at 10:30, v2.1.3, A4, Q3, item 3.2.1, 555-0142, COVID-19"), []);
        assert_eq!(
            found("up 5k, -3.5 degrees, 12 pupils, £1.1bn."),
            [("5k", 5000.0), ("-3.5", -3.5), ("12", 12.0), ("£1.1bn", 1_100_000_000.0)]
        );
        assert_eq!(found("1,20 and 1,2345"), [("1", 1.0), ("20", 20.0), ("1", 1.0), ("2345", 2345.0)]);
    }

    #[test]
    fn new_values_keep_the_old_style() {
        for (old, value, new) in [
            ("$4.2 million", 5_149_000.0, "$5.1 million"),
            ("12.5%", 0.0825, "8.3%"),
            ("(1,204)", -980.0, "(980)"),
            ("(1,204)", 980.0, "980"),
            ("€950", 1250.4, "€1,250"),
            ("1200", 1350.5, "1351"),
            ("5,600.75", 6600.75, "6,600.75"),
            ("£3m", -2_600_000.0, "-£3m"),
        ] {
            assert_eq!(rewrite(old, value).as_deref(), Some(new), "{old}");
        }
        assert_eq!(rewrite("North", 3.0), None);
    }

    #[test]
    fn copies_are_recognised_by_value_and_context() {
        let like = |t: &str, v: f64, label: &str| numbers(t).first().and_then(|n| likeness(n, v, label, t));
        assert_eq!(like("Total revenue was 5,600.75", 5600.75, "Total"), Some(Likeness::Likely));
        assert_eq!(like("Revenue reached $5.6 million", 5_600_750.0, "Revenue, 2026"), Some(Likeness::Possible));
        assert_eq!(like("There were 12 pupils", 12.0, "Pupils"), None);
        assert_eq!(like("Total revenue was 5,601.75", 5600.75, "Total"), None);
    }
}

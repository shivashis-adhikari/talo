//! An XML tree that writes back exactly what it read.
//!
//! Every tag keeps its original source text. Changing an attribute discards the source of that one
//! tag; everything else is copied through untouched.

use crate::error::{Result, bad};
use quick_xml::{Reader, events::Event};

const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    El(El),
    /// Character data as it appears in the file, entities included.
    Text(String),
    /// Declarations, comments and processing instructions.
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct El {
    pub name: String,
    attrs: Vec<(String, String)>,
    source: Option<String>,
    empty_tag: bool,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub struct Doc {
    before: Vec<Node>,
    pub root: El,
    after: Vec<Node>,
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Characters XML 1.0 cannot carry at all.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn parse_attrs(tag: &str) -> Vec<(String, String)> {
    // `tag` is the full source of a start tag that quick-xml has already accepted.
    let inner = tag.trim_start_matches('<').trim_end_matches('>').trim_end_matches('/');
    let mut rest = inner.find(|c: char| c.is_whitespace()).map_or("", |i| &inner[i..]);
    let mut out = Vec::new();
    while let Some(eq) = rest.find('=') {
        let name = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
        let Some(end) = after[1..].find(quote) else { break };
        out.push((name, unescape(&after[1..=end])));
        rest = &after[end + 2..];
    }
    out
}

/// Prefixes this codebase looks elements up by. Files may use any prefix they like.
const PREFIXES: &[(&str, &str)] = &[
    ("http://schemas.openxmlformats.org/spreadsheetml/2006/main", ""),
    ("http://schemas.openxmlformats.org/wordprocessingml/2006/main", "w"),
    ("http://schemas.openxmlformats.org/presentationml/2006/main", "p"),
    ("http://schemas.openxmlformats.org/drawingml/2006/main", "a"),
    ("http://schemas.openxmlformats.org/drawingml/2006/chart", "c"),
    ("http://schemas.openxmlformats.org/drawingml/2006/picture", "pic"),
    ("http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing", "xdr"),
    ("http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing", "wp"),
    ("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "r"),
    ("http://schemas.openxmlformats.org/package/2006/relationships", ""),
    ("http://schemas.openxmlformats.org/package/2006/content-types", ""),
    ("http://schemas.openxmlformats.org/markup-compatibility/2006", "mc"),
    ("http://schemas.microsoft.com/office/word/2010/wordml", "w14"),
    ("http://schemas.microsoft.com/office/excel/2006/main", "xm"),
    ("urn:schemas-microsoft-com:vml", "v"),
    ("urn:schemas-microsoft-com:office:office", "o"),
    ("urn:schemas-microsoft-com:office:excel", "x"),
];

fn usual_prefix(uri: &str) -> Option<&'static str> {
    PREFIXES.iter().find(|(u, _)| *u == uri).map(|(_, p)| *p)
}

impl Doc {
    /// Renames elements and attributes that use an unusual prefix for a namespace this codebase
    /// knows. Files made by the usual programs come through without a single change.
    pub fn usual_prefixes(&mut self) {
        let mut odd: Vec<(String, String)> = Vec::new();
        self.root.walk(&mut |e| {
            for (n, uri) in &e.attrs {
                let prefix = if n == "xmlns" { Some("") } else { n.strip_prefix("xmlns:") };
                if let (Some(p), Some(usual)) = (prefix, usual_prefix(uri))
                    && p != usual
                    && !odd.iter().any(|(u, _)| u == uri)
                {
                    odd.push((uri.clone(), usual.to_string()));
                }
            }
        });
        if odd.is_empty() {
            return;
        }
        rename(&mut self.root, &mut Vec::new());
        for (uri, p) in odd {
            let name = if p.is_empty() { "xmlns".to_string() } else { format!("xmlns:{p}") };
            if self.root.attr(&name).is_none() {
                self.root.set(&name, uri);
            }
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Doc> {
        let text = decode(bytes)?;
        let mut reader = Reader::from_str(&text);
        let mut stack: Vec<El> = Vec::new();
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let mut root: Option<El> = None;
        loop {
            let start = reader.buffer_position() as usize;
            let event = reader.read_event().map_err(|e| bad(format!("The file contains damaged XML ({e})")))?;
            let end = reader.buffer_position() as usize;
            let raw = text.get(start..end).unwrap_or_default();
            let node = match event {
                Event::Eof => break,
                Event::DocType(_) => return Err(bad("The file contains a document type declaration, which TALO does not accept")),
                Event::Start(e) => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(bad("The file is nested too deeply to open safely"));
                    }
                    let name = e.name().as_ref().to_string();
                    stack.push(El { name, attrs: parse_attrs(raw), source: Some(raw.to_string()), empty_tag: false, children: Vec::new() });
                    continue;
                }
                Event::Empty(e) => {
                    let name = e.name().as_ref().to_string();
                    Node::El(El { name, attrs: parse_attrs(raw), source: Some(raw.to_string()), empty_tag: true, children: Vec::new() })
                }
                Event::End(_) => match stack.pop() {
                    Some(el) => Node::El(el),
                    None => return Err(bad("The file contains damaged XML")),
                },
                Event::Text(_) | Event::CData(_) | Event::GeneralRef(_) => Node::Text(raw.to_string()),
                _ => Node::Other(raw.to_string()),
            };
            match stack.last_mut() {
                Some(parent) => {
                    if let (Node::Text(t), Some(Node::Text(prev))) = (&node, parent.children.last_mut()) {
                        prev.push_str(t);
                    } else {
                        parent.children.push(node);
                    }
                }
                None => match node {
                    Node::El(el) if root.is_none() => root = Some(el),
                    other if root.is_none() => before.push(other),
                    other => after.push(other),
                },
            }
        }
        if !stack.is_empty() {
            return Err(bad("The file ends in the middle of its XML"));
        }
        let root = root.ok_or_else(|| bad("The file contains an empty XML part"))?;
        Ok(Doc { before, root, after })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        self.before.iter().for_each(|n| n.write(&mut out));
        self.root.write(&mut out);
        self.after.iter().for_each(|n| n.write(&mut out));
        out.into_bytes()
    }
}

/// UTF-8 with or without a byte-order mark, or UTF-16 with one.
pub fn decode(bytes: &[u8]) -> Result<String> {
    let utf16 = |swap: bool| {
        let units = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| if swap { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
        String::from_utf16(&units.collect::<Vec<_>>())
            .map(|s| s.replacen("UTF-16", "UTF-8", 1).replacen("utf-16", "UTF-8", 1))
            .map_err(|_| bad("The file contains text that is not valid UTF-16"))
    };
    match bytes {
        [0xff, 0xfe, ..] => utf16(false),
        [0xfe, 0xff, ..] => utf16(true),
        [0xef, 0xbb, 0xbf, rest @ ..] => {
            String::from_utf8(rest.to_vec()).map_err(|_| bad("The file contains text that is not valid UTF-8"))
        }
        _ => String::from_utf8(bytes.to_vec()).map_err(|_| bad("The file contains text that is not valid UTF-8")),
    }
}

impl Node {
    pub fn write(&self, out: &mut String) {
        match self {
            Node::El(el) => el.write(out),
            Node::Text(t) | Node::Other(t) => out.push_str(t),
        }
    }
    pub fn el(&self) -> Option<&El> {
        match self {
            Node::El(el) => Some(el),
            _ => None,
        }
    }
    pub fn el_mut(&mut self) -> Option<&mut El> {
        match self {
            Node::El(el) => Some(el),
            _ => None,
        }
    }
}

fn rename(e: &mut El, scope: &mut Vec<(String, String)>) {
    let depth = scope.len();
    for (n, uri) in &e.attrs {
        if n == "xmlns" {
            scope.push((String::new(), uri.clone()));
        } else if let Some(p) = n.strip_prefix("xmlns:") {
            scope.push((p.to_string(), uri.clone()));
        }
    }
    let usual = |name: &str, element: bool| {
        let (p, local) = name.split_once(':').unwrap_or(("", name));
        if (p.is_empty() && !element) || p == "xmlns" {
            return None;
        }
        let new = scope.iter().rev().find(|(s, _)| s == p).and_then(|(_, uri)| usual_prefix(uri))?;
        // An attribute without a prefix belongs to no namespace, so it always needs one.
        (new != p && (element || !new.is_empty())).then(|| if new.is_empty() { local.to_string() } else { format!("{new}:{local}") })
    };
    if let Some(new) = usual(&e.name, true) {
        e.name = new;
        e.source = None;
    }
    for i in 0..e.attrs.len() {
        if let Some(new) = usual(&e.attrs[i].0, false) {
            e.attrs[i].0 = new;
            e.source = None;
        }
    }
    e.els_mut().for_each(|c| rename(c, scope));
    scope.truncate(depth);
}

impl From<El> for Node {
    fn from(el: El) -> Node {
        Node::El(el)
    }
}

impl El {
    pub fn new(name: &str) -> El {
        El { name: name.into(), attrs: Vec::new(), source: None, empty_tag: false, children: Vec::new() }
    }
    /// Parses a fragment written in this codebase. Only for literals and already-escaped text.
    pub fn parse(fragment: &str) -> Result<El> {
        Doc::parse(fragment.as_bytes()).map(|d| d.root)
    }
    pub fn with(mut self, name: &str, value: impl ToString) -> El {
        self.set(name, value);
        self
    }
    pub fn child_of(mut self, child: impl Into<Node>) -> El {
        self.children.push(child.into());
        self
    }
    pub fn text_node(mut self, text: &str) -> El {
        self.children.push(Node::Text(escape(text)));
        self
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    pub fn attrs(&self) -> &[(String, String)] {
        &self.attrs
    }
    pub fn num(&self, name: &str) -> Option<f64> {
        self.attr(name).and_then(|v| v.trim().parse().ok())
    }
    pub fn set(&mut self, name: &str, value: impl ToString) {
        let value = value.to_string();
        if self.attr(name) == Some(&value) {
            return;
        }
        self.source = None;
        match self.attrs.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value,
            None => self.attrs.push((name.into(), value)),
        }
    }
    pub fn unset(&mut self, name: &str) {
        if self.attr(name).is_some() {
            self.source = None;
            self.attrs.retain(|(n, _)| n != name);
        }
    }
    pub fn els(&self) -> impl DoubleEndedIterator<Item = &El> {
        self.children.iter().filter_map(Node::el)
    }
    pub fn els_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut El> {
        self.children.iter_mut().filter_map(Node::el_mut)
    }
    pub fn child(&self, name: &str) -> Option<&El> {
        self.els().find(|e| e.name == name)
    }
    pub fn child_mut(&mut self, name: &str) -> Option<&mut El> {
        self.els_mut().find(|e| e.name == name)
    }
    pub fn path(&self, names: &[&str]) -> Option<&El> {
        names.iter().try_fold(self, |el, n| el.child(n))
    }
    pub fn path_mut(&mut self, names: &[&str]) -> Option<&mut El> {
        let mut el = self;
        for n in names {
            el = el.child_mut(n)?;
        }
        Some(el)
    }
    pub fn named<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = &'a El> {
        self.els().filter(move |e| e.name == name)
    }
    /// The first descendant with this name, depth first.
    pub fn find(&self, name: &str) -> Option<&El> {
        self.els().find_map(|e| if e.name == name { Some(e) } else { e.find(name) })
    }
    pub fn find_mut(&mut self, name: &str) -> Option<&mut El> {
        for e in self.els_mut() {
            if e.name == name {
                return Some(e);
            }
            if let Some(hit) = e.find_mut(name) {
                return Some(hit);
            }
        }
        None
    }
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a El)) {
        f(self);
        self.els().for_each(|e| e.walk(f));
    }
    pub fn walk_mut(&mut self, f: &mut impl FnMut(&mut El)) {
        f(self);
        self.els_mut().for_each(|e| e.walk_mut(f));
    }
    pub fn remove(&mut self, name: &str) {
        self.children.retain(|n| n.el().is_none_or(|e| e.name != name));
    }
    /// Text of this element and everything inside it, unescaped.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for n in &self.children {
            match n {
                Node::Text(t) => match t.strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
                    Some(cdata) => out.push_str(cdata),
                    None => out.push_str(&unescape(t)),
                },
                Node::El(e) => out.push_str(&e.text()),
                Node::Other(_) => {}
            }
        }
        out
    }
    /// Finds the named child or adds it, keeping children in the order the format's schema requires.
    pub fn ensure(&mut self, name: &str, order: &[&str]) -> &mut El {
        let at = match self.children.iter().position(|n| n.el().is_some_and(|e| e.name == name)) {
            Some(i) => i,
            None => self.place(El::new(name), order),
        };
        match &mut self.children[at] {
            Node::El(e) => e,
            _ => unreachable!("position() only returns elements"),
        }
    }
    /// Inserts a child at its schema position, replacing one of the same name, and returns its index.
    pub fn place(&mut self, el: El, order: &[&str]) -> usize {
        self.remove(&el.name);
        let rank = |n: &str| order.iter().position(|o| *o == n);
        let at = match rank(&el.name) {
            Some(mine) => self.children.iter().position(|n| n.el().and_then(|e| rank(&e.name)).is_some_and(|r| r > mine)),
            None => None,
        }
        .unwrap_or(self.children.len());
        self.children.insert(at, el.into());
        at
    }
    /// The element at a path of child indexes such as `3.0.2`.
    pub fn at(&self, path: &[usize]) -> Option<&El> {
        path.iter().try_fold(self, |el, i| el.children.get(*i).and_then(Node::el))
    }
    pub fn at_mut(&mut self, path: &[usize]) -> Option<&mut El> {
        let mut el = self;
        for i in path {
            el = el.children.get_mut(*i)?.el_mut()?;
        }
        Some(el)
    }
    /// Child indexes leading to the first element that matches, depth first.
    pub fn path_to(&self, wanted: &impl Fn(&El) -> bool) -> Option<Vec<usize>> {
        for (i, n) in self.children.iter().enumerate() {
            let Some(e) = n.el() else { continue };
            if wanted(e) {
                return Some(vec![i]);
            }
            if let Some(mut rest) = e.path_to(wanted) {
                rest.insert(0, i);
                return Some(rest);
            }
        }
        None
    }
    pub fn write(&self, out: &mut String) {
        let closed = self.children.is_empty() && (self.empty_tag || self.source.is_none());
        match &self.source {
            Some(src) if self.empty_tag && !closed => {
                out.push_str(src.trim_end_matches('>').trim_end_matches('/').trim_end());
                out.push('>');
            }
            Some(src) => out.push_str(src),
            None => {
                out.push('<');
                out.push_str(&self.name);
                for (n, v) in &self.attrs {
                    out.push(' ');
                    out.push_str(n);
                    out.push_str("=\"");
                    out.push_str(&escape(v));
                    out.push('"');
                }
                out.push_str(if closed { "/>" } else { ">" });
            }
        }
        if !closed {
            self.children.iter().for_each(|c| c.write(out));
            out.push_str("</");
            out.push_str(&self.name);
            out.push('>');
        }
    }
    pub fn xml(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unusual_prefixes_are_translated_and_usual_ones_untouched() {
        let odd = r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:drawing xmlns:q="http://schemas.openxmlformats.org/officeDocument/2006/relationships" q:id="rId1" name="n"/></x:worksheet>"#;
        let mut d = Doc::parse(odd.as_bytes()).unwrap();
        d.usual_prefixes();
        assert_eq!(d.root.name, "worksheet");
        assert_eq!(d.root.child("drawing").unwrap().attr("r:id"), Some("rId1"));
        let again = Doc::parse(&d.to_bytes()).unwrap();
        assert!(again.root.attr("xmlns").is_some() && again.root.attr("xmlns:r").is_some());
        let usual = r#"<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:z='u' ><w:r/></w:p>"#;
        let mut d = Doc::parse(usual.as_bytes()).unwrap();
        d.usual_prefixes();
        assert_eq!(d.to_bytes(), usual.as_bytes());
    }

    #[test]
    fn unchanged_xml_is_written_back_exactly() {
        let src = "<?xml version=\"1.0\"?>\r\n<!-- note --><w:a  x='1'   y=\"a &amp; b\"><w:b/><w:b />\n t&#160;&lt; <w:c></w:c><![CDATA[<raw>]]></w:a>\n";
        assert_eq!(String::from_utf8(Doc::parse(src.as_bytes()).unwrap().to_bytes()).unwrap(), src);
    }

    #[test]
    fn editing_one_tag_leaves_its_neighbours_alone() {
        let mut d = Doc::parse(b"<a  q='1'><b  z='2'/><c  y='3'/></a>").unwrap();
        d.root.child_mut("c").unwrap().set("y", "4 & 5");
        assert_eq!(String::from_utf8(d.to_bytes()).unwrap(), "<a  q='1'><b  z='2'/><c y=\"4 &amp; 5\"/></a>");
    }

    #[test]
    fn rejects_doctype_and_deep_nesting_and_truncation() {
        assert!(Doc::parse(b"<!DOCTYPE a [<!ENTITY x \"y\">]><a>&x;</a>").is_err());
        assert!(Doc::parse(format!("{}{}", "<a>".repeat(400), "</a>".repeat(400)).as_bytes()).is_err());
        assert!(Doc::parse(b"<a><b></b>").is_err());
    }

    #[test]
    fn children_are_added_in_schema_order() {
        let mut e = El::parse("<p><one/><four/></p>").unwrap();
        e.ensure("two", &["one", "two", "three", "four"]);
        assert_eq!(e.xml(), "<p><one/><two/><four/></p>");
    }
}

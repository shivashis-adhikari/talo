//! The ZIP container shared by all three Office formats, plus its content types and relationships.

use crate::error::{Result, bad, missing};
use crate::xml::{Doc, El};
use indexmap::IndexMap;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

const MAX_ENTRIES: usize = 10_000;
const MAX_PART: u64 = 512 << 20;
const MAX_TOTAL: u64 = 1 << 30;

pub type Bytes = Arc<Vec<u8>>;

#[derive(Debug, Clone, Default)]
pub struct Package {
    parts: IndexMap<String, Bytes>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Docx,
    Xlsx,
    Pptx,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Docx => "docx",
            Kind::Xlsx => "xlsx",
            Kind::Pptx => "pptx",
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Kind::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Kind::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Kind::Pptx => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Rel {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub external: bool,
}

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

impl Package {
    pub fn read(bytes: &[u8]) -> Result<Package> {
        if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            return Err(bad(
                "This file is password-protected or in the older .doc, .xls or .ppt format. Remove the password or save it in the current format, then try again.",
            ));
        }
        let mut zip =
            zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad("This is not a Word, Excel or PowerPoint file, or it is damaged"))?;
        if zip.len() > MAX_ENTRIES {
            return Err(bad("This file contains too many parts to open safely"));
        }
        let mut parts = IndexMap::new();
        let mut total = 0u64;
        for i in 0..zip.len() {
            let entry = zip.by_index(i).map_err(|_| bad("Part of this file is damaged or encrypted"))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(|_| bad("This file contains a part whose name cannot be read"))?.into_owned();
            if name.starts_with('/') || name.contains('\\') || name.split('/').any(|s| s == "..") {
                return Err(bad("This file contains a part with an unsafe name"));
            }
            // Some tools read the name in front of the data, others the one in the directory at the
            // end. A file where they disagree is built to look different to different programs.
            let at = entry.header_start() as usize;
            let local = bytes
                .get(at + 26..at + 28)
                .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
                .and_then(|n| bytes.get(at + 30..at + 30 + n));
            if local != Some(name.as_bytes()) {
                return Err(bad("This file's internal directory does not match its contents"));
            }
            let mut data = Vec::new();
            entry.take(MAX_PART + 1).read_to_end(&mut data).map_err(|_| bad("Part of this file is damaged"))?;
            total += data.len() as u64;
            if data.len() as u64 > MAX_PART || total > MAX_TOTAL {
                return Err(bad("This file expands to more than 1 GB, which is over the limit"));
            }
            if parts.insert(name, Arc::new(data)).is_some() {
                return Err(bad("This file contains the same part twice"));
            }
        }
        Ok(Package { parts })
    }

    pub fn from_parts(parts: impl IntoIterator<Item = (String, Bytes)>) -> Package {
        Package { parts: parts.into_iter().collect() }
    }

    /// Writes the container. The same parts always give the same bytes.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        let failed = |_| bad("The file could not be written");
        for (name, data) in &self.parts {
            zip.start_file(name.as_str(), opts.large_file(data.len() as u64 > u32::MAX as u64)).map_err(failed)?;
            zip.write_all(data).map_err(|_| bad("The file could not be written"))?;
        }
        Ok(zip.finish().map_err(failed)?.into_inner())
    }

    /// A fingerprint of the contents that does not depend on how the file was compressed.
    pub fn digest(&self) -> String {
        let mut names: Vec<_> = self.parts.iter().collect();
        names.sort_by_key(|(n, _)| n.as_str());
        let mut h = Sha256::new();
        for (name, data) in names {
            h.update((name.len() as u64).to_le_bytes());
            h.update(name.as_bytes());
            h.update(Sha256::digest(data.as_slice()));
        }
        hex(&h.finalize())
    }

    pub fn kind(&self) -> Result<Kind> {
        let main = self.rels("").into_iter().find(|r| r.kind.ends_with("/officeDocument")).map(|r| r.target).unwrap_or_default();
        let ct = self.content_type(&main).unwrap_or_default();
        if ct.contains("wordprocessingml") || ct.contains("ms-word") {
            Ok(Kind::Docx)
        } else if ct.contains("spreadsheetml") || ct.contains("ms-excel.sheet.macro") {
            Ok(Kind::Xlsx)
        } else if ct.contains("presentationml") || ct.contains("ms-powerpoint") {
            Ok(Kind::Pptx)
        } else {
            Err(bad("This is not a Word, Excel or PowerPoint file"))
        }
    }

    pub fn main_part(&self) -> Result<String> {
        self.rels("")
            .into_iter()
            .find(|r| r.kind.ends_with("/officeDocument"))
            .map(|r| r.target)
            .ok_or_else(|| bad("This file has no main document part"))
    }

    pub fn parts(&self) -> impl Iterator<Item = (&String, &Bytes)> {
        self.parts.iter()
    }
    pub fn get(&self, name: &str) -> Option<&Bytes> {
        self.parts.get(name)
    }
    pub fn has(&self, name: &str) -> bool {
        self.parts.contains_key(name)
    }
    pub fn set(&mut self, name: &str, data: Vec<u8>) {
        if self.parts.get(name).is_none_or(|old| **old != data) {
            self.parts.insert(name.into(), Arc::new(data));
        }
    }
    pub fn xml(&self, name: &str) -> Result<Doc> {
        let mut doc = Doc::parse(self.get(name).ok_or_else(|| missing(format!("The file is missing {name}")))?)?;
        doc.usual_prefixes();
        Ok(doc)
    }

    pub fn content_type(&self, part: &str) -> Option<String> {
        let types = self.xml("[Content_Types].xml").ok()?;
        let abs = format!("/{part}");
        let ext = part.rsplit('.').next().unwrap_or_default();
        types
            .root
            .named("Override")
            .find(|e| e.attr("PartName").is_some_and(|p| p.eq_ignore_ascii_case(&abs)))
            .or_else(|| types.root.named("Default").find(|e| e.attr("Extension").is_some_and(|x| x.eq_ignore_ascii_case(ext))))
            .and_then(|e| e.attr("ContentType"))
            .map(Into::into)
    }

    /// Adds a new part and registers its content type.
    pub fn add_part(&mut self, name: &str, content_type: &str, data: Vec<u8>) -> Result<()> {
        let mut types = self.xml("[Content_Types].xml")?;
        let abs = format!("/{name}");
        types.root.children.retain(|n| n.el().is_none_or(|e| e.attr("PartName") != Some(&abs)));
        types.root.children.push(El::new("Override").with("PartName", &abs).with("ContentType", content_type).into());
        self.set("[Content_Types].xml", types.to_bytes());
        self.set(name, data);
        Ok(())
    }

    pub fn remove_part(&mut self, name: &str) -> Result<()> {
        self.parts.shift_remove(name);
        self.parts.shift_remove(&rels_path(name));
        let mut types = self.xml("[Content_Types].xml")?;
        let abs = format!("/{name}");
        types.root.children.retain(|n| n.el().is_none_or(|e| e.attr("PartName") != Some(&abs)));
        self.set("[Content_Types].xml", types.to_bytes());
        Ok(())
    }

    /// A part name of the form `prefix{n}suffix` that is not taken.
    pub fn free_name(&self, prefix: &str, suffix: &str) -> String {
        (1..).map(|n| format!("{prefix}{n}{suffix}")).find(|n| !self.has(n)).unwrap_or_default()
    }

    /// Relationships of a part, with targets resolved to part names. Pass "" for the package itself.
    pub fn rels(&self, part: &str) -> Vec<Rel> {
        let Ok(doc) = self.xml(&rels_path(part)) else { return Vec::new() };
        let dir = part.rsplit_once('/').map_or("", |(d, _)| d);
        doc.root
            .els()
            .filter_map(|e| {
                let external = e.attr("TargetMode") == Some("External");
                let target = e.attr("Target")?;
                Some(Rel {
                    id: e.attr("Id")?.into(),
                    kind: e.attr("Type")?.into(),
                    target: if external { target.into() } else { resolve(dir, target) },
                    external,
                })
            })
            .collect()
    }

    pub fn rel(&self, part: &str, id: &str) -> Option<Rel> {
        self.rels(part).into_iter().find(|r| r.id == id)
    }

    pub fn rel_of_kind(&self, part: &str, suffix: &str) -> Option<Rel> {
        self.rels(part).into_iter().find(|r| r.kind.ends_with(suffix))
    }

    pub fn add_rel(&mut self, part: &str, kind: &str, target: &str, external: bool) -> Result<String> {
        let path = rels_path(part);
        let mut doc = match self.get(&path) {
            Some(data) => Doc::parse(data)?,
            None => Doc::parse(
                format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{RELS_NS}\"/>").as_bytes(),
            )?,
        };
        let target = if external { target.to_string() } else { relative(part, target) };
        if let Some(found) = doc.root.els().find(|e| e.attr("Type") == Some(kind) && e.attr("Target") == Some(&target)) {
            return Ok(found.attr("Id").unwrap_or_default().into());
        }
        let next = doc.root.els().filter_map(|e| e.attr("Id")?.strip_prefix("rId")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let id = format!("rId{next}");
        let mut el = El::new("Relationship").with("Id", &id).with("Type", kind).with("Target", target);
        if external {
            el.set("TargetMode", "External");
        }
        doc.root.children.push(el.into());
        self.set(&path, doc.to_bytes());
        Ok(id)
    }

    pub fn remove_rel(&mut self, part: &str, id: &str) -> Result<()> {
        let path = rels_path(part);
        let mut doc = self.xml(&path)?;
        doc.root.children.retain(|n| n.el().is_none_or(|e| e.attr("Id") != Some(id)));
        self.set(&path, doc.to_bytes());
        Ok(())
    }

    /// Stores an image and returns its part name. The same image is stored once.
    pub fn add_media(&mut self, dir: &str, data: Vec<u8>) -> Result<String> {
        let (ext, mime) = image_type(&data).ok_or_else(|| bad("Only PNG, JPEG and GIF images can be inserted"))?;
        if let Some((name, _)) = self.parts.iter().find(|(n, d)| n.starts_with(dir) && ***d == data) {
            return Ok(name.clone());
        }
        // Named after what it shows, so that a name is never reused for a different picture.
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&data, &mut h);
        let name = self.free_name(&format!("{dir}/image{:08x}-", std::hash::Hasher::finish(&h) as u32), &format!(".{ext}"));
        let mut types = self.xml("[Content_Types].xml")?;
        if !types.root.named("Default").any(|e| e.attr("Extension").is_some_and(|x| x.eq_ignore_ascii_case(ext))) {
            types.root.children.insert(0, El::new("Default").with("Extension", ext).with("ContentType", mime).into());
            self.set("[Content_Types].xml", types.to_bytes());
        }
        self.set(&name, data);
        Ok(name)
    }
}

pub fn image_type(data: &[u8]) -> Option<(&'static str, &'static str)> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some(("png", "image/png")),
        [0xff, 0xd8, 0xff, ..] => Some(("jpeg", "image/jpeg")),
        [b'G', b'I', b'F', b'8', ..] => Some(("gif", "image/gif")),
        _ => None,
    }
}

/// Pixel size of a PNG, GIF or JPEG, read from its header.
pub fn image_size(d: &[u8]) -> Option<(u32, u32)> {
    let be16 = |i: usize| d.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u32);
    match image_type(d)?.0 {
        "png" => {
            let be32 = |i: usize| d.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
            Some((be32(16)?, be32(20)?))
        }
        "gif" => Some((u16::from_le_bytes([*d.get(6)?, *d.get(7)?]) as u32, u16::from_le_bytes([*d.get(8)?, *d.get(9)?]) as u32)),
        _ => {
            let mut i = 2;
            loop {
                while *d.get(i)? != 0xff {
                    i += 1;
                }
                let marker = *d.get(i + 1)?;
                if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                    return Some((be16(i + 7)?, be16(i + 5)?));
                }
                i += 2 + if matches!(marker, 0xff | 0x01 | 0xd0..=0xd9) { 0 } else { be16(i + 2)? as usize };
            }
        }
    }
}

pub fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.into();
    }
    let mut out: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

fn relative(part: &str, target: &str) -> String {
    let from: Vec<&str> = part.split('/').collect();
    let to: Vec<&str> = target.split('/').collect();
    let from = &from[..from.len() - 1];
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out = vec![".."; from.len() - same];
    out.extend(&to[same..]);
    out.join("/")
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn short_hash(data: &str) -> String {
    hex(&Sha256::digest(data.as_bytes())[..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_targets_round_trip() {
        for (part, target) in [
            ("word/document.xml", "word/media/image1.png"),
            ("ppt/slides/slide1.xml", "ppt/media/a.png"),
            ("xl/workbook.xml", "docProps/x.xml"),
            ("", "word/document.xml"),
        ] {
            let rel = relative(part, target);
            assert_eq!(resolve(part.rsplit_once('/').map_or("", |(d, _)| d), &rel), target);
        }
    }

    #[test]
    fn refuses_unsafe_names_and_mismatched_headers() {
        let make = |name: &str| {
            let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap().into_inner()
        };
        assert!(Package::read(&make("../evil")).is_err());
        let mut cloaked = make("good.xml");
        assert!(Package::read(&cloaked).is_ok());
        cloaked[30] = b'h';
        assert!(Package::read(&cloaked).is_err());
        assert!(Package::read(b"plain text").is_err());
    }
}

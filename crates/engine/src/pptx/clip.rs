//! Objects lifted off a slide together with everything they need, so that they can be put on
//! another slide or into another presentation.

use super::*;
use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    w: f64,
    h: f64,
    xml: String,
    /// Namespaces the XML relies on.
    names: Vec<(String, String)>,
    links: Vec<Link>,
    /// Text of a box that took its look from the layout, with that look written out.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<(String, Vec<SlideParagraph>)>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Link {
    id: String,
    kind: String,
    /// The address, for a link that leads out of the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<Part>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Part {
    name: String,
    content_type: String,
    data: String,
    links: Vec<Link>,
}

/// What a copied object may bring along. Anything else, such as an embedded program, is refused.
const KINDS: [&str; 10] = [
    "image",
    "chart",
    "package",
    "chartStyle",
    "chartColorStyle",
    "diagramData",
    "diagramLayout",
    "diagramQuickStyle",
    "diagramColors",
    "diagramDrawing",
];
fn kind_of(kind: &str) -> Option<&'static str> {
    let last = kind.rsplit('/').next()?;
    KINDS.into_iter().find(|k| *k == last)
}
const LIMIT: usize = 60_000_000;

impl Deck {
    /// Takes a copy of an object, as it looks on its slide.
    pub fn clip(&self, slide: &str, shape: &str) -> Result<Clip> {
        let (i, path) = self.target(slide, shape)?;
        let cannot = || Error::Unsupported("That object can\u{2019}t be copied on its own. Duplicate the slide instead.".into());
        let v = self.slide_view(i).shapes.into_iter().find(|s| !s.fixed && s.id == *shape).ok_or_else(cannot)?;
        let s = &self.slides[i];
        let mut e = s.doc.root.at(&path).cloned().ok_or_else(|| missing("That object is no longer on the slide"))?;
        let links = self.links(&s.part, &e, &mut 0)?.ok_or_else(cannot)?;
        // Two objects can't hold the same place in a layout, so the copy stands on its own.
        let held = e.els_mut().find(|e| e.name.starts_with("p:nv")).and_then(|n| n.child_mut("p:nvPr")).is_some_and(|pr| {
            let had = pr.child("p:ph").is_some();
            pr.remove("p:ph");
            had
        });
        let text = v.text.filter(|_| held).map(|t| {
            (
                t.anchor,
                t.paragraphs
                    .into_iter()
                    .map(|p| SlideParagraph {
                        text: None,
                        align: Some(p.align),
                        level: p.level,
                        bullet: Some(p.bullet.is_some()),
                        numbered: Some(p.numbered),
                        runs: p.runs,
                    })
                    .collect(),
            )
        });
        let names =
            s.doc.root.attrs().iter().filter(|(n, _)| n.starts_with("xmlns:")).map(|(n, v)| (n.to_string(), v.to_string())).collect();
        Ok(Clip { x: v.x, y: v.y, w: v.w, h: v.h, xml: e.xml(), names, links, text })
    }

    /// Everything kept beside `part` that `e` points at. `None` if some of it can't be copied.
    fn links(&self, part: &str, e: &El, size: &mut usize) -> Result<Option<Vec<Link>>> {
        let mut ids: Vec<String> = Vec::new();
        e.walk(&mut |e| ids.extend(REL_ATTRS.iter().filter_map(|n| e.attr(n)).map(String::from)));
        ids.sort();
        ids.dedup();
        let mut out = Vec::new();
        for r in self.pkg.rels(part).into_iter().filter(|r| ids.contains(&r.id)) {
            if r.external {
                out.push(Link { id: r.id, kind: "hyperlink".into(), url: Some(r.target), part: None });
                continue;
            }
            let Some(kind) = kind_of(&r.kind) else { return Ok(None) };
            let data = self.pkg.get(&r.target).ok_or_else(|| missing("Part of that object is missing from the file"))?;
            *size += data.len();
            if *size > LIMIT {
                return Err(invalid("That object is too large to copy"));
            }
            let mut links = Vec::new();
            if kind == "chart" {
                // A chart points at its data and its colours without naming them in a list.
                for c in self.pkg.rels(&r.target).into_iter().filter(|c| !c.external) {
                    let (Some(k), Some(d)) = (kind_of(&c.kind), self.pkg.get(&c.target)) else { continue };
                    links.push(Link {
                        id: c.id,
                        kind: k.into(),
                        url: None,
                        part: Some(Part {
                            content_type: self.pkg.content_type(&c.target).unwrap_or_default(),
                            data: crate::base64_encode(d),
                            name: c.target,
                            links: Vec::new(),
                        }),
                    });
                }
            }
            out.push(Link {
                id: r.id,
                kind: kind.into(),
                url: None,
                part: Some(Part {
                    content_type: self.pkg.content_type(&r.target).unwrap_or_default(),
                    data: crate::base64_encode(data),
                    name: r.target,
                    links,
                }),
            });
        }
        Ok(Some(out))
    }

    /// Puts a copy on a slide and returns its number.
    pub(super) fn paste(&mut self, i: usize, clip: &Clip, shift: f64) -> Result<u32> {
        if [clip.x, clip.y, clip.w, clip.h].iter().any(|v| !v.is_finite() || v.abs() > 20_000.0) || clip.w < 0.0 || clip.h < 0.0 {
            return Err(invalid("That position or size is out of range"));
        }
        let names: String = clip
            .names
            .iter()
            .filter(|(n, _)| n.starts_with("xmlns:") && !NS.contains(&format!("{n}=")))
            .map(|(n, v)| format!(" {n}=\"{}\"", escape(v)))
            .collect();
        let shell = El::parse(&format!("<p:x {NS}{names}>{}</p:x>", clip.xml))?;
        let mut all = shell.els();
        let (Some(mut e), None) =
            (all.next().filter(|e| ["p:sp", "p:pic", "p:cxnSp", "p:graphicFrame"].contains(&e.name.as_str())).cloned(), all.next())
        else {
            return Err(invalid("That is not something that can go on a slide"));
        };
        let part = self.slides[i].part.clone();
        let swap = self.bring(&part, &clip.links)?;
        let id = self.next_id(i);
        let mut n = id;
        e.walk_mut(&mut |e| {
            if e.name == "p:cNvPr" {
                e.set("id", n);
                n += 1;
            }
            for a in REL_ATTRS {
                if let Some(old) = e.attr(a).map(String::from) {
                    match swap.get(&old) {
                        Some(new) => e.set(a, new),
                        None => e.unset(a),
                    }
                }
            }
        });
        let holder = if e.name == "p:graphicFrame" {
            e.ensure("p:xfrm", &["p:nvGraphicFramePr", "p:xfrm", "a:graphic"])
        } else {
            e.ensure("p:spPr", &["p:nvSpPr", "p:nvPicPr", "p:nvCxnSpPr", "p:blipFill", "p:spPr", "p:style", "p:txBody"])
                .ensure("a:xfrm", SPPR)
        };
        let off = holder.ensure("a:off", &["a:off", "a:ext"]);
        off.set("x", ((clip.x + shift) * PT).round());
        off.set("y", ((clip.y + shift) * PT).round());
        let ext = holder.ensure("a:ext", &["a:off", "a:ext"]);
        ext.set("cx", (clip.w * PT).round());
        ext.set("cy", (clip.h * PT).round());
        if let Some((anchor, _)) = &clip.text
            && let Some(b) = e.child_mut("p:txBody")
        {
            b.ensure("a:bodyPr", &["a:bodyPr", "a:lstStyle", "a:p"]).set(
                "anchor",
                match anchor.as_str() {
                    "middle" => "ctr",
                    "bottom" => "b",
                    _ => "t",
                },
            );
        }
        for (n, v) in shell.attrs() {
            if self.slides[i].doc.root.attr(n).is_none() {
                self.slides[i].doc.root.set(n, v);
            }
        }
        self.place_el(i, e)?;
        if let Some((_, text)) = &clip.text {
            let path = self.find(i, &id.to_string()).ok_or_else(|| missing("Object not found"))?;
            self.set_text(i, &path, None, text, None)?;
        }
        Ok(id)
    }

    /// Adds what an object needs to the file. Answers with the new name of each link.
    fn bring(&mut self, to: &str, links: &[Link]) -> Result<HashMap<String, String>> {
        let mut out = HashMap::new();
        for l in links {
            let new = match (&l.url, &l.part) {
                (Some(url), _) if ["https://", "http://", "mailto:"].iter().any(|s| url.starts_with(s)) => {
                    self.pkg.add_rel(to, &format!("{REL}/hyperlink"), url, true)?
                }
                (None, Some(p)) => {
                    let kind = kind_of(&l.kind).ok_or_else(|| invalid("That object brings something along that can\u{2019}t be pasted"))?;
                    let data = crate::base64_decode(&p.data).ok_or_else(|| invalid("The copied object is damaged"))?;
                    let name = if kind == "image" && crate::package::image_type(&data).is_some() {
                        self.pkg.add_media("ppt/media", data)?
                    } else {
                        let (stem, ext) = p.name.rsplit_once('.').unwrap_or((&p.name, "xml"));
                        let stem = stem.rsplit('/').next().unwrap_or(stem);
                        let dir = match kind {
                            "image" => "ppt/media",
                            "package" => "ppt/embeddings",
                            k if k.starts_with("diagram") => "ppt/diagrams",
                            _ => "ppt/charts",
                        };
                        let allowed = match kind {
                            "image" => ["emf", "wmf", "svg", "tiff", "tif", "bmp"].contains(&ext) && p.content_type.starts_with("image/"),
                            "package" => ext == "xlsx",
                            _ => ext == "xml" && p.content_type.ends_with("+xml"),
                        };
                        if !allowed || !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                            return Err(invalid("That object brings something along that can\u{2019}t be pasted"));
                        }
                        if ext == "xml" {
                            Doc::parse(&data)?;
                        }
                        let name = self
                            .pkg
                            .free_name(&format!("{dir}/{}", stem.trim_end_matches(|c: char| c.is_ascii_digit())), &format!(".{ext}"));
                        self.pkg.add_part(&name, &p.content_type, data)?;
                        let swap = self.bring(&name, &p.links)?;
                        if swap.iter().any(|(a, b)| a != b) {
                            let mut doc = self.pkg.xml(&name)?;
                            rename_links(&mut doc.root, &swap);
                            self.pkg.set(&name, doc.to_bytes());
                        }
                        name
                    };
                    let kind = if kind.starts_with("chartS") || kind.starts_with("chartC") {
                        format!("http://schemas.microsoft.com/office/2011/relationships/{kind}")
                    } else if kind == "diagramDrawing" {
                        "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing".into()
                    } else {
                        format!("{REL}/{kind}")
                    };
                    self.pkg.add_rel(to, &kind, &name, false)?
                }
                _ => continue,
            };
            out.insert(l.id.clone(), new);
        }
        Ok(out)
    }
}

/// Points everything in `e` at the new names of its links.
pub(super) fn rename_links(e: &mut El, swap: &HashMap<String, String>) {
    e.walk_mut(&mut |e| {
        for a in REL_ATTRS {
            if let Some(new) = e.attr(a).and_then(|v| swap.get(v)).cloned() {
                e.set(a, new);
            }
        }
    });
}

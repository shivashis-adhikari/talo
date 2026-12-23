//! How a slide arrives, and what happens on it while it is shown.

use super::*;
use std::collections::HashSet;

const SLD: &[&str] = &["p:cSld", "p:clrMapOvr", "p:transition", "p:timing", "p:extLst"];
const P: &str = "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

/// The numbers PowerPoint uses for the side an effect comes from.
fn subtype(s: Side) -> u32 {
    match s {
        Side::Left => 8,
        Side::Right => 2,
        Side::Top => 1,
        Side::Bottom => 4,
    }
}
/// The way something moves that comes from a side.
fn heading(s: Side) -> &'static str {
    match s {
        Side::Left => "r",
        Side::Right => "l",
        Side::Top => "d",
        Side::Bottom => "u",
    }
}
/// XML for a slide, which already knows what the prefix `p` stands for.
fn part(xml: &str) -> Result<El> {
    let mut e = El::parse(xml)?;
    e.walk_mut(&mut |e| e.unset("xmlns:p"));
    Ok(e)
}
fn millis(seconds: f64) -> u64 {
    (seconds * 1000.0).round() as u64
}
fn delay_of(ctn: &El) -> f64 {
    ctn.path(&["p:stCondLst", "p:cond"]).and_then(|c| c.num("delay")).unwrap_or(0.0) / 1000.0
}
fn inner(ctn: &El) -> impl Iterator<Item = &El> {
    ctn.child("p:childTnLst").into_iter().flat_map(El::els)
}
fn nodes<'a>(ctn: &'a El) -> impl Iterator<Item = &'a El> {
    inner(ctn).filter(|e| e.name == "p:par").filter_map(|p: &'a El| p.child("p:cTn"))
}

fn transition_el(root: &El) -> Option<&El> {
    root.els().find_map(|e| match e.name.as_str() {
        "p:transition" => Some(e),
        "mc:AlternateContent" => e.path(&["mc:Choice", "p:transition"]).or_else(|| e.path(&["mc:Fallback", "p:transition"])),
        _ => None,
    })
}

pub(super) fn transition(root: &El) -> Option<Transition> {
    let e = transition_el(root)?;
    let slow = match e.attr("spd") {
        Some("slow") => 1.0,
        Some("med") => 0.75,
        _ => 0.5,
    };
    let how = e.els().find(|c| !matches!(c.name.as_str(), "p:sndAc" | "p:extLst"));
    let side = |or: &str| {
        let d = how.and_then(|h| h.attr("dir")).unwrap_or(or);
        SIDES.into_iter().find(|s| heading(*s) == d)
    };
    let (effect, from) = match how.map(|h| h.name.as_str()) {
        None => (Arrival::None, None),
        Some("p:fade") => (Arrival::Fade, None),
        Some("p:push") => (Arrival::Push, side("l")),
        Some("p:wipe") => (Arrival::Wipe, side("l")),
        Some("p:cover") if side("l").is_some() => (Arrival::Cover, side("l")),
        Some(_) => (Arrival::Other, None),
    };
    let after = e.num("advTm").map(|t| t / 1000.0);
    if effect == Arrival::None && after.is_none() {
        return None;
    }
    let seconds = e.num("p14:dur").map_or(slow, |d| d / 1000.0).clamp(0.0, 60.0);
    Some(Transition { effect, from, seconds, after, click: !matches!(e.attr("advClick"), Some("0" | "false")) })
}

fn main_seq(root: &El) -> Option<&El> {
    let first = root.path(&["p:timing", "p:tnLst", "p:par", "p:cTn"])?;
    inner(first).find(|s| s.name == "p:seq" && s.child("p:cTn").is_some_and(|c| c.attr("nodeType") == Some("mainSeq")))
}

/// The animations in order, and whether TALO can write all of them the way they are.
pub(super) fn steps(root: &El) -> (Vec<Step>, bool) {
    let mut out: Vec<Step> = Vec::new();
    let mut whole = true;
    let Some(seq) = main_seq(root).and_then(|s| s.child("p:cTn")) else { return (out, true) };
    for effect in nodes(seq).flat_map(nodes).flat_map(nodes) {
        let mut targets: Vec<&El> = Vec::new();
        let mut seconds: f64 = 0.0;
        effect.walk(&mut |e| match e.name.as_str() {
            "p:tgtEl" => targets.extend(e.els()),
            "p:cTn" if !std::ptr::eq(e, effect) => {
                whole &= e.attr("repeatCount").is_none() && e.attr("autoRev").is_none();
                seconds = seconds.max(e.num("dur").filter(|d| *d > 1.0).unwrap_or(0.0) / 1000.0);
            }
            "p:iterate" | "p:animMotion" | "p:animRot" | "p:animScale" | "p:animClr" | "p:cmd" | "p:audio" | "p:video" => whole = false,
            _ => {}
        });
        whole &= effect.attr("repeatCount").is_none() && effect.attr("autoRev").is_none();
        let leaving = match effect.attr("presetClass") {
            Some("entr") => false,
            Some("exit") => true,
            _ => {
                whole = false;
                continue;
            }
        };
        let id = effect.num("presetID").unwrap_or(0.0) as u32;
        let side = effect.num("presetSubtype").and_then(|n| SIDES.into_iter().find(|s| subtype(*s) as f64 == n));
        let (kind, from) = match (id, side) {
            (1, _) => (Effect::Appear, None),
            (2, Some(s)) => (Effect::Fly, Some(s)),
            (10, _) => (Effect::Fade, None),
            (22, Some(s)) => (Effect::Wipe, Some(s)),
            (23, _) => (Effect::Zoom, None),
            _ => {
                whole = false;
                (Effect::Fade, None)
            }
        };
        let start = match effect.attr("nodeType") {
            Some("clickEffect") => Start::Click,
            Some("afterEffect") => Start::After,
            _ => Start::With,
        };
        let Some(target) = targets.iter().find(|t| t.name == "p:spTgt") else {
            whole = false;
            continue;
        };
        let Some(shape) = target.attr("spid").map(String::from) else { continue };
        let paragraphs = match target.els().next() {
            None => None,
            Some(t) if t.name == "p:bg" => None,
            Some(t) => match t.child("p:pRg") {
                Some(r) => Some((r.num("st").unwrap_or(0.0) as u32, r.num("end").unwrap_or(0.0) as u32)),
                None => {
                    whole = false;
                    None
                }
            },
        };
        let one = |paragraph, start| Step {
            shape: shape.clone(),
            paragraph,
            effect: kind,
            out: leaving,
            start,
            seconds,
            delay: delay_of(effect),
            from,
        };
        match paragraphs {
            None => out.push(one(None, start)),
            Some((a, z)) => out.extend((a..=z.max(a).min(a + 200)).map(|p| one(Some(p), if p == a { start } else { Start::With }))),
        }
    }
    (out, whole)
}

/// Writes the tree of timings that PowerPoint keeps for a list of animations.
struct Writer {
    id: u32,
}
impl Writer {
    fn id(&mut self) -> u32 {
        self.id += 1;
        self.id
    }

    fn effect(&mut self, s: &Step, first: bool, group: Option<u32>) -> String {
        let para = s.paragraph.map(|p| format!("<p:txEl><p:pRg st=\"{p}\" end=\"{p}\"/></p:txEl>")).unwrap_or_default();
        let target = format!("<p:tgtEl><p:spTgt spid=\"{}\">{para}</p:spTgt></p:tgtEl>", s.shape);
        let ms = millis(s.seconds).max(1);
        let from = s.from.unwrap_or(Side::Bottom);
        let (preset, sub) = match s.effect {
            Effect::Appear => (1, 0),
            Effect::Fly => (2, subtype(from)),
            Effect::Fade => (10, 0),
            Effect::Wipe => (22, subtype(from)),
            Effect::Zoom => (23, if s.out { 32 } else { 16 }),
        };
        let own = self.id();
        let mut body = String::new();
        let shown = |w: &mut Writer, value: &str, at: u64| {
            format!(
                "<p:set><p:cBhvr><p:cTn id=\"{}\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"{at}\"/></p:stCondLst></p:cTn>{target}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"{value}\"/></p:to></p:set>",
                w.id()
            )
        };
        if !s.out {
            body += &shown(self, "visible", 0);
        }
        let anim = |w: &mut Writer, what: &str, a: &str, z: &str, more: &str| {
            format!(
                "<p:anim calcmode=\"lin\" valueType=\"num\"><p:cBhvr{more}><p:cTn id=\"{}\" dur=\"{ms}\" fill=\"hold\"/>{target}<p:attrNameLst><p:attrName>{what}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm=\"0\"><p:val>{a}</p:val></p:tav><p:tav tm=\"100000\"><p:val>{z}</p:val></p:tav></p:tavLst></p:anim>",
                w.id()
            )
        };
        let text = |v: &str| format!("<p:strVal val=\"{v}\"/>");
        match s.effect {
            Effect::Appear => {}
            Effect::Fade | Effect::Wipe => {
                let filter = match (s.effect, from) {
                    (Effect::Fade, _) => "fade",
                    (_, Side::Left) => "wipe(left)",
                    (_, Side::Right) => "wipe(right)",
                    (_, Side::Top) => "wipe(up)",
                    (_, Side::Bottom) => "wipe(down)",
                };
                body += &format!(
                    "<p:animEffect transition=\"{}\" filter=\"{filter}\"><p:cBhvr><p:cTn id=\"{}\" dur=\"{ms}\"/>{target}</p:cBhvr></p:animEffect>",
                    if s.out { "out" } else { "in" },
                    self.id()
                );
            }
            Effect::Fly => {
                let h = if s.out { "" } else { "#" };
                let (x, y) = match from {
                    Side::Left => (format!("0-{h}ppt_w/2"), format!("{h}ppt_y")),
                    Side::Right => (format!("1+{h}ppt_w/2"), format!("{h}ppt_y")),
                    Side::Top => (format!("{h}ppt_x"), format!("0-{h}ppt_h/2")),
                    Side::Bottom => (format!("{h}ppt_x"), format!("1+{h}ppt_h/2")),
                };
                for (what, away) in [("ppt_x", x), ("ppt_y", y)] {
                    let (away, home) = (text(&away), text(&format!("{h}{what}")));
                    let (a, z) = if s.out { (home, away) } else { (away, home) };
                    body += &anim(self, what, &a, &z, " additive=\"base\"");
                }
            }
            Effect::Zoom => {
                for what in ["ppt_w", "ppt_h"] {
                    let (small, full) = ("<p:fltVal val=\"0\"/>".to_string(), text(&format!("{}{what}", if s.out { "" } else { "#" })));
                    let (a, z) = if s.out { (full, small) } else { (small, full) };
                    body += &anim(self, what, &a, &z, "");
                }
            }
        }
        if s.out {
            body += &shown(self, "hidden", if s.effect == Effect::Appear { 0 } else { ms - 1 });
        }
        let node = match s.start {
            Start::Click => "clickEffect",
            Start::With => "withEffect",
            Start::After => "afterEffect",
        };
        let node = if first && s.start == Start::Click { "clickEffect" } else { node };
        let group = group.map(|g| format!(" grpId=\"{g}\"")).unwrap_or_default();
        format!(
            "<p:par><p:cTn id=\"{own}\" presetID=\"{preset}\" presetClass=\"{}\" presetSubtype=\"{sub}\" fill=\"hold\"{group} nodeType=\"{node}\"><p:stCondLst><p:cond delay=\"{}\"/></p:stCondLst><p:childTnLst>{body}</p:childTnLst></p:cTn></p:par>",
            if s.out { "exit" } else { "entr" },
            millis(s.delay)
        )
    }

    /// `groups` says which build each step belongs to, for objects with text.
    fn seq(&mut self, steps: &[Step], groups: &[Option<u32>]) -> String {
        let top = self.id();
        let mut clicks = String::new();
        let mut at = 0;
        while at < steps.len() {
            let end = (at + 1..steps.len()).find(|k| steps[*k].start == Start::Click).unwrap_or(steps.len());
            let own = self.id();
            let mut parts = String::new();
            let (mut k, mut since) = (at, 0);
            while k < end {
                let next = (k + 1..end).find(|j| steps[*j].start == Start::After).unwrap_or(end);
                let part = self.id();
                let all: String = (k..next).map(|j| self.effect(&steps[j], j == at, groups[j])).collect();
                parts += &format!(
                    "<p:par><p:cTn id=\"{part}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"{since}\"/></p:stCondLst><p:childTnLst>{all}</p:childTnLst></p:cTn></p:par>"
                );
                since += steps[k..next].iter().map(|s| millis(s.delay) + millis(s.seconds)).max().unwrap_or(0);
                k = next;
            }
            // What comes before the first click starts together with the slide.
            let begin = if steps[at].start == Start::Click {
                String::new()
            } else {
                format!("<p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"{top}\"/></p:cond>")
            };
            clicks += &format!(
                "<p:par><p:cTn id=\"{own}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/>{begin}</p:stCondLst><p:childTnLst>{parts}</p:childTnLst></p:cTn></p:par>"
            );
            at = end;
        }
        let on = |evt: &str| format!("<p:cond evt=\"{evt}\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>");
        format!(
            "<p:seq {P} concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"{top}\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst>{clicks}</p:childTnLst></p:cTn><p:prevCondLst>{}</p:prevCondLst><p:nextCondLst>{}</p:nextCondLst></p:seq>",
            on("onPrev"),
            on("onNext")
        )
    }
}

impl Deck {
    pub(super) fn set_transition(&mut self, slides: &[String], t: Option<&Transition>) -> Result<Vec<Change>> {
        let all: Vec<usize> = if slides.is_empty() {
            (0..self.slides.len()).collect()
        } else {
            slides.iter().map(|s| self.slide(s)).collect::<Result<_>>()?
        };
        let mut fresh = None;
        if let Some(t) = t {
            if !(0.0..=60.0).contains(&t.seconds) || t.after.is_some_and(|a| !(0.0..=86_400.0).contains(&a)) {
                return Err(invalid("That is too long or too short"));
            }
            let dir = heading(t.from.unwrap_or(Side::Right));
            let how = match t.effect {
                Arrival::None => String::new(),
                Arrival::Fade => "<p:fade/>".into(),
                Arrival::Push => format!("<p:push dir=\"{dir}\"/>"),
                Arrival::Wipe => format!("<p:wipe dir=\"{dir}\"/>"),
                Arrival::Cover => format!("<p:cover dir=\"{dir}\"/>"),
                Arrival::Other => return Err(Error::Unsupported("TALO can keep that transition, but not make it.".into())),
            };
            let speed = if t.seconds <= 0.5 {
                ""
            } else if t.seconds < 1.0 {
                " spd=\"med\""
            } else {
                " spd=\"slow\""
            };
            let mut rest = String::new();
            if !t.click {
                rest += " advClick=\"0\"";
            }
            if let Some(a) = t.after {
                rest += &format!(" advTm=\"{}\"", millis(a));
            }
            if !how.is_empty() || !rest.is_empty() {
                let one = |dur: &str| format!("<p:transition{speed}{dur}{rest}>{how}</p:transition>");
                fresh = Some(format!(
                    "<mc:AlternateContent {P} xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" Requires=\"p14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
                    one(&format!(" p14:dur=\"{}\"", millis(t.seconds))),
                    one("")
                ));
            }
        }
        let fresh = fresh.map(|x| part(&x)).transpose()?;
        let mut out = Vec::new();
        for i in all {
            let place = format!("Slide {}", i + 1);
            let s = &mut self.slides[i];
            let sound = transition_el(&s.doc.root).and_then(|e| e.child("p:sndAc")).cloned();
            s.doc.root.children.retain(|n| {
                n.el().is_none_or(|e| {
                    e.name != "p:transition" && !(e.name == "mc:AlternateContent" && e.els().any(|c| c.child("p:transition").is_some()))
                })
            });
            if let Some(mut e) = fresh.clone() {
                if let Some(sound) = sound {
                    e.walk_mut(&mut |t| {
                        if t.name == "p:transition" {
                            t.children.push(sound.clone().into());
                        }
                    });
                }
                let rank = |e: &El| SLD.iter().position(|n| *n == e.name).unwrap_or(0);
                let at = s.doc.root.children.iter().position(|n| n.el().is_some_and(|e| rank(e) > 2)).unwrap_or(s.doc.root.children.len());
                s.doc.root.children.insert(at, e.into());
            }
            s.dirty = true;
            let after = match t.map(|t| t.effect) {
                None | Some(Arrival::None) => "No transition",
                Some(Arrival::Fade) => "Transition: fade",
                Some(Arrival::Push) => "Transition: push",
                Some(Arrival::Wipe) => "Transition: wipe",
                Some(_) => "Transition: cover",
            };
            out.push(Change { target: s.id.clone(), place, before: String::new(), after: after.into() });
        }
        Ok(out)
    }

    pub(super) fn set_animations(&mut self, slide: &str, steps: &[Step]) -> Result<Vec<Change>> {
        let i = self.slide(slide)?;
        let view = self.slide_view(i);
        let old = self::steps(&self.slides[i].doc.root).0;
        if view.steps_fixed && !steps.is_empty() {
            return Err(Error::Unsupported(
                "This slide has animations that only PowerPoint can change. Remove them all first, or leave them as they are.".into(),
            ));
        }
        if steps.len() > 500 {
            return Err(invalid("That is too many animations for one slide"));
        }
        for s in steps {
            let shape = view
                .shapes
                .iter()
                .find(|v| !v.fixed && v.id == s.shape)
                .ok_or_else(|| missing("One of those objects isn't on the slide"))?;
            if s.shape.parse::<u32>().is_err() || self.target(slide, &s.shape)?.1.len() != self.home_depth(i) + 1 {
                return Err(invalid("An object inside a group can't be animated by itself"));
            }
            if s.paragraph.is_some_and(|p| shape.text.as_ref().is_none_or(|t| p as usize >= t.paragraphs.len())) {
                return Err(missing("That object has fewer lines than that"));
            }
            if !(0.0..=60.0).contains(&s.seconds) || !(0.0..=60.0).contains(&s.delay) {
                return Err(invalid("An animation can take up to 60 seconds"));
            }
        }
        self.write_steps(i, steps)?;
        let n = |n: usize| match n {
            0 => "No animations".to_string(),
            1 => "1 animation".into(),
            n => format!("{n} animations"),
        };
        Ok(vec![Change { target: slide.into(), place: format!("Slide {}", i + 1), before: n(old.len()), after: n(steps.len()) }])
    }

    /// How deep in the slide the objects lie that aren't in a group.
    fn home_depth(&self, i: usize) -> usize {
        self.slides[i].doc.root.path_to(&|e: &El| e.name == "p:spTree").map_or(0, |p| p.len())
    }

    fn write_steps(&mut self, i: usize, steps: &[Step]) -> Result<()> {
        // An object's text can come in several goes, and each has a number that ties it to a list at the end.
        let mut builds: HashMap<&str, Vec<(bool, bool)>> = HashMap::new();
        let mut list = String::new();
        let mut groups = Vec::new();
        for s in steps {
            let e = self.target(&self.slides[i].id, &s.shape).ok().and_then(|(_, p)| self.slides[i].doc.root.at(&p));
            let Some(e) = e.filter(|e| e.name == "p:sp") else {
                groups.push(None);
                continue;
            };
            let all = builds.entry(&s.shape).or_default();
            let kind = (s.paragraph.is_some(), s.out);
            let n = match all.iter().position(|k| kind.0 && *k == kind) {
                Some(n) => n,
                None => {
                    let look = e.child("p:style").is_some()
                        || e.child("p:spPr").is_some_and(|p| {
                            p.els().any(|c| matches!(c.name.as_str(), "a:solidFill" | "a:gradFill" | "a:blipFill" | "a:ln"))
                        });
                    let how = if kind.0 {
                        " build=\"p\""
                    } else if look {
                        " animBg=\"1\""
                    } else {
                        ""
                    };
                    list += &format!("<p:bldP {P} spid=\"{}\" grpId=\"{}\"{how}/>", s.shape, all.len());
                    all.push(kind);
                    all.len() - 1
                }
            };
            groups.push(Some(n as u32));
        }
        let s = &mut self.slides[i];
        s.dirty = true;
        let root = &mut s.doc.root;
        if steps.is_empty() && root.child("p:timing").is_none() {
            return Ok(());
        }
        if root.path(&["p:timing", "p:tnLst", "p:par", "p:cTn", "p:childTnLst"]).is_none() {
            let shell = format!(
                "<p:timing {P}><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst/></p:cTn></p:par></p:tnLst></p:timing>"
            );
            root.place(part(&shell)?, SLD);
        }
        let Some(timing) = root.child_mut("p:timing") else { return Ok(()) };
        // Films, sounds and things that start when something is clicked stand beside the main list, and stay.
        let mut top = 1;
        let mut others = 0;
        if let Some(home) = timing.path_mut(&["p:tnLst", "p:par", "p:cTn", "p:childTnLst"]) {
            home.children.retain(|n| {
                n.el().is_some_and(|e| e.child("p:cTn").is_none_or(|c| e.name != "p:seq" || c.attr("nodeType") != Some("mainSeq")))
            });
            home.walk(&mut |e| {
                if e.name == "p:cTn" {
                    top = top.max(e.num("id").unwrap_or(0.0) as u32);
                }
            });
            others = home.els().count();
            if !steps.is_empty() {
                let seq = Writer { id: top }.seq(steps, &groups);
                home.children.insert(0, part(&seq)?.into());
            }
        }
        let mut used = HashSet::new();
        if let Some(t) = timing.child("p:tnLst") {
            t.walk(&mut |e| used.extend(e.attr("spid").map(String::from)));
        }
        let own: HashSet<&str> = steps.iter().map(|s| s.shape.as_str()).collect();
        let fresh = part(&format!("<p:bldLst {P}>{list}</p:bldLst>"))?;
        let blds = timing.ensure("p:bldLst", &["p:tnLst", "p:bldLst", "p:extLst"]);
        blds.children.retain(|n| n.el().and_then(|e| e.attr("spid")).is_some_and(|id| used.contains(id) && !own.contains(id)));
        blds.children.extend(fresh.children);
        if blds.els().next().is_none() {
            timing.remove("p:bldLst");
        }
        if steps.is_empty() && others == 0 {
            root.remove("p:timing");
        }
        Ok(())
    }

    /// Takes animations off a slide that point at an object, or a line of its text, that is gone.
    /// One that points nowhere makes PowerPoint refuse the file.
    pub(super) fn tidy_motion(&mut self, i: usize, shape: &str, lines: usize) -> Result<()> {
        let points = |root: &El| {
            let mut hit = false;
            if let Some(t) = root.child("p:timing") {
                t.walk(&mut |e| {
                    hit |= e.name == "p:spTgt"
                        && e.attr("spid") == Some(shape)
                        && (lines == 0 || e.path(&["p:txEl", "p:pRg"]).is_some_and(|r| r.num("end").is_some_and(|z| z >= lines as f64)))
                });
            }
            hit
        };
        if !points(&self.slides[i].doc.root) {
            return Ok(());
        }
        let (all, whole) = steps(&self.slides[i].doc.root);
        if whole {
            let left: Vec<Step> =
                all.into_iter().filter(|s| s.shape != shape || (lines > 0 && s.paragraph.is_none_or(|p| (p as usize) < lines))).collect();
            self.write_steps(i, &left)?;
        }
        if points(&self.slides[i].doc.root) {
            self.slides[i].doc.root.remove("p:timing");
        }
        Ok(())
    }
}

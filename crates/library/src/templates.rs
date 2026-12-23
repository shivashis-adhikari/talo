//! Starter files. Each is a short list of edits to a blank file, kept as text in `templates/`.

use crate::error::{Fail, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use talo_engine::ops::Op;
use talo_engine::{File, Kind, Package, blank};

const ALL: [(&str, &str); 14] = [
    ("essay", include_str!("../templates/essay.json")),
    ("report", include_str!("../templates/report.json")),
    ("letter", include_str!("../templates/letter.json")),
    ("cv", include_str!("../templates/cv.json")),
    ("lesson-plan", include_str!("../templates/lesson-plan.json")),
    ("meeting-notes", include_str!("../templates/meeting-notes.json")),
    ("household-budget", include_str!("../templates/household-budget.json")),
    ("grade-book", include_str!("../templates/grade-book.json")),
    ("timetable", include_str!("../templates/timetable.json")),
    ("project-plan", include_str!("../templates/project-plan.json")),
    ("invoice", include_str!("../templates/invoice.json")),
    ("talk", include_str!("../templates/talk.json")),
    ("lesson-slides", include_str!("../templates/lesson-slides.json")),
    ("pitch", include_str!("../templates/pitch.json")),
];

#[derive(Deserialize)]
struct Template {
    id: String,
    kind: Kind,
    name: String,
    group: String,
    about: String,
    ops: Vec<Op>,
}

fn read(id: &str) -> Result<Template> {
    let (_, text) = ALL.iter().find(|t| t.0 == id).ok_or_else(|| Fail::missing("There is no template with that name."))?;
    Ok(serde_json::from_str(text)?)
}

pub fn list() -> Vec<Value> {
    ALL.iter()
        .filter_map(|t| read(t.0).ok())
        .map(|t| json!({"id": t.id, "kind": t.kind, "name": t.name, "group": t.group, "about": t.about}))
        .collect()
}

/// Fills a blank file. The empty paragraph a blank document has to start with is dropped once there
/// is something else in it.
pub fn apply(pkg: Package, ops: &[Op]) -> Result<Package> {
    let mut f = File::open(pkg)?;
    let first = if let File::Document(d) = &f { d.text().into_iter().next().filter(|t| t.text.is_empty()) } else { None };
    for op in ops {
        f.apply(op, &|_| None)?;
    }
    if let (Some(first), File::Document(d)) = (first, &mut f) {
        let text = d.text();
        if text.len() > 1 && text[0].id == first.id && text[0].text.is_empty() {
            d.apply(&Op::DeleteBlock { block: first.id, base: None }, &|_| None)?;
        }
    }
    Ok(f.finish()?)
}

pub fn build(id: &str) -> Result<(Package, String)> {
    let t = read(id)?;
    Ok((apply(blank(t.kind)?, &t.ops)?, t.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_builds_without_mistakes() {
        for (id, _) in ALL {
            let t = read(id).unwrap();
            assert_eq!(t.id, id);
            let f = File::open(build(id).unwrap().0).unwrap();
            let wrong: Vec<_> = f.check().unwrap().into_iter().filter(|i| i.level == "error").collect();
            assert!(wrong.is_empty(), "{id}: {wrong:?}");
        }
    }
}

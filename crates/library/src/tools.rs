//! What AI assistants can do, offered over the Model Context Protocol. The assistant starts
//! `talo mcp`, which works on the same library as the app and needs no network.

use crate::changes::{Edit, Outcome};
use crate::error::{Fail, Result};
use crate::store::{Library, Who, lock};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use std::fmt::Write;
use std::sync::Arc;
use talo_engine::pptx::TextBody;
use talo_engine::refs::{Range, cell_name, parse_cell};
use talo_engine::{File, Kind};

const ABOUT: &str = "TALO is an office app on this computer for Word, Excel and PowerPoint files. Read a file before editing it, so that you have the ids its edits need. \
Edits you send are shown to the person as suggestions, which they accept or decline one by one, unless they have allowed you to edit directly. \
Give each set of edits a short title in plain words. In spreadsheets, write formulas instead of typing results. \
When a number in a document comes from a spreadsheet, use link_number so that it stays up to date.";

const EDITS: &str = r##"The edits, applied in order. Each is an object with "op" and these fields. Sizes on slides are in points; a slide is 960 by 540. Colours are RRGGBB.

Word: {"op":"set_text","block":ID,"text":"..."} keeps the formatting. {"op":"insert_paragraph","after":ID or "start" or leave out for the end,"paragraph":{"text":"...","style":"Heading1"|"Heading2"|"Title"|leave out,"list":{"num":"bullet"|"number"}}}. {"op":"delete_block","block":ID}. {"op":"insert_table","after":ID,"rows":[["A","B"],["1","2"]]}. {"op":"edit_table","block":ID,"action":"insert_row"|"delete_row"|"insert_column"|"delete_column","at":0}.

Excel: {"op":"set_cells","sheet":"Budget","cells":[{"cell":"B5","value":"=SUM(B2:B4)"}]}. {"op":"format_cells","sheet":..,"range":"A1:D1","format":{"bold":true,"fill":"1F7A5C","color":"FFFFFF","number_format":"#,##0.00","align":"right","border":"all"}}. {"op":"edit_lines","sheet":..,"axis":"rows"|"columns","action":"insert"|"delete","at":3,"count":1}. {"op":"add_sheet","name":..}. {"op":"rename_sheet","sheet":..,"name":..}. {"op":"sort_range","sheet":..,"range":"A2:D9","column":"B","descending":true}. {"op":"add_chart","sheet":..,"kind":"column"|"bar"|"line"|"area"|"pie","range":"A1:C5","title":..,"at":"F2"}. {"op":"set_filter","sheet":..,"range":"A1:D9"} adds filter buttons to a table with headings, and {"op":"filter_column","sheet":..,"column":"C","show":["Open","Late"]} then hides the other rows. {"op":"set_list","sheet":..,"range":"C2:C50","options":["Open","Paid"] or "from":"Lists!A2:A9"} gives cells a drop-down list. {"op":"add_rule","sheet":..,"range":"D2:D50","rule":{"when":"greater"|"less"|"between"|"equal"|"contains"|"empty"|"duplicate"|"top"|"bottom"|"above_average"|"below_average"|"formula","values":["100"],"fill":"FFC7CE","color":"9C0006"}} colours cells by what is in them; use "when":"scale","colors":["FFFFFF","7CC2A0"] or "when":"bars","colors":["7FB8A4"] to show size.

PowerPoint, where read_file shows objects as [slide/object] and these edits take the two ids apart: {"op":"set_shape_text","slide":ID,"shape":ID,"paragraphs":[{"text":"..."}]}. {"op":"add_slide","after":ID,"layout":"Title and content"|"Title slide"|"Section header"|"Two columns"|"Title only"|"Blank"}. {"op":"add_shape","slide":ID,"kind":"text"|"rect"|"roundRect"|"ellipse"|"rightArrow"|"line","x":60,"y":130,"w":300,"h":80,"text":".."}. {"op":"add_table","slide":ID,"rows":[[..]],"x":..,"y":..,"w":..,"h":..}. {"op":"add_slide_chart","slide":ID,"kind":"column","title":..,"labels":["Jan"],"series":[{"name":..,"values":[1]}],"x":..,"y":..,"w":..,"h":..}. {"op":"move_shape","slide":ID,"shape":ID,"x":..,"y":..,"w":..,"h":..}. {"op":"delete_shape",..}. {"op":"delete_slide","slide":ID}. {"op":"set_notes","slide":ID,"text":..}. {"op":"set_transition","slides":[ID] or [] for all,"transition":{"effect":"fade"|"push"|"wipe"|"cover","from":"right","seconds":0.5}}. {"op":"set_animations","slide":ID,"steps":[{"shape":ID,"paragraph":0,"effect":"appear"|"fade"|"fly"|"wipe"|"zoom","start":"click"|"with"|"after"}]} replaces the slide's animations; leave out "paragraph", which counts from 0, to animate the whole object. {"op":"set_theme","name":"Moss","colors":["1F2A24","FFFFFF","23483A","EEF3EE","2F7D57","D9A227","8A5A3C","3C7FA6","B4483C","6E7F3A"],"heading":"Georgia","body":"Calibri"} changes every slide; the colours are text, background, second text (also the background of title slides), second background, then six for shapes and charts."##;

/// Name, description, whether it only reads, and the arguments.
fn all() -> Vec<(&'static str, String, bool, Value)> {
    let file = json!({"type": "string", "description": "The file's id, from list_files or search."});
    let schema =
        |props: Value, need: &[&str]| json!({"type": "object", "properties": props, "required": need, "additionalProperties": false});
    let edits = json!({"type": "array", "items": {"type": "object", "properties": {"op": {"type": "string"}}, "required": ["op"]}, "description": EDITS});
    vec![
        ("list_files", "Lists the files opened in TALO, the last used first, with their ids. Add `query` to search by name.".into(), true, schema(json!({"query": {"type": "string"}}), &[])),
        (
            "read_file",
            "Reads a file as text with the ids and addresses that edits use. Long files come in parts: pass the `next` value it gives as `from`. For a spreadsheet, choose a `sheet` and, if you like, a `range`; formulas are shown next to their results.".into(),
            true,
            schema(json!({"file": file, "from": {"type": "integer", "minimum": 0}, "sheet": {"type": "string"}, "range": {"type": "string", "description": "Such as A1:F40"}}), &["file"]),
        ),
        (
            "open_file",
            "Adds a Word, Excel, PowerPoint or CSV file on this computer to TALO by its full path and gives its id. The person has to allow this in TALO's settings.".into(),
            false,
            schema(json!({"path": {"type": "string"}}), &["path"]),
        ),
        ("search", "Finds words in all files opened in TALO, or in one of them.".into(), true, schema(json!({"query": {"type": "string"}, "file": file}), &["query"])),
        (
            "edit_file",
            "Changes a file. The person sees each edit as before and after and decides on it, unless they have allowed you to edit directly. All edits are checked first: if one can't be made, none are sent and you are told why.".into(),
            false,
            schema(json!({"file": file, "title": {"type": "string", "description": "What this does, in a few plain words."}, "note": {"type": "string", "description": "Why, if it isn't obvious."}, "edits": edits}), &["file", "title", "edits"]),
        ),
        (
            "create_file",
            "Makes a new file in the person's TALO folder, with optional first edits.".into(),
            false,
            schema(json!({"kind": {"type": "string", "enum": ["docx", "xlsx", "pptx"]}, "name": {"type": "string"}, "edits": edits}), &["kind", "name"]),
        ),
        ("check_file", "Lists mistakes in a file: broken formulas, typed numbers among formulas, text that doesn't fit its box, overlaps, missing picture descriptions, and linked numbers that are behind.".into(), true, schema(json!({"file": file}), &["file"])),
        (
            "link_number",
            "Links a number in a document or slide to a spreadsheet cell, so that it is updated when the cell changes. The number keeps the way it is written, such as \"$4.2 million\".".into(),
            false,
            schema(json!({"file": file, "target": {"type": "string", "description": "The id of the paragraph or shape the number is in."}, "number": {"type": "string", "description": "The number exactly as it is written there."}, "spreadsheet": {"type": "string", "description": "The id of the spreadsheet file."}, "cell": {"type": "string", "description": "Such as Budget!B5"}}), &["file", "target", "number", "spreadsheet", "cell"]),
        ),
        ("trace_numbers", "Shows which numbers in documents and slides are linked to which cells, and numbers that may be out of date.".into(), true, schema(json!({"file": file}), &["file"])),
        ("list_suggestions", "Lists suggestions that are waiting, and what became of recent ones.".into(), true, schema(json!({"file": file}), &[])),
        ("comment", "Leaves a comment on a paragraph, cell or shape, for questions and things you are unsure about.".into(), false, schema(json!({"file": file, "target": {"type": "string", "description": "An id or a cell such as Budget!B5. Leave out to comment on the whole file."}, "text": {"type": "string"}}), &["file", "text"])),
    ]
}

fn text_of(a: &Value, name: &str) -> Result<String> {
    a[name].as_str().map(str::trim).filter(|s| !s.is_empty()).map(Into::into).ok_or_else(|| Fail::invalid(format!("`{name}` is missing.")))
}

fn ops(a: &Value) -> Result<Vec<talo_engine::ops::Op>> {
    let list = a["edits"].as_array().cloned().unwrap_or_default();
    list.into_iter()
        .enumerate()
        .map(|(i, o)| {
            serde_json::from_value(o)
                .map_err(|e| Fail::invalid(format!("Edit {} is not written correctly: {e}. See the description of `edits`.", i + 1)))
        })
        .collect()
}

fn read(file: &mut File, a: &Value) -> Result<String> {
    let from = a["from"].as_u64().unwrap_or(0) as usize;
    let mut out = String::new();
    if let File::Workbook(b) = file {
        let tabs = b.tabs();
        let i = match a["sheet"].as_str() {
            Some(s) => b.sheet_index(s)?,
            None => 0,
        };
        let within = match a["range"].as_str() {
            Some(r) => {
                Some(Range::parse(r).ok_or_else(|| Fail::invalid(format!("\u{201c}{r}\u{201d} is not a range. Write it like A1:F40.")))?)
            }
            None => None,
        };
        let _ = writeln!(
            out,
            "Sheets: {}. This is \u{201c}{}\u{201d}.",
            tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "),
            tabs[i].name
        );
        let cells: Vec<_> = b.filled(i)?.into_iter().filter(|(r, c, ..)| within.is_none_or(|w| w.contains(*r, *c))).collect();
        let mut row = 0;
        for (r, c, _, text, formula) in cells.iter().skip(from).take(1500) {
            if *r != row {
                row = *r;
                out.push('\n');
            } else {
                out.push_str(" | ");
            }
            let _ = write!(out, "{}: {}", cell_name(*r, *c), text.trim());
            if *formula {
                let _ = write!(out, " [{}]", b.input(i, *r, *c)?);
            }
        }
        if cells.len() > from + 1500 {
            let _ = write!(out, "\n\n{} more cells. next: {}", cells.len() - from - 1500, from + 1500);
        }
        return Ok(out);
    }
    if let File::Deck(d) = file {
        let slides = d.view().slides;
        for (i, s) in slides.iter().enumerate().skip(from).take(40) {
            let _ = writeln!(out, "\nSlide {} (slide {}, {}{})", i + 1, s.id, s.layout, if s.hidden { ", hidden" } else { "" });
            // Empty boxes are listed too, because they are there to be filled in.
            for x in s.shapes.iter().filter(|x| !x.fixed) {
                let _ = write!(out, "[{}/{}] {}, {} at {:.0},{:.0} size {:.0}x{:.0}: ", s.id, x.id, x.name, x.kind, x.x, x.y, x.w, x.h);
                let _ = match (&x.table, &x.chart) {
                    (Some(t), _) => write!(
                        out,
                        "\n{}",
                        t.rows
                            .iter()
                            .map(|r| r.cells.iter().map(|c| said(Some(&c.text))).collect::<Vec<_>>().join(" | "))
                            .collect::<Vec<_>>()
                            .join("\n")
                    ),
                    (_, Some(c)) => write!(out, "chart {}", c.title),
                    _ if x.kind == "picture" => write!(out, "{}", if x.alt.is_empty() { "(no description)" } else { &x.alt }),
                    _ => write!(out, "{}", Some(said(x.text.as_ref())).filter(|t| !t.is_empty()).unwrap_or_else(|| "(empty)".into())),
                };
                out.push('\n');
            }
            if !s.notes.is_empty() {
                let _ = writeln!(out, "Notes: {}", s.notes);
            }
        }
        if slides.len() > from + 40 {
            let _ = write!(out, "\n{} more slides. next: {}", slides.len() - from - 40, from + 40);
        }
        return Ok(out);
    }
    let blocks = file.text()?;
    for t in blocks.iter().skip(from).take(300) {
        let _ = write!(out, "[{}] ", t.id);
        if let Some(h) = t.heading {
            let _ = write!(out, "{} ", "#".repeat(h as usize));
        } else if t.place.contains("table row") {
            let _ = write!(out, "({}) ", t.place.split(", ").skip_while(|p| !p.starts_with("table")).collect::<Vec<_>>().join(", "));
        }
        let _ = writeln!(out, "{}{}", t.text, if t.locked.is_some() { " (can't be edited here)" } else { "" });
    }
    if blocks.len() > from + 300 {
        let _ = write!(out, "\n{} more. next: {}", blocks.len() - from - 300, from + 300);
    }
    if blocks.iter().all(|b| b.text.is_empty()) {
        out.push_str("The file is empty.");
    }
    Ok(out)
}

fn said(t: Option<&TextBody>) -> String {
    t.map(|t| t.paragraphs.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

/// The text at a place in a file, or nothing if there is no such place.
fn text_at(file: &mut File, target: &str) -> Option<String> {
    match file {
        File::Document(d) => d.block(target).map(|_| ()),
        File::Workbook(b) => {
            let (sheet, cell) = target.rsplit_once('!')?;
            let (i, (r, c)) = (b.sheet_index(sheet).ok()?, parse_cell(cell)?);
            return b.shown(i, r, c).ok();
        }
        File::Deck(d) => (d.hash(target).is_some() || d.view().slides.iter().any(|s| s.id == target)).then_some(()),
    }?;
    Some(file.text().ok()?.into_iter().find(|t| t.id == target).map(|t| t.text).unwrap_or_default())
}

fn lines<T>(items: &[T], none: &str, line: impl Fn(&T) -> String) -> String {
    if items.is_empty() { none.into() } else { items.iter().map(line).collect::<Vec<_>>().join("\n") }
}

/// Runs a tool and returns its answer as text.
pub fn call(app: &Library, who: &Who, name: &str, a: Value) -> Result<String> {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    match name {
        "list_files" => {
            let q = a["query"].as_str().unwrap_or_default().to_lowercase();
            let files: Vec<_> = app.list()?.into_iter().filter(|f| f.name.to_lowercase().contains(&q)).take(200).collect();
            Ok(lines(&files, "No files found.", |f| {
                format!(
                    "{} {} \u{201c}{}\u{201d}, changed {} by {}{}",
                    f.id,
                    f.kind.as_str(),
                    f.name,
                    crate::db::iso(f.updated),
                    f.updated_by,
                    if f.waiting > 0 { format!(", {} open suggestions", f.waiting) } else { String::new() }
                )
            }))
        }
        "read_file" => {
            let id = text_of(&a, "file")?;
            read(lock(&*app.open(&id)?).file()?, &a)
        }
        "open_file" => {
            if !app.settings()?.assistants_open {
                return Err(Fail::invalid(
                    "The person hasn't allowed assistants to open files. They can open the file in TALO themselves, or allow it in TALO's settings under Assistants.",
                ));
            }
            let id = app.open_path(who, std::path::Path::new(&text_of(&a, "path")?))?;
            Ok(format!("Opened as {id}."))
        }
        "search" => {
            let found = app.search(&text_of(&a, "query")?, a["file"].as_str(), 40)?;
            Ok(lines(&found, "Nothing found.", |f| match s(f, "target") {
                t if t.is_empty() => format!("{} \u{201c}{}\u{201d}, by its name", s(f, "file"), s(f, "name")),
                t => format!(
                    "{} \u{201c}{}\u{201d} [{t}] {}: {}",
                    s(f, "file"),
                    s(f, "name"),
                    s(f, "place"),
                    s(f, "text").replace(['\u{2}', '\u{3}'], "")
                ),
            }))
        }
        "edit_file" => {
            let id = text_of(&a, "file")?;
            let edit = Edit { ops: ops(&a)?, title: text_of(&a, "title")?, note: s(&a, "note"), suggest: false };
            Ok(match app.edit(who, &id, edit)? {
                Outcome::Saved { changes, .. } => {
                    format!("Saved {} changes.\n{}", changes.len(), lines(&changes, "", |c| format!("{}: {}", c.place, c.after)))
                }
                Outcome::Suggested { change, changes } => {
                    format!("Sent as suggestion {change} with {} changes. The person decides on each one in TALO.", changes.len())
                }
            })
        }
        "create_file" => {
            let kind = match s(&a, "kind").as_str() {
                "docx" => Kind::Docx,
                "xlsx" => Kind::Xlsx,
                "pptx" => Kind::Pptx,
                _ => return Err(Fail::invalid("`kind` has to be docx, xlsx or pptx.")),
            };
            let pkg = crate::templates::apply(talo_engine::blank(kind)?, &ops(&a)?)?;
            let to = app.new_path(std::path::Path::new(&app.settings()?.folder), &text_of(&a, "name")?, kind.as_str())?;
            let id = app.create(who, &to, pkg, json!({}))?;
            Ok(format!("Created {id} at {}.", to.display()))
        }
        "check_file" => Ok(lines(&app.check(&text_of(&a, "file")?)?, "No mistakes found.", |i| {
            format!("{} [{}] {}: {}", s(i, "level"), s(i, "target"), s(i, "place"), s(i, "message"))
        })),
        "link_number" => {
            let (id, target, number) = (text_of(&a, "file")?, text_of(&a, "target")?, text_of(&a, "number")?);
            let text = lock(&*app.open(&id)?)
                .file()?
                .text()?
                .into_iter()
                .find(|t| t.id == target)
                .ok_or_else(|| Fail::missing("There is no text with that id. Read the file again."))?
                .text;
            let at = text
                .find(&number)
                .ok_or_else(|| Fail::invalid(format!("\u{201c}{number}\u{201d} is not in that text, which says: {text}")))?;
            let place = crate::links::Place { target, start: text[..at].chars().count(), length: number.chars().count() };
            let link =
                crate::links::NewLink { source: text_of(&a, "spreadsheet")?, cell: text_of(&a, "cell")?, as_shown: false, auto: false };
            Ok(match app.attach(who, &id, &link, &place)? {
                Outcome::Saved { .. } => "Linked.".into(),
                Outcome::Suggested { change, .. } => {
                    format!("Sent as suggestion {change}. The number is linked once the person accepts it.")
                }
            })
        }
        "trace_numbers" => {
            let n = app.numbers(Some(&text_of(&a, "file")?))?;
            let empty = vec![];
            let part = |k: &str| n[k].as_array().unwrap_or(&empty);
            Ok(format!(
                "Linked numbers:\n{}\n\nTyped numbers that may be out of date:\n{}",
                lines(part("links"), "None.", |l| format!(
                    "{} in \u{201c}{}\u{201d} [{}] comes from \u{201c}{}\u{201d} {} {}: {}{}",
                    s(l, "text"),
                    s(&l["file"], "name"),
                    s(l, "target"),
                    s(&l["source"], "name"),
                    s(l, "sheet"),
                    s(l, "cell"),
                    s(l, "state"),
                    l["next"].as_str().map(|x| format!(", now {x}")).unwrap_or_default()
                )),
                lines(part("mentions"), "None.", |m| format!(
                    "{} in \u{201c}{}\u{201d} [{}], from {} in \u{201c}{}\u{201d}",
                    s(m, "text"),
                    s(&m["file"], "name"),
                    s(m, "target"),
                    s(m, "cell"),
                    s(&m["source"], "name")
                ))
            ))
        }
        "list_suggestions" => {
            let mut found = app.suggestions(a["file"].as_str(), "all")?;
            found.truncate(40);
            Ok(lines(&found, "No suggestions.", |c| {
                let parts = lines(&c.items, "", |i| {
                    format!(
                        "  {}: {} -> {} ({}{})",
                        i.diff.first().map_or("", |d| &d.place),
                        i.diff.first().map_or("", |d| &d.before),
                        i.diff.first().map_or("", |d| &d.after),
                        i.state,
                        if i.note.is_empty() { String::new() } else { format!(", {}", i.note) }
                    )
                });
                format!("{} \u{201c}{}\u{201d} for \u{201c}{}\u{201d}, {}\n{parts}", c.id, c.title, c.file_name, c.state)
            }))
        }
        "comment" => {
            let (id, target) = (text_of(&a, "file")?, s(&a, "target"));
            let quote = if target.is_empty() {
                String::new()
            } else {
                text_at(&mut *lock(&*app.open(&id)?).file()?, &target)
                    .ok_or_else(|| Fail::missing(format!("There is no place called {target} in this file. Read the file again.")))?
            };
            app.comment(who, &id, None, &target, &quote, &text_of(&a, "text")?)?;
            Ok("Comment added.".into())
        }
        _ => Err(Fail::missing(format!("There is no tool called {name}."))),
    }
}

fn definitions() -> Vec<Tool> {
    all()
        .into_iter()
        .map(|(name, about, reads, schema)| {
            let schema = schema.as_object().cloned().unwrap_or_default();
            Tool::new(name, about, schema).with_annotations(ToolAnnotations::new().read_only(reads).destructive(false).open_world(false))
        })
        .collect()
}

fn info() -> ServerConfig {
    ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
        .with_server_info(Implementation::new("talo", env!("CARGO_PKG_VERSION")).with_title("TALO"))
        .with_instructions(ABOUT)
}

fn answer(r: std::result::Result<String, String>) -> CallToolResponse {
    match r {
        Ok(t) => CallToolResult::success(vec![ContentBlock::text(t)]),
        // The assistant sees the reason and can correct itself.
        Err(m) => CallToolResult::error(vec![ContentBlock::text(m)]),
    }
    .into()
}

#[derive(Clone)]
struct Server(Arc<Library>);

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        info()
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(definitions()))
    }
    async fn call_tool(&self, r: CallToolRequestParams, c: RequestContext<RoleServer>) -> std::result::Result<CallToolResponse, ErrorData> {
        let name =
            c.peer.peer_info().map(|p| p.client_info.title.clone().unwrap_or_else(|| p.client_info.name.clone())).unwrap_or_default();
        let app = self.0.clone();
        let args = Value::Object(r.arguments.unwrap_or_default());
        let done = tokio::task::spawn_blocking(move || {
            let done = call(&app, &app.assistant(&name)?, &r.name, args);
            // This process may be stopped at any time, so nothing is left for later.
            app.flush_all()?;
            done
        });
        Ok(answer(done.await.map_err(|_| ErrorData::internal_error("The tool stopped unexpectedly", None))?.map_err(|e: Fail| e.message)))
    }
}

/// Answers an assistant over standard input and output until it hangs up.
pub fn serve(app: Arc<Library>) -> std::result::Result<(), Box<dyn std::error::Error>> {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_time().build()?.block_on(async {
        let s = rmcp::serve_server(Server(app), rmcp::transport::stdio()).await?;
        s.waiting().await?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assistant_reads_every_kind_of_file_and_only_suggests() {
        let dir = tempfile::tempdir().unwrap();
        let app = Library::open_in(&dir.path().join("library")).unwrap();
        app.set("folder", dir.path().join("files").to_str().unwrap()).unwrap();
        let who = app.assistant("Helper").unwrap();
        let tool = |name: &str, a: Value| call(&app, &who, name, a);
        let made = |a: Value| tool("create_file", a).unwrap().split(' ').nth(1).unwrap().to_string();

        let costs = made(
            json!({"kind": "xlsx", "name": "Costs", "edits": [{"op": "set_cells", "sheet": "Sheet1", "cells": [{"cell": "A1", "value": "Rent"}, {"cell": "B1", "value": "950"}, {"cell": "B2", "value": "=B1*12"}]}]}),
        );
        assert!(tool("read_file", json!({"file": costs})).unwrap().contains("B2: 11400 [=B1*12]"));

        let note = made(
            json!({"kind": "docx", "name": "Note", "edits": [{"op": "insert_paragraph", "paragraph": {"text": "Rent is 11,400 a year."}}]}),
        );
        let text = tool("read_file", json!({"file": note})).unwrap();
        let block = text.split_once("] Rent is").unwrap().0.rsplit('[').next().unwrap().to_string();
        let sent =
            tool("link_number", json!({"file": note, "target": block, "number": "11,400", "spreadsheet": costs, "cell": "Sheet1!B2"}))
                .unwrap();
        assert!(sent.contains("once the person accepts it"), "{sent}");
        assert_eq!(app.numbers(Some(&note)).unwrap()["links"].as_array().unwrap().len(), 0);

        // The boxes of a new slide are empty, and still have to be found to be filled in.
        let talk = made(json!({"kind": "pptx", "name": "Talk"}));
        let text = tool("read_file", json!({"file": talk})).unwrap();
        assert!(text.contains("[256/2] Title, shape at") && text.contains("(empty)"), "{text}");
        let sent = tool("edit_file", json!({"file": talk, "title": "Name it", "edits": [{"op": "set_shape_text", "slide": "256", "shape": "2", "paragraphs": [{"text": "Costs"}]}]})).unwrap();
        assert!(sent.starts_with("Sent as suggestion"), "{sent}");
        assert!(!tool("read_file", json!({"file": talk})).unwrap().contains("Costs"));

        assert!(tool("comment", json!({"file": note, "target": "nowhere", "text": "?"})).is_err());
        tool("comment", json!({"file": costs, "target": "Sheet1!B2", "text": "Before tax?"})).unwrap();
        assert_eq!(app.comments(&costs).unwrap()[0]["quote"], "11400");
        assert!(tool("open_file", json!({"path": "/etc/hosts"})).unwrap_err().message.contains("hasn't allowed"));
        // Deciding is for the person, so there is no tool for it.
        assert!(all().iter().all(|t| !t.0.contains("accept") && !t.0.contains("decide")));
    }
}

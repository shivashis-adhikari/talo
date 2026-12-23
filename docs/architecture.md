# How TALO is put together

TALO is a desktop app. Rust does the work, a React interface draws it, and Tauri puts the two in a
window. There is no server and no account.

| Part | Where | Job |
|---|---|---|
| Engine | `crates/engine` | Reads and edits .docx, .xlsx and .pptx. No network, no database. |
| Library | `crates/library` | Versions, suggestions, comments, linked numbers, the signed history, tools for assistants |
| App | `app` | Windows, menus, dialogs, printing. `talo mcp` starts the same program for an assistant. |
| Interface | `ui` | `folio` for documents, `grid` for spreadsheets, `deck` for slides, `home` for the start window |

## Decisions

**Files are edited in place.** TALO changes the part of the file an edit is about and leaves the rest
byte for byte as it was, including things it can't show. If an edit can't be made safely, it is refused
with a reason.

**Every paragraph, cell and shape has an address and a fingerprint.** An edit carries the fingerprint
it was made against. If that one item has changed since, the edit is a conflict. Anything else in the
file may have changed, so a person and an assistant can work on the same file.

**People and assistants use the same edits.** The list is in `crates/engine/src/ops.rs`. The editors,
suggestions, undo and the assistant tools all go through it.

**Links belong to the computer, not the file.** Someone who receives a file sees ordinary text.

**Formulas are worked out by IronCalc.** Where it lacks a function, TALO keeps the value the file came
with instead of writing an error over it.

**Windows are drawn by the system's own web view.** Text input for every language, accessibility and
printing already work there, and the app doesn't have to carry a browser with it.

## Rules that are easy to miss

- Files come from strangers. Read ZIP and XML through `package.rs` and `xml.rs`, so that the limits on
  size, number of parts and nesting apply.
- `unwrap`, `expect`, `panic` and `unsafe` are refused by the build outside tests.
- New ids are the highest existing one plus one. Styles, strings and relationships are never renumbered.
- In the library, never call `self.db()` in the header of a `for`, `match` or `if let` whose body uses
  the database too. It locks up. The order of locks is disk turn, open file, database.
- WebKit doesn't draw text below 9px that was shrunk with CSS `zoom`. Use a transform.

//! Starts the app the way an assistant does and hangs up again.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn an_assistant_connects_and_hangs_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_talo"))
        .arg("mcp")
        .env("TALO_LIBRARY", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = app.stdin.take().unwrap();
    let mut lines = BufReader::new(app.stdout.take().unwrap()).lines();
    writeln!(to, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}},"clientInfo":{{"name":"test","version":"1"}}}}}}"#).unwrap();
    assert!(lines.next().unwrap().unwrap().contains(r#""name":"talo""#));
    writeln!(to, r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#).unwrap();
    writeln!(to, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    assert!(lines.next().unwrap().unwrap().contains("link_number"));
    drop(to);
    assert!(app.wait().unwrap().success());
}

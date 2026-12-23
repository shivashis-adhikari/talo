//! Lets the interface run in a browser while someone works on it: `npm run dev` in `ui/` sends its
//! requests here. It answers this computer only and is not part of the app.
//!
//!     TALO_LIBRARY=/tmp/talo cargo run -p talo-library --example bridge
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use talo_library::{Fail, Library, commands};

fn answer(s: &mut TcpStream, code: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(s, "HTTP/1.1 {code}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len())?;
    s.write_all(body)
}

fn percent(s: &str) -> String {
    let mut out = vec![];
    let mut b = s.bytes();
    while let Some(c) = b.next() {
        out.push(if c == b'%' {
            u8::from_str_radix(&format!("{}{}", b.next().unwrap() as char, b.next().unwrap() as char), 16).unwrap()
        } else {
            c
        });
    }
    String::from_utf8(out).unwrap()
}

/// Stands in for the file dialogs: everything is saved next to the library.
fn app(lib: &Library, name: &str, a: &Value) -> Result<Value, Fail> {
    let out = lib.dir.join("Out");
    match name {
        "ask" => commands::handle(lib, a["name"].as_str().unwrap(), &a["args"]),
        "choose_place" => {
            std::fs::create_dir_all(&out)?;
            Ok(json!(out.join(format!("{}.{}", a["name"].as_str().unwrap(), a["ending"].as_str().unwrap()))))
        }
        "choose_folder" => Ok(json!(out)),
        "trash_file" => commands::handle(lib, "unlist", a),
        "assistant_command" => Ok(json!({"command": "/Applications/TALO.app/Contents/MacOS/talo", "args": ["mcp"]})),
        _ => {
            eprintln!("{name} {a}");
            Ok(json!(null))
        }
    }
}

fn main() {
    let dir =
        std::path::absolute(PathBuf::from(std::env::var_os("TALO_LIBRARY").expect("set TALO_LIBRARY to a folder for trying things out")))
            .unwrap();
    let lib = Arc::new(Library::open_in(&dir).unwrap());
    lib.set("folder", &dir.join("Files").to_string_lossy()).unwrap();
    let windows: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
    let w = windows.clone();
    lib.listen(move |e| {
        let line = format!("data: {}\n\n", json!(e));
        w.lock().unwrap().retain_mut(|s| s.write_all(line.as_bytes()).is_ok());
    });
    let l = lib.clone();
    std::thread::spawn(move || {
        for round in (0..12).cycle() {
            std::thread::sleep(Duration::from_millis(500));
            let all: Vec<String> = l.list().unwrap().into_iter().map(|f| f.id).collect();
            l.tick(round, &all).unwrap();
        }
    });
    let port = std::env::var("PORT").unwrap_or_else(|_| "7340".into());
    for s in TcpListener::bind(format!("127.0.0.1:{port}")).unwrap().incoming().flatten() {
        let (lib, windows) = (lib.clone(), windows.clone());
        std::thread::spawn(move || {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            r.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).unwrap();
            let mut s = s;
            let path = first.split(' ').nth(1).unwrap_or_default().trim_start_matches("/bridge/").to_string();
            if path == "live" {
                s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\n\r\n").unwrap();
                windows.lock().unwrap().push(s);
            } else if let Some(p) = path.strip_prefix("media/") {
                let (id, part) = p.split('?').next().unwrap().split_once('/').unwrap();
                let _ = match lib.picture(id, &percent(part)) {
                    Ok((data, kind)) => answer(&mut s, "200 OK", kind, &data),
                    Err(e) => answer(&mut s, "404 Not Found", "text/plain", e.message.as_bytes()),
                };
            } else {
                let _ = match app(&lib, &path, &serde_json::from_slice(&body).unwrap_or_default()) {
                    Ok(v) => answer(&mut s, "200 OK", "application/json", v.to_string().as_bytes()),
                    Err(e) => answer(&mut s, "400 Bad Request", "application/json", json!(e).to_string().as_bytes()),
                };
            }
        });
    }
}

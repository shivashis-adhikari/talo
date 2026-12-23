//! The TALO app. It opens windows, passes their requests to the library, and connects the two to
//! the computer: file dialogs, double-clicked files, menus, printing and quitting.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use talo_library::{Fail, Library, commands, tools};
use tauri::http::{Response, header};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::{DialogExt, FilePath, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

type Lib = Arc<Library>;
struct Quitting(AtomicBool);

fn system(e: impl std::fmt::Display) -> Fail {
    Fail::new("system", format!("This computer said no: {e}."))
}

/// Requests can take a moment, so they never run on the thread that draws the windows.
async fn work<T: Send + 'static>(f: impl FnOnce() -> Result<T, Fail> + Send + 'static) -> Result<T, Fail> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(system)?
}

#[tauri::command]
async fn ask(lib: State<'_, Lib>, name: String, args: Value) -> Result<Value, Fail> {
    let lib = lib.inner().clone();
    work(move || commands::handle(&lib, &name, &args)).await
}

fn label(id: &str) -> String {
    format!("file-{id}")
}

fn window(app: &AppHandle, label: &str, query: &str, title: &str, size: (f64, f64)) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(label) {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
        return Ok(w);
    }
    let b = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html{query}").into()))
        .title(title)
        .inner_size(size.0, size.1)
        .min_inner_size(720.0, 480.0);
    #[cfg(target_os = "macos")]
    let b =
        b.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true).traffic_light_position(tauri::LogicalPosition::new(16.0, 21.0));
    // Editors take dropped pictures themselves. The start window opens dropped files.
    let b = if label == "home" { b } else { b.disable_drag_drop_handler() };
    b.build()
}

/// Tells a window that is already open what to show.
fn go(app: &AppHandle, file: &str, target: &str) {
    let _ = app.emit("live", json!({"kind": "go", "file": file, "data": {"target": target}}));
}

fn show_home(app: &AppHandle, page: Option<&str>) {
    let is_open = app.get_webview_window("home").is_some();
    let query = page.map(|p| format!("?page={p}")).unwrap_or_default();
    if let Err(e) = window(app, "home", &query, "TALO", (1080.0, 740.0)) {
        eprintln!("{e}");
    }
    if let Some(p) = page.filter(|_| is_open) {
        go(app, "", p);
    }
}

fn show_file(app: &AppHandle, id: &str, target: Option<&str>) -> Result<(), Fail> {
    let f = app.state::<Lib>().info(id)?;
    let is_open = app.get_webview_window(&label(id)).is_some();
    let place = target.map(|t| format!("&go={}", escape(t))).unwrap_or_default();
    window(app, &label(id), &format!("?file={id}&kind={}{place}", f.kind.as_str()), &f.name, (1280.0, 860.0)).map_err(system)?;
    app.state::<Lib>().used(id)?;
    if let Some(t) = target.filter(|_| is_open) {
        go(app, id, t);
    }
    Ok(())
}

/// Opens files by path and shows a message for each one that can't be opened.
fn open_paths(app: &AppHandle, paths: Vec<PathBuf>) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lib = app.state::<Lib>().inner().clone();
        for p in paths {
            if let Err(e) = lib.open_path(&lib.me(), &p).and_then(|id| show_file(&app, &id, None)) {
                app.dialog().message(e.message).title("TALO couldn\u{2019}t open this file").kind(MessageDialogKind::Error).show(|_| {});
            }
        }
    });
}

#[tauri::command]
async fn open_file(app: AppHandle, id: String, target: Option<String>) -> Result<(), Fail> {
    work(move || show_file(&app, &id, target.as_deref())).await
}

fn show_label(id: &str) -> String {
    format!("show-{id}")
}

/// Fills another screen with the slides. The window that asks keeps the notes.
#[tauri::command]
async fn open_show(app: AppHandle, window: WebviewWindow, id: String) -> Result<(), Fail> {
    let here = window.current_monitor().map_err(system)?.map(|m| *m.position());
    let other = window.available_monitors().map_err(system)?.into_iter().find(|m| Some(*m.position()) != here);
    let Some(screen) = other else {
        return Err(Fail::new(
            "missing",
            "There is no other screen. Connect one, and make sure it doesn\u{2019}t show the same as this one.",
        ));
    };
    close_show(app.clone(), id.clone()).await?;
    let at = screen.position().to_logical::<f64>(screen.scale_factor());
    let size = screen.size().to_logical::<f64>(screen.scale_factor());
    let w = WebviewWindowBuilder::new(&app, show_label(&id), WebviewUrl::App(format!("index.html?file={id}&show=1").into()))
        .title("Slide show")
        .position(at.x, at.y)
        .inner_size(size.width, size.height)
        .decorations(false)
        .focused(false)
        .skip_taskbar(true)
        .background_color(tauri::window::Color(0, 0, 0, 255))
        .build()
        .map_err(system)?;
    w.set_fullscreen(true).map_err(system)?;
    window.set_focus().map_err(system)
}

#[tauri::command]
async fn close_show(app: AppHandle, id: String) -> Result<(), Fail> {
    app.get_webview_window(&show_label(&id)).map_or(Ok(()), |w| w.destroy().map_err(system))
}

#[tauri::command]
async fn open_home(app: AppHandle, page: Option<String>) {
    show_home(&app, page.as_deref());
}

const OPENS: [&str; 6] = ["docx", "xlsx", "pptx", "csv", "tsv", "txt"];

#[tauri::command]
async fn choose_files(app: AppHandle, window: WebviewWindow) -> Result<(), Fail> {
    work(move || {
        let found =
            app.dialog().file().set_parent(&window).add_filter("Documents, spreadsheets and presentations", &OPENS).blocking_pick_files();
        open_paths(&app, found.into_iter().flatten().filter_map(|f| f.into_path().ok()).collect());
        Ok(())
    })
    .await
}

fn path(p: Option<FilePath>) -> Option<PathBuf> {
    p.and_then(|p| p.into_path().ok())
}

/// Asks where to save. Nothing is written yet.
#[tauri::command]
async fn choose_place(
    app: AppHandle,
    window: WebviewWindow,
    title: String,
    name: String,
    ending: String,
    folder: Option<PathBuf>,
) -> Result<Option<PathBuf>, Fail> {
    work(move || {
        let mut d = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .set_file_name(name)
            .add_filter(ending.to_uppercase(), &[ending.as_str()]);
        if let Some(f) = folder.filter(|f| f.is_dir()) {
            d = d.set_directory(f);
        }
        Ok(path(d.blocking_save_file()).map(|p| {
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(&ending)) {
                p
            } else {
                PathBuf::from(format!("{}.{ending}", p.display()))
            }
        }))
    })
    .await
}

#[tauri::command]
async fn choose_folder(app: AppHandle, window: WebviewWindow) -> Result<Option<PathBuf>, Fail> {
    work(move || Ok(path(app.dialog().file().set_parent(&window).blocking_pick_folder()))).await
}

#[tauri::command]
async fn reveal(app: AppHandle, lib: State<'_, Lib>, id: String) -> Result<(), Fail> {
    app.opener().reveal_item_in_dir(lib.path_of(&id)?).map_err(system)
}

#[tauri::command]
async fn open_link(app: AppHandle, url: String) -> Result<(), Fail> {
    // Links come from files, which may come from anyone. Only these kinds are harmless to follow.
    if !["https://", "http://", "mailto:"].iter().any(|k| url.to_lowercase().starts_with(k)) {
        return Err(Fail::new("invalid", "TALO only opens web and email links."));
    }
    app.opener().open_url(url, None::<&str>).map_err(system)
}

/// Opens the print dialog. Documents bring the size of their pages in points, and slides ask for
/// paper on its side. The Mac's web view needs to be told; the others read it from the page.
#[tauri::command]
fn print(window: WebviewWindow, size: Option<(f64, f64)>, wide: bool) -> Result<(), Fail> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSPaperOrientation, NSPrintInfo};
        let paper = NSPrintInfo::new();
        match size {
            Some((w, h)) => paper.setPaperSize(objc2_foundation::NSSize::new(w, h)),
            None if wide => paper.setOrientation(NSPaperOrientation::Landscape),
            None => {}
        }
        NSPrintInfo::setSharedPrintInfo(&paper);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (size, wide);
    window.print().map_err(system)
}

/// Moves a file to the trash and takes it off the list.
#[tauri::command]
async fn trash_file(app: AppHandle, lib: State<'_, Lib>, id: String) -> Result<(), Fail> {
    let lib = lib.inner().clone();
    if let Some(w) = app.get_webview_window(&label(&id)) {
        w.destroy().map_err(system)?;
    }
    work(move || {
        let p = lib.path_of(&id)?;
        if p.exists() {
            lib.flush(&id)?;
            trash::delete(&p).map_err(system)?;
        }
        lib.unlist(&id)
    })
    .await
}

/// How an assistant starts TALO's tools.
#[tauri::command]
fn assistant_command() -> Result<Value, Fail> {
    let me = std::env::current_exe().map_err(system)?;
    // Inside an AppImage the program's own path only lasts as long as the app runs.
    let me = std::env::var_os("APPIMAGE").map_or(me, PathBuf::from);
    Ok(json!({"command": me, "args": ["mcp"]}))
}

/// Closes every window, which lets each one save what is still being typed, and then the app.
#[tauri::command]
async fn quit(app: AppHandle) {
    app.state::<Quitting>().0.store(true, Ordering::SeqCst);
    let open = app.webview_windows();
    if open.is_empty() {
        app.exit(0);
    }
    for w in open.values() {
        let _ = w.close();
    }
    // A window that doesn't answer must not keep the app from closing.
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(Duration::from_secs(4));
        app.exit(0);
    });
}

/// Pictures inside files, addressed as `talo://localhost/<file>/<part>`.
fn picture(lib: &Library, path: &str) -> Result<Response<Vec<u8>>, Fail> {
    let path = percent(path.trim_start_matches('/'));
    let (id, part) = path.split_once('/').ok_or_else(|| Fail::new("missing", "No such picture."))?;
    let (data, kind) = lib.picture(id, part)?;
    Response::builder().header(header::CONTENT_TYPE, kind).header(header::CACHE_CONTROL, "max-age=3600").body(data).map_err(system)
}

fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn percent(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = (*first == b'%').then(|| tail.get(..2).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())).flatten();
        out.push(hex.unwrap_or(*first));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where TALO keeps versions, comments and links. `TALO_LIBRARY` points it somewhere else, for
/// trying things out without touching your own files. New files are then saved in there too.
fn library() -> Result<Lib, Fail> {
    let own = std::env::var_os("TALO_LIBRARY").map(std::path::absolute).transpose()?;
    let dir = own
        .clone()
        .or_else(|| dirs::data_dir().map(|d| d.join("TALO")))
        .ok_or_else(|| Fail::new("system", "This computer has no folder for app data."))?;
    let lib = Library::open_in(&dir)?;
    if let Some(d) = own {
        lib.set("folder", &d.join("Files").to_string_lossy())?;
    }
    lib.first_name(&whoami::realname().unwrap_or_default())?;
    Ok(lib)
}

/// Saves files shortly after each edit and notices what others did to them.
fn keep_up(app: AppHandle, lib: Lib) {
    std::thread::spawn(move || {
        let mut seen = lib.others().unwrap_or_default();
        for round in (0..12).cycle() {
            std::thread::sleep(Duration::from_millis(500));
            let showing: Vec<String> = app.webview_windows().keys().filter_map(|l| l.strip_prefix("file-").map(Into::into)).collect();
            if let Err(e) = lib.tick(round, &showing) {
                eprintln!("{e}");
            }
            let now = lib.others().unwrap_or(seen);
            if now != seen {
                seen = now;
                let _ = app.emit("live", json!({"kind": "behind", "file": "", "data": {}}));
            }
        }
    });
}

fn files_in(args: impl Iterator<Item = String>, from: &Path) -> Vec<PathBuf> {
    args.filter(|a| !a.starts_with('-')).map(|a| from.join(a)).filter(|p| p.is_file()).collect()
}

fn main() {
    tracing_subscriber::fmt().with_writer(std::io::stderr).with_max_level(tracing_subscriber::filter::LevelFilter::WARN).init();
    let lib = match library() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("TALO could not open its library: {e}");
            std::process::exit(1);
        }
    };
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if let Err(e) = tools::serve(lib) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    let pictures = lib.clone();
    let mut builder = tauri::Builder::default();
    // A second start hands its files to the app that is already running. Trying things out in a
    // separate library is the exception.
    if std::env::var_os("TALO_LIBRARY").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, from| {
            let files = files_in(args.into_iter().skip(1), Path::new(&from));
            if files.is_empty() { show_home(app, None) } else { open_paths(app, files) }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_filter(|label| !label.starts_with("show-"))
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .manage(lib.clone())
        .manage(Quitting(AtomicBool::new(false)))
        .register_asynchronous_uri_scheme_protocol("talo", move |_, request, answer| {
            let lib = pictures.clone();
            std::thread::spawn(move || {
                answer.respond(picture(&lib, request.uri().path()).unwrap_or_else(|_| {
                    let mut r = Response::new(Vec::new());
                    *r.status_mut() = tauri::http::StatusCode::NOT_FOUND;
                    r
                }))
            });
        })
        .invoke_handler(tauri::generate_handler![
            ask,
            open_file,
            open_home,
            open_show,
            close_show,
            choose_files,
            choose_place,
            choose_folder,
            reveal,
            open_link,
            print,
            trash_file,
            assistant_command,
            quit
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            lib.listen({
                let handle = handle.clone();
                move |e| drop(handle.emit("live", e))
            });
            keep_up(handle.clone(), lib.clone());
            let files = files_in(std::env::args().skip(1), &std::env::current_dir().unwrap_or_default());
            if files.is_empty() {
                show_home(&handle, None)
            } else {
                open_paths(&handle, files)
            }
            Ok(())
        })
        .on_window_event(|w, e| match e {
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => open_paths(w.app_handle(), paths.clone()),
            WindowEvent::Destroyed => {
                let app = w.app_handle();
                if let Some(id) = w.label().strip_prefix("file-") {
                    let _ = app.state::<Lib>().flush(id);
                    if let Some(show) = app.get_webview_window(&show_label(id)) {
                        let _ = show.destroy();
                    }
                }
                if app.state::<Quitting>().0.load(Ordering::SeqCst)
                    && app.webview_windows().len() <= usize::from(app.webview_windows().contains_key(w.label()))
                {
                    app.exit(0);
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(a) => a,
        Err(e) => {
            eprintln!("TALO could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            open_paths(app, urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
            // Files opened by double-click are all the person asked for.
            if let Some(w) = app.get_webview_window("home").filter(|_| app.webview_windows().len() == 1) {
                let _ = w.close();
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { has_visible_windows: false, .. } => show_home(app, None),
        // On a Mac an app stays open without windows, as people expect there.
        #[cfg(target_os = "macos")]
        RunEvent::ExitRequested { code: None, api, .. } if !app.state::<Quitting>().0.load(Ordering::SeqCst) => api.prevent_exit(),
        RunEvent::Exit => {
            if let Err(e) = app.state::<Lib>().flush_all() {
                eprintln!("{e}");
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_decoded() {
        assert_eq!(percent("a%20b/%C3%A9.png"), "a b/\u{e9}.png");
        assert_eq!(percent("100%"), "100%");
        assert_eq!(percent("%zz%2"), "%zz%2");
        assert_eq!(percent(&escape("Q4 & \u{e9}!B5")), "Q4 & \u{e9}!B5");
    }
}

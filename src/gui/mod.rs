//! gui: the app (the default `peptide` mode), a native window using the system webview (wry):
//! WKWebView on macOS, WebView2 on Windows, WebKitGTK on Linux. The whole UI is HTML/CSS/JS
//! (src/ui/ partials); this file is the glue between the page and the rest of Peptide.

use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};

#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;

use tao::window::WindowBuilder;
use wry::http::Request;
use wry::{Rect, WebViewBuilder};

#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;


/// Events pushed into the loop from worker threads, forwarded to the page.
enum Ev {
    Js(String),   // script for the page to run (a callback with what was asked for)
    GameView(String), // where on the page the game's own picture goes (`{x,y,w,h}`), or "off"
    LensSnap,         // glass has appeared over the page: take a picture of the page for it to bend
    LensGame,         // glass moved over the game's picture: hand it the part under it now
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    GameFrame,      // the game has presented another frame: the view shows it (where the app shows the game's picture)
    Title(String),  // what the main window's title bar says (the open project, or the app's name)
    Panels(String), // the animation editor's panels and which are showing, for the app's View menu
    PaneOpen(String),  // a panel of the editor gets a window of its own: {id, title, x, y, w, h}, measured from the main window's page
    PaneClose(String), // that panel's window goes
    Peer { from: String, json: String }, // one window's page to others': {to: "main" | "all" | a panel's id, msg}
    PaneDrag { id: String, edge: String }, // a panel's window moved (edge "") or resized from an edge ("e", "sw" ...) by its page, as the system drags a title bar
    CancelClose, // the user chose Cancel in the unsaved-changes close prompt
    Quit, // the page agrees the app can close (it was asked, and nothing unsaved stands in the way)
}

const PACK_PREFIX: &str = "@@pack:";          // @@pack:<json{project}> — build the .fra in-process
/// whether the game the view shows is the editor's own (it is put away, not handed back, when the view goes)
#[cfg(windows)]
static EDITOR_VIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Echo a GUI event to stderr when PEPTIDE_GUI_TRACE=1 (the in-code GUI test harness).
fn gui_trace(tag: &str, msg: &str) {
    if std::env::var("PEPTIDE_GUI_TRACE").map(|v| v == "1").unwrap_or(false) {
        let m: String = msg.chars().take(160).collect();
        eprintln!("[gui-trace] {tag}: {m}");
    }
}
// Screen-router verbs (Home / Setup / Converter / editor). Heavy work
// (conversion, publishing, file dialogs) runs on a worker thread and posts
// results back via Ev::Js — never block the tao event loop.
const PICK_DIR_PREFIX: &str = "@@pick:dir:";       // @@pick:dir:<replyFn>
const PICK_FILE_PREFIX: &str = "@@pick:file:";     // @@pick:file:<replyFn>[:<ext>]
const SETUP_SAVE_PREFIX: &str = "@@setup:save:";   // @@setup:save:<json>
const SETUP_RESET: &str = "@@setup:reset";         // clear config -> reopen first-run wizard
const CONVERT_PREFIX: &str = "@@convert:start:";   // @@convert:start:<json>
const PUBLISH_PREFIX: &str = "@@publish:add:";      // @@publish:add:<json {char, output}>
const STAGE_OPEN: &str = "@@stage:open";           // pick a stage .fraytools + recreate it for the parallax preview
const TRAIL_OPEN: &str = "@@trail:open";           // pick a character .fraytools + read its trails for the trail viewer
const TRAIL_RELOAD_PREFIX: &str = "@@trail:reload:"; // @@trail:reload:<json{project}> — read the open project again
const TRAIL_SAVE_PREFIX: &str = "@@trail:save:";   // @@trail:save:<json{project, batch|file,text|old,new|add, export?}> — write edits (and pack, for an export), then read again
const TRAIL_PLACE_PREFIX: &str = "@@trail:place:"; // @@trail:place:<json{project, paths, at}> — pictures of the library to put on the timeline
const TRAIL_FILE_PREFIX: &str = "@@trail:file:";   // @@trail:file:<json{project, path}> — one file of the library, to show
// a panel of the animation editor in a window of its own is the same page again, showing that panel alone. the pages
// keep each other current themselves; all that is done here is making and closing the windows and passing their
// messages along
const PANE_OPEN_PREFIX: &str = "@@pane:open:";     // @@pane:open:<json{id, title, x, y, w, h}>
const PANE_CLOSE_PREFIX: &str = "@@pane:close:";   // @@pane:close:<id>
const PEER_PREFIX: &str = "@@peer:";               // @@peer:<json{to, msg}> — handed to the page(s) named, as onPeer(from, msg)
const TRAIL_LIVE_PREFIX: &str = "@@trail:live:";    // @@trail:live:<json{id, animation, respawn}> — the running game session plays that animation (after a respawn, for an export)
const GITHUB_PREFIX: &str = "@@github:";          // @@github:<json{op, project?, ...}> — signing in, the project's repository, syncing it (`github.rs`)
const TRAIL_FILEOP_PREFIX: &str = "@@trail:fileop:"; // @@trail:fileop:<json{project, also, op}> — a library file made, renamed, brought in or trashed, then the project read again
const TRAIL_PANELS_PREFIX: &str = "@@trail:panels:"; // @@trail:panels:<json[{id, name, on}]> — what the editor's panels are, for the app's View menu
const TRAIL_ERRORS: &str = "@@trail:errors";      // the script errors the game has reported in this machine's sessions, for the code editor
const TRAIL_AS3_API_PREFIX: &str = "@@trail:as3api:";   // a project native to SSF2: its package's classes, to complete its ActionScript from
const TRAIL_AS3_CHECK_PREFIX: &str = "@@trail:as3check:"; // a frame's ActionScript compiled into its clip, for the problems the compiler finds
const TRAIL_API: &str = "@@trail:api";            // the published scripting api, for the code editor's completion and checks
const TRAIL_EXPORT_PREFIX: &str = "@@trail:export:"; // @@trail:export:<json{project}> — pack the project as it is on disk
const STAGE_LOAD_PREFIX: &str = "@@stage:load:";   // @@stage:load:<project.fraytools> — that project's stage, for the parallax preview
const STAGE_ENGINE_PREFIX: &str = "@@stage:engine:"; // @@stage:engine:<ssf2|fraymakers> — pull that engine's parallax params live

pub fn launch() -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    apply_default_linux_env_vars();
    thread::spawn(register_link_scheme);
    
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let builder = WindowBuilder::new()
        .with_title("Peptide")
        .with_window_icon(app_icon())
        .with_inner_size(LogicalSize::new(940.0, 720.0)).with_min_inner_size(LogicalSize::new(360.0, 400.0));
    let window = builder.build(&event_loop).map_err(|e| io(&e.to_string()))?;
    //   PEPTIDE_STAGE_PREVIEW=<.fraytools>  open that stage in the parallax preview on launch
    //                                       (skips the file picker; handy for testing).
    if let Ok(p) = std::env::var("PEPTIDE_STAGE_PREVIEW") {
        if !p.trim().is_empty() {
            let (px, path) = (event_loop.create_proxy(), std::path::PathBuf::from(p.trim()));
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(3500));
                let _ = px.send_event(Ev::Js("window.showScreen && showScreen('stage')".into()));
                match stage_preview_json(&path) {
                    Ok(json) => { let _ = px.send_event(Ev::Js(format!("window.onStagePreview && onStagePreview({json})"))); }
                    Err(e) => eprintln!("[gui-trace] stage-preview load failed: {e}"),
                }
                // test hook: force the virtual mouse to (x,y) in 0..1 so a screenshot shows a
                // specific camera pan (otherwise the preview tracks the real mouse).
                if let Ok(m) = std::env::var("PEPTIDE_STAGE_PREVIEW_MOUSE") {
                    thread::sleep(Duration::from_millis(400));
                    let mut it = m.split(',');
                    let x: f64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0.5);
                    let y: f64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0.5);
                    let _ = px.send_event(Ev::Js(format!("window.stageSetMouse && stageSetMouse({x},{y})")));
                }
                if std::env::var("PEPTIDE_STAGE_PREVIEW_TARGETS").is_ok() {
                    thread::sleep(Duration::from_millis(450));
                    let _ = px.send_event(Ev::Js("window.stageDemoTargets && stageDemoTargets()".into()));
                }
                if let Ok(e) = std::env::var("PEPTIDE_STAGE_PREVIEW_ENGINE") {
                    thread::sleep(Duration::from_millis(500));
                    let _ = px.send_event(Ev::Js(format!("window.stageSetEngine && stageSetEngine({})", js_str(e.trim()))));
                }
            });
        }
    }

    // the installed injections, for the Injections dialog's list: what each says about itself
    let injections = injections_json();
    // the Injections menu's choice from the last run is this run's launches' list from the start
    let on = crate::injections::chosen();
    crate::injections::choose(&on.join(","));
    // what the page asked to be kept between runs (where its panels are, the projects opened lately): a web view made
    // from a page's text has no storage of its own to keep it in
    let init = format!("window.__PREFS__={};window.__INJECTIONS__={};window.__INJECTIONS_DIR__={};window.__INJECTIONS_ON__={};",
        std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({})),
        injections, js_str(&crate::injections::injections_dir().display().to_string()), serde_json::json!(on));

    let ipc_proxy = event_loop.create_proxy();
    // Read the UI from disk at launch (no compiled-in copy); wry's with_html
    // borrows a &str, so the String must outlive the builder.
    let ui_html = crate::read_asset("peptide_ui.html");
    let pane_html = ui_html.clone();
    let pane_init = init.clone();
    // PEPTIDE_GUI_EVAL=<file.js>: that script runs in the main window's page once it has loaded, so a run from a
    // terminal can drive the page (it reports back with ipc `@@log:<text>`, printed here)
    let init = match std::env::var("PEPTIDE_GUI_EVAL").ok().and_then(|f| std::fs::read_to_string(f).ok()) {
        Some(js) => format!("{init};window.addEventListener('load', function(){{ {js}\n }});"),
        None => init,
    };
    let pane_proxy = event_loop.create_proxy();
    let mut panes: std::collections::HashMap<String, (tao::window::Window, wry::WebView)> = std::collections::HashMap::new();
    let mut close_asked = false;

    // (macOS: the page is see-through over the window's own colour, so the game's picture can lie under its stage)
    #[cfg(target_os = "macos")]
    crate::game_view::backdrop(&window, (38.0 / 255.0, 38.0 / 255.0, 36.0 / 255.0));
    // files dragged in from the desktop: the page is told what and where they landed (it brings them into the library, and
    // onto the timeline when that is where they fell); the webview itself does nothing with them
    let drop_proxy = event_loop.create_proxy();
    let lens_proxy = event_loop.create_proxy();
    let webview_builder = WebViewBuilder::new()
        .with_drag_drop_handler(move |e| {
            let js = match e {
                wry::DragDropEvent::Enter { position, .. } | wry::DragDropEvent::Over { position } => format!("window.onFilesOver && onFilesOver({}, {})", position.0, position.1),
                wry::DragDropEvent::Drop { paths, position } => format!("window.onFilesDropped && onFilesDropped({}, {}, {})",
                    serde_json::json!(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()), position.0, position.1),
                wry::DragDropEvent::Leave => "window.onFilesOver && onFilesOver(null)".to_string(),
                _ => return true,
            };
            let _ = drop_proxy.send_event(Ev::Js(js));
            true
        })
        // (the glass lens's pictures of the page: see lens.rs)
        .with_asynchronous_custom_protocol("peptidelens".into(), |_id, req, responder| { responder.respond(crate::lens::serve(&format!("{}{}", req.uri().host().unwrap_or(""), req.uri().path()))); })
        .with_transparent(cfg!(target_os = "macos"))
        // (the page drives a game and shows its picture: it is not to be slowed when its window is covered)
        .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
        .with_html(&ui_html)
        .with_initialization_script(&init)
        .with_bounds(Rect {
          position: LogicalPosition::new(0, 0).into(),
          size: LogicalSize::new(940, 720).into(),
        })
        .with_ipc_handler(move |req: Request<String>| {
            let body = req.body().to_string();
            gui_trace("ipc", &body);
            let b = body.as_str();
            if let Some(v) = b.strip_prefix("@@opt:injections:") {
                // the Injections menu's choice, sent before each launch: done here, on the message
                // thread, so the patcher the launch spawns next finds its settings in place.
                // the built-in ones are settings that patcher reads; the rest are PEPTIDE_INJECTIONS
                crate::injections::choose(v);
            } else if let Some(json) = b.strip_prefix(TRAIL_LIVE_PREFIX) {
                let json = json.to_string();
                let px = ipc_proxy.clone();
                thread::spawn(move || trail_live_gui_or_session(&json, px));
            } else if b.starts_with("@@") {
                handle_screen_verb(b, &ipc_proxy);
            }
        });
    
    #[cfg(not(target_os = "linux"))]
    let webview = webview_builder
        .build(&window)
        .map_err(|e| io(&e.to_string()))?;

    #[cfg(target_os = "linux")]
    let webview = {
        use gtk::traits::WidgetExt;
        // Note that for linux targets we need to initialize gtk before building the webview
        gtk::init().map_err(|e| io(&e.to_string()))?;
        // Likewise for display we have to build using an instance of gtk::Box, here we use the default
        if let Some(vbox) = window.default_vbox() {
            vbox.show_all();
            webview_builder
                .build_gtk(vbox)
                .map_err(|e| io(&e.to_string()))?
        } else {
            use gtk::traits::ContainerExt;
            // We create our own vbox instance if the default vbox isn't present
            let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
            window.gtk_window().add(&vbox);
            vbox.show_all();
            webview_builder
                .build_gtk(&vbox)
                .map_err(|e| io(&e.to_string()))?
        }
    };




    // the menu bar (macOS): a panel chosen in its View menu is the page's to show or hide
    #[cfg(target_os = "macos")]
    {
        let menu_proxy = event_loop.create_proxy();
        crate::app_menu::install(move |id| {
            if std::env::var("PEPTIDE_MENU_CHECK").ok().as_deref() == Some("1") { eprintln!("menu check: chose {id}"); }
            let _ = menu_proxy.send_event(Ev::Js(format!("window.dkMenu && dkMenu({})", js_str(&id))));
        });
        crate::app_menu::check();
    }
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    let game_proxy = event_loop.create_proxy();
    event_loop.run(move |event, _t, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                // Route the page to Setup or Home based on the persisted config.
                let _ = webview.evaluate_script(&format!(
                    "window.bootRoute && bootRoute({})", config_json()));
            }
            // the system handed over a link while Peptide is running (macOS does this for a
            // link that started it, too)
            Event::Opened { urls } => {
                for id in urls.iter().filter_map(|url| install_asked_by(url.as_str())) {
                    eprintln!("peptide: a link asks to install {id}");
                    *LINK_ASKED.lock().unwrap() = Some(id.clone());
                    let _ = webview.evaluate_script(&install_link_js(&id));
                    window.set_focus();
                }
            }
            Event::UserEvent(Ev::LensGame) => { if let Some(js) = crate::lens::game_shot() { let _ = webview.evaluate_script(&js); } }
            Event::UserEvent(Ev::LensSnap) => {
                let px = lens_proxy.clone();
                crate::lens::snap(&webview, move |js| { let _ = px.send_event(Ev::Js(js)); });
            }
            Event::UserEvent(Ev::Js(js)) => {
                if js.contains("Failed") || js.contains("Error") {
                    gui_trace("Ev::Js", &js);
                }
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(Ev::PaneOpen(json)) => {
                let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
                let Some(id) = req["id"].as_str().map(str::to_string) else { return };
                if let Some((w, _)) = panes.get(&id) { w.set_focus(); return; }
                let scale = window.scale_factor();
                let origin = window.inner_position().map(|p| p.to_logical::<f64>(scale)).unwrap_or(LogicalPosition::new(80.0, 80.0));
                let num = |k: &str, d: f64| req[k].as_f64().unwrap_or(d);
                let built = tao::window::WindowBuilder::new()
                    .with_title(format!("{} - Peptide", req["title"].as_str().unwrap_or("Panel")))
                    .with_window_icon(app_icon())
                    .with_inner_size(LogicalSize::new(num("w", 520.0).max(240.0), num("h", 420.0).max(160.0)))
                    .with_position(LogicalPosition::new(origin.x + num("x", 80.0), origin.y + num("y", 80.0)))
                    // (no frame of the system's: the page draws the panel's own shape, and its name bar drags the window)
                    .with_decorations(false)
                    .with_transparent(true)
                    .build(_t);
                let pane_window = match built { Ok(w) => w, Err(e) => { eprintln!("peptide: no window for the {id} panel: {e}"); return; } };
                let (from, px) = (id.clone(), pane_proxy.clone());
                let builder = WebViewBuilder::new()
                    .with_transparent(true)
                    .with_html(&pane_html)
                    .with_initialization_script(format!("{pane_init};window.__PANE__={};", js_str(&id)))
                    .with_ipc_handler(move |req: Request<String>| {
                        // a panel's page only ever talks to the other pages: what it wants of the app goes through the main one
                        let body = req.body();
                        gui_trace(&format!("ipc from the {from} panel"), body);
                        if let Some(text) = body.strip_prefix("@@log:") { eprintln!("[page:{from}] {text}"); }
                        if let Some(json) = body.strip_prefix(PEER_PREFIX) { let _ = px.send_event(Ev::Peer { from: from.clone(), json: json.to_string() }); }
                        if let Some(edge) = body.strip_prefix("@@pane:drag:") { let _ = px.send_event(Ev::PaneDrag { id: from.clone(), edge: edge.to_string() }); }
                    });
                #[cfg(not(target_os = "linux"))]
                let made = builder.build(&pane_window);
                #[cfg(target_os = "linux")]
                let made = {
                    use gtk::traits::{ContainerExt, WidgetExt};
                    use tao::platform::unix::WindowExtUnix;
                    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
                    pane_window.gtk_window().add(&vbox);
                    vbox.show_all();
                    builder.build_gtk(&vbox)
                };
                match made { Ok(view) => { panes.insert(id, (pane_window, view)); } Err(e) => eprintln!("peptide: no page for the {id} panel: {e}") }
            }
            Event::UserEvent(Ev::PaneClose(id)) => { panes.remove(&id); }
            Event::UserEvent(Ev::PaneDrag { id, edge }) => {
                if let Some((w, _)) = panes.get(&id) {
                    use tao::window::ResizeDirection as D;
                    let dir = match edge.as_str() { "e" => Some(D::East), "w" => Some(D::West), "s" => Some(D::South), "n" => Some(D::North), "se" => Some(D::SouthEast), "sw" => Some(D::SouthWest), "ne" => Some(D::NorthEast), "nw" => Some(D::NorthWest), _ => None };
                    let _ = match dir { Some(d) => w.drag_resize_window(d), None => w.drag_window() };
                }
            }
            Event::UserEvent(Ev::Peer { from, json }) => {
                let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
                let to = req["to"].as_str().unwrap_or("");
                let js = format!("window.onPeer && onPeer({}, {})", js_str(&from), req["msg"]);
                if (to == "main" || to == "all") && from != "main" { let _ = webview.evaluate_script(&js); }
                for (id, (_, view)) in panes.iter() { if (to == "all" || to == id) && *id != from { let _ = view.evaluate_script(&js); } }
            }
            // a panel's own window: closing it puts the panel back in the main window; where it is dragged to is the main
            // page's to know, so a panel let go of over a place it can dock snaps in there
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id != window.id() => {
                if let Some(id) = panes.iter().find(|(_, (w, _))| w.id() == window_id).map(|(id, _)| id.clone()) {
                    panes.remove(&id);
                    let _ = webview.evaluate_script(&format!("window.onPaneClosed && onPaneClosed({})", js_str(&id)));
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::Resized(size), .. } if window_id != window.id() => {
                if let Some((id, (w, _))) = panes.iter().find(|(_, (w, _))| w.id() == window_id) {
                    let size = size.to_logical::<f64>(w.scale_factor());
                    let _ = webview.evaluate_script(&format!("window.onPaneSized && onPaneSized({}, {}, {})", js_str(id), size.width, size.height));
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::Moved(at), .. } if window_id != window.id() => {
                if let Some((id, (w, _))) = panes.iter().find(|(_, (w, _))| w.id() == window_id) {
                    let scale = window.scale_factor();
                    let (here, main) = (at.to_logical::<f64>(w.scale_factor()), window.inner_position().map(|p| p.to_logical::<f64>(scale)).unwrap_or(LogicalPosition::new(0.0, 0.0)));
                    let _ = webview.evaluate_script(&format!("window.onPaneMoved && onPaneMoved({}, {}, {})", js_str(id), here.x - main.x, here.y - main.y));
                }
            }
            Event::UserEvent(Ev::Title(title)) => window.set_title(&title),
            #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
            Event::UserEvent(Ev::GameView(json)) => {
                match serde_json::from_str::<serde_json::Value>(&json).ok().filter(|v| v.is_object()) {
                    Some(r) => {
                        let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
                        // (which game: the editor's own for its stage, else the one started for testing)
                        #[cfg(target_os = "macos")]
                        crate::game_view::set_source(r["source"].as_str().and_then(crate::trail_engine::tap_of).unwrap_or_else(crate::game_view::info_path));
                        #[cfg(windows)]
                        EDITOR_VIEW.store(r["source"].is_string(), Ordering::SeqCst);
                        crate::game_view::awake(true);
                        let live = crate::game_view::place(&window, n("x"), n("y"), n("w"), n("h"), r["whole"] == true);
                        // (the editor's own game not up yet: its window is taken the moment it is shown)
                        #[cfg(windows)]
                        if !live && r["source"].is_string() { crate::game_view::wait_for_game(&window); }
                        if std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some() { eprintln!("game view: placed at {json}, showing a frame: {live}"); }
                        // (and behind it, filling the whole stage, the same picture blurred for the glass over it)
                        let around = &r["around"];
                        let g = |k: &str| around[k].as_f64().unwrap_or(0.0);
                        crate::game_view::surround(&window, around.is_object().then(|| (g("x"), g("y"), g("w"), g("h"))));
                        let px = game_proxy.clone();
                        crate::game_view::watch(move || { let _ = px.send_event(Ev::GameFrame); });
                        // (something of the page over the game: on Windows and Linux its window steps out from over the page and is shown as captured)
                        #[cfg(any(windows, target_os = "linux"))]
                        crate::game_view::cover(&window, r["cover"] == true);
                        let _ = webview.evaluate_script(&format!("window.onGameView && onGameView({live})"));
                    }
                    None => {
                        if std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some() { eprintln!("game view: taken away ({json})"); }
                        crate::game_view::awake(false);
                        // (the editor's own game is put away, to be shown again; any other goes back to being a window of its own)
                        #[cfg(windows)]
                        if EDITOR_VIEW.load(Ordering::SeqCst) { crate::game_view::stow(); } else { crate::game_view::hide(); }
                        #[cfg(not(windows))]
                        crate::game_view::hide();
                    }
                }
            }
            #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
            Event::UserEvent(Ev::GameFrame) => {
                crate::game_view::frame();
                // (glass over the game bends the frame just shown)
                if let Some(js) = crate::lens::game_shot() { let _ = webview.evaluate_script(&js); }
                #[cfg(any(windows, target_os = "linux"))]
                if let Some(js) = crate::lens::cover_shot() { let _ = webview.evaluate_script(&js); }
            }
            #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
            // (no picture of the game is shown in the app here: where it goes is said and let be)
            Event::UserEvent(Ev::GameView(at)) => { let _ = at; }
            Event::UserEvent(Ev::Panels(json)) => {
                #[cfg(target_os = "macos")]
                crate::app_menu::set_panels(&json);
                #[cfg(not(target_os = "macos"))]
                let _ = json;
            }
            Event::UserEvent(Ev::CancelClose) => {
                close_asked = false;
            }
            // closing the app: the page is asked first, so changes not yet saved can be saved or dropped by choice. it
            // answers with `@@app:quit`. asked a second time the app closes whatever the page says, so a page that has
            // stopped answering cannot hold the window open
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id == window.id() && !close_asked => {
                close_asked = true;
                let _ = webview.evaluate_script("if (window.onAppClose) { onAppClose(); } else { window.ipc.postMessage('@@app:quit'); }");
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id == window.id() => {
                // (a game window taken into this one goes back to the game before this one closes)
                #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                crate::game_view::hide();
                crate::trail_engine::live_pause(false);
                crate::trail_engine::live_stop();
                // (a game left running here would be a window on the desktop)
                #[cfg(windows)]
                crate::trail_engine::end_games();
                panes.clear();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Ev::Quit) => {
                // (a game window taken into this one goes back to the game before this one closes)
                #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                crate::game_view::hide();
                crate::trail_engine::live_pause(false);
                crate::trail_engine::live_stop();
                // (a game left running here would be a window on the desktop)
                #[cfg(windows)]
                crate::trail_engine::end_games();
                panes.clear();
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}


mod about;
mod boot;
mod ipc;
mod preview;

use boot::*;
use ipc::*;
use preview::*;
pub use ipc::{open_link_at_start, LINK_SCHEME};

/// Minimal standard-alphabet base64 (no external dep) — for the icon data: URL.
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b0 = ch[0] as u32;
        let b1 = *ch.get(1).unwrap_or(&0) as u32;
        let b2 = *ch.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if ch.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if ch.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Encode an arbitrary string as a safe JavaScript string literal.
fn js_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The window's icon (the taskbar and the title bar on Windows and Linux; macOS takes the
/// bundle's). made with the rest of the icons by tools/make-icons.sh.
fn app_icon() -> Option<tao::window::Icon> {
    let img = image::load_from_memory(include_bytes!("../../assets/icon/peptide-256.png")).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    tao::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

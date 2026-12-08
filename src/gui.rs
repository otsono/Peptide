//! gui — the graphical chat console (the default `peptide` mode): a native window using
//! the system webview (wry) — WKWebView on macOS, WebView2/Edge on Windows, WebKitGTK on
//! Linux. The whole UI is HTML/CSS/JS (src/peptide_ui.html, Claude dark theme); this file
//! is the glue: boot the engine, stream replies into the page, send the page's commands to
//! the socket, and drive the staged reconnect/boot flow when the connection is lost.

use std::io::{BufReader, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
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

use crate::debug_target::DebugTarget; // feature surface: match_status / char_icon
use crate::interpreter::{split_commands, translate, Translated};

/// Events pushed into the loop from worker threads, forwarded to the page.
enum Ev {
    Line(String), // an engine reply line -> onLine(...)
    Js(String),   // arbitrary JS to evaluate (status, modal, reconnect/boot callbacks)
    Overlay(bool),// engage/disengage overlay (float-on-top) — fired when a session connects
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
    Quit, // the page agrees the app can close (it was asked, and nothing unsaved stands in the way)
}

type SharedWriter = Arc<Mutex<Option<TcpStream>>>;
type SharedCleanup = Arc<Mutex<Option<crate::ui::Cleanup>>>;
type SharedConn = Arc<Mutex<(u16, String)>>; // the live session's port + auth token

// IPC control messages (everything else is a user command -> translate).
const RECONNECT: &str = "@@reconnect";     // TCP back into the current session
const BOOT_QUICK: &str = "@@boot:quick";   // launch a fresh engine, auto-spawn for testing
const BOOT_MATCH: &str = "@@boot:match:";  // the launch screen's match: {p1,p2,a1,a2,stage,remember}
const BOOT_REGULAR: &str = "@@boot:regular"; // launch a fresh engine, no auto-spawn
const BOOT_SSF2: &str = "@@boot:ssf2";     // launch the patched SSF2 app + drive the same console
const BOOT_SSF2_QUICK: &str = "@@boot:ssf2quick"; // ...straight into a match with SSF2's default fighter
const PACK_PREFIX: &str = "@@pack:";          // @@pack:<json{project}> — build the .fra in-process
// the script interpreter an injection's Peptide-side script runs in (src/peptide_side)
const SIDE_INTERPRETER: &str = include_str!("peptide_side/peptide_side.js");
// what that script starts with: `Peptide` and the names beside it
const SIDE_FRAME: &str = include_str!("peptide_side/frame.js");
const DISCONNECT: &str = "@@disconnect";   // tear down the current engine (status-button menu)

/// Which engine the live console is attached to. The whole console — commands,
/// the matchStatus poll, replies — routes by this so "Launch Peptide" drives
/// Fraymakers OR SSF2 through the identical UI. 0 = Fraymakers, 1 = SSF2.
static GUI_ENGINE: AtomicU8 = AtomicU8::new(0);

fn engine_is_ssf2() -> bool { GUI_ENGINE.load(Ordering::Relaxed) == 1 }

/// Echo a GUI event to stderr when PEPTIDE_GUI_TRACE=1 (the in-code GUI test harness).
fn gui_trace(tag: &str, msg: &str) {
    if std::env::var("PEPTIDE_GUI_TRACE").map(|v| v == "1").unwrap_or(false) {
        let m: String = msg.chars().take(160).collect();
        eprintln!("[gui-trace] {tag}: {m}");
    }
}

// ── Standalone transparent overlay (the separate debugger HUD floated over the game) ──
// The GUI feeds it the same way the CLI session does: tee the engine stream to a log the
// overlay tails. A separate process/window, so it never touches THIS Peptide window.
/// The overlay this window started, the log it reads, and the game it was told to follow.
struct Overlay {
    log: Option<std::fs::File>,
    child: Option<crate::overlay::OverlayGuard>,
    owners: &'static str,
}
static OVERLAY: Mutex<Overlay> = Mutex::new(Overlay { log: None, child: None, owners: "" });
const SHOW_OVERLAY: &str = "@@overlay:show"; // bring the overlay back after it was closed

fn overlay_log_path() -> std::path::PathBuf {
    crate::engine_link::default_session_dir().join("gui-out.log")
}

/// The window owner names of the game the console is attached to: the overlay follows those.
fn overlay_owners() -> &'static str {
    if engine_is_ssf2() { "ssf2" } else { "fraymakers,hl" }
}

/// Mirror one engine line into the overlay's tail log (no-op until an overlay was started).
fn tee_overlay(raw: &str) {
    if let Ok(mut o) = OVERLAY.lock() {
        if let Some(f) = o.log.as_mut() {
            use std::io::Write;
            let _ = writeln!(f, "{raw}");
        }
    }
}

/// Put the overlay over the game the console is attached to, unless one is already there. It is
/// started again when it was closed, and replaced when it follows the other engine's game.
/// `fresh`: a session has just connected, so a new overlay starts from an empty log; without it
/// a reopened overlay reads the session's log from the top and shows what the closed one did.
/// It watchdogs our pid and exits when we do. Opt out with PEPTIDE_OVERLAY=0.
fn show_overlay(fresh: bool) {
    let owners = overlay_owners();
    let old = {
        let Ok(mut o) = OVERLAY.lock() else { return };
        if o.owners == owners && o.child.as_mut().is_some_and(|c| c.running()) {
            return;
        }
        o.child.take()
    };
    drop(old); // closes it, which can take a moment: not while the log is held
    let path = overlay_log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(mut o) = OVERLAY.lock() else { return };
    if fresh || o.log.is_none() {
        let _ = std::fs::write(&path, "");
    }
    if o.log.is_none() {
        // appended to, as the lines SSF2 pushes are: the two writers never overwrite each other
        o.log = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok();
    }
    // SSF2's state changes and script errors arrive unasked, and are written here as they do
    crate::ssf2_link::set_push_log(path.clone());
    o.owners = owners;
    o.child = crate::overlay::spawn_for_session(&path, &[], owners);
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
const PROJECTS_LIST: &str = "@@projects:list";      // enumerate .fraytools projects (launch modal)
const LAUNCH_CONTENT: &str = "@@launch:content";    // installed custom stages + assists (launch modal)
const STAGE_OPEN: &str = "@@stage:open";           // pick a stage .fraytools + recreate it for the parallax preview
const TRAIL_OPEN: &str = "@@trail:open";           // pick a character .fraytools + read its trails for the trail viewer
const TRAIL_RELOAD_PREFIX: &str = "@@trail:reload:"; // @@trail:reload:<json{project}> — read the open project again
const TRAIL_ENGINE_STOP: &str = "@@trail:engine:stop"; // end the game kept for the trail viewer's renders
const TRAIL_ENGINE_PREFIX: &str = "@@trail:engine:"; // @@trail:engine:<json{project, entry, first, last}> — the game draws that trail's move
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
    register_link_scheme();
    
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    // Overlay mode (peptide todo #8): with $PEPTIDE_OVERLAY=1 the console floats ON TOP of the
    // running game — always-on-top, compact, parked in the top-right corner — so you can drive
    // tests while watching the match. Toggle on/off live with the in-window shortcut (see the
    // KeyboardInput handler below). Default (unset) is the normal full-size window.
    let overlay = std::env::var("PEPTIDE_OVERLAY").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false);
    let mut builder = WindowBuilder::new()
        .with_title("Peptide")
        .with_window_icon(app_icon())
        .with_always_on_top(overlay)
        .with_min_inner_size(LogicalSize::new(360.0, 280.0));
    builder = if overlay {
        builder.with_inner_size(LogicalSize::new(440.0, 560.0))
    } else {
        builder.with_inner_size(LogicalSize::new(940.0, 720.0)).with_min_inner_size(LogicalSize::new(360.0, 400.0))
    };
    let window = builder.build(&event_loop).map_err(|e| io(&e.to_string()))?;
    // overlay starts parked top-right of the primary monitor.
    if overlay {
        if let Some(mon) = window.current_monitor() {
            let sz = mon.size().to_logical::<f64>(window.scale_factor());
            window.set_outer_position(LogicalPosition::new((sz.width - 440.0 - 24.0).max(0.0), 24.0));
        }
    }
    let mut overlay_on = overlay; // live-toggle state for the always-on-top shortcut

    // No eager engine boot: the window opens to Setup (first run) or Home, and the
    // engine is launched lazily only when the user picks "Launch Peptide". The
    // shared engine handles start empty and are filled by boot_new/reconnect.
    let writer: SharedWriter = Arc::new(Mutex::new(None));
    let cleanup: SharedCleanup = Arc::new(Mutex::new(None));
    let conn: SharedConn = Arc::new(Mutex::new((0, String::new())));

    // matchStatus feed: poll the engine ~5×/s while connected. The reply (E:MATCHSTATUS:…)
    // is routed to the status widgets by spawn_reader, NOT the chat. Host-driven so the
    // engine needs no per-frame bytecode (commands.hsx::matchStatus does the gathering).
    {
        let poll_writer = writer.clone();
        let poll_cleanup = cleanup.clone();
        let poll_proxy = event_loop.create_proxy();
        thread::spawn(move || {
            // PEPTIDE_NO_POLL=1 disables the matchStatus/PING poll (isolation: does the
            // per-200ms `e matchStatus()` write hang the engine's frame loop on match start?).
            let no_poll = std::env::var("PEPTIDE_NO_POLL").map(|v| v == "1").unwrap_or(false);
            let mut ssf2_misses = 0u32; // consecutive PING failures → SSF2 has gone away
            loop {
            thread::sleep(Duration::from_millis(200));
            if no_poll { continue; }
            if engine_is_ssf2() {
                // SSF2: first a cheap PING — this is BOTH the liveness check (so we
                // notice when SSF2 is closed/crashes; there's no socket EOF like
                // Fraymakers) and the gate for the heavier matchStatus read.
                let alive = crate::ssf2_link::request("PING", Duration::from_millis(700))
                    .map(|r| r == "pong").unwrap_or(false);
                if !alive {
                    ssf2_misses += 1;
                    if ssf2_misses >= 5 {
                        // SSF2 stopped answering — treat it as gone: tear down + tell
                        // the page (no auto-reconnect; SSF2 has no reconnect path).
                        ssf2_misses = 0;
                        tee_overlay("[engine stream ended]"); // its overlay goes with it
                        GUI_ENGINE.store(0, Ordering::Relaxed);
                        if let Some(mut c) = poll_cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }
                        let _ = poll_proxy.send_event(Ev::Js(
                            "window.onSsf2Closed && onSsf2Closed()".into()));
                    }
                    continue;
                }
                ssf2_misses = 0;
                // pull the matchStatus feed through the SAME trait surface
                // (DebugTarget::match_status) and route it to the widget. Whenever a
                // match exists — however it was started — the widget populates.
                let mut target = crate::ssf2_target::Ssf2Target::new();
                if let Ok(Some(line)) = target.match_status() {
                    route_ssf2_line(&line, &poll_proxy);
                }
                // and what this launch's injections told Peptide, when one has a panel for it
                if injections_listen() {
                    if let Ok(line) = target.eval("toldFeed()") {
                        route_ssf2_line(&line, &poll_proxy);
                    }
                }
            } else if let Ok(mut g) = poll_writer.lock() {
                // Fraymakers: poll over the live socket (engine runs commands.hsx::matchStatus).
                if let Some(s) = g.as_mut() {
                    if s.write_all(b"e matchStatus()\n").and_then(|_| s.flush()).is_err() {
                        // socket dropped — leave it; boot_new/reconnect installs a fresh one
                    }
                    // and what this launch's injections told Peptide, when one has a panel for it
                    if injections_listen() {
                        let _ = s.write_all(b"e toldFeed()\n").and_then(|_| s.flush());
                    }
                }
            }
            }
        });
    }

    // Test harness: drive the GUI from code so boot bugs are reproducible headlessly.
    //   PEPTIDE_GUI_AUTOBOOT=<verb>   fire one boot IPC after the page loads. <verb> is the
    //                                 part after "@@boot:", e.g. "quick:mario", "regular",
    //                                 "ssf2:mario". Equivalent to clicking that boot button.
    //   PEPTIDE_GUI_TRACE=1           echo every IPC message + page-bound Ev::Js to stderr,
    //                                 so a run can be captured + read back (with screenshots).
    if let Ok(verb) = std::env::var("PEPTIDE_GUI_AUTOBOOT") {
        if !verb.trim().is_empty() {
            let px = event_loop.create_proxy();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(3500)); // let the page boot-route + render
                let msg = format!("@@boot:{}", verb.trim());
                eprintln!("[gui-trace] AUTOBOOT -> {msg}");
                let _ = px.send_event(Ev::Js(format!(
                    "window.ipc && window.ipc.postMessage({})", js_str(&msg))));
            });
        }
    }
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

    let char_name = crate::config::Config::load().char_name();
    // the installed injections, for the launch dialog's list: what each says about itself
    let injections = injections_json();
    // the Injections menu's choice from the last run is this run's launches' list from the start
    let on = crate::injections::chosen();
    crate::injections::choose(&on.join(","));
    // what the page asked to be kept between runs (where its panels are, the projects opened lately): a web view made
    // from a page's text has no storage of its own to keep it in
    let init = format!("window.__PREFS__={};window.__CHAR__={};window.__INJECTIONS__={};window.__INJECTIONS_DIR__={};window.__INJECTIONS_ON__={};window.__SIDE_INTERPRETER__={};window.__SIDE_FRAME__={};",
        std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({})),
        js_str(&char_name), injections, js_str(&crate::injections::injections_dir().display().to_string()), serde_json::json!(on),
        serde_json::json!(SIDE_INTERPRETER), serde_json::json!(SIDE_FRAME));

    let ipc_writer = writer.clone();
    let ipc_cleanup = cleanup.clone();
    let ipc_conn = conn.clone();
    let ipc_proxy = event_loop.create_proxy();
    let ipc_char = char_name.clone();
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
        .with_transparent(cfg!(target_os = "macos") && !overlay)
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
            let (w, cl, cn, px, ch) = (ipc_writer.clone(), ipc_cleanup.clone(), ipc_conn.clone(),
                                       ipc_proxy.clone(), ipc_char.clone());
            let b = body.as_str();
            if b == RECONNECT {
                thread::spawn(move || reconnect_existing(w, cn, px, ch));
            } else if let Some(json) = b.strip_prefix(BOOT_MATCH) {
                let json = json.to_string();
                thread::spawn(move || boot_match(&json, w, cl, cn, px));
            } else if b.starts_with(BOOT_QUICK) {
                // @@boot:quick[:<char>] — the trailing char (the picked project) is
                // baked as the launch default; absent -> fall back to the config char.
                let chosen = boot_char(b, BOOT_QUICK).unwrap_or(ch);
                thread::spawn(move || boot_new(w, cl, cn, px, chosen, true));
            } else if b.starts_with(BOOT_REGULAR) {
                let chosen = boot_char(b, BOOT_REGULAR).unwrap_or(ch);
                thread::spawn(move || boot_new(w, cl, cn, px, chosen, false));
            } else if b == BOOT_SSF2_QUICK {
                // a match with nothing picked: SSF2's own default fighter, the launch the
                // command line makes for `peptide ssf2 session`
                let chosen = Some(crate::config::Config::load().ssf2_char());
                thread::spawn(move || boot_ssf2(cl, px, chosen));
            } else if b.starts_with(BOOT_SSF2) {
                // @@boot:ssf2[:<char>] — patch + launch SSF2 and attach the console to it.
                // With a character: fast-boot (auto-spawn it). Without: a normal boot to
                // the SSF2 menu (no spawn) — the user drives it from the console.
                let chosen = boot_char(b, BOOT_SSF2);
                thread::spawn(move || boot_ssf2(cl, px, chosen));
            } else if b == SHOW_OVERLAY {
                thread::spawn(|| show_overlay(false));
            } else if b == DISCONNECT {
                thread::spawn(move || disconnect_engine(w, cl, px));
            } else if let Some(slot) = b.strip_prefix("@@icon:") {
                // A character's stock icon for match slot <slot>, via the SAME feature
                // surface (DebugTarget::char_icon). Fraymakers rips the icon over its
                // socket; SSF2 reports no icon (capability gap) so the widget keeps its
                // glyph. Only the transport differs — the feature is one trait method.
                if let Ok(n) = slot.trim().parse::<u32>() {
                    if engine_is_ssf2() {
                        let mut target = crate::ssf2_target::Ssf2Target::new();
                        if let Ok(Some(line)) = target.char_icon(n) { route_ssf2_line(&line, &ipc_proxy); }
                    } else {
                        handle_command(&format!("e iconFeed({n})"), &ipc_writer, &ipc_proxy);
                    }
                }
            } else if let Some(rest) = b.strip_prefix("@@injections:run:") {
                // an injection's Peptide-side code running script in the game: `<n>:<script>`.
                // it goes down the connection Peptide already holds, as a typed line would, and
                // the answer comes back tagged with the request's number
                if let Some((request, script)) = rest.split_once(':') {
                    let one_line = script.replace(['\n', '\r'], " ");
                    let line = format!("e \"{}{request}|\" + ({one_line})", crate::interpreter::RAN_TAG);
                    handle_command(&line, &ipc_writer, &ipc_proxy);
                }
            } else if let Some(v) = b.strip_prefix("@@opt:injections:") {
                // the Injections menu's choice, sent before each launch: done here, on the message
                // thread, so the patcher the launch spawns next finds its settings in place.
                // the built-in ones are settings that patcher reads; the rest are PEPTIDE_INJECTIONS
                crate::injections::choose(v);
                // the panels the chosen injections add, for the debugger screen
                let _ = ipc_proxy.send_event(Ev::Js(format!("window.onInjectionPanels && onInjectionPanels({})", panels_json())));
                // and the code they run in the app
                let _ = ipc_proxy.send_event(Ev::Js(format!("window.onInjectionScripts && onInjectionScripts({})", peptide_scripts_json())));
            } else if let Some(path) = b.strip_prefix("@@batch:run:") {
                queue_job(Job::Script(path.to_string()), &w, &px);
            } else if b == "@@batch:stop" {
                BATCH_STOP.store(true, Ordering::SeqCst);
            } else if b.starts_with("@@") {
                handle_screen_verb(b, &ipc_proxy);
            } else {
                handle_command(&body, &ipc_writer, &ipc_proxy);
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
            Event::UserEvent(Ev::Line(line)) => {
                let _ = webview.evaluate_script(&format!("window.onLine && onLine({})", js_str(&line)));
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
                if js.contains("onReconnected") || js.contains("Failed") || js.contains("crash")
                    || js.contains("onPatchProgress") || js.contains("SSF2") {
                    gui_trace("Ev::Js", &js);
                }
                let _ = webview.evaluate_script(&js);
            }
            // A session connected: put the standalone transparent debugger overlay over
            // the game (a separate process/window — does NOT touch this Peptide window).
            // Once per connection; the overlay watchdogs our pid and self-exits when we do.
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
                        crate::game_view::awake(true);
                        let live = crate::game_view::place(&window, n("x"), n("y"), n("w"), n("h"), r["whole"] == true);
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
            Event::UserEvent(Ev::Overlay(true)) => {
                // off this thread: replacing one that follows the other game waits for it to close
                thread::spawn(|| show_overlay(true));
            }
            // F8 toggles overlay (always-on-top) live, so you can pop the console on top of the
            // game and drop it back without relaunching (peptide todo #8).
            Event::WindowEvent { event: WindowEvent::KeyboardInput { event: ref key_ev, .. }, .. }
                if key_ev.state == tao::event::ElementState::Pressed
                    && key_ev.physical_key == tao::keyboard::KeyCode::F8 =>
            {
                overlay_on = !overlay_on;
                window.set_always_on_top(overlay_on);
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
                panes.clear();
                if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) {
                    c.dispose();
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Ev::Quit) => {
                // (a game window taken into this one goes back to the game before this one closes)
                #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                crate::game_view::hide();
                crate::trail_engine::live_pause(false);
                panes.clear();
                if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) {
                    c.dispose();
                }
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

fn io(msg: &str) -> std::io::Error {
    std::io::Error::other(msg.to_string())
}

/// Parse the optional `:<char>` suffix off a boot verb (`@@boot:quick:mario` ->
/// `Some("mario")`, `@@boot:quick` -> `None`).
fn boot_char(verb: &str, prefix: &str) -> Option<String> {
    verb.strip_prefix(prefix)
        .and_then(|r| r.strip_prefix(':'))
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// A small JSON blob describing the current config + setup state, passed to the
/// page's `bootRoute` so it can open the Setup wizard (first run / incomplete) or
/// Home. Carries autodetect results so the wizard can pre-fill + badge the paths.
fn config_json() -> String {
    let cfg = crate::config::Config::load();
    let s = |v: &str| js_str(v);
    let frayroot = cfg.fraymakers_root().map(|p| p.display().to_string()).unwrap_or_default();
    // Autodetect for the wizard: did we find each game on disk?
    let fraymakers_detected = crate::platform::fraymakers_root().is_some();
    // SSF2 — the second engine "Launch Peptide" can drive. Pre-fill with the
    // configured path, else the autodetected install; flag whether one was found
    // so the wizard can show a "detected" badge like Fraymakers'.
    let ssf2_detected = crate::platform::detected_ssf2_path().is_some();
    let ssf2_val = if !cfg.ssf2_app.is_empty() {
        cfg.ssf2_app.clone()
    } else {
        crate::platform::detected_ssf2_path().map(|p| p.display().to_string()).unwrap_or_default()
    };
    // SSF2 is usable for Launch if the resolved path exists on disk.
    let ssf2_ready = cfg.ssf2_app().map(|p| p.exists()).unwrap_or(false);
    format!(
        "{{\"configured\":{},\"setupComplete\":{},\"currentChar\":{},\"stage\":{},\"assist\":{},\
          \"fraymakersRoot\":{},\
          \"fraymakersDetected\":{},\
          \"ssf2App\":{},\"ssf2Detected\":{},\"ssf2Ready\":{},\
          \"outputDir\":{},\"miscSsf\":{}}}",
        cfg.configured,
        cfg.setup_complete(),
        s(&cfg.char_name()),
        s(&cfg.stage()),
        s(&cfg.assist()),
        s(&frayroot),
        fraymakers_detected,
        s(&ssf2_val),
        ssf2_detected,
        ssf2_ready,
        s(&cfg.output_dir().display().to_string()),
        s(&cfg.misc_ssf),
    )
}

/// Dispatch a screen-router control message. Everything that blocks (file
/// dialogs, conversion, publishing) runs on a worker thread that posts results
/// back via Ev::Js — the tao event loop must never block.
/// Whether anything in the app wants what the game's scripts tell Peptide: a panel, or an
/// injection's own Peptide-side code. With neither, the game is not asked.
fn injections_listen() -> bool {
    !crate::injections::panels().is_empty() || !crate::injections::peptide_scripts().is_empty()
}

/// The panels this launch's injections add to the app, as the page draws them.
fn panels_json() -> serde_json::Value {
    serde_json::Value::Array(crate::injections::panels().iter()
        .map(|panel| serde_json::json!({ "title": panel.title, "listen": panel.listen })).collect())
}

/// The code this launch's injections run in the app itself, as the page loads it.
fn peptide_scripts_json() -> serde_json::Value {
    serde_json::Value::Array(crate::injections::peptide_scripts().iter()
        .map(|(id, code)| serde_json::json!({ "id": id, "code": code })).collect())
}

/// The game's answer to script an injection's Peptide-side code asked it to run
/// (`<request number>|<answer>`): back to the page, which hands it to the code that asked.
fn send_ran(payload: &str, proxy: &EventLoopProxy<Ev>) {
    let (request, answer) = payload.split_once('|').unwrap_or((payload, ""));
    let _ = proxy.send_event(Ev::Js(format!("window.onInjectionRan && onInjectionRan({}, {})", js_str(request), js_str(answer))));
}

/// What injections told Peptide since the last poll (`<channel>|<text>`, tab-separated): each
/// goes to the page, which shows it in the panel listening on that channel.
fn send_told(payload: &str, proxy: &EventLoopProxy<Ev>) {
    for told in payload.split('\t').filter(|t| !t.is_empty()) {
        let (channel, text) = told.split_once('|').unwrap_or((told, ""));
        let _ = proxy.send_event(Ev::Js(format!("window.onTold && onTold({}, {})", js_str(channel), js_str(text))));
    }
}

/// The installed injections as the page's table lists them: what each says about itself.
fn injections_json() -> serde_json::Value {
    serde_json::Value::Array(crate::injections::installed().iter().map(|s| serde_json::json!({
        "id": s.id, "name": s.name, "version": s.version, "author": s.author, "category": s.category,
        "description": s.description, "engines": s.engines, "changes_match": s.changes_match,
        "built_in": s.built_in, "needs_newer": crate::injections::too_old_for(&s.needs_peptide).unwrap_or_default(),
        "needs_peptide": s.needs_peptide, "on_by_default": s.on_by_default, "adds": s.adds(),
        "files": s.file_names(), "native": s.native,
    })).collect())
}

/// Tell the page what is installed now.
fn send_installed_injections(proxy: &EventLoopProxy<Ev>) {
    let dir = crate::injections::injections_dir().display().to_string();
    let _ = proxy.send_event(Ev::Js(format!("window.onInjections && onInjections({}, {})", injections_json(), js_str(&dir))));
}

/// Tell the page what the registry lists, or why it could not be read. Off the message thread:
/// this waits on the network.
fn send_listed_injections(proxy: &EventLoopProxy<Ev>) {
    let proxy = proxy.clone();
    thread::spawn(move || {
        let (rows, error) = match crate::injections::fetch_index() {
            Ok(listed) => (listed.iter().map(|l| serde_json::json!({
                "id": l.id, "name": l.name, "version": l.version, "author": l.author, "category": l.category,
                "description": l.description, "engines": l.engines, "changes_match": l.changes_match,
                "needs_newer": crate::injections::too_old_for(&l.needs_peptide).unwrap_or_default(),
                "needs_peptide": l.needs_peptide, "adds": l.adds, "files": l.file_names(),
            })).collect(), String::new()),
            Err(why) => (Vec::new(), why),
        };
        let _ = proxy.send_event(Ev::Js(format!("window.onInjectionsListed && onInjectionsListed({}, {})",
            serde_json::Value::Array(rows), js_str(&error))));
    });
}

/// The Injections menu's messages. True when `verb` was one of them.
// ---- peptide:// links ----
// the marketplace's Install button is a link, `peptide://install/<id>`. the system hands it to
// Peptide (running already, or started for it), and the Injections menu opens asking whether
// to install that one. a link never installs anything by itself: the person says yes in the app.

/// how a link to Peptide starts
pub const LINK_SCHEME: &str = "peptide://";

/// the injection a link asked for, kept until the page is there to be told
static LINK_ASKED: Mutex<Option<String>> = Mutex::new(None);

/// The injection id a link asks to install, if the link is one of ours and the id is one.
fn install_asked_by(link: &str) -> Option<String> {
    let id = link.strip_prefix(LINK_SCHEME)?.strip_prefix("install/")?.trim_end_matches('/');
    let plain = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| id.to_string())
}

/// A link Peptide was started with: remembered for the page to ask about once it has loaded.
pub fn open_link_at_start(link: &str) {
    if let Some(id) = install_asked_by(link) {
        *LINK_ASKED.lock().unwrap() = Some(id);
    }
}

/// What the page is told when a link asks for an injection.
fn install_link_js(id: &str) -> String {
    format!("window.onInstallLink && onInstallLink({})", js_str(id))
}

/// Make this copy of Peptide the one the system opens for peptide:// links. macOS reads it
/// from the app bundle; Windows and Linux are told here, each time the app starts, so a copy
/// that was moved still works.
fn register_link_scheme() {
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(target_os = "windows")]
    {
        let key = r"HKCU\Software\Classes\peptide";
        let run = |args: &[&str]| { let _ = std::process::Command::new("reg").args(args).output(); };
        run(&["add", key, "/ve", "/d", "URL:Peptide", "/f"]);
        run(&["add", key, "/v", "URL Protocol", "/d", "", "/f"]);
        run(&["add", &format!(r"{key}\shell\open\command"), "/ve", "/d", &format!("\"{}\" \"%1\"", exe.display()), "/f"]);
    }
    #[cfg(target_os = "linux")]
    {
        let Some(apps) = dirs::data_dir().map(|d| d.join("applications")) else { return };
        let entry = format!("[Desktop Entry]\nType=Application\nName=Peptide\nExec=\"{}\" %u\nNoDisplay=true\nMimeType=x-scheme-handler/peptide;\n", exe.display());
        if std::fs::create_dir_all(&apps).is_ok() && std::fs::write(apps.join("peptide-link.desktop"), entry).is_ok() {
            let _ = std::process::Command::new("xdg-mime").args(["default", "peptide-link.desktop", "x-scheme-handler/peptide"]).output();
        }
    }
    let _ = exe;
}

fn handle_injections_verb(verb: &str, proxy: &EventLoopProxy<Ev>) -> bool {
    let Some(what) = verb.strip_prefix("@@injections:") else { return false };
    if what == "link" {
        // the page has loaded: tell it the link Peptide was started with, if there was one
        if let Some(id) = LINK_ASKED.lock().unwrap().take() {
            eprintln!("peptide: started by a link asking to install {id}");
            let _ = proxy.send_event(Ev::Js(install_link_js(&id)));
        }
    } else if what == "list" {
        // the menu opened, or Refresh: what is installed at once, what the registry has when it answers
        send_installed_injections(proxy);
        send_listed_injections(proxy);
    } else if what == "site" {
        // the same list on the web, in the person's own browser
        let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
        let _ = std::process::Command::new(opener).arg(crate::injections::MARKETPLACE_URL).spawn();
    } else if what == "open" {
        // show the injections folder in the system's file browser, making it if it is not there
        let dir = crate::injections::injections_dir();
        let _ = std::fs::create_dir_all(&dir);
        let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
        let _ = std::process::Command::new(opener).arg(&dir).spawn();
    } else if let Some(id) = what.strip_prefix("install:") {
        // a download: off the message thread, and the page hears how it went
        let (id, proxy) = (id.to_string(), proxy.clone());
        thread::spawn(move || {
            let error = crate::injections::install_listed(&id).err().unwrap_or_default();
            send_installed_injections(&proxy);
            let _ = proxy.send_event(Ev::Js(format!("window.onInjectionChanged && onInjectionChanged({}, {})", js_str(&id), js_str(&error))));
        });
    } else if let Some(id) = what.strip_prefix("remove:") {
        let error = crate::injections::remove(id).err().unwrap_or_default();
        send_installed_injections(proxy);
        let _ = proxy.send_event(Ev::Js(format!("window.onInjectionChanged && onInjectionChanged({}, {})", js_str(id), js_str(&error))));
    }
    true
}

fn handle_screen_verb(verb: &str, proxy: &EventLoopProxy<Ev>) {
    if let Some(json) = verb.strip_prefix("@@prefs:") {
        // one thing the page wants kept: `{ k, v }` (v null forgets it)
        if let Ok(one) = serde_json::from_str::<serde_json::Value>(json) {
            if let Some(key) = one["k"].as_str() {
                let path = prefs_path();
                let mut all = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
                if one["v"].is_null() { if let Some(o) = all.as_object_mut() { o.remove(key); } } else { all[key] = one["v"].clone(); }
                if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
                let _ = std::fs::write(&path, all.to_string());
            }
        }
        return;
    }
    if verb == "@@lens:snap" { let _ = proxy.send_event(Ev::LensSnap); return; }
    if let Some(at) = verb.strip_prefix("@@lens:game:") { crate::lens::want_game(at); let _ = proxy.send_event(Ev::LensGame); return; }
    if let Some(rest) = verb.strip_prefix("@@game:view:") { let _ = proxy.send_event(Ev::GameView(rest.to_string())); return; }
    if let Some(on) = verb.strip_prefix("@@game:tap:") {
        // whether the next game started loads the library that shares its frames (macOS)
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        { if on == "1" { if let Err(e) = crate::game_view::arm() { eprintln!("peptide: the game view's library could not be written: {e}"); } } else { crate::game_view::disarm(); } }
        let _ = on;
        return;
    }
    if let Some(title) = verb.strip_prefix("@@title:") { let _ = proxy.send_event(Ev::Title(title.chars().take(120).collect())); return; }
    if verb == "@@home:list" {
        let px = proxy.clone();
        thread::spawn(move || {
            // the cards at once, then each one's picture as it is found (reading a library for it takes a moment)
            let cards = home_cards();
            let _ = px.send_event(Ev::Js(format!("window.onHome && onHome({cards})")));
            let mut seen: Vec<String> = Vec::new();
            for c in cards["recent"].as_array().into_iter().flatten().chain(cards["found"].as_array().into_iter().flatten()) {
                let Some(path) = c["path"].as_str() else { continue };
                if seen.iter().any(|s| s == path) { continue; }
                seen.push(path.to_string());
                if let Some((thumb, wears)) = home_thumb(std::path::Path::new(path)) {
                    let _ = px.send_event(Ev::Js(format!("window.onHomeThumb && onHomeThumb({}, {}, {wears})", js_str(path), js_str(&thumb))));
                }
            }
        });
        return;
    }
    // @@sprite:<.fraytools>: one animation of the project to play on its own (a card, a conversion's result)
    if let Some(path) = verb.strip_prefix("@@sprite:") {
        let (path, px) = (path.to_string(), proxy.clone());
        thread::spawn(move || {
            let json = sprite_json(std::path::Path::new(&path)).unwrap_or_else(|| "null".into());
            let _ = px.send_event(Ev::Js(format!("window.onSprite && onSprite({}, {json})", js_str(&path))));
        });
        return;
    }
    if verb == "@@app:quit" {
        let _ = proxy.send_event(Ev::Quit);
        return;
    }
    if let Some(text) = verb.strip_prefix("@@log:") {
        eprintln!("[page] {text}");
        return;
    }
    if handle_injections_verb(verb, proxy) {
        return;
    }
    if let Some(rest) = verb.strip_prefix(PICK_DIR_PREFIX) {
        // <replyFn>[:<start>] (the start path last: it can hold a drive colon)
        let mut it = rest.splitn(2, ':');
        let reply = it.next().unwrap_or("").to_string();
        let start = it.next().unwrap_or("").to_string();
        let px = proxy.clone();
        thread::spawn(move || pick_path(true, &reply, "", &start, &px));
    } else if let Some(rest) = verb.strip_prefix(PICK_FILE_PREFIX) {
        // <replyFn>[:<ext>[:<start>]]
        let mut it = rest.splitn(3, ':');
        let reply = it.next().unwrap_or("").to_string();
        let ext = it.next().unwrap_or("").to_string();
        let start = it.next().unwrap_or("").to_string();
        let px = proxy.clone();
        thread::spawn(move || pick_path(false, &reply, &ext, &start, &px));
    } else if let Some(json) = verb.strip_prefix(SETUP_SAVE_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || save_setup(&json, &px));
    } else if verb == SETUP_RESET {
        let px = proxy.clone();
        thread::spawn(move || reset_setup(&px));
    } else if verb == LAUNCH_CONTENT {
        let px = proxy.clone();
        thread::spawn(move || list_launch_content(&px));
    } else if verb == PROJECTS_LIST {
        let px = proxy.clone();
        thread::spawn(move || list_projects(&px));
    } else if let Some(json) = verb.strip_prefix(CONVERT_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || run_convert(&json, &px));
    } else if let Some(json) = verb.strip_prefix(PUBLISH_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || add_publish_folder(&json, &px));
    } else if let Some(json) = verb.strip_prefix(PACK_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || run_pack(&json, &px));
    } else if let Some(path) = verb.strip_prefix(STAGE_LOAD_PREFIX) {
        // the stage preview of a project already open in the editor: no file to pick
        let (path, px) = (std::path::PathBuf::from(path), proxy.clone());
        thread::spawn(move || match stage_preview_json(&path) {
            Ok(json) => { let _ = px.send_event(Ev::Js(format!("window.onStagePreview && onStagePreview({json})"))); }
            Err(e) => { let _ = px.send_event(Ev::Js(format!("window.onStagePreviewError && onStagePreviewError({})", js_str(&e)))); }
        });
    } else if verb == STAGE_OPEN {
        let px = proxy.clone();
        thread::spawn(move || open_stage_preview(&px));
    } else if verb == TRAIL_OPEN {
        let px = proxy.clone();
        thread::spawn(move || open_trail_view(&px));
    } else if verb == TRAIL_ENGINE_STOP {
        let px = proxy.clone();
        thread::spawn(move || {
            let said = if crate::trail_engine::stop() { "the game kept for trails is stopped" } else { "no game is kept for trails" };
            let _ = px.send_event(Ev::Js(format!("window.onTrailEngineNote && onTrailEngineNote(-1, {})", js_str(said))));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_ENGINE_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || engine_trail_view(&json, &px));
    } else if let Some(json) = verb.strip_prefix(TRAIL_RELOAD_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || edit_trail_view(&json, false, &px));
    } else if verb == "@@trail:live-stop" {
        // (Live left: its game stops where it is until Live, or Game, wants it again)
        crate::trail_engine::live_stop();
        crate::trail_engine::live_pause(true);
    } else if let Some(json) = verb.strip_prefix("@@trail:live-opt:") {
        crate::trail_engine::live_options(&serde_json::from_str(json).unwrap_or(serde_json::Value::Null));
    } else if let Some(on) = verb.strip_prefix("@@trail:live-play:") {
        crate::trail_engine::live_by_hand(on == "1");
    } else if let Some(mask) = verb.strip_prefix("@@trail:live-hold:") {
        crate::trail_engine::live_hold(mask.parse().unwrap_or(0));
    } else if let Some(on) = verb.strip_prefix("@@trail:live-rec:") {
        crate::trail_engine::live_record(on == "1");
    } else if let Some(json) = verb.strip_prefix("@@trail:live-start:") {
        // the open animation played for real in the editor's own game, over and over (the stage's Live)
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || {
            let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
            let (project, name) = (req["project"].as_str().unwrap_or(""), req["move"].as_str().unwrap_or(""));
            let mut note = |m: &str| { let _ = px.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(m)))); };
            let px2 = px.clone();
            let each = Box::new(move |what: &str, m: &str| {
                let call = match what { "rec" => "onTrailRec", "roll" => "onTrailRoll", _ => "onTrailNote" };
                let _ = px2.send_event(Ev::Js(format!("window.{call} && {call}({})", js_str(m))));
            });
            let said = crate::trail_engine::live_start(std::path::Path::new(project), name, req["game"].as_str().unwrap_or(""), &mut note, each);
            let _ = px.send_event(Ev::Js(match said {
                Ok(_) => format!("window.onTrailLive && onTrailLive(true, {})", js_str(name)),
                Err(e) => format!("window.onTrailLive && onTrailLive(false, {})", js_str(&e)),
            }));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_LIVE_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || {
            let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
            let said = match (req["id"].as_str(), req["animation"].as_str()) {
                (Some(id), Some(animation)) => crate::trail_engine::live_play(id, animation, req["respawn"].as_bool() == Some(true), None),
                _ => Err("no animation was named".into()),
            };
            // (with no session running there is nothing to say after an export: it was only an offer)
            let quiet = req["quiet"].as_bool() == Some(true);
            let text = match said { Ok(t) => t, Err(e) if quiet && e.starts_with("no game session") => return, Err(e) => e };
            let _ = px.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&text))));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_FILEOP_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || { library_trail_view(&json, &px); github_after(&json, &px); });
    } else if let Some(json) = verb.strip_prefix(GITHUB_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || github_op(&json, &px));
    } else if let Some(json) = verb.strip_prefix(PANE_OPEN_PREFIX) {
        let _ = proxy.send_event(Ev::PaneOpen(json.to_string()));
    } else if let Some(id) = verb.strip_prefix(PANE_CLOSE_PREFIX) {
        let _ = proxy.send_event(Ev::PaneClose(id.to_string()));
    } else if let Some(json) = verb.strip_prefix(PEER_PREFIX) {
        let _ = proxy.send_event(Ev::Peer { from: "main".into(), json: json.to_string() });
    } else if let Some(json) = verb.strip_prefix(TRAIL_PANELS_PREFIX) {
        let _ = proxy.send_event(Ev::Panels(json.to_string()));
    } else if verb == TRAIL_ERRORS {
        let js = format!("window.onTrailErrors && onTrailErrors({})", crate::trail_engine::script_errors());
        let _ = proxy.send_event(Ev::Js(js));
    } else if let Some(json) = verb.strip_prefix(TRAIL_AS3_API_PREFIX) {
        let px = proxy.clone();
        let want: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        thread::spawn(move || {
            let dir = std::path::Path::new(want["project"].as_str().unwrap_or("")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
            let js = match crate::native_frames::api_table(&dir) {
                Ok(table) => format!("window.onTrailAs3Api && onTrailAs3Api({table})"),
                Err(e) => format!("window.onTrailAs3Api && onTrailAs3Api(null, {})", js_str(&format!("{e:#}"))),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_AS3_CHECK_PREFIX) {
        let px = proxy.clone();
        let want: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        thread::spawn(move || {
            let dir = std::path::Path::new(want["project"].as_str().unwrap_or("")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
            let said = crate::native_frames::check(&dir, want["entity"].as_str().unwrap_or(""), want["anim"].as_str().unwrap_or(""), want["start"].as_u64().unwrap_or(0), want["code"].as_str().unwrap_or(""));
            let out = match said { Ok(p) => serde_json::json!({ "probs": p }), Err(e) => serde_json::json!({ "error": format!("{e:#}") }) };
            let js = format!("window.onTrailAs3Check && onTrailAs3Check({}, {})", want["code"], out);
            let _ = px.send_event(Ev::Js(js));
        });
    } else if verb == TRAIL_API {
        let px = proxy.clone();
        thread::spawn(move || {
            let js = match crate::fray_api::table_json() {
                Ok(table) => format!("window.onTrailApi && onTrailApi({table})"),
                Err(e) => format!("window.onTrailApi && onTrailApi(null, {})", js_str(&e)),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_PLACE_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || {
            let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
            let paths: Vec<String> = req["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect();
            let js = match req["project"].as_str() {
                Some(project) => match crate::trail_view::place_json(std::path::Path::new(project), &paths) {
                    Ok(list) => format!("window.onTrailPlace && onTrailPlace({list}, {})", req["at"]),
                    Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
                },
                None => "window.onTrailViewError && onTrailViewError(\"no project was named\")".to_string(),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_FILE_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || {
            let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
            let js = match (req["project"].as_str(), req["path"].as_str()) {
                (Some(project), Some(path)) => match crate::trail_view::file_json(std::path::Path::new(project), path) {
                    Ok(file) => format!("window.onTrailFile && onTrailFile({file})"),
                    Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
                },
                _ => "window.onTrailViewError && onTrailViewError(\"no file was named\")".to_string(),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_EXPORT_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || edit_trail_view(&json, false, &px));
    } else if let Some(json) = verb.strip_prefix(TRAIL_SAVE_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || { edit_trail_view(&json, true, &px); github_after(&json, &px); });
    } else if let Some(engine) = verb.strip_prefix(STAGE_ENGINE_PREFIX) {
        let (engine, px) = (engine.to_string(), proxy.clone());
        thread::spawn(move || {
            let js = match engine_params_json(&engine) {
                Ok(j) => format!("window.onEngineParams && onEngineParams({j})"),
                Err(e) => format!("window.onEngineParams && onEngineParams({})",
                    serde_json::json!({ "engine": engine, "error": e })),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    }
    // Unknown @@verbs are ignored (forward-compat with the page).
}

/// a project's picture for its card: the preview its first palette file names (found by the guid in the pictures' own
/// bookkeeping, the ones named as previews looked at first), where it is small enough to hand over. with it, what the
/// palette's base costume turns each stored colour into (`[[from, to], ...]`): art is kept in stored colours, and the
/// page shows it as it is worn.
fn home_thumb(project: &std::path::Path) -> Option<(String, serde_json::Value)> {
    use base64::Engine;
    let (all, guid, wears) = base_costume(project)?;
    let needle = format!("\"{guid}\"");
    let mut metas: Vec<&std::path::PathBuf> = all.iter().filter(|p| p.to_string_lossy().ends_with(".png.meta")).collect();
    metas.sort_by_key(|p| !p.to_string_lossy().to_lowercase().contains("preview"));
    let meta = metas.into_iter().find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains(&needle)))?;
    let bytes = std::fs::read(meta.to_string_lossy().trim_end_matches(".meta")).ok().filter(|b| b.len() <= 400_000)?;
    Some((format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)), serde_json::json!(wears)))
}

/// the project's first palette file: every file of its library, the picture the palette is for, and what its base costume
/// turns each stored colour into (`[[from, to], ...]`)
type Costume = (Vec<std::path::PathBuf>, String, Vec<serde_json::Value>);
fn base_costume(project: &std::path::Path) -> Option<Costume> {
    let lib = project.parent()?.join("library");
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) { for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else { out.push(p); } } }
    let mut all = Vec::new();
    walk(&lib, &mut all);
    all.sort();
    let palette = all.iter().filter(|p| p.extension().is_some_and(|e| e == "palettes")).find_map(|p| read(p).filter(|v| v["imageAsset"].is_string()))?;
    let guid = palette["imageAsset"].as_str()?.to_string();
    // the costume marked as the base one (the first, where none is)
    let maps: Vec<&serde_json::Value> = palette["maps"].as_array().into_iter().flatten().collect();
    let base = maps.iter().find(|m| m["pluginMetadata"].as_object().is_some_and(|o| o.values().any(|v| v["isBase"] == true))).or(maps.first());
    let wears: Vec<serde_json::Value> = base.into_iter().flat_map(|m| m["colors"].as_array().into_iter().flatten()).filter_map(|c| {
        let from = palette["colors"].as_array()?.iter().find(|x| x["$id"] == c["paletteColorId"])?["color"].as_str()?;
        let to = c["targetColor"].as_str()?;
        (from != to).then(|| serde_json::json!([from, to]))
    }).collect();
    Some((all, guid, wears))
}

/// one animation of a project, to play by itself: the main entity's (the first character, else the first entity) `stand`,
/// the animation Fraymakers plays while a fighter stands, else its first. its frames and placed pictures as the editor reads
/// them, only the pictures it shows, and the base costume's colours (as the card's picture wears them). none when the project
/// has no animation with pictures, or they are too big to hand over.
fn sprite_json(project: &std::path::Path) -> Option<String> {
    let bare: serde_json::Value = serde_json::from_str(&crate::trail_view::view(project, false, &[]).ok()?).ok()?;
    let ents = bare["entities"].as_array()?;
    if !ents.iter().any(|e| e["kind"] == "CHARACTER") {
        if let Some(stage) = ents.iter().find(|e| e["kind"] == "STAGE") { return stage_scene(project, &bare, stage); }
    }
    let e = ents.iter().find(|e| e["kind"] == "CHARACTER").or_else(|| ents.iter().find(|e| e["animations"].as_array().is_some_and(|a| !a.is_empty())))?;
    let stem = e["file"].as_str()?;
    let anims: Vec<&str> = e["animations"].as_array()?.iter().filter_map(|a| a.as_str()).collect();
    let anim = anims.iter().find(|a| **a == "stand").or(anims.first())?;
    let key = format!("{stem}::{anim}");
    let full: serde_json::Value = serde_json::from_str(&crate::trail_view::view(project, true, std::slice::from_ref(&key)).ok()?).ok()?;
    let mv = full["moves"].get(&key)?.clone();
    let mut images = serde_json::Map::new();
    let mut size = 0usize;
    for sym in mv["syms"].as_array().into_iter().flatten() {
        let Some(g) = sym["img"].as_str() else { continue };
        if images.contains_key(g) { continue; }
        let Some(url) = full["images"][g].as_str() else { continue };
        size += url.len();
        images.insert(g.to_string(), serde_json::json!(url));
    }
    if images.is_empty() || size > 8_000_000 { return None; }
    let wears = base_costume(project).map(|c| serde_json::json!(c.2)).unwrap_or_else(|| serde_json::json!([]));
    Some(serde_json::json!({ "name": anim, "move": { "total": mv["total"], "syms": mv["syms"], "frames": mv["frames"] }, "images": images, "wears": wears }).to_string())
}

/// a stage project's picture, as the game opens on it: the animation its manifest shows the stage by (its content's
/// `metadata.ui.render.animation`, else the entity's first), with its camera box, and every animation its stats name as a
/// background (looked up on the entity the background's content names, else the stage's own), with the stats' text for the
/// page to read the backgrounds' placing from. none when it has no pictures, or they are too big to hand over.
fn stage_scene(project: &std::path::Path, bare: &serde_json::Value, stage: &serde_json::Value) -> Option<String> {
    let (stem, id) = (stage["file"].as_str()?, stage["id"].as_str().unwrap_or_default());
    let anims = |e: &serde_json::Value| -> Vec<String> { e["animations"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_string)).collect() };
    let manifest: serde_json::Value = bare["manifestText"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let content = manifest["content"].as_array().and_then(|a| a.iter().find(|c| c["id"] == id && c["objectStatsId"].is_string()).cloned()).unwrap_or_default();
    let own = anims(stage);
    let anim = content["metadata"]["ui"]["render"]["animation"].as_str().filter(|a| own.iter().any(|x| x == a)).map(str::to_string).or_else(|| own.first().cloned())?;
    let stats = content["objectStatsId"].as_str().and_then(|s| bare["scriptIds"][s].as_str())
        .and_then(|rel| std::fs::read_to_string(project.parent().unwrap_or(project).join(rel)).ok()).unwrap_or_default();
    // the backgrounds: each `{ … }` after `backgrounds:` that names an animation, on the entity of the content it names
    let mut keys = vec![format!("{stem}::{anim}")];
    if let Some(at) = stats.find("backgrounds") {
        let ents = bare["entities"].as_array().cloned().unwrap_or_default();
        for block in stats[at..].split('{').skip(1) {
            let field = |k: &str| block.split(k).nth(1).and_then(|r| r.split('"').nth(1)).map(str::to_string);
            let Some(bg) = field("animationId") else { continue };
            let on = field("getContent(").and_then(|c| ents.iter().find(|e| e["id"] == c.as_str())).unwrap_or(stage);
            let Some(file) = on["file"].as_str() else { continue };
            let key = format!("{file}::{bg}");
            if anims(on).contains(&bg) && !keys.contains(&key) { keys.push(key); }
        }
    }
    let full: serde_json::Value = serde_json::from_str(&crate::trail_view::view(project, true, &keys).ok()?).ok()?;
    let (mut images, mut size, mut bgs) = (serde_json::Map::new(), 0usize, serde_json::Map::new());
    let mut take = |mv: &serde_json::Value| -> serde_json::Value {
        for sym in mv["syms"].as_array().into_iter().flatten() {
            let Some(g) = sym["img"].as_str() else { continue };
            if images.contains_key(g) { continue; }
            let Some(url) = full["images"][g].as_str() else { continue };
            size += url.len();
            images.insert(g.to_string(), serde_json::json!(url));
        }
        serde_json::json!({ "total": mv["total"], "syms": mv["syms"], "frames": mv["frames"], "cam": mv["raw"]["CAMERA"] })
    };
    let main = take(full["moves"].get(&keys[0])?);
    for k in &keys[1..] { if let Some(mv) = full["moves"].get(k) { bgs.insert(k.rsplit("::").next().unwrap_or(k).to_string(), take(mv)); } }
    if images.is_empty() || size > 12_000_000 { return None; }
    Some(serde_json::json!({ "name": anim, "move": main, "bgs": bgs, "stats": stats, "images": images, "wears": [] }).to_string())
}

/// the home screen's projects: the ones opened lately (from the page's kept list) and every one in the projects folder
/// and beside those, each with its name, what it is (the type of the first thing its manifest declares) and the game it is kept for.
fn home_cards() -> serde_json::Value {
    fn card(project: &std::path::Path) -> serde_json::Value {
        let dir = project.parent().unwrap_or(project);
        let kind = std::fs::read_to_string(dir.join("library").join("manifest.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|m| m["content"].as_array().and_then(|a| a.first().and_then(|c| c["type"].as_str().map(str::to_string))));
        serde_json::json!({ "path": project.display().to_string(), "name": project.file_stem().map(|s| s.to_string_lossy().into_owned()),
            "folder": dir.file_name().map(|s| s.to_string_lossy().into_owned()), "kind": kind, "native": crate::native_project::native_of(dir).name(), "thumb": null, "exists": project.is_file() })
    }
    let kept: Vec<String> = std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["peptide.recent"].as_str().and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())).unwrap_or_default();
    let recent: Vec<serde_json::Value> = kept.iter().map(|p| card(std::path::Path::new(p))).filter(|c| c["exists"] == true).collect();
    // the projects folder, and the folders the projects opened lately sit in (their neighbours are projects too)
    let mut dirs: Vec<std::path::PathBuf> = resolved_project_dir().into_iter().collect();
    for p in &kept { if let Some(d) = std::path::Path::new(p).parent().and_then(|d| d.parent()) { if d.is_dir() && !dirs.iter().any(|x| x == d) { dirs.push(d.to_path_buf()); } } }
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for dir in dirs {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = entry.path();
            let one = if p.is_dir() { crate::platform::find_project_file(&p) } else if p.extension().is_some_and(|x| x == "fraytools") { Some(p) } else { None };
            if let Some(f) = one { if !found.contains(&f) { found.push(f); } }
        }
    }
    found.sort();
    serde_json::json!({ "recent": recent, "found": found.iter().map(|p| card(p.as_path())).collect::<Vec<_>>() })
}

/// where the page's own preferences are kept between runs.
fn prefs_path() -> std::path::PathBuf {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide").join("ui-prefs.json")
}

/// Pick a stage `.fraytools` and recreate its layers (art + per-layer parallax rate) for the
/// in-GUI parallax preview. Reads the emitted package back (entity + StageStats + sprite PNGs),
/// sends the layer list to the page as `onStagePreview(json)`.
fn open_stage_preview(proxy: &EventLoopProxy<Ev>) {
    let mut d = rfd::FileDialog::new().add_filter("Fraymakers stage", &["fraytools"]);
    if let Some(start) = resolved_project_dir() { d = d.set_directory(start); }
    let Some(path) = d.pick_file() else { return };
    match stage_preview_json(&path) {
        Ok(json) => { let _ = proxy.send_event(Ev::Js(format!("window.onStagePreview && onStagePreview({json})"))); }
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onStagePreviewError && onStagePreviewError({})", js_str(&e.to_string())))); }
    }
}

/// Pull a game engine's camera-background parallax parameters LIVE out of its executable, so
/// the preview is driven by the real engines (not the converter's ported constants). SSF2:
/// read the logical view size (`Main.m_width`/`m_height`) from `SSF2.swf`; its `Vcam`
/// auto-derives each layer's pan rate `(w-viewW)/(2w)`. Fraymakers: confirm the `ParallaxBG`
/// engine class in `hlboot`; it has no auto-pan (it applies the explicit per-layer multiplier
/// the converter wrote, computed via SSF2's formula) and reads the view from each stage's
/// `GameCameraConfig` (the 640x360 default), so the rate is the same — the switch verifies the
/// conversion is 1:1.
fn engine_params_json(engine: &str) -> Result<String, String> {
    let cfg = crate::config::Config::load();
    match engine {
        "ssf2" => {
            let app = cfg.ssf2_app().ok_or_else(|| "SSF2 app not configured (Setup → SSF2 path)".to_string())?;
            let swf = [app.join("Contents/Resources/SSF2.swf"), app.join("SSF2.swf"), app.clone()]
                .into_iter().find(|p| p.is_file())
                .ok_or_else(|| format!("SSF2.swf not found under {}", app.display()))?;
            let bytes = std::fs::read(&swf).map_err(|e| e.to_string())?;
            let e = ssf2_converter::engine_probe::ssf2_engine(&bytes)
                .ok_or_else(|| "could not read engine params from SSF2.swf".to_string())?;
            // The mode the camera-background uses is the string value the engine stores (panMode).
            let modes: Vec<String> = e.modes.iter().map(|(_, v)| v.clone()).collect();
            Ok(serde_json::json!({
                "engine": "ssf2", "label": "SSF2", "view_w": e.view_w, "view_h": e.view_h,
                "auto": true, "divisor": 2, "formula": format!("(w - {}) / (2·w)", e.view_w),
                "fps": e.fps, "modes": modes, "config_fields": e.config_fields,
                "source": format!("{} · Vcam / Main", swf.display()),
            }).to_string())
        }
        "fraymakers" => {
            let root = cfg.fraymakers_root().ok_or_else(|| "Fraymakers not configured (Setup → Fraymakers path)".to_string())?;
            let hlboot = crate::config::Config::load().boot_file(&root);
            let fm = fm_engine(&hlboot)
                .ok_or_else(|| format!("could not read parallax params from {}", hlboot.display()))?;
            let present = !fm.config_fields.is_empty();
            Ok(serde_json::json!({
                "engine": "fraymakers", "label": "Fraymakers", "view_w": 640, "view_h": 360,
                "auto": false, "divisor": 2, "formula": "explicit xPanMultiplier (inherits the SSF2 rate)",
                "modes": fm.modes, "config_fields": fm.config_fields,
                "source": format!("{} · ParallaxBG{}", hlboot.display(), if present { " ✓" } else { " (class not found)" }),
            }).to_string())
        }
        other => Err(format!("unknown engine {other:?}")),
    }
}

/// Parallax params pulled live from the Fraymakers `hlboot` bytecode.
struct FmEngine {
    /// `ParallaxMode` modes (e.g. BOUNDS / PAN / DEPTH).
    modes: Vec<String>,
    /// `ParallaxBGConfig` author-facing fields (the camera-background config schema).
    config_fields: Vec<String>,
}

/// Read the Fraymakers camera-background parallax schema out of `hlboot` (the engine class +
/// its mode enum), so the preview is driven by the real engine, not the converter's ported
/// constants. `None` if the bytecode can't be read or the parallax class is absent.
fn fm_engine(hlboot: &std::path::Path) -> Option<FmEngine> {
    use std::io::BufReader;
    let mut r = BufReader::new(std::fs::File::open(hlboot).ok()?);
    let code = hlbc::Bytecode::deserialize(&mut r).ok()?;
    crate::find_type(&code, "pxf.core.camera.ParallaxBG")?; // confirm the engine class is present
    let config_fields = fm_config_fields(&code);
    let modes = fm_mode_constants(&code, "pxf.core.camera.$ParallaxMode");
    Some(FmEngine { modes, config_fields })
}

/// Author-facing fields of `ParallaxBGConfig` (its own declared fields, not the inherited
/// disposable/serialization base-class plumbing), the camera-background config schema.
fn fm_config_fields(code: &hlbc::Bytecode) -> Vec<String> {
    let Some(ti) = crate::find_type(code, "pxf.core.camera.ParallaxBGConfig") else { return Vec::new() };
    let Some(o) = code.types[ti].get_type_obj() else { return Vec::new() };
    o.own_fields.iter().filter_map(|f| {
        let n = code.strings[f.name.0].as_str();
        (!n.is_empty() && !n.starts_with("__")).then(|| n.to_string())
    }).collect()
}

/// Mode names of an abstract-enum statics type (`@:enum abstract`, compiled to a statics Obj
/// whose members are `Int` constants like `BOUNDS`/`PAN`/`DEPTH`). Selects by FIELD TYPE (the
/// members are the `Int` slots), which survives a recompile and any added modes, while dropping
/// the reflection plumbing by type (`CONSTANT_MAP`/`CONSTANT_MAP_NAME` are maps, `constToString`
/// is a function) and the `__`-prefixed base slots.
fn fm_mode_constants(code: &hlbc::Bytecode, statics_name: &str) -> Vec<String> {
    let Some(ti) = crate::find_type(code, statics_name) else { return Vec::new() };
    let Some(o) = code.types[ti].get_type_obj() else { return Vec::new() };
    o.own_fields.iter().filter_map(|f| {
        let n = code.strings[f.name.0].as_str();
        let is_int = matches!(code.types.get(f.t.0), Some(hlbc::types::Type::I32));
        (is_int && !n.starts_with("__")).then(|| n.to_string())
    }).collect()
}

/// Pick a character `.fraytools` and read its trails for the trail viewer: the list in its script,
/// the modes and fallbacks in its settings script, and each listed move's poses and boxes. sent to
/// the page as `onTrailView(json)`.
fn open_trail_view(proxy: &EventLoopProxy<Ev>) {
    let mut d = rfd::FileDialog::new().add_filter("Fraymakers project", &["fraytools"]);
    if let Some(start) = resolved_project_dir() { d = d.set_directory(start); }
    let Some(path) = d.pick_file() else { return };
    let js = match crate::trail_view::view_json(&path) {
        Ok(json) => format!("window.onTrailView && onTrailView({json})"),
        Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
    };
    let _ = proxy.send_event(Ev::Js(js));
}

/// The trail viewer's Game button: the game draws one listed move frame by frame on a blank
/// stage (`trail_engine`) and the frames go to the page as pictures. One at a time: a second
/// ask while one runs is turned away, since both would drive the same game.
fn engine_trail_view(json: &str, proxy: &EventLoopProxy<Ev>) {
    use base64::Engine;
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let name = req["move"].as_str().unwrap_or("").to_string();
    let filed = req["as"].as_str().unwrap_or(&name).to_string();        // (what the page files the frames under: the name it knows the animation by)
    let entry = js_str(&filed);
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailEngineError && onTrailEngineError({entry}, {})", js_str(&e)))); };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) { return fail("the game is still drawing the last one asked for".into()); }
    let (first, last) = (req["first"].as_u64().unwrap_or(1) as usize, req["last"].as_u64().unwrap_or(u64::MAX) as usize);
    let mut note = |n: &str| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailEngineNote && onTrailEngineNote({entry}, {})", js_str(n)))); };
    let after = req["after"].as_u64().unwrap_or(0) as usize;
    let result = crate::trail_engine::render(&project, &name, first, last, after, &req["edits"], &mut note);
    BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    match result {
        Ok(r) => {
            let frames: Vec<serde_json::Value> = r.frames.iter().map(|f| serde_json::json!({ "frame": f.frame, "foot": [f.foot.0, f.foot.1],
                "png": format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&f.png)) })).collect();
            let js = serde_json::json!({ "move": filed, "frames": frames, "notes": r.notes }).to_string();
            let _ = proxy.send_event(Ev::Js(format!("window.onTrailEngine && onTrailEngine({js})")));
        }
        Err(e) => fail(e),
    }
}

/// The trail viewer's Save and Reload: write the edit the page sent into the open project (Save
/// only), then read the project again so the page shows what the files now say.
/// A change to the library's own files from the editor (`trail_view::library_op`), then the
/// project read again. Asking how many places name a file answers with that count instead, and
/// an import with no files named asks which.
fn library_trail_view(json: &str, proxy: &EventLoopProxy<Ev>) {
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)))); };
    let Ok(req) = serde_json::from_str::<serde_json::Value>(json) else { return fail("the page sent a change that could not be read".into()) };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    let mut op = req["op"].clone();
    if op["op"] == "refs" {
        let path = op["path"].as_str().unwrap_or("");
        match crate::trail_view::file_references(&project, path) {
            Ok(n) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailRefs && onTrailRefs({}, {n})", js_str(path)))); }
            Err(e) => fail(e),
        }
        return;
    }
    if op["op"] == "clipnested" {
        let sub: Vec<(u16, u16)> = op["sub"].as_array().into_iter().flatten().filter_map(|v| Some((v[0].as_u64()? as u16, v[1].as_u64()? as u16))).collect();
        match crate::trail_view::clip_nested(&project, op["folder"].as_str().unwrap_or(""), &sub) {
            Ok(info) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailClipNested && onTrailClipNested({info})"))); }
            Err(e) => fail(e),
        }
        return;
    }
    if op["op"] == "import" && !op["files"].is_array() {
        let Some(files) = rfd::FileDialog::new().pick_files() else { return };
        op["files"] = serde_json::json!(files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>());
    }
    match crate::trail_view::library_op(&project, &op) {
        Ok(said) => {
            let also: Vec<String> = req["also"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
            match crate::trail_view::view(&project, true, &also) {
                Ok(view) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailView && onTrailView({view}, {{ keep: true }}); window.onTrailNote && onTrailNote({})", js_str(&said)))); }
                Err(e) => fail(e),
            }
        }
        Err(e) => fail(e),
    }
}

/// what github says back to the page: `onGithub({ op, project, ... })`
fn github_say(proxy: &EventLoopProxy<Ev>, op: &str, project: &str, more: serde_json::Value) {
    let mut v = serde_json::json!({ "op": op, "project": project });
    if let (Some(o), Some(m)) = (v.as_object_mut(), more.as_object()) { o.extend(m.clone()); }
    let _ = proxy.send_event(Ev::Js(format!("window.onGithub && onGithub({v})")));
}

/// a save or a file change made: the project sent to github, where it is kept there with sync on
fn github_after(json: &str, proxy: &EventLoopProxy<Ev>) {
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let Some(project) = req["project"].as_str().map(str::to_string) else { return };
    let Some(dir) = std::path::Path::new(&project).parent().map(std::path::Path::to_path_buf) else { return };
    let px = proxy.clone();
    crate::github::sync_soon(&dir, false, move |v| github_say(&px, "sync", &project, v));
}

/// the github settings: the account (signing in and out), how new repositories are made and whether saves
/// are sent, and each project's repository: made, made public or private, synced now, let go of
fn github_op(json: &str, proxy: &EventLoopProxy<Ev>) {
    use crate::github as gh;
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let project = req["project"].as_str().unwrap_or("").to_string();
    let dir = std::path::Path::new(&project).parent().filter(|_| !project.is_empty()).map(std::path::Path::to_path_buf);
    // (the projects the settings list: their folders, from the project files the page names)
    let dirs: Vec<std::path::PathBuf> = req["projects"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).filter_map(|p| std::path::Path::new(p).parent().map(std::path::Path::to_path_buf)).collect();
    let remote = || gh::Curl { token: gh::signed_in().map(|(t, _)| t) };
    let status = |px: &EventLoopProxy<Ev>| github_say(px, "status", &project, gh::status(&dirs));
    let fail = |px: &EventLoopProxy<Ev>, e: String| github_say(px, "error", &project, serde_json::json!({ "message": e }));
    let syncing = |d: &std::path::Path| { let (px, p) = (proxy.clone(), project.clone()); gh::sync_soon(d, true, move |v| github_say(&px, "sync", &p, v)); };
    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
    match req["op"].as_str().unwrap_or("") {
        "status" => status(proxy),
        "signin" => {
            let (px, p) = (proxy.clone(), project.clone());
            match gh::sign_in(move |code, page| {
                github_say(&px, "code", &p, serde_json::json!({ "code": code, "page": page }));
                let _ = std::process::Command::new(opener).arg(page).spawn();
            }) { Ok(_) => status(proxy), Err(e) => { fail(proxy, e); status(proxy); } }
        }
        "signout" => { gh::sign_out(); status(proxy); }
        // (github's sign-in page again, for the code: that page and no other)
        "page" => if req["page"].as_str().is_some_and(|p| p.starts_with("https://github.com/")) { let _ = std::process::Command::new(opener).arg(req["page"].as_str().unwrap_or("")).spawn(); },
        "prefs" => match gh::set_prefs(req["private"].as_bool(), req["sync"].as_bool()) { Ok(_) => status(proxy), Err(e) => fail(proxy, e) },
        "create" => match &dir {
            Some(d) => match gh::create(&remote(), d, req["name"].as_str().unwrap_or(""), req["private"].as_bool().unwrap_or(true)) {
                Ok(_) => { status(proxy); syncing(d); }
                Err(e) => { fail(proxy, e); status(proxy); }
            },
            None => fail(proxy, "no project was named".into()),
        },
        "private" => match dir.as_deref().map(|d| gh::set_private(&remote(), d, req["private"].as_bool().unwrap_or(true))) {
            Some(Ok(_)) => status(proxy), Some(Err(e)) => { fail(proxy, e); status(proxy); } None => fail(proxy, "no project was named".into()),
        },
        "sync" => if let Some(d) = &dir { syncing(d); },
        // (a project opened: what changed while it was shut goes up, where saves are sent)
        "opened" => if let Some(d) = &dir { let (px, p) = (proxy.clone(), project.clone()); gh::sync_soon(d, false, move |v| github_say(&px, "sync", &p, v)); },
        "psync" => { if let Some(d) = &dir { if let Err(e) = gh::set_sync(d, req["on"].as_bool()) { fail(proxy, e); } } status(proxy); }
        "unlink" => { if let Some(d) = &dir { if let Err(e) = gh::unlink(d) { fail(proxy, e); } } status(proxy); }
        // its versions: the list, what one changed, and the project (or one file of it) put back as one was
        "history" => if let Some(d) = &dir { match gh::history(&remote(), d) {
            Ok(v) => github_say(proxy, "history", &project, serde_json::json!({ "list": v })),
            Err(e) => github_say(proxy, "history", &project, serde_json::json!({ "error": e })),
        } },
        "version" => if let (Some(d), Some(sha)) = (&dir, req["sha"].as_str()) { match gh::version(&remote(), d, sha) {
            Ok(v) => github_say(proxy, "version", &project, v),
            Err(e) => github_say(proxy, "version", &project, serde_json::json!({ "sha": sha, "error": e })),
        } },
        "restore" => if let (Some(d), Some(sha)) = (&dir, req["sha"].as_str()) {
            match gh::restore(&remote(), d, sha, req["path"].as_str()) {
                Ok(v) => github_say(proxy, "restored", &project, v),
                Err(e) => github_say(proxy, "restored", &project, serde_json::json!({ "error": e })),
            }
            status(proxy);
        },
        "open" => if let Some(g) = dir.as_deref().and_then(gh::link) {
            let _ = std::process::Command::new(opener).arg(format!("https://github.com/{}/{}", g["owner"].as_str().unwrap_or(""), g["repo"].as_str().unwrap_or(""))).spawn();
        },
        _ => {}
    }
}

fn edit_trail_view(json: &str, save: bool, proxy: &EventLoopProxy<Ev>) {
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)))); };
    let Ok(req) = serde_json::from_str::<serde_json::Value>(json) else { return fail("the page sent an edit that could not be read".into()) };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    let saved = if save {
        match crate::trail_view::save(&project, &req) { Ok(file) => js_str(&file), Err(e) => return fail(e) }
    } else { "null".to_string() };
    // Export: the project as it now is on disk, packed into its publish folders (the game's own among them)
    // (a project native to SSF2 exports as the package the game reads, with its edits written into it)
    let ssf2 = project.parent().is_some_and(|d| crate::native_project::native_of(d) == crate::native_project::Native::Ssf2);
    if req["export"].as_bool() == Some(true) && ssf2 {
        let said = match crate::native_project::export_ssf(&project) {
            Ok((at, built)) => format!("exported {}{}{}{}", at.display(),
                if built.played.is_empty() { String::new() } else { format!(", {} nested clip(s) set to play or blend as set", built.played.len()) },
                if built.code.is_empty() { String::new() } else { format!(", its own code: {}", built.code.join(", ")) },
                if built.written.not_written.is_empty() { String::new() } else { format!(" ({} change(s) the package has no value of its own for: {})", built.written.not_written.len(), built.written.not_written.join(", ")) }),
            Err(e) => return fail(format!("export: {e}")),
        };
        let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&said))));
    } else if req["export"].as_bool() == Some(true) {
        let said = match crate::pack::pack(&["--project".to_string(), project.display().to_string()]) {
            Ok(warnings) => format!("exported {} to its publish folders{}", project.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                if warnings.is_empty() { String::new() } else { format!(" ({} warnings: {})", warnings.len(), warnings.join("; ")) }),
            Err(e) => return fail(format!("export: {e}")),
        };
        let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&said))));
    }
    // the animations being looked at beside the listed ones come back too
    let also: Vec<String> = req["also"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
    match crate::trail_view::view(&project, true, &also) {
        Ok(view) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailView && onTrailView({view}, {{ keep: true, saved: {saved} }})"))); }
        Err(e) => fail(e),
    }
}

/// Reconstruct a stage's preview layers from its emitted Fraymakers project: each IMAGE layer's
/// placement (x/y/scale) from the `.entity`, its sprite as a base64 data URL (matched by the
/// `imageAsset` guid), and its parallax rate (`xPanMultiplier` from the StageStats camera
/// backgrounds; fixed stage layers get rate 1). Returns the JSON the page renders.
fn stage_preview_json(fraytools: &std::path::Path) -> Result<String, String> {
    use std::collections::HashMap;
    let err = |m: String| m;
    let dir = fraytools.parent().ok_or_else(|| "stage path has no parent".to_string())?;
    let lib = dir.join("library");
    // the single .entity under library/entities/
    let ent_dir = lib.join("entities");
    let entity_path = std::fs::read_dir(&ent_dir).map_err(|e| err(format!("read {}: {e}", ent_dir.display())))?
        .filter_map(|e| e.ok()).map(|e| e.path())
        .find(|p| p.extension().and_then(|x| x.to_str()) == Some("entity"))
        .ok_or_else(|| "no .entity in the project's library/entities".to_string())?;
    let id = entity_path.file_stem().and_then(|s| s.to_str()).unwrap_or("stage").to_string();
    let entity: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&entity_path).map_err(|e| err(e.to_string()))?
    ).map_err(|e| err(format!("parse entity: {e}")))?;

    // guid -> data URL, from the sprite .meta (guid) + sibling .png.
    let sprites = lib.join("sprites").join("Stage");
    let mut guid_url: HashMap<String, String> = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(&sprites) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("meta") { continue; }
            let Ok(meta) = serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&p).unwrap_or_default()) else { continue };
            let Some(guid) = meta["guid"].as_str() else { continue };
            let png = p.with_extension(""); // strip ".meta" -> "<name>.png"
            if let Ok(bytes) = std::fs::read(&png) {
                guid_url.insert(guid.to_string(), format!("data:image/png;base64,{}", base64_encode(&bytes)));
            }
        }
    }

    // parallax rates: scan the StageStats for each `animationId: "parallaxN" … xPanMultiplier: v`.
    let stats = std::fs::read_to_string(lib.join("scripts").join("stage").join(format!("{id}StageStats.hx"))).unwrap_or_default();
    let rates = parse_parallax_rates(&stats);

    // index the entity pools.
    let arr = |v: &serde_json::Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
    let id_of = |v: &serde_json::Value| v["$id"].as_str().unwrap_or("").to_string();
    let layers_by_id: HashMap<String, serde_json::Value> = arr(&entity, "layers").into_iter().map(|l| (id_of(&l), l)).collect();
    let kf_sym: HashMap<String, String> = arr(&entity, "keyframes").into_iter()
        .map(|k| (id_of(&k), k["symbol"].as_str().unwrap_or("").to_string())).collect();
    let sym_by_id: HashMap<String, serde_json::Value> = arr(&entity, "symbols").into_iter().map(|s| (id_of(&s), s)).collect();

    // collect IMAGE layers, parallax animations first (drawn farthest-back), then the stage
    // animation (the fixed backdrop / stage art / foreground, in order).
    let anims = arr(&entity, "animations");
    let ordered: Vec<&serde_json::Value> = anims.iter().filter(|a| a["name"].as_str().unwrap_or("").starts_with("parallax"))
        .chain(anims.iter().filter(|a| a["name"].as_str() == Some("stage"))).collect();
    let mut out: Vec<serde_json::Value> = Vec::new();
    for a in ordered {
        let aname = a["name"].as_str().unwrap_or("");
        let parallax = aname.starts_with("parallax");
        let rate = if parallax { rates.get(aname).copied().unwrap_or(0.5) } else { 1.0 };
        for lid in a["layers"].as_array().cloned().unwrap_or_default() {
            let Some(layer) = layers_by_id.get(lid.as_str().unwrap_or("")) else { continue };
            if layer["type"].as_str() != Some("IMAGE") { continue; }
            let Some(kf) = layer["keyframes"].as_array().and_then(|k| k.first()).and_then(|k| k.as_str()) else { continue };
            let Some(sym) = kf_sym.get(kf).and_then(|s| sym_by_id.get(s)) else { continue };
            let Some(url) = sym["imageAsset"].as_str().and_then(|g| guid_url.get(g)) else { continue };
            out.push(serde_json::json!({
                "name": layer["name"], "url": url,
                "x": sym["x"], "y": sym["y"], "scale": sym["scaleX"],
                "rate": rate, "parallax": parallax,
            }));
        }
    }
    Ok(serde_json::json!({ "id": id, "layers": out }).to_string())
}

/// Map each `parallaxN` camera background to its `xPanMultiplier`, scanned from the StageStats.
fn parse_parallax_rates(stats: &str) -> std::collections::HashMap<String, f64> {
    let mut out = std::collections::HashMap::new();
    let mut cur: Option<String> = None;
    for line in stats.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("animationId:") {
            let name = rest.trim().trim_matches([' ', '"', ',']).to_string();
            cur = name.starts_with("parallax").then_some(name);
        } else if let Some(rest) = t.strip_prefix("xPanMultiplier:") {
            if let Some(a) = &cur {
                if let Ok(v) = rest.trim().trim_end_matches(',').trim().parse::<f64>() {
                    out.insert(a.clone(), v);
                }
            }
        }
    }
    out
}

/// A string field of the flat object the page sends (`{"k":"v",...}`), unescaped.
fn json_str_field(json: &str, key: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(json).ok()?.get(key)?.as_str().map(str::to_string)
}

/// The configured project folder (`output_dir`) as an absolute, existing
/// directory — for defaulting file pickers there. `None` if it doesn't exist.
fn resolved_project_dir() -> Option<std::path::PathBuf> {
    let d = crate::config::Config::load().output_dir();
    let abs = if d.is_absolute() { d } else { std::env::current_dir().ok()?.join(d) };
    abs.is_dir().then_some(abs)
}

/// Resolve the `.fraytools` project FILE for a converted character, so the
/// "isn't built yet" modal can publish it inline. Looks for the conversion's
/// `<output>/<char>/<char>.fraytools`, then a top-level `<output>/<char>.fraytools`.
/// `None` when no project exists (then we fall back to the generic boot-failed prompt).
fn project_file_for(char_name: &str) -> Option<String> {
    crate::platform::find_project_for(&crate::config::Config::load().output_dir(), char_name)
        .map(|p| p.display().to_string())
}

/// what a boot names: a project's path (from the launch list or Browse) launches the fighter that
/// project's manifest declares, and a bare id launches that fighter. returns the fighter id and the
/// project that builds it, when one is known.
fn launch_target(chosen: &str) -> (String, Option<String>) {
    let p = std::path::Path::new(chosen);
    if p.extension().is_some_and(|x| x == "fraytools") {
        let id = crate::platform::project_fighter_id(p)
            .unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        return (id, Some(chosen.to_string()));
    }
    (chosen.to_string(), project_file_for(chosen))
}

/// Open a native folder/file picker (rfd) and call back the named JS function with
/// the chosen path (or empty string if cancelled).
/// `start` is what the field already holds: the dialog opens on it (or the nearest folder of
/// it that exists), so Browse continues from the entered location.
fn pick_path(dir: bool, reply_fn: &str, ext: &str, start: &str, proxy: &EventLoopProxy<Ev>) {
    let start = start.trim().trim_matches(|c| c == '"' || c == '\'');
    let from = (!start.is_empty())
        .then(|| crate::platform::nearest_existing_dir(std::path::Path::new(start)))
        .flatten();
    let chosen = if dir {
        let mut d = rfd::FileDialog::new();
        if let Some(f) = &from { d = d.set_directory(f); }
        d.pick_folder()
    } else {
        let mut d = rfd::FileDialog::new();
        if let Some(f) = &from { d = d.set_directory(f); }
        // `ext` may be a comma-separated list (e.g. "ssf,swf,dat") so a single
        // picker can accept every supported input type, matching what the
        // converter reads. Empty = no filter (any file).
        let exts: Vec<&str> = ext.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !exts.is_empty() { d = d.add_filter(exts.join("/"), &exts); }
        // A `.fraytools` pick (launch / the editor) opens in the configured
        // project folder by default, since that's where projects live.
        if ext == "fraytools" && from.is_none() {
            if let Some(start) = resolved_project_dir() {
                d = d.set_directory(start);
            }
        }
        d.pick_file()
    };
    let path = chosen.map(|p| p.display().to_string()).unwrap_or_default();
    // Guard the reply-fn name to a safe identifier so we never inject arbitrary JS.
    if reply_fn.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !reply_fn.is_empty() {
        let _ = proxy.send_event(Ev::Js(format!(
            "window.{f} && {f}({p})", f = reply_fn, p = js_str(&path))));
    }
}

/// Persist the setup wizard form (`{fraymakersRoot, ssf2App, outputDir,
/// miscSsf}`) and report back whether setup is now complete. Marks the config as
/// `configured` so the first-run wizard doesn't reappear. The character is no
/// longer a setup field — it's chosen at launch by picking a `.fraytools` project.
fn save_setup(json: &str, proxy: &EventLoopProxy<Ev>) {
    let mut cfg = crate::config::Config::load();
    if let Some(v) = json_str_field(json, "fraymakersRoot") { cfg.fraymakers_root = v; }
    if let Some(v) = json_str_field(json, "ssf2App")        { cfg.ssf2_app = v; }
    if let Some(v) = json_str_field(json, "outputDir")      { cfg.output_dir = v; }
    if let Some(v) = json_str_field(json, "miscSsf")        { cfg.misc_ssf = v; }
    cfg.configured = true;
    cfg.save();
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onSetupSaved && onSetupSaved({})", config_json())));
}

/// Clear the persisted config and re-route the page to the first-run wizard with
/// freshly autodetected defaults (the Setup screen's "Reset to defaults" button).
fn reset_setup(proxy: &EventLoopProxy<Ev>) {
    crate::config::Config::reset();
    let _ = proxy.send_event(Ev::Js(format!(
        "window.bootRoute && bootRoute({})", config_json())));
}

/// The launch screen's match: player 1 and 2 (a fighter id, a `.fraytools` path, or empty for
/// the default fighter), each player's assist, the stage, and whether to remember
/// them. Resolves each fighter, offers to publish a picked project that isn't built, sets the
/// stage and assists for this boot (FRAY_STAGE / FRAY_ASSIST), and quick-boots the two of them.
fn boot_match(json: &str, w: SharedWriter, cl: SharedCleanup, cn: SharedConn, px: EventLoopProxy<Ev>) {
    let pick = |k: &str| json_str_field(json, k).unwrap_or_default().trim().to_string();
    let (p1, p2, a1, a2, stage) = (pick("p1"), pick("p2"), pick("a1"), pick("a2"), pick("stage"));
    let remember = serde_json::from_str::<serde_json::Value>(json).ok()
        .and_then(|v| v["remember"].as_bool()).unwrap_or(false);
    let mut cfg = crate::config::Config::load();
    // a player with no pick plays the default fighter
    let pick_fighter = |p: &str| if p.is_empty() { (crate::config::DEFAULT_FIGHTER.to_string(), None) } else { launch_target(p) };
    let ((id1, proj1), (id2, proj2)) = (pick_fighter(&p1), pick_fighter(&p2));
    if let Some(root) = crate::platform::fraymakers_root() {
        for (id, proj) in [(&id1, &proj1), (&id2, &proj2)] {
            let Some(project) = proj else { continue };
            if crate::platform::find_custom_package(&root.join("custom"), id, "character").is_none() {
                let _ = px.send_event(Ev::Js(format!(
                    "window.onNotBuilt && onNotBuilt({}, {})", js_str(id), js_str(project))));
                return;
            }
        }
    }
    let or_default = |a: &str| if a.is_empty() { crate::config::DEFAULT_ASSIST.to_string() } else { a.to_string() };
    let assists = if a1.is_empty() && a2.is_empty() { String::new() } else { format!("{},{}", or_default(&a1), or_default(&a2)) };
    for (var, val) in [("FRAY_STAGE", &stage), ("FRAY_ASSIST", &assists)] {
        if val.is_empty() { std::env::remove_var(var); } else { std::env::set_var(var, val); }
    }
    cfg.remember_launch = remember;
    let keep = |v: &str| if remember { v.to_string() } else { String::new() };
    (cfg.launch_p1, cfg.launch_p2, cfg.launch_a1, cfg.launch_a2) = (keep(&p1), keep(&p2), keep(&a1), keep(&a2));
    (cfg.stage, cfg.assist) = (keep(&stage), keep(&assists));
    cfg.save();
    boot_new(w, cl, cn, px, format!("{id1},{id2}"), true);
}

/// The launch screen's stage and assist choices: every custom stage and assist installed in the
/// game's custom folder (found by what each package declares), the defaults, and the remembered
/// picks. Posts `onLaunchContent({...})` back to the page.
fn list_launch_content(proxy: &EventLoopProxy<Ev>) {
    let cfg = crate::config::Config::load();
    let installed = crate::platform::fraymakers_root()
        .map(|r| crate::platform::custom_packages(&r.join("custom"))).unwrap_or_default();
    let ids = |kind: &str| -> Vec<String> {
        let mut v: Vec<String> = installed.iter().filter(|(_, k, _)| k == kind).map(|(id, _, _)| id.clone()).collect();
        v.sort(); v.dedup(); v
    };
    let list = |v: Vec<String>| format!("[{}]", v.iter().map(|s| js_str(s)).collect::<Vec<_>>().join(","));
    let json = format!(
        "{{\"stages\":{},\"assists\":{},\"defaultStage\":{},\"defaultAssist\":{},\"defaultFighter\":{},\"stage\":{},\"p1\":{},\"p2\":{},\"a1\":{},\"a2\":{},\"remember\":{}}}",
        list(ids("stage")), list(ids("assist")),
        js_str(crate::config::DEFAULT_STAGE), js_str(crate::config::DEFAULT_ASSIST), js_str(crate::config::DEFAULT_FIGHTER),
        js_str(if cfg.remember_launch { &cfg.stage } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_p1 } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_p2 } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_a1 } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_a2 } else { "" }),
        cfg.remember_launch);
    let _ = proxy.send_event(Ev::Js(format!("window.onLaunchContent && onLaunchContent({json})")));
}

/// Enumerate the converted `.fraytools` projects in the output dir for the launch
/// modal: each `<output>/<char>/<char>.fraytools` (and any top-level `.fraytools`).
/// Posts `onProjects([{char, path}, …])` back to the page.
fn list_projects(proxy: &EventLoopProxy<Ev>) {
    let dir = crate::config::Config::load().output_dir();
    let mut items: Vec<(String, String, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let proj = if p.is_dir() {
                crate::platform::find_project_file(&p)
            } else if p.extension().map(|x| x == "fraytools").unwrap_or(false) {
                Some(p.clone())
            } else {
                None
            };
            if let Some(proj) = proj {
                if let Some(stem) = proj.file_stem().map(|s| s.to_string_lossy().into_owned()) {
                    // Show the folder that holds the .fraytools, relative as configured
                    // (e.g. "./characters/mario"), not the full path to the file.
                    let folder = proj.parent().unwrap_or(&proj).display().to_string();
                    if !stem.is_empty() { items.push((stem, folder, proj.display().to_string())); }
                }
            }
        }
    }
    items.sort();
    items.dedup();
    let mut json = String::from("[");
    for (i, (c, path, project)) in items.iter().enumerate() {
        if i > 0 { json.push(','); }
        json.push_str(&format!("{{\"char\":{},\"path\":{},\"project\":{}}}", js_str(c), js_str(path), js_str(project)));
    }
    json.push(']');
    let _ = proxy.send_event(Ev::Js(format!("window.onProjects && onProjects({json})")));
}

/// Run an in-process conversion (`{input, output?, name?, miscSsf?, game?}`) on this
/// worker thread, reporting progress + the result back to the convert screen.
fn run_convert(json: &str, proxy: &EventLoopProxy<Ev>) {
    use ssf2_converter::{run_conversion, ConvertOptions};
    let Some(input) = json_str_field(json, "input").filter(|s| !s.is_empty()) else {
        let _ = proxy.send_event(Ev::Js(
            "window.onConvertError && onConvertError(\"no input file selected\")".into()));
        return;
    };
    let cfg = crate::config::Config::load();
    let mut opts = ConvertOptions::new(&input);
    opts.output = json_str_field(json, "output").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from).unwrap_or_else(|| cfg.output_dir());
    opts.name = json_str_field(json, "name").filter(|s| !s.is_empty());
    opts.id = json_str_field(json, "id").filter(|s| !s.is_empty());
    opts.display_name = json_str_field(json, "displayName").filter(|s| !s.is_empty());
    opts.misc_ssf = json_str_field(json, "miscSsf").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| if cfg.misc_ssf.is_empty() { None } else { Some(std::path::PathBuf::from(&cfg.misc_ssf)) });
    // the installed game, whose shared packages hold the items, sounds and effects a fighter
    // borrows: the convert screen's own field, else the SSF2 path the settings keep
    opts.game = json_str_field(json, "game").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from).or_else(|| cfg.ssf2_app());

    if let Err(e) = crate::convert::refuse_output_in_game(&opts.output) {
        let _ = proxy.send_event(Ev::Js(format!(
            "window.onConvertError && onConvertError({})", js_str(&e.to_string()))));
        return;
    }

    let _ = proxy.send_event(Ev::Js(format!(
        "window.onConvertProgress && onConvertProgress({})",
        js_str(&format!("Converting {}…", input)))));

    // (an import keeps the package's own code; a conversion translates it now)
    let (native, from) = (json_str_field(json, "native").as_deref() != Some("fraymakers"), opts.input.clone());
    let ran = if native { crate::native_project::import(opts) } else { run_conversion(opts).inspect(|s| crate::native_project::mark_fraymakers(&crate::native_project::project_folder(s), &from)) };
    match ran {
        Ok(summary) => {
            // Build a JSON result: project dir, chars, .fraytools files, warnings.
            let files: Vec<String> = summary.fraytools_files.iter()
                .map(|p| p.display().to_string()).collect();
            let result = format!(
                "{{\"projectDir\":{},\"characters\":{},\"files\":{},\"warnings\":{}}}",
                js_str(&summary.project_dir.display().to_string()),
                js_array(&summary.characters),
                js_array(&files),
                js_array(&summary.warnings),
            );
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onConvertDone && onConvertDone({result})")));
        }
        Err(e) => {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onConvertError && onConvertError({})", js_str(&e.to_string()))));
        }
    }
}

/// Add the Fraymakers `custom/<Char>` folder to a converted character's
/// `.fraytools` publishFolders (`{char, output}`), reporting the result.
fn add_publish_folder(json: &str, proxy: &EventLoopProxy<Ev>) {
    let cfg = crate::config::Config::load();
    let char_name = json_str_field(json, "char").filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.char_name());
    let output = json_str_field(json, "output").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from).unwrap_or_else(|| cfg.output_dir());
    let char_dir = output.join(&char_name);
    match crate::platform::ensure_fraymakers_publish_folder(&char_name, &char_dir) {
        Ok(rel) => {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onPublishResult && onPublishResult(true, {})",
                js_str(&format!("Added publish folder: {rel}")))));
        }
        Err(e) => {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onPublishResult && onPublishResult(false, {})", js_str(&e))));
        }
    }
}

// Sets an environment variable to a given value if unset
//
// * `key` - The environment variable key 
// * `value` - The value to be set to the environment variable
// * `unset_if_empty` - When true, the environment variable is unset if the value is empty
#[cfg(target_os = "linux")]
fn set_default_env_var(key:&str, value:&str, unset_if_empty:bool) {
    let env_var = std::env::var_os(key);
    if env_var.is_none() {
        std::env::set_var(key, value);
    } else if let Some(v) = env_var {
        if unset_if_empty && v.is_empty() {
            std::env::remove_var(key);
        }
    }
}

// Setting default environment variables to fix rendering issues on linux
#[cfg(target_os = "linux")]
pub(crate) fn apply_default_linux_env_vars() {
    // Using x11 by default
    set_default_env_var("GDK_BACKEND", "x11", true);
    // Hopefully should deal with rendering issues on nvidia gpus
    set_default_env_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1", true);
    set_default_env_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1", true);
}

/// `@@pack:<json>`: the package built from the project's library, in-process, and written to
/// every publish folder the project names (the game's custom folder among them). the same
/// packer the verify gates publish with.
fn run_pack(json: &str, proxy: &EventLoopProxy<Ev>) {
    let Some(project) = json_str_field(json, "project").filter(|s| !s.is_empty()) else {
        let _ = proxy.send_event(Ev::Js("window.onPackResult && onPackResult(false, \"Pick a .fraytools project first.\")".into()));
        return;
    };
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onPackProgress && onPackProgress({})", js_str(&format!("Publishing {project}…")))));
    // an absolute path, whatever the page was handed: the packer resolves the library beside it
    let project = std::fs::canonicalize(&project).map(|p| p.display().to_string()).unwrap_or(project);
    let argv = vec!["--project".to_string(), project.clone()];
    let js = match crate::pack::pack(&argv) {
        Ok(warnings) => {
            let mut msg = format!("Published {project} to its publish folders");
            for w in &warnings { msg.push_str(&format!("\nWarning: {w}")); }
            format!("window.onPackResult && onPackResult(true, {})", js_str(&msg))
        }
        Err(e) => format!("window.onPackResult && onPackResult(false, {})", js_str(&e.to_string())),
    };
    let _ = proxy.send_event(Ev::Js(js));
}

/// JSON array of strings for evaluate_script payloads.
fn js_array(items: &[String]) -> String {
    let mut s = String::from("[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 { s.push(','); }
        s.push_str(&js_str(it));
    }
    s.push(']');
    s
}

/// Try to TCP back into the running session: re-bind the last port + token and wait a few
/// seconds for the engine to dial in again (no relaunch). Succeeds only if a Fraymakers is
/// alive and reconnects; otherwise the page advances its reconnect flow.
fn reconnect_existing(writer: SharedWriter, conn: SharedConn, proxy: EventLoopProxy<Ev>, char_name: String) {
    let (port, token) = conn.lock().ok().map(|g| g.clone()).unwrap_or((0, String::new()));
    if port == 0 {
        let _ = proxy.send_event(Ev::Js("window.onReconnectFailed && onReconnectFailed(\"no_session\")".into()));
        return;
    }
    match crate::ui::reawait(port, &token, 4) {
        Some((reader, w)) => {
            if let Ok(mut g) = writer.lock() { *g = Some(w); }
            // reconnecting to a live match -> don't auto-spawn (the character already exists)
            spawn_reader(reader, proxy.clone(), writer.clone(), None);
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onReconnected && onReconnected({}, {}, false)", port, js_str(&char_name))));
            let _ = proxy.send_event(Ev::Overlay(true));
        }
        None => {
            let _ = proxy.send_event(Ev::Js("window.onReconnectFailed && onReconnectFailed(\"no_session\")".into()));
        }
    }
}

/// Launch a fresh patched engine and wait (bounded) for it to connect. `quick` auto-spawns
/// the test character on the page; regular boots clean for normal play. On failure the page
/// returns to the "Fraymakers doesn't seem to be open" prompt.
fn boot_new(writer: SharedWriter, cleanup: SharedCleanup, conn: SharedConn,
            proxy: EventLoopProxy<Ev>, chosen: String, quick: bool) {
    let (char_name, project) = launch_target(&chosen);
    // a project that was never published has nothing for the game to load: offer to publish it
    // rather than boot into a match that crashes as it spawns the fighter
    if quick && !char_name.is_empty() {
        if let (Some(project), Some(root)) = (&project, crate::platform::fraymakers_root()) {
            if crate::platform::find_custom_package(&root.join("custom"), &char_name, "character").is_none() {
                let _ = proxy.send_event(Ev::Js(format!(
                    "window.onNotBuilt && onNotBuilt({}, {})", js_str(&char_name), js_str(project))));
                return;
            }
        }
    }
    // switching (back) to Fraymakers: flip the console engine (the SSF2 poll branch
    // is gated on GUI_ENGINE, so this also stops it).
    GUI_ENGINE.store(0, Ordering::Relaxed);
    // tear down whatever was there (dead engine + temp files), then patch + launch anew.
    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) {
        c.dispose();
    }
    if let Ok(mut g) = writer.lock() { *g = None; }

    // Stream the bytecode preflight progress into the boot modal as a real bar.
    let pp = proxy.clone();
    let on_progress = move |done: usize, total: usize, label: &str| {
        let _ = pp.send_event(Ev::Js(format!(
            "window.onPatchProgress && onPatchProgress({}, {}, {})",
            done, total, js_str(label))));
    };
    // Quick boot = HEADLESS fast-boot (skip Title, bake the picked custom char); the page
    // sends `spawn <char>` on READY. Regular boot = full (non-headless) Title/UGC boot that
    // is just a live TCP link with no auto-spawn. Both keep active TCP.
    let bake = if quick && !char_name.is_empty() { Some(char_name.as_str()) } else { None };
    match crate::ui::patch_and_launch_with_progress(Some(&on_progress), bake, None) {
        // 60s (was 30): a cold fast-boot can take longer than 30s to dial in, and a timeout
        // here disposes the guard — which KILLS the just-launched engine (looks like a crash).
        // The CLI session uses 45s; give the GUI even more headroom.
        Ok((port, token, mut guard)) => match crate::ui::reawait(port, &token, 60) {
            Some((reader, w)) => {
                if let Ok(mut g) = writer.lock() { *g = Some(w); }
                if let Ok(mut g) = cleanup.lock() { *g = Some(guard); }
                if let Ok(mut g) = conn.lock() { *g = (port, token); }
                // Quick boot fires the shared fastboot launch on READY (host-side, same
                // policy as the CLI); a regular boot doesn't auto-launch.
                let autostart = if quick {
                    crate::fastboot::command(crate::fastboot::Engine::Fraymakers,
                        &crate::fastboot::BootOptions { char_name: Some(char_name.clone()), stage_name: None, full: false })
                } else { None };
                spawn_reader(reader, proxy.clone(), writer.clone(), autostart);
                let _ = proxy.send_event(Ev::Js(format!(
                    "window.onReconnected && onReconnected({}, {}, {})",
                    port, js_str(&char_name), if quick { "true" } else { "false" })));
                let _ = proxy.send_event(Ev::Overlay(true));
            }
            None => {
                guard.dispose(); // kill the engine that never dialed in
                // It may have crashed during boot — show the crash modal if it left a log.
                thread::sleep(Duration::from_millis(450));
                match read_crash_log() {
                    Some(log) => { let _ = proxy.send_event(Ev::Js(crash_js(&log, &[]))); }
                    None => { let _ = proxy.send_event(Ev::Js(
                        "window.onBootFailed && onBootFailed(\"Fraymakers didn’t connect.\")".into())); }
                }
            }
        },
        Err(e) => {
            let msg = e.to_string();
            // The character has never been published — its `.fra` doesn't exist yet.
            // This isn't a "Fraymakers isn't open" situation, so route it to a dedicated
            // modal that can publish the project inline (Export Now) and then re-boot,
            // but only when we can locate the `.fraytools` to publish.
            match (msg.contains("isn't built yet"), project.or_else(|| project_file_for(&char_name))) {
                (true, Some(project)) => {
                    let _ = proxy.send_event(Ev::Js(format!(
                        "window.onNotBuilt && onNotBuilt({}, {})",
                        js_str(&char_name), js_str(&project))));
                }
                _ => {
                    let _ = proxy.send_event(Ev::Js(format!(
                        "window.onBootFailed && onBootFailed({})", js_str(&msg))));
                }
            }
        }
    }
}

/// Boot the patched SSF2 app and attach the live console to it — the SSF2 analogue
/// of `boot_new`. Patches + launches SSF2, waits for the reflection handler, flips
/// the console to SSF2 mode, then auto-spawns the chosen character so the user lands
/// in a live match exactly like the Fraymakers quick-boot. Commands, replies and the
/// matchStatus widget then route through the SSF2 backend (same Command vocabulary).
fn boot_ssf2(cleanup: SharedCleanup, proxy: EventLoopProxy<Ev>, char_name: Option<String>) {
    // tear down whatever engine was running (Fraymakers or a prior SSF2).
    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }

    let pp = proxy.clone();
    let progress = move |done: usize, total: usize, label: &str| {
        let _ = pp.send_event(Ev::Js(format!(
            "window.onPatchProgress && onPatchProgress({}, {}, {})", done, total, js_str(label))));
    };
    progress(1, 4, "patching SSF2…");

    // Bind the loopback server BEFORE launch (the engine dials in from its ctor),
    // patch the app to connect to that port, then launch + accept.
    let port = crate::ssf2_link::pick_port();
    crate::ssf2_link::disconnect();
    let listener = match crate::ssf2_link::bind(port) {
        Ok(l) => l,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("Couldn’t open the SSF2 link port: {e}"))))); return; }
    };
    // Quick boot: bake the chosen char + stage so SSF2 skips the disclaimer/menus and loads
    // straight toward the match (see inject_quickboot). No char chosen → a normal boot.
    let fastboot: Option<(String, String)> = char_name.clone()
        .filter(|c| !c.is_empty())
        .map(|c| (c, crate::config::Config::load().ssf2_stage()));
    let app = match crate::ssf2::install_patched(
        port, fastboot.as_ref().map(|(c, s)| (c.as_str(), s.as_str()))) {
        Ok(a) => a,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("Couldn’t patch SSF2: {e}"))))); return; }
    };
    progress(2, 4, "launching SSF2…");
    let exe = app.join("Contents/MacOS/SSF2");
    let child = match std::process::Command::new(&exe)
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("Couldn’t launch SSF2: {e}"))))); return; }
    };
    // accept the engine's dial-in over TCP (bounded so a no-show can't hang the boot).
    if let Err(e) = crate::ssf2_link::accept_engine(&listener, 30) {
        let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("SSF2 didn’t connect: {e}"))))); return;
    }
    // register the process for window-close teardown (reuses the Cleanup path).
    if let Ok(mut g) = cleanup.lock() { *g = Some(crate::ui::Cleanup::for_engine(child)); }

    // Wait for SSF2's event-driven READY (injected at the boot disclaimer — see
    // inject_ready_signal) before the quick-boot spawn, so it isn't fired into the loading
    // hook (which crashes). Falls back to the responsiveness settle if READY never comes.
    progress(3, 4, "waiting for SSF2 to finish loading…");
    // Quick boot skips the disclaimer (no event READY) → responsiveness heuristic; a normal
    // boot waits for the disclaimer READY. Generous timeout for a cold boot either way.
    let settled = if fastboot.is_some() {
        crate::ssf2_link::wait_ready(10, Duration::from_secs(60))
    } else {
        crate::ssf2_link::wait_ready_signal(Duration::from_secs(60))
    };
    // SSF2 is already connected (accept_engine passed). The responsiveness probe can be
    // flakier under the GUI's event loop than in the CLI, so don't HARD-FAIL on it the way
    // we used to (that's the "stuck then fails at 3/4" report) — match the CLI session, which
    // proceeds and accepts commands anyway. A genuinely-not-ready engine surfaces at spawn.
    if !settled {
        let _ = proxy.send_event(Ev::Js(
            "window.onLine && onLine(\"SYS:SSF2 connected but slow to settle — continuing…\")".into()));
    }
    progress(4, 4, "ready");

    let label = char_name.clone().unwrap_or_default();

    // Auto-spawn (if a character was chosen) happens BEFORE flipping GUI_ENGINE to
    // SSF2 — otherwise the matchStatus poll (gated on GUI_ENGINE) would run during
    // the spawn's resource load and its per-frame file IO would contend with SSF2's
    // async loader, making the spawn flaky. So: spawn with the link to ourselves,
    // THEN turn the console (and its poll) on.
    if let Some(ch) = char_name.filter(|c| !c.is_empty()) {
        // Same shared fastboot policy as the CLI + the Fraymakers GUI — only the transport
        // differs (SSF2 is synchronous RPC, so we fire it inline here rather than on a
        // READY line). `wait_ready` above is the SSF2 analogue of Fraymakers' READY.
        let opts = crate::fastboot::BootOptions { char_name: Some(ch.clone()), stage_name: None, full: false };
        if let Some(cmd) = crate::fastboot::command(crate::fastboot::Engine::Ssf2, &opts) {
            let _ = proxy.send_event(Ev::Line(format!("SYS:Engine ready — spawning {ch}…")));
            let mut target = crate::ssf2_target::Ssf2Target::new();
            match crate::debug_target::run_command(&mut target, &cmd) {
                Ok(Some(reply)) => { let _ = proxy.send_event(Ev::Line(reply)); }
                Ok(None) => {}
                Err(e) => { let _ = proxy.send_event(Ev::Line(format!("SYS:ERR:{e}"))); }
            }
        }
    } else {
        let _ = proxy.send_event(Ev::Line("SYS:SSF2 ready — type `spawn <char>` to start a match.".into()));
    }

    // Now flip the console to SSF2 and drop the page into it. autospawn=false: the
    // spawn already happened here, so the page must not fire a READY auto-spawn.
    GUI_ENGINE.store(1, Ordering::Relaxed);
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onReconnected && onReconnected(0, {}, false, \"SSF2\")", js_str(&label))));
    let _ = proxy.send_event(Ev::Overlay(true));
}

/// Tear down the live engine on request (the status-button "Disconnect"). Fraymakers
/// gets a clean `x` exit (closes the socket) before the process is killed; SSF2's
/// process is killed via its Cleanup. Resets the console to Fraymakers/disconnected
/// and notifies the page WITHOUT triggering the auto-reconnect flow.
fn disconnect_engine(writer: SharedWriter, cleanup: SharedCleanup, proxy: EventLoopProxy<Ev>) {
    if engine_is_ssf2() {
        crate::ssf2_link::disconnect(); // drop the loopback socket
    } else if let Ok(mut g) = writer.lock() {
        if let Some(s) = g.as_mut() { let _ = s.write_all(b"x\n"); let _ = s.flush(); }
        *g = None;
    }
    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }
    tee_overlay("[engine stream ended]"); // the overlay closes with the engine it was over
    GUI_ENGINE.store(0, Ordering::Relaxed);
    let _ = proxy.send_event(Ev::Js("window.onManualDisconnect && onManualDisconnect()".into()));
}

/// Route one SSF2 reply line to the page the same way `spawn_reader` routes the
/// Fraymakers socket: matchStatus → the status widget, everything else → the chat.
/// (SSF2 has no charIcon feed.)
fn route_ssf2_line(line: &str, proxy: &EventLoopProxy<Ev>) {
    if let Some((ch, payload)) = crate::interpreter::channel_payload(line) {
        if ch == "matchStatus" {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onMatchStatus && onMatchStatus({})", js_str(payload))));
        } else if ch == "told" {
            send_told(payload, proxy);
        } else if ch == "ran" {
            send_ran(payload, proxy);
        }
        return; // other channels (charIcon) don't exist on SSF2
    }
    let _ = proxy.send_event(Ev::Line(line.to_string()));
}

/// Read the engine crash log (`<fraymakers>/error.log`) if the engine left one. The boot
/// path deletes it before launch, so its presence after a drop means a real crash. Trimmed
/// to a modal-friendly tail. `None` = no crash log (a clean/transient disconnect).
fn read_crash_log() -> Option<String> {
    let root = crate::config::Config::load().fraymakers_root()?;
    let text = std::fs::read_to_string(root.join("error.log")).ok()?;
    let t = text.trim();
    if t.is_empty() { return None; }
    if t.len() <= 1600 { return Some(t.to_string()); }
    // the tail, cut on a character boundary: the log can carry text that is not ASCII
    let mut start = t.len() - 1600;
    while !t.is_char_boundary(start) { start += 1; }
    Some(format!("…{}", &t[start..]))
}

/// The engine's connection ended. If it left a crash log, surface the crash modal with it;
/// otherwise treat it as a transient drop and let the page run its reconnect flow.
fn engine_gone(proxy: &EventLoopProxy<Ev>, resdiag: &[String]) {
    // give the engine a moment to flush error.log after the socket closes
    thread::sleep(Duration::from_millis(450));
    match read_crash_log() {
        Some(log) => { let _ = proxy.send_event(Ev::Js(crash_js(&log, resdiag))); }
        None => { let _ = proxy.send_event(Ev::Js("window.onDisconnected && onDisconnected()".into())); }
    }
}

/// Build the `onCrash(rawEngineLog, enhancedLog)` call. `enhancedLog` is the host-side
/// Enhanced-log text (interpreter::interpret_crash), built from the intact engine log PLUS
/// the engine's `RESDIAG:` breadcrumbs (the failing resource id). The two views are kept
/// separate on the page: Enhanced (this) vs Engine log (the raw error.log).
fn crash_js(log: &str, resdiag: &[String]) -> String {
    let enhanced = crate::interpreter::interpret_crash(log, resdiag).unwrap_or_default();
    format!("window.onCrash && onCrash({}, {})", js_str(log), js_str(&enhanced))
}

/// Socket bytes -> lines -> event loop (-> page). Routes channel feeds (matchStatus/charIcon)
/// to their widgets and filters per-frame ANIM telemetry out of the chat (it's in the widget).
/// On EOF/error the engine connection is gone -> crash modal (if it crashed) or reconnect.
/// Pump the Fraymakers engine's line stream to the webview. `autostart`, when set, is the
/// shared fastboot command (`fastboot::command`) to fire ONCE the engine reports READY —
/// the GUI's quick-boot match launch, driven host-side via the SAME policy as the CLI so
/// the two never drift (the page no longer launches matches). `None` = a regular/link
/// boot or a reconnect to an already-live match: don't auto-launch.
/// GUI sink for the shared Fraymakers stream router (`session::pump_fray_stream`): routes
/// channel feeds to their widgets, captures RESDIAG breadcrumbs for the crash modal, drops
/// per-frame ANIM telemetry from the chat, fires the quick-boot fastboot launch on READY,
/// and forwards normal lines to the page.
struct GuiStreamSink {
    proxy: EventLoopProxy<Ev>,
    writer: SharedWriter,
    autostart: Option<String>, // the fastboot command, taken once on the first READY
    resdiag: Vec<String>,      // breadcrumbs for the Enhanced (advanced) crash log
    injections_loaded: bool,   // this launch's injections were sent for at its first READY
}
impl crate::session::FrayStreamSink for GuiStreamSink {
    fn on_ready(&mut self) {
        // injections load now, before any match is launched: the game loads them (and their
        // pictures) when it is first sent a line, and that must not be in the middle of a match
        if !self.injections_loaded && std::env::var("PEPTIDE_INJECTIONS").is_ok_and(|v| !v.trim().is_empty()) {
            self.injections_loaded = true;
            if let (Translated::Wire(w), Ok(mut g)) = (translate("e 0"), self.writer.lock()) {
                if let Some(s) = g.as_mut() { write_wire(s, &w); }
            }
        }
        // First READY → fire the shared fastboot launch host-side (quick boot). The READY
        // line itself is still forwarded to the page (on_line) so it flips its status.
        if let Some(cmd) = self.autostart.take() {
            if let Translated::Wire(w) = translate(&cmd) {
                if let Ok(mut g) = self.writer.lock() {
                    if let Some(s) = g.as_mut() {
                        let _ = self.proxy.send_event(Ev::Line("SYS:Engine ready — launching…".into()));
                        write_wire(s, &w);
                    }
                }
            }
        }
    }
    fn on_resdiag(&mut self, line: &str) { self.resdiag.push(line.to_string()); } // enhanced log, not chat
    fn on_channel(&mut self, channel: &str, payload: &str) {
        match channel {
            "charIcon" => {
                // payload = "<slot>:<png-hex>;<palette>" -> recolor + data: URL.
                if let Some((slot, rest)) = payload.split_once(':') {
                    let (hex, palette) = rest.split_once(';').unwrap_or((rest, ""));
                    if let Some(url) = icon_data_url(hex, palette) {
                        let _ = self.proxy.send_event(Ev::Js(format!(
                            "window.onIcon && onIcon({}, {})", js_str(slot), js_str(&url))));
                    }
                }
            }
            "told" => send_told(payload, &self.proxy),
            "ran" => send_ran(payload, &self.proxy),
            _ => {
                let _ = self.proxy.send_event(Ev::Js(format!(
                    "window.onMatchStatus && onMatchStatus({})", js_str(payload))));
            }
        }
    }
    // on_anim: dropped — shown live in the matchStatus widget, not the chat transcript.
    fn on_line(&mut self, raw: &str) {
        // an answer the console is owed is the console's, whatever else is running
        let owed = raw.starts_with("E:") && eval_answered();
        if let Some(tx) = GUI_EVAL.lock().ok().and_then(|g| g.clone()).filter(|_| !owed) {
            // a command Peptide is running reads the game's replies itself; the input frames it plays are its own
            if let Some(v) = raw.strip_prefix("E:") { let _ = tx.send(v.to_string()); return; }
            if raw.starts_with("I:OK") { return; }
        }
        tee_overlay(raw); // mirror to the standalone overlay's tail log (SCRIPTERR/ANIM/etc.)
        let _ = self.proxy.send_event(Ev::Line(raw.to_string()));
    }
    fn on_eof(&mut self) {
        eval_forget();
        // The engine stream ended (crash or quit). The GUI survives to show reconnect, so the
        // overlay's parent-pid watchdog won't fire — write the close marker into its tail log
        // so it tears down too (also covers non-macOS, where the window-vanish poll doesn't run).
        tee_overlay("[engine stream ended]");
        engine_gone(&self.proxy, &self.resdiag);
    }
}

fn spawn_reader(reader: BufReader<TcpStream>, proxy: EventLoopProxy<Ev>,
                writer: SharedWriter, autostart: Option<String>) {
    thread::spawn(move || {
        let mut sink = GuiStreamSink { proxy, writer, autostart, resdiag: Vec::new(), injections_loaded: false };
        crate::session::pump_fray_stream(reader, &mut sink);
    });
}

/// A command from the page: translate (friendly -> wire / hscript) and send it to the
/// engine. Client/Error outcomes are echoed back to the page as SYS lines.
///
/// One chat message may hold several commands separated by blank lines; each is
/// translated and dispatched on its own (in order), so they reach the engine as distinct
/// wire frames with distinct replies. A single (multi-line) command is just the one-block
/// case. See `interpreter::split_commands`.
fn handle_command(text: &str, writer: &SharedWriter, proxy: &EventLoopProxy<Ev>) {
    queue_job(Job::Lines(split_commands(text)), writer, proxy);
}

// what the console is asked to run, run by one worker in the order it was asked: SSF2 answers
// over a link that blocks, and a command Peptide runs itself (a watch, a wait on the frame
// clock) takes as long as the game does, so they run off the window's thread, and a line typed
// meanwhile, or a script, waits its turn instead of overtaking them
enum Job { Lines(Vec<String>), Script(String) }
static JOBS: Mutex<Option<std::sync::mpsc::Sender<(Job, SharedWriter, EventLoopProxy<Ev>)>>> = Mutex::new(None);
fn queue_job(job: Job, writer: &SharedWriter, proxy: &EventLoopProxy<Ev>) {
    let Ok(mut g) = JOBS.lock() else { return };
    let mut item = (job, writer.clone(), proxy.clone());
    if let Some(tx) = g.as_ref() {
        match tx.send(item) { Ok(()) => return, Err(e) => item = e.0 }
    }
    let (tx, rx) = std::sync::mpsc::channel::<(Job, SharedWriter, EventLoopProxy<Ev>)>();
    thread::spawn(move || for (job, w, px) in rx {
        match job {
            Job::Lines(cmds) => for c in &cmds { run_line(c, &w, &px); },
            Job::Script(path) => run_batch(&path, &w, &px),
        }
    });
    let _ = tx.send(item);
    *g = Some(tx);
}

// a command Peptide runs itself borrows the game's eval replies while it reads them (else the
// console would show every sample a watch takes), and only one runs at a time, since a second
// would take the first one's replies
static GUI_EVAL: Mutex<Option<std::sync::mpsc::Sender<String>>> = Mutex::new(None);
static GUI_HOST: Mutex<()> = Mutex::new(());

// the answers the game still owes the console: one for each eval line sent it, and it answers in
// order. they are shown in the console even while a command Peptide runs is reading the game's
// replies, and that command first waits for them, so it never reads an earlier line's answer
// (and a script's `tick` after a `dmg` starts once the damage is set)
static EVAL_OWED: (Mutex<u32>, std::sync::Condvar) = (Mutex::new(0), std::sync::Condvar::new());
fn is_eval_line(l: &str) -> bool { l == "e" || l.starts_with("e ") || l.starts_with("e@") }
/// Send a translated wire line to the game, counting the answers it now owes.
fn write_wire(s: &mut TcpStream, w: &str) {
    let evals = w.lines().filter(|l| is_eval_line(l.trim_start())).count() as u32;
    // counted before it goes, so the answer can never arrive first
    if evals > 0 { if let Ok(mut n) = EVAL_OWED.0.lock() { *n += evals; } }
    let _ = s.write_all(format!("{w}\n").as_bytes());
    let _ = s.flush();
}
/// An eval answer came in: true when it was one the console is owed.
fn eval_answered() -> bool {
    let Ok(mut n) = EVAL_OWED.0.lock() else { return false };
    if *n == 0 { return false; }
    *n -= 1;
    EVAL_OWED.1.notify_all();
    true
}
/// Wait for the answers still owed. Woken by each one as it lands; the cap is only for an answer
/// a game that went away will never send, after which nothing is owed.
fn eval_settle() {
    let Ok(n) = EVAL_OWED.0.lock() else { return };
    if let Ok((mut n, _)) = EVAL_OWED.1.wait_timeout_while(n, Duration::from_secs(3), |n| *n > 0) { *n = 0; }
}
fn eval_forget() { if let Ok(mut n) = EVAL_OWED.0.lock() { *n = 0; } EVAL_OWED.1.notify_all(); }

/// One command, run to its end: on SSF2 through its target; on Fraymakers as the line it is
/// sent as or, for what Peptide runs itself, over the game's socket with its replies, the way
/// the terminal driver runs it. What it says goes to the page.
fn run_line(cmd: &str, writer: &SharedWriter, proxy: &EventLoopProxy<Ev>) {
    if engine_is_ssf2() {
        let mut target = crate::ssf2_target::Ssf2Target::new();
        match crate::debug_target::run_command(&mut target, cmd) {
            Ok(Some(reply)) => route_ssf2_line(&reply, proxy),
            Ok(None) => {}
            Err(e) => {
                tee_overlay(&format!("<< ERR: {e}")); // counted by the overlay, as a session's is
                let _ = proxy.send_event(Ev::Line(format!("SYS:ERR:{e}")));
            }
        }
        return;
    }
    if crate::engine_link::is_host_side(cmd) {
        let Some(mut stream) = writer.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.try_clone().ok())) else {
            let _ = proxy.send_event(Ev::Line("SYS:ERR:no game is connected".into()));
            return;
        };
        let _one = GUI_HOST.lock();
        eval_settle();
        let (tx, rx) = std::sync::mpsc::channel();
        if let Ok(mut g) = GUI_EVAL.lock() { *g = Some(tx); }
        let said = crate::engine_link::run_host_side(&mut stream, cmd, &rx);
        if let Ok(mut g) = GUI_EVAL.lock() { *g = None; }
        if let Some(lines) = said.filter(|l| !l.is_empty()) { let _ = proxy.send_event(Ev::Line(lines.join("\n"))); }
        return;
    }
    match translate(cmd) {
        Translated::Wire(w) => {
            if w.is_empty() { return; }
            if let Ok(mut g) = writer.lock() {
                if let Some(s) = g.as_mut() { write_wire(s, &w); }
            }
        }
        Translated::Client(t) => { let _ = proxy.send_event(Ev::Line(format!("SYS:OUT:{}", t.trim_end_matches('\n')))); }
    }
}

// a script: a file of commands, one a line (blank lines and `#` notes skipped), run in order
// through the same path a typed line takes, as `peptide tell --file` runs one. Stop ends it
// before its next line.
static BATCH_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn run_batch(path: &str, writer: &SharedWriter, proxy: &EventLoopProxy<Ev>) {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!("window.onBatchDone && onBatchDone(0, 0, false, {})", js_str(&format!("{path}: {e}"))))); return; }
    };
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    BATCH_STOP.store(false, Ordering::SeqCst);
    let mut ran = 0;
    for (i, l) in lines.iter().enumerate() {
        if BATCH_STOP.load(Ordering::SeqCst) { break; }
        let _ = proxy.send_event(Ev::Js(format!("window.onBatchLine && onBatchLine({i}, {}, {})", lines.len(), js_str(l))));
        run_line(l, writer, proxy);
        ran += 1;
    }
    let stopped = ran < lines.len();
    let _ = proxy.send_event(Ev::Js(format!("window.onBatchDone && onBatchDone({ran}, {}, {stopped}, \"\")", lines.len())));
}

/// Decode an engine-emitted PNG hex string (`haxe.io.Bytes.toHex`), apply the character's
/// palette-swap map (`<src>><dst> …`, ARGB ints), and return a `data:image/png;base64,…` URL
/// for the matchStatus icon. The base texture is captured un-recolored (the swap is a shader),
/// so we replay the exact-color map here. `None` on malformed/empty hex.
fn icon_data_url(hex: &str, palette: &str) -> Option<String> {
    let bytes = hex_to_bytes(hex)?;
    let png = recolor_png(&bytes, palette).unwrap_or(bytes);
    Some(format!("data:image/png;base64,{}", base64_encode(&png)))
}

/// Hex string -> bytes. `None` on odd length, non-hex chars, or an implausibly short payload.
fn hex_to_bytes(hex: &str) -> Option<Vec<u8>> {
    let h = hex.trim().as_bytes();
    if h.len() < 16 || !h.len().is_multiple_of(2) { return None; }
    let mut bytes = Vec::with_capacity(h.len() / 2);
    let mut i = 0;
    while i < h.len() {
        let hi = (h[i] as char).to_digit(16)?;
        let lo = (h[i + 1] as char).to_digit(16)?;
        bytes.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Some(bytes)
}

/// Parse the palette feed (`"<src>><dst> <src>><dst> …"`, signed decimal ARGB ints) into an
/// exact-color replacement map, dropping identity entries (src == dst — colors this palette
/// leaves unchanged). Empty map => nothing to recolor.
fn parse_palette(s: &str) -> std::collections::HashMap<u32, u32> {
    let mut m = std::collections::HashMap::new();
    for tok in s.split_whitespace() {
        if let Some((a, b)) = tok.split_once('>') {
            if let (Ok(src), Ok(dst)) = (a.parse::<i32>(), b.parse::<i32>()) {
                let (s, d) = (src as u32, dst as u32);
                if s != d { m.insert(s, d); }
            }
        }
    }
    m
}

/// Apply the palette map to a PNG: decode, replace each pixel whose ARGB matches a `src` with its
/// `dst`, re-encode. Colors are `0xAARRGGBB` (alpha high byte). `None` (=> caller keeps the base
/// PNG) when there's nothing to do or the image can't be decoded.
fn recolor_png(png: &[u8], palette: &str) -> Option<Vec<u8>> {
    let map = parse_palette(palette);
    if map.is_empty() { return None; }
    let mut rgba = image::load_from_memory(png).ok()?.to_rgba8();
    for px in rgba.pixels_mut() {
        let [r, g, b, a] = px.0;
        let key = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        if let Some(&d) = map.get(&key) {
            px.0 = [((d >> 16) & 0xff) as u8, ((d >> 8) & 0xff) as u8, (d & 0xff) as u8, ((d >> 24) & 0xff) as u8];
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba).write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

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
    let img = image::load_from_memory(include_bytes!("../assets/icon/peptide-256.png")).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    tao::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    fn png_1px(rgba: [u8; 4]) -> Vec<u8> {
        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba(rgba));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn parse_palette_skips_identity_and_garbage() {
        // -1 is identity (white->white); -65536 (0xFFFF0000 red) -> -16711936 (0xFF00FF00 green).
        let m = parse_palette("-1>-1 -65536>-16711936 junk 5>x");
        assert_eq!(m.len(), 1);
        assert_eq!(m.get(&0xFFFF0000), Some(&0xFF00FF00));
    }

    #[test]
    fn recolor_swaps_exact_argb_colors() {
        let png = png_1px([0xFF, 0x00, 0x00, 0xFF]); // opaque red
        let out = recolor_png(&png, "-65536>-16711936").unwrap(); // red -> green
        let res = image::load_from_memory(&out).unwrap().to_rgba8();
        assert_eq!(res.get_pixel(0, 0).0, [0x00, 0xFF, 0x00, 0xFF]); // now opaque green
    }

    #[test]
    fn recolor_noop_without_palette_keeps_base() {
        let png = png_1px([0x12, 0x34, 0x56, 0xFF]);
        assert!(recolor_png(&png, "").is_none());          // empty map -> caller keeps base
        assert!(recolor_png(&png, "-1>-1").is_none());     // only identity -> nothing to do
    }

    #[test]
    fn icon_data_url_handles_bad_and_passthrough() {
        assert!(icon_data_url("", "").is_none());          // empty hex
        assert!(icon_data_url("zzzz", "").is_none());      // non-hex
        let hexed: String = png_1px([1, 2, 3, 255]).iter().map(|b| format!("{b:02x}")).collect();
        assert!(icon_data_url(&hexed, "").unwrap().starts_with("data:image/png;base64,"));
    }
}

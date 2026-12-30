//! gui — the graphical chat console (the default `peptide` mode): a native window using
//! the system webview (wry) — WKWebView on macOS, WebView2/Edge on Windows, WebKitGTK on
//! Linux. The whole UI is HTML/CSS/JS (src/ui/ partials, Claude dark theme); this file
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
    #[cfg(windows)]
    GameComing,       // the editor's own game is being started: its window is kept off the desktop as it comes up
    #[cfg(windows)]
    PageDied { gone: bool }, // the page's own process ended (`gone`: the web view with it, so no page can be shown again)
    #[cfg(windows)]
    PageBack,         // the page has loaded again after that
    LensSnap,         // glass has appeared over the page: take a picture of the page for it to bend
    ProbeShot(String),          // a probe run asks for a picture of the window, written to this path
    ProbeFrame,                 // ...or for one frame of the page drawn now (a locked screen draws none by itself)
    #[cfg(target_os = "macos")]
    ProbeShotTaken(String, u32, u32, Vec<u8>),      // ...the page's part of it, to have the game laid under on the main thread
    LensGame,         // glass moved over the game's picture: hand it the part under it now
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    GameFrame,      // the game has presented another frame: the view shows it (where the app shows the game's picture)
    Title(String),  // what the main window's title bar says (the open project, or the app's name)
    Menus(String), // what the page's File, Edit and View menus hold, for the system's menu bar (Windows, Linux)
    Panels(String), // the animation editor's panels and which are showing, for the app's View menu
    PaneOpen(String),  // a panel of the editor gets a window of its own: {id, title, x, y, w, h}, measured from the main window's page
    PaneShow(String),  // that window, opened out of sight, is shown at its place now that it has drawn: {id, x, y}
    PaneClose(String), // that panel's window goes
    Peer { from: String, json: String }, // one window's page to others': {to: "main" | "all" | a panel's id, msg}
    PaneDrag { id: String, edge: String }, // a panel's window moved (edge "") or resized from an edge ("e", "sw" ...) by its page, as the system drags a title bar
    CancelClose, // the user chose Cancel in the unsaved-changes close prompt
    #[cfg(target_os = "macos")]
    AskQuit,     // Quit was chosen (its key, the Dock, a logout): the page is asked, as closing the window asks it
    Quit, // the page agrees the app can close (it was asked, and nothing unsaved stands in the way)
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    RecordTick, // capture one composited frame for PEPTIDE_RECORD_MP4
    RecordStop, // flush and close the active PEPTIDE_RECORD_MP4 recording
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
const PLACES_PREFIX: &str = "@@places:";      // @@places:<json{project, folders, yes}> — whether a project may publish to these folders
const PACK_PREFIX: &str = "@@pack:";          // @@pack:<json{project}> — build the .fra in-process
// the script interpreter an injection's Peptide-side script runs in (src/peptide_side)
const SIDE_INTERPRETER: &str = include_str!("../peptide_side/peptide_side.js");
// what that script starts with: `Peptide` and the names beside it
const SIDE_FRAME: &str = include_str!("../peptide_side/frame.js");
/// whether a window may go to `url`: only the page it was made with. any other would have the app's own controls
fn own_page(url: String) -> bool { ["about:", "data:", "blob:"].iter().any(|own| url.starts_with(own)) }
/// what the page fetches from the app
fn served(_id: wry::WebViewId, req: Request<Vec<u8>>, responder: wry::RequestAsyncResponder) {
    responder.respond(crate::lens::serve(&format!("{}{}", req.uri().host().unwrap_or(""), req.uri().path())));
}
const DISCONNECT: &str = "@@disconnect";   // tear down the current engine (status-button menu)

/// Which engine the live console is attached to. The whole console — commands,
/// the matchStatus poll, replies — routes by this so "Launch Peptide" drives
/// Fraymakers OR SSF2 through the identical UI. 0 = Fraymakers, 1 = SSF2.
static GUI_ENGINE: AtomicU8 = AtomicU8::new(0);
/// whether the game shown on the page is the editor's own (Windows: put away when it leaves the page, not given back)
#[cfg(windows)]
static EDITOR_VIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The game the console is attached to, as the target that knows how its engine is reached.
/// Everything the console does goes through this, so it is the one place the engine is read.
fn attached(writer: &SharedWriter, proxy: &EventLoopProxy<Ev>) -> Box<dyn DebugTarget> {
    if GUI_ENGINE.load(Ordering::Relaxed) == 1 {
        Box::new(crate::ssf2_target::Ssf2Target::new())
    } else {
        Box::new(console_target::FraymakersSocket { writer: writer.clone(), proxy: proxy.clone() })
    }
}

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
    // (a window open beside the first keeps its own, in its own folder)
    let own = crate::trail_engine::instance_root();
    if own == crate::platform::peptide_home_dir() { crate::engine_link::default_session_dir() } else { own }.join("gui-out.log")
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
/// `owners`: the window owner names of that game, which the overlay follows.
fn show_overlay(fresh: bool, owners: &'static str) {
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
const TRAIL_SAVE_PREFIX: &str = "@@trail:save:";   // @@trail:save:<json{project, batch|file,text|old,new|add, export?}> — write edits (and pack, for an export), then read again
const TRAIL_PLACE_PREFIX: &str = "@@trail:place:"; // @@trail:place:<json{project, paths, at}> — pictures of the library to put on the timeline
const TRAIL_FILE_PREFIX: &str = "@@trail:file:";   // @@trail:file:<json{project, path}> — one file of the library, to show
// a panel of the animation editor in a window of its own is the same page again, showing that panel alone. the pages
// keep each other current themselves; all that is done here is making and closing the windows and passing their
// messages along
const PANE_OPEN_PREFIX: &str = "@@pane:open:";     // @@pane:open:<json{id, title, x, y, w, h}>
const PANE_SHOW_PREFIX: &str = "@@pane:show:";     // @@pane:show:<json{id, x, y}>
const PANE_CLOSE_PREFIX: &str = "@@pane:close:";   // @@pane:close:<id>
const PEER_PREFIX: &str = "@@peer:";               // @@peer:<json{to, msg}> — handed to the page(s) named, as onPeer(from, msg)
const TRAIL_LIVE_PREFIX: &str = "@@trail:live:";    // @@trail:live:<json{id, animation, respawn}> — the running game session plays that animation (after a respawn, for an export)
const GITHUB_PREFIX: &str = "@@github:";          // @@github:<json{op, project?, ...}> — signing in, the project's repository, syncing it (`github.rs`)
const TRAIL_FILEOP_PREFIX: &str = "@@trail:fileop:"; // @@trail:fileop:<json{project, also, op}> — a library file made, renamed, brought in or trashed, then the project read again
const APP_MENUS_PREFIX: &str = "@@app:menus:"; // @@app:menus:<json[{key, items}]> — the page's menus, for the system's menu bar
const TRAIL_PANELS_PREFIX: &str = "@@trail:panels:"; // @@trail:panels:<json[{id, name, on}]> — what the editor's panels are, for the app's View menu
const TRAIL_ERRORS_CLEAR: &str = "@@trail:errors:clear";      // those put away: only what it reports from here on is told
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
    crate::trail_engine::claim_instance();
    #[cfg(windows)]
    mixer::start();
    thread::spawn(register_link_scheme);
    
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
    // the window opens where it was and as large, or (the first time) roomy and inside the screen
    let kept_place = if overlay { None } else { window_place::kept() };
    if !overlay {
        let (w, h) = match kept_place {
            Some(p) => (p.w, p.h),
            None => window_place::first_size(event_loop.primary_monitor().map(|m| { let s = m.size().to_logical::<f64>(m.scale_factor()); (s.width, s.height) })),
        };
        builder = builder.with_inner_size(LogicalSize::new(w, h));
    }
    let window = builder.build(&event_loop).map_err(|e| io(&e.to_string()))?;
    if let Some(p) = kept_place {
        let screens: Vec<(i32, i32, i32, i32)> = window.available_monitors().map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32)).collect();
        if window_place::on_a_screen(p, &screens) { window.set_outer_position(tao::dpi::PhysicalPosition::new(p.x, p.y)); }
        if p.max { window.set_maximized(true); }
    }
    // (where the window is while it is neither maximized nor minimized: what is kept as it closes)
    let mut place_now = kept_place.or_else(|| if overlay { None } else { window_place::of(&window) });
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
            let mut misses = 0u32; // polls in a row the game did not answer: it has gone away
            loop {
            thread::sleep(Duration::from_millis(200));
            if no_poll { continue; }
            let mut target = attached(&poll_writer, &poll_proxy);
            // first whether the game still answers (a game whose link reports its own end is
            // never asked), which also gates the heavier matchStatus read
            if !target.alive() {
                misses += 1;
                if misses >= 5 {
                    // it stopped answering: treat it as gone, tear down and tell the page
                    // (no auto-reconnect: a game reached by request has no reconnect path)
                    misses = 0;
                    tee_overlay("[engine stream ended]"); // its overlay goes with it
                    GUI_ENGINE.store(0, Ordering::Relaxed);
                    if let Some(mut c) = poll_cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }
                    let _ = poll_proxy.send_event(Ev::Js(
                        "window.onSsf2Closed && onSsf2Closed()".into()));
                }
                continue;
            }
            misses = 0;
            // the matchStatus feed (DebugTarget::match_status), routed to the widget. Whenever
            // a match exists, however it was started, the widget populates.
            if let Ok(Some(line)) = target.match_status() {
                route_reply(&line, &poll_proxy);
            }
            // and what this launch's injections told Peptide, when one has a panel for it
            if injections_listen() {
                if let Ok(Some(line)) = target.told_feed() {
                    route_reply(&line, &poll_proxy);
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
    #[cfg(windows)]
    let ui_html = { let (html, script) = crate::ui_page(Some(crate::lens::SCRIPT_AT)); crate::lens::keep_script(script); html };
    #[cfg(not(windows))]
    let ui_html = crate::ui_page(None).0;
    let pane_html = ui_html.clone();
    let pane_init = init.clone();
    // PEPTIDE_GUI_EVAL=<file.js>: that script runs in the main window's page once it has loaded, so a run from a
    // terminal can drive the page (it reports back with ipc `@@log:<text>`, printed here)
    // (`probeShot(path, then)` writes a picture of the window to path and calls `then(ok)` once it is there.
    // `probeFrames(n, then)` waits n of the page's frames; a hidden page (a locked screen) draws none by itself, so
    // there each one is asked of the app, which has the page draw it. a hidden page holds its css animations at their
    // start, so while hidden they end at once: a picture shows where things come to rest)
    const PROBE_SHOT: &str = "window.probeShot=function(path, then){ (window.__shots=window.__shots||{})[path]=then||function(){}; window.ipc.postMessage('@@probe:shot:'+path); };\
        window.onProbeShot=function(path, ok){ var f=window.__shots&&window.__shots[path]; if(f){ delete window.__shots[path]; f(ok); } };\
        window.probeFrames=function(n, then){ if(n<=0){ then(); return; } var next=function(){ probeFrames(n-1, then); };\
        if(!document.hidden){ requestAnimationFrame(next); return; } window.__frameNext=next; window.ipc.postMessage('@@probe:frame'); };\
        window.onProbeFrame=function(){ var f=window.__frameNext; window.__frameNext=null; if(f) f(); };\
        document.addEventListener('DOMContentLoaded', function(){ var s=document.createElement('style');\
        s.textContent='html[data-probe-hidden] *,html[data-probe-hidden] *::before,html[data-probe-hidden] *::after{animation-duration:0s!important;animation-delay:0s!important;transition-duration:0s!important;transition-delay:0s!important}';\
        document.head.appendChild(s); var vis=function(){ document.documentElement.toggleAttribute('data-probe-hidden', document.hidden); }; vis(); document.addEventListener('visibilitychange', vis); });";
    let init = match std::env::var("PEPTIDE_GUI_EVAL").ok().and_then(|f| std::fs::read_to_string(f).ok()) {
        Some(js) => format!("{init};{PROBE_SHOT}window.addEventListener('load', function(){{ {js}\n }});"),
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
        .with_asynchronous_custom_protocol("peptidelens".into(), served)
        .with_transparent(cfg!(target_os = "macos") && !overlay)
        // (the page drives a game and shows its picture: it is not to be slowed when its window is covered)
        .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
        .with_html(&ui_html)
        .with_navigation_handler(own_page)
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
                thread::spawn(move || reconnect_existing(w, cl, cn, px, ch));
            } else if let Some(json) = b.strip_prefix(BOOT_MATCH) {
                let json = json.to_string();
                thread::spawn(move || boot_match(&json, w, cl, cn, px));
            } else if b.starts_with(BOOT_QUICK) {
                // @@boot:quick[:<char>] — the trailing char (the picked project) is
                // baked as the launch default; absent -> fall back to the config char.
                let chosen = boot_char(b, BOOT_QUICK).unwrap_or_else(|| crate::config::Config::load().char_name());
                thread::spawn(move || boot_new(w, cl, cn, px, chosen, true));
            } else if b.starts_with(BOOT_REGULAR) {
                let chosen = boot_char(b, BOOT_REGULAR).unwrap_or_else(|| crate::config::Config::load().char_name());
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
                let owners = attached(&w, &px).window_owners();
                thread::spawn(move || show_overlay(false, owners));
            } else if b == DISCONNECT {
                thread::spawn(move || disconnect_engine(w, cl, px));
            } else if let Some(slot) = b.strip_prefix("@@icon:") {
                // A character's stock icon for match slot <slot>, via the SAME feature
                // surface (DebugTarget::char_icon). Fraymakers rips the icon over its
                // socket; SSF2 reports no icon (capability gap) so the widget keeps its
                // glyph. Only the transport differs — the feature is one trait method.
                if let Ok(n) = slot.trim().parse::<u32>() {
                    if let Ok(Some(line)) = attached(&ipc_writer, &ipc_proxy).char_icon(n) { route_reply(&line, &ipc_proxy); }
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
            } else if b == "@@record:stop" {
                let _ = px.send_event(Ev::RecordStop);
            } else if let Some(json) = b.strip_prefix(TRAIL_LIVE_PREFIX) {
                let json = json.to_string();
                thread::spawn(move || trail_live_gui_or_session(&json, w, px));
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
    // (a run driven from a terminal keeps its page's frames coming when the window is covered or the screen locked)
    #[cfg(target_os = "macos")]
    if std::env::var_os("PEPTIDE_GUI_EVAL").is_some() { crate::lens::keep_frames_when_hidden(&webview); }




    // the menu bar (macOS): a panel chosen in its View menu is the page's to show or hide
    #[cfg(target_os = "macos")]
    {
        let menu_proxy = event_loop.create_proxy();
        crate::app_menu::install(move |id| {
            if std::env::var("PEPTIDE_MENU_CHECK").ok().as_deref() == Some("1") { eprintln!("menu check: chose {id}"); }
            if id == "quit" { let _ = menu_proxy.send_event(Ev::AskQuit); return; }
            if id == "show-log" { crate::crash_log::reveal(); return; }
            let _ = menu_proxy.send_event(Ev::Js(format!("window.dkMenu && dkMenu({})", js_str(&id))));
        });
        crate::app_menu::check();
    }
    // the menu bar (Windows, Linux): the page says what its menus hold, and takes each choice back
    #[cfg(any(windows, target_os = "linux"))]
    {
        let menu_proxy = event_loop.create_proxy();
        // (the page shows the same menus in its own bar until it hears, with the first it tells, that the system's are up)
        crate::menu_bar::install(&window, move |id| { let _ = menu_proxy.send_event(Ev::Js(format!("window.appMenuPick && appMenuPick({})", js_str(&id)))); });
    }
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    let game_proxy = event_loop.create_proxy();
    // (a crash on another thread is told to the page, which says so and offers the log)
    {
        let crash_proxy = std::sync::Mutex::new(event_loop.create_proxy());
        crate::crash_log::on_crash(move |said| {
            if let Ok(px) = crash_proxy.lock() { let _ = px.send_event(Ev::Js(format!("window.onAppCrash && onAppCrash({})", js_str(&said)))); }
        });
    }
    #[cfg(windows)]
    let (mut page_deaths, mut page_died) = (0, None);
    #[cfg(windows)]
    page_process::watch(&webview, event_loop.create_proxy());
    let mut recorder = std::env::var_os("PEPTIDE_RECORD_MP4")
        .filter(|s| !s.is_empty())
        .and_then(|out| {
            let fps = std::env::var("PEPTIDE_RECORD_FPS")
                .ok()
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(12);
            record::Recorder::start(std::path::PathBuf::from(out), fps, event_loop.create_proxy())
        });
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
                for path in urls.iter().filter_map(|url| url.to_file_path().ok()).filter(|p| opens_file(p)) {
                    eprintln!("peptide: asked to open {}", path.display());
                    *FILE_ASKED.lock().unwrap() = Some(path.clone());
                    ask_open(path, lens_proxy.clone());
                    window.set_focus();
                }
                for id in urls.iter().filter_map(|url| install_asked_by(url.as_str())) {
                    eprintln!("peptide: a link asks to install {id}");
                    *LINK_ASKED.lock().unwrap() = Some(id.clone());
                    let _ = webview.evaluate_script(&install_link_js(&id));
                    window.set_focus();
                }
            }
            Event::UserEvent(Ev::LensGame) => { if let Some(js) = crate::lens::game_shot() { let _ = webview.evaluate_script(&js); } }
            // a probe's picture: the page as WebKit draws it apart from the screen, the game's frame laid under its hole.
            // the page is told once the file is written, so the probe goes on from the picture it asked for
            Event::UserEvent(Ev::ProbeShot(path)) => {
                #[cfg(target_os = "macos")]
                {
                    let px = lens_proxy.clone();
                    crate::lens::page_rgba(&webview, move |w, h, rgba| { let _ = px.send_event(Ev::ProbeShotTaken(path, w, h, rgba)); });
                }
                #[cfg(not(target_os = "macos"))]
                { let _ = webview.evaluate_script(&format!("window.onProbeShot && onProbeShot({}, false)", serde_json::Value::String(path))); }
            }
            Event::UserEvent(Ev::ProbeFrame) => {
                #[cfg(target_os = "macos")]
                {
                    let px = lens_proxy.clone();
                    crate::lens::draw_once(&webview, move || { let _ = px.send_event(Ev::Js("window.onProbeFrame && onProbeFrame()".into())); });
                }
                #[cfg(not(target_os = "macos"))]
                { let _ = webview.evaluate_script("window.onProbeFrame && onProbeFrame()"); }
            }
            #[cfg(target_os = "macos")]
            Event::UserEvent(Ev::ProbeShotTaken(path, w, h, rgba)) => {
                let game = crate::game_view::crop((0.0, 0.0, w as f64, h as f64), 4096);
                let px = lens_proxy.clone();
                std::thread::spawn(move || {
                    let ok = crate::lens::probe_png(std::path::Path::new(&path), w, h, &rgba, game);
                    if let Err(e) = &ok { eprintln!("probe shot {path}: {e}"); }
                    let _ = px.send_event(Ev::Js(format!("window.onProbeShot && onProbeShot({}, {})", serde_json::Value::String(path), ok.is_ok())));
                });
            }
            Event::UserEvent(Ev::LensSnap) => {
                let px = lens_proxy.clone();
                crate::lens::snap(&webview, move |js| { let _ = px.send_event(Ev::Js(js)); });
            }
            Event::UserEvent(Ev::Js(js)) => {
                if js.contains("onReconnected") || js.contains("Failed") || js.contains("crash")
                    || js.contains("onPatchProgress") || js.contains("SSF2") {
                    gui_trace("Ev::Js", &js);
                }
                let _ = webview.evaluate_script(&said(&js));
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
                    // (its page takes a moment to load and draw: it is shown when that is done, `PaneShow`)
                    .with_visible(false)
                    .build(_t);
                let pane_window = match built { Ok(w) => w, Err(e) => { eprintln!("peptide: no window for the {id} panel: {e}"); return; } };
                let (from, px) = (id.clone(), pane_proxy.clone());
                let builder = WebViewBuilder::new()
                    .with_transparent(true)
                    // (loaded while its panel is still in the hand: it takes the keys when it is shown)
                    .with_focused(false)
                    .with_asynchronous_custom_protocol("peptidelens".into(), served)
                    .with_html(&pane_html)
                    .with_navigation_handler(own_page)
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
            Event::UserEvent(Ev::PaneShow(json)) => {
                let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
                if let Some((w, _)) = req["id"].as_str().and_then(|id| panes.get(id)) {
                    let (x, y, scale) = (req["x"].as_f64().unwrap_or(80.0), req["y"].as_f64().unwrap_or(80.0), window.scale_factor());
                    // (windows measures its whole desktop in pixels, whatever each screen's scale: points are worked out from
                    // the main window's screen, not the one this window was made on)
                    #[cfg(windows)]
                    if let Ok(p) = window.inner_position() { w.set_outer_position(tao::dpi::PhysicalPosition::new(p.x as f64 + x * scale, p.y as f64 + y * scale)); }
                    #[cfg(not(windows))]
                    if let Ok(p) = window.inner_position().map(|p| p.to_logical::<f64>(scale)) { w.set_outer_position(LogicalPosition::new(p.x + x, p.y + y)); }
                    w.set_visible(true);
                    w.set_focus();
                }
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
                let js = said(&js);
                if (to == "main" || to == "all") && from != "main" { let _ = webview.evaluate_script(&js); }
                for (id, (_, view)) in panes.iter() { if (to == "all" || to == id) && *id != from { let _ = view.evaluate_script(&js); } }
            }
            // a panel's own window: closing it puts the panel back in the main window; where it is dragged to is the main
            // page's to know, so a panel let go of over a place it can dock snaps in there
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_) | WindowEvent::Moved(_), .. } if window_id == window.id() && !overlay => {
                match window_place::shape(&window) {
                    // (out of sight for now: what it was stays)
                    (_, true) => {}
                    (true, _) => if let Some(p) = place_now.as_mut() { p.max = true; },
                    _ => if let Some(p) = window_place::of(&window) { place_now = Some(p); },
                }
            }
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
                    let (here, main) = (at.to_logical::<f64>(if cfg!(windows) { scale } else { w.scale_factor() }), window.inner_position().map(|p| p.to_logical::<f64>(scale)).unwrap_or(LogicalPosition::new(0.0, 0.0)));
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
                        {
                            EDITOR_VIEW.store(r["source"].is_string(), Ordering::SeqCst);
                            crate::game_view::game_is(r["source"].is_string(), r["source"].as_str().and_then(crate::trail_engine::live_game_pid));
                        }
                        crate::game_view::awake(true);
                        let live = crate::game_view::place(&window, n("x"), n("y"), n("w"), n("h"), r["whole"] == true);
                        // (the editor's own game not up yet: its window is taken the moment it is shown)
                        #[cfg(windows)]
                        if !live && r["source"].is_string() { crate::game_view::wait_for_game(&window); }
                        // (the game's window had the keys as it came up: they are the page's)
                        #[cfg(windows)]
                        if live && crate::game_view::just_taken() && window.is_focused() { let _ = webview.focus(); }
                        if std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some() { eprintln!("game view: placed at {json}, showing a frame: {live}"); }
                        // (elsewhere the game's own window is what is placed, at that size)
                        #[cfg(target_os = "macos")]
                        if r["fit"] == true { crate::game_view::fit(n("w"), n("h"), window.scale_factor()); }
                        // (and behind it, filling the whole stage, the same picture blurred for the glass over it)
                        let around = &r["around"];
                        let g = |k: &str| around[k].as_f64().unwrap_or(0.0);
                        crate::game_view::surround(&window, around.is_object().then(|| (g("x"), g("y"), g("w"), g("h"))));
                        let px = game_proxy.clone();
                        crate::game_view::watch(move || { let _ = px.send_event(Ev::GameFrame); });
                        // (something of the page over the game: on Windows and Linux its window steps out from over the page and is shown as captured)
                        #[cfg(any(windows, target_os = "linux"))]
                        crate::game_view::cover(&window, r["cover"] == true);
                        // (the drawing about to move onto the game's picture is told where the grid is in it)
                        let grid = (live && r["melt"] == true).then(|| crate::game_view::crop((n("x"), n("y"), n("w"), n("h")), 4096)
                            .and_then(|(w, h, px, at)| crate::trail_stage::grid_seen(w as usize, h as usize, &px).map(|(x, y, unit)| {
                                let k = at.2 / w as f64;
                                serde_json::json!({ "x": at.0 + x * k, "y": at.1 + y * k, "unit": unit * k })
                            })).unwrap_or(serde_json::Value::Null));
                        let grid = grid.map(|g| format!(", {g}")).unwrap_or_default();
                        let _ = webview.evaluate_script(&format!("window.onGameView && onGameView({live}{grid})"));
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
            // a click on the game laid in the window: the page plays it by hand, and hears the keys for it
            #[cfg(windows)]
            Event::WindowEvent { event: WindowEvent::MouseInput { state: tao::event::ElementState::Pressed, button: tao::event::MouseButton::Left, .. }, window_id, .. }
                if window_id == window.id() && crate::game_view::clicked() => {
                let _ = webview.focus();
                let _ = webview.evaluate_script("window.onGameClick && onGameClick()");
            }
            #[cfg(windows)]
            Event::UserEvent(Ev::GameComing) => crate::game_view::wait_for_game(&window),
            // the page's process ended: the page is shown again (what was not saved is offered back, as after a crash of
            // the app), unless it keeps ending or the web view went with it
            #[cfg(windows)]
            Event::UserEvent(Ev::PageDied { gone }) => {
                crate::trail_engine::live_stop();
                crate::game_view::stow();
                crate::trail_engine::live_pause(true);
                // (a panel in a window of its own talks to the page that opened it: the new page opens it again)
                panes.clear();
                const LONG_AGO: std::time::Duration = std::time::Duration::from_secs(60);
                if page_died.is_some_and(|at: std::time::Instant| at.elapsed() > LONG_AGO) { page_deaths = 0; }
                page_died = Some(std::time::Instant::now());
                page_deaths += 1;
                if gone || page_deaths > 3 || webview.load_html(&ui_html).is_err() {
                    crate::crash_log::crash_dialog("Peptide's page stopped working. Work that was not saved is offered back when the project is next opened.");
                    let _ = lens_proxy.send_event(Ev::Quit);
                }
            }
            #[cfg(windows)]
            Event::UserEvent(Ev::PageBack) => { let _ = webview.evaluate_script(&format!("window.bootRoute && bootRoute({}); window.onAppCrash && onAppCrash('the page')", config_json())); }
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
            Event::UserEvent(Ev::Menus(json)) => {
                #[cfg(any(windows, target_os = "linux"))]
                if crate::menu_bar::set(&json) { let _ = webview.evaluate_script("window.APP_MENUS_UP || (window.APP_MENUS_UP=true, window.appMenuNative && appMenuNative())"); }
                #[cfg(not(any(windows, target_os = "linux")))]
                let _ = json;
            }
            Event::UserEvent(Ev::Panels(json)) => {
                #[cfg(target_os = "macos")]
                crate::app_menu::set_panels(&json);
                #[cfg(not(target_os = "macos"))]
                let _ = json;
            }
            Event::UserEvent(Ev::Overlay(true)) => {
                // off this thread: replacing one that follows the other game waits for it to close
                let owners = attached(&writer, &lens_proxy).window_owners();
                thread::spawn(move || show_overlay(true, owners));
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
            Event::UserEvent(Ev::CancelClose) => {
                close_asked = false;
            }
            // Quit (its key, the Dock's, a logout): the page is asked, as closing the window asks it. asked again while
            // it is still deciding, nothing more happens (a quit key pressed twice drops nothing)
            #[cfg(target_os = "macos")]
            Event::UserEvent(Ev::AskQuit) => {
                if !close_asked {
                    close_asked = true;
                    let _ = webview.evaluate_script("if (window.onAppClose) { onAppClose(); } else { window.ipc.postMessage('@@app:quit'); }");
                }
            }
            // closing the app: the page is asked first, so changes not yet saved can be saved or dropped by choice. it
            // answers with `@@app:quit`. asked a second time the app closes whatever the page says, so a page that has
            // stopped answering cannot hold the window open
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id == window.id() && !close_asked => {
                close_asked = true;
                let _ = webview.evaluate_script("if (window.onAppClose) { onAppClose(); } else { window.ipc.postMessage('@@app:quit'); }");
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id == window.id() => {
                if let Some(mut rec) = recorder.take() { rec.finish(); }
                if let Some(p) = place_now { window_place::keep(p); }
                // (Live's games go on first: one held still answers nothing, and ends only once it can)
                crate::trail_engine::live_stop();
                crate::trail_engine::live_pause(false);
                // (a game window taken into this one goes back to the game before this one closes; the editor's own game is
                // ended with the app on Windows, so its window stays out of sight until then)
                #[cfg(windows)]
                if EDITOR_VIEW.load(Ordering::SeqCst) { crate::game_view::stow(); } else { crate::game_view::hide(); }
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                crate::game_view::hide();
                // (Live's games end with the app: left running they would play on unseen, sound and all. the window goes
                // first, since a game takes a moment to end)
                window.set_visible(false);
                crate::trail_engine::end_games();
                #[cfg(windows)]
                mixer::end();
                panes.clear();
                if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) {
                    c.dispose();
                }
                #[cfg(target_os = "macos")]
                crate::app_menu::QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Ev::RecordTick) => {
                if let Some(rec) = recorder.as_ref() {
                    rec.capture_frame(&webview);
                }
            }
            Event::UserEvent(Ev::RecordStop) => {
                if let Some(mut rec) = recorder.take() {
                    rec.finish();
                }
            }
            Event::UserEvent(Ev::Quit) => {
                if let Some(mut rec) = recorder.take() { rec.finish(); }
                if let Some(p) = place_now { window_place::keep(p); }
                // (Live's games go on first: one held still answers nothing, and ends only once it can)
                crate::trail_engine::live_stop();
                crate::trail_engine::live_pause(false);
                // (a game window taken into this one goes back to the game before this one closes; the editor's own game is
                // ended with the app on Windows, so its window stays out of sight until then)
                #[cfg(windows)]
                if EDITOR_VIEW.load(Ordering::SeqCst) { crate::game_view::stow(); } else { crate::game_view::hide(); }
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                crate::game_view::hide();
                // (Live's games end with the app: left running they would play on unseen, sound and all. the window goes
                // first, since a game takes a moment to end)
                window.set_visible(false);
                crate::trail_engine::end_games();
                #[cfg(windows)]
                mixer::end();
                panes.clear();
                if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) {
                    c.dispose();
                }
                #[cfg(target_os = "macos")]
                crate::app_menu::QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}


mod about;
mod boot;
mod console_target;
mod ipc;
mod preview;
mod record;
#[cfg(windows)]
mod mixer;
#[cfg(windows)]
mod page_process;
mod window_place;

use boot::*;
// (the overlay sets the same Linux environment before its own window opens)
#[cfg(target_os = "linux")]
pub(crate) use boot::apply_default_linux_env_vars;
use ipc::*;
use preview::*;
pub(crate) use preview::SAVE_LOCK;
pub use ipc::{open_file_at_start, open_link_at_start, opens_file, LINK_SCHEME};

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

/// A game that said it is quitting is given this long to be gone. One that is not by then is ended, or it would stay behind
/// with no window, and Steam would go on showing it as running. (its process says nothing as it ends: it is looked at)
fn see_out(cleanup: &SharedCleanup, grace: Duration) {
    let Some(pid) = cleanup.lock().ok().and_then(|g| g.as_ref().and_then(|c| c.engine_pid())) else { return };
    let until = std::time::Instant::now() + grace;
    loop {
        if let Ok(mut g) = cleanup.lock() {
            let Some(c) = g.as_mut().filter(|c| c.engine_pid() == Some(pid)) else { return };
            if !c.runs(pid) { return; }
            if std::time::Instant::now() >= until { c.dispose(); return; }
        }
        thread::sleep(Duration::from_millis(50));
    }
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
    cleanup: SharedCleanup,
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
    fn on_bye(&mut self) {
        let cleanup = self.cleanup.clone();
        thread::spawn(move || see_out(&cleanup, Duration::from_secs(3)));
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
                writer: SharedWriter, cleanup: SharedCleanup, autostart: Option<String>) {
    thread::spawn(move || {
        let mut sink = GuiStreamSink { proxy, writer, cleanup, autostart, resdiag: Vec::new(), injections_loaded: false };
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
    // (down the one ordered way to the game a session uses: an input timeline goes a line an engine frame)
    crate::engine_link::queue_wire(s, w);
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

/// One command, run to its end by the game the console is attached to. What it says goes to the page.
fn run_line(cmd: &str, writer: &SharedWriter, proxy: &EventLoopProxy<Ev>) {
    match attached(writer, proxy).send(cmd) {
        Ok(Some(reply)) => route_reply(&reply, proxy),
        Ok(None) => {}
        Err(e) => {
            tee_overlay(&format!("<< ERR: {e}")); // counted by the overlay, as a session's is
            let _ = proxy.send_event(Ev::Line(format!("SYS:ERR:{e}")));
        }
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

/// script for the page to run, an error in it handed to the page's own report: one thrown out of
/// here would reach the page's handler with no message and no line.
fn said(js: &str) -> String { format!("try{{ {js}\n}}catch(e){{ window.pageFailed && pageFailed(e); }}") }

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

#[cfg(test)]
#[cfg(unix)]
mod quit_tests {
    use super::*;

    /// a program that runs until it is ended or its input closes
    fn game() -> std::process::Child {
        std::process::Command::new("/bin/sh").args(["-c", "read line"])
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn a_game_that_said_it_quits_is_ended_if_it_stays_and_no_other_is() {
        let stays = game();
        let pid = stays.id();
        let held: SharedCleanup = Arc::new(Mutex::new(Some(crate::ui::Cleanup::for_engine(stays))));
        see_out(&held, Duration::ZERO);
        assert_eq!(held.lock().unwrap().as_ref().unwrap().engine_pid(), None, "it is ended");
        // one that goes by itself is left to
        let mut goes = game();
        drop(goes.stdin.take());
        *held.lock().unwrap() = Some(crate::ui::Cleanup::for_engine(goes));
        see_out(&held, Duration::from_secs(60));
        assert!(held.lock().unwrap().as_ref().unwrap().engine_pid().is_some_and(|p| p != pid));
        // and one launched while the last was still going is not the one that said it
        let last = game();
        let next = game();
        let next_pid = next.id();
        *held.lock().unwrap() = Some(crate::ui::Cleanup::for_engine(last));
        let other = held.clone();
        let seen = thread::spawn(move || see_out(&other, Duration::from_secs(60)));
        *held.lock().unwrap() = Some(crate::ui::Cleanup::for_engine(next));
        if held.lock().unwrap().as_mut().unwrap().runs(next_pid) { drop(held.lock().unwrap().take()); }
        seen.join().unwrap();
    }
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

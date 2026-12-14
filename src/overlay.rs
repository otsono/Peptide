//! overlay — a standalone, semi-transparent debugger HUD that floats over the running
//! game (any engine). It is NOT the Peptide GUI: it's a separate, decoration-less window with a
//! tiny webview that never takes the game's focus, spawned as its own process so
//! it works identically whether the session was started from the CLI (`peptide session`)
//! or the GUI. It just tails the session's `out.log` and renders the live state + the
//! `SCRIPTERR:` stream (the socket-mirrored engine/script errors).
//!
//! It can be dragged and resized inside the game window it sits on, and closed from its own
//! button; where it was left is kept for the next one.
//!
//! `peptide overlay [--log <path>]` — `--log` points at the session mirror to tail
//! (defaults to the standard session `out.log`). The session spawns this for you.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;
use crate::arg_val;

enum Ev {
    Line(String),
    /// Where the game window is: `(x, y, w, h, window)`. The overlay is kept inside that area and
    /// restacked directly above that window, so it rides the game's z-order instead of floating
    /// over every app. macOS sends the window's bounds in screen points with its window number;
    /// Windows sends its client area in pixels with its handle, and Linux its area in pixels with
    /// its X window.
    Follow(f64, f64, f64, f64, i64),
    /// What the page asks for: `ready`, `grab`, `move <dx> <dy>`, `size <dw> <dh>`, `done`,
    /// `collapse`, `expand`, `close`.
    Ui(String),
    /// The game is minimized: the overlay is hidden until it is back.
    #[cfg(any(windows, target_os = "linux"))]
    Hide,
    /// The overlay is done (its game or its session is gone): leave through the event loop.
    #[cfg(windows)]
    Quit,
}

/// End the overlay from one of its threads. On Windows it leaves through the event loop, which
/// closes the webview first: a webview cut off mid-run keeps its browser process around for a
/// while, and the next overlay cannot start its own until that one has gone.
fn leave(_proxy: &tao::event_loop::EventLoopProxy<Ev>) -> ! {
    #[cfg(windows)]
    if _proxy.send_event(Ev::Quit).is_ok() {
        // the event loop ends the process; this thread has nothing left to do
        loop {
            std::thread::park();
        }
    }
    std::process::exit(0)
}

/// How far in from the game window's top-left the overlay starts out, and how big. Where it is
/// dragged and resized to from there is up to the user, inside the game window.
///
/// WIDTH is what an engine error wants: it is a sentence, and the room to say it on one or two
/// lines is width, not height. HEIGHT is kept low -- the overlay sits on top of the game
/// being watched, and a tall panel hides the thing you are trying to look at.
const INSET: f64 = 16.0;
const START_W: f64 = 620.0;
const START_H: f64 = 240.0;
/// The smallest it can be made: its header and one line.
const MIN_W: f64 = 220.0;
const MIN_H: f64 = 96.0;
/// How big it is while collapsed to its icon.
const ICON: f64 = 44.0;
/// Where the overlay's area starts on screen while there is no game window to sit on.
const NO_GAME_AT: (f64, f64) = (8.0, 32.0);

/// Where the overlay is and how big, measured from the top-left of the game's area.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// collapsed to its icon: it keeps its place, and its size for when it is opened again
    icon: bool,
}

impl Layout {
    const START: Layout = Layout { x: INSET, y: INSET, w: START_W, h: START_H, icon: false };

    /// How big it is on screen.
    fn size(self) -> (f64, f64) {
        if self.icon { (ICON, ICON) } else { (self.w, self.h) }
    }

    /// This layout kept inside an area `(w, h)`: no smaller than the least size, no larger than
    /// the area, and wholly within it. With no area there is only the least size to keep to.
    fn within(self, area: Option<(f64, f64)>) -> Layout {
        if self.icon {
            // only the icon's place is held to the area: the size is not on screen
            let (aw, ah) = area.unwrap_or((f64::INFINITY, f64::INFINITY));
            return Layout { x: self.x.clamp(0.0, (aw - ICON).max(0.0)), y: self.y.clamp(0.0, (ah - ICON).max(0.0)), ..self };
        }
        let Some((aw, ah)) = area else {
            return Layout { x: self.x.max(0.0), y: self.y.max(0.0), w: self.w.max(MIN_W), h: self.h.max(MIN_H), ..self };
        };
        let w = self.w.max(MIN_W).min(aw).max(1.0);
        let h = self.h.max(MIN_H).min(ah).max(1.0);
        Layout { x: self.x.clamp(0.0, (aw - w).max(0.0)), y: self.y.clamp(0.0, (ah - h).max(0.0)), w, h, ..self }
    }

    /// Dragged by `(dx, dy)`: the size stays, the place gives way at the area's edges.
    fn moved(self, dx: f64, dy: f64, area: Option<(f64, f64)>) -> Layout {
        Layout { x: self.x + dx, y: self.y + dy, ..self.within(area) }.within(area)
    }

    /// Resized by `(dw, dh)` from its bottom-right corner: the place stays, the size gives way.
    fn resized(self, dw: f64, dh: f64, area: Option<(f64, f64)>) -> Layout {
        let at = self.within(area);
        if at.icon {
            return at;
        }
        let (mut w, mut h) = ((at.w + dw).max(MIN_W), (at.h + dh).max(MIN_H));
        if let Some((aw, ah)) = area {
            w = w.min((aw - at.x).max(1.0));
            h = h.min((ah - at.y).max(1.0));
        }
        Layout { w, h, ..at }.within(area)
    }

    /// Where one starts out over a game whose area is `(w, h)`: no more than half its width and
    /// two fifths of its height, so a small game window is not covered by its own overlay.
    fn start_in(area: (f64, f64)) -> Layout {
        let w = START_W.min(area.0 * 0.5).max(MIN_W);
        let h = START_H.min(area.1 * 0.4).max(MIN_H);
        Layout { w, h, ..Layout::START }.within(Some(area))
    }

    /// The file one game's overlay is kept in: the games' windows are not the same size, so
    /// where an overlay was left over one says nothing about the other.
    fn file(game: &str) -> Option<PathBuf> {
        let game: String = game.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        dirs::cache_dir().map(|d| d.join("peptide").join(format!("overlay-layout-{game}.txt")))
    }

    /// Where the last overlay over this game was left, if one was.
    fn load(game: &str) -> Option<Layout> {
        let text = std::fs::read_to_string(Layout::file(game)?).ok()?;
        let mut n = text.split_whitespace().map(|v| v.parse::<f64>().ok().filter(|v| v.is_finite()));
        Some(Layout { x: n.next()??, y: n.next()??, w: n.next()??, h: n.next()??, icon: n.next().flatten() == Some(1.0) })
    }

    fn save(self, game: &str) {
        let Some(file) = Layout::file(game) else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, format!("{} {} {} {} {}\n", self.x, self.y, self.w, self.h, self.icon as u8));
    }
}

/// How many of the game area's units one of the layout's is: the area comes in pixels on Windows,
/// and in the same points the layout is in everywhere else.
fn unit(window: &tao::window::Window) -> f64 {
    if cfg!(any(windows, target_os = "linux")) { window.scale_factor() } else { 1.0 }
}

/// Put the overlay where its layout says: inside the game's area and just above the game's
/// window when there is one, else near the top-left of the screen.
fn place(window: &tao::window::Window, layout: Layout, game: Option<(f64, f64, f64, f64, i64)>) {
    let Some((gx, gy, gw, gh, game_window)) = game else {
        let at = layout.within(None);
        window.set_outer_position(LogicalPosition::new(NO_GAME_AT.0 + at.x, NO_GAME_AT.1 + at.y));
        window.set_inner_size(LogicalSize::new(at.size().0, at.size().1));
        return;
    };
    let u = unit(window);
    let at = layout.within(Some((gw / u, gh / u)));
    let (x, y, w, h) = (gx + at.x * u, gy + at.y * u, at.size().0 * u, at.size().1 * u);
    #[cfg(windows)]
    win::place_over_game(window, (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32), game_window as isize);
    #[cfg(target_os = "macos")]
    {
        window.set_outer_position(LogicalPosition::new(x, y));
        window.set_inner_size(LogicalSize::new(w, h));
        order_above_game(window, game_window);
    }
    // (the X server's pixels; the window manager keeps it above the game, which it is told it belongs to)
    #[cfg(target_os = "linux")]
    {
        use tao::dpi::{PhysicalPosition, PhysicalSize};
        let _ = game_window;
        window.set_outer_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
        window.set_inner_size(PhysicalSize::new(w.round().max(1.0) as u32, h.round().max(1.0) as u32));
        window.set_visible(true);
    }
}

/// The overlay window's title (how a session finds the window of the overlay it spawned).
const TITLE: &str = "Peptide Overlay";

/// Kills the spawned overlay process when the owning session drops.
pub(crate) struct OverlayGuard(std::process::Child);
impl OverlayGuard {
    /// Whether the overlay is still up (it closes itself from its own button, and with its game).
    pub(crate) fn running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}
impl Drop for OverlayGuard {
    fn drop(&mut self) {
        // asked to close first on Windows, and ended only if it does not (see `leave`)
        #[cfg(windows)]
        win::close_and_wait(&self.0);
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Spawn the overlay for a debug session, tailing `logp`. Engine-agnostic: BOTH the
/// Fraymakers (`link`) and SSF2 (`ssf2_link`) sessions call this with their own log
/// path, so the host-facing overlay feature is shared, not bolted onto one engine. Returns
/// None when disabled (`--no-overlay` / `PEPTIDE_OVERLAY=0`) or if spawn fails — the overlay
/// is cosmetic and must never take a session down. The child also watchdogs `--parent`, so
/// it self-exits on a session SIGKILL where Drop can't run.
/// `owners`: the window owner names of the game this session drives, comma separated (a
/// session knows its own game; the overlay is told, and follows only those windows)
pub(crate) fn spawn_for_session(logp: &std::path::Path, args: &[String], owners: &str) -> Option<OverlayGuard> {
    let off = args.iter().any(|a| a == "--no-overlay")
        || std::env::var("PEPTIDE_OVERLAY").map(|v| v == "0").unwrap_or(false);
    if off {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    std::process::Command::new(exe)
        .arg("overlay")
        .arg("--log")
        .arg(logp)
        .arg("--parent")
        .arg(std::process::id().to_string())
        .arg("--owners")
        .arg(owners)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
        .map(OverlayGuard)
}

/// Minimal JSON string literal (the only host→page payload is one log line).
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// the window owner names this overlay follows (`--owners a,b`, from its session)
static OWNERS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Is `owner` (a window's owning app or process name, lowercased) one this overlay follows? An
/// exact process name (`hl`) or a name containing the word (`Fraymakers`, `SSF2-patched`). NOT
/// "peptide": that is our own overlay window, which would self-attach and drift.
fn owner_wanted(owner: &str) -> bool {
    let want = OWNERS.lock().unwrap_or_else(|e| e.into_inner());
    want.iter().any(|w| owner == *w || (w.len() > 2 && owner.contains(w.as_str())))
}

pub fn run(args: &[String]) -> std::io::Result<()> {
    // (through X11 on Linux, as the app runs, so the game's window can be found and followed under Wayland too)
    #[cfg(target_os = "linux")]
    crate::gui::apply_default_linux_env_vars();
    let log_path = arg_val(args, "--log")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::engine_link::default_session_dir().join("out.log"));
    // which game window this overlay belongs over: the owner names its session named, so two
    // sessions with both games open each follow their own
    let owners = arg_val(args, "--owners").unwrap_or_else(|| "fraymakers,hl".to_string());
    *OWNERS.lock().unwrap_or_else(|e| e.into_inner()) = owners.split(',').map(|o| o.trim().to_lowercase()).filter(|o| !o.is_empty()).collect();
    // the game this overlay's place is kept for: the first name its session gave
    let kept_for = owners.split(',').next().unwrap_or("").trim().to_lowercase();

    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    // a display-only HUD: an accessory app that never comes to the front on its own (no Dock icon,
    // no activation when its window opens), so a session's overlay never takes the user's focus
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Prohibited);
        event_loop.set_activate_ignoring_other_apps(false);
    }
    let proxy = event_loop.create_proxy();

    let builder = WindowBuilder::new();
    #[cfg(windows)]
    let builder = {
        use tao::platform::windows::WindowBuilderExtWindows;
        builder
            // a transparent window still has a surface of its own under the webview, and nothing
            // clears it: left alone it shows white behind the page. erased to black it is clear.
            .with_background_color((0, 0, 0, 0))
            // the frame an undecorated window keeps for its shadow is drawn as an opaque border
            .with_undecorated_shadow(false)
            // a display-only HUD: no taskbar button, and never the active window
            .with_skip_taskbar(true)
            .with_focusable(false)
            // not shown until its page is ready and its game's window is found: shown before
            // that it is a blank window at the corner of the screen
            .with_visible(false)
    };
    // (a display-only HUD on Linux too: no taskbar entry)
    #[cfg(target_os = "linux")]
    let builder = {
        use tao::platform::unix::WindowBuilderExtUnix;
        builder.with_skip_taskbar(true)
    };
    let window = builder
        .with_title(TITLE)
        .with_decorations(false)
        .with_transparent(true)
        // NOT always-on-top: the follow thread restacks the overlay directly above the game
        // window each poll, so it tracks the game's z-order and drops behind whatever app the
        // user switches to (instead of floating over everything — the old disruptive behavior).
        .with_resizable(false)
        .with_focused(false)
        // A starting size only: the follow thread resizes it against the game window as soon as
        // it finds one, and keeps it bounded by it from then on.
        .with_inner_size(LogicalSize::new(396.0, 240.0))
        .build(&event_loop)
        .map_err(|e| std::io::Error::other(e.to_string()))?;

    // Where the last overlay was left. Until a game window is found it is parked near the
    // top-left of the screen; from then on it is kept inside that window.
    let saved = Layout::load(&kept_for);
    let mut layout = saved.unwrap_or(Layout::START).within(None);
    // one with no place kept is sized against its game when the game's window is first found
    let mut fitted = saved.is_some();
    // whether the page has said it is up (Windows waits for that before showing the window)
    let mut ready = cfg!(not(windows));
    let mut grabbed = layout;
    let mut game: Option<(f64, f64, f64, f64, i64)> = None;
    place(&window, layout, game);
    // tao's with_transparent alone leaves the NSWindow opaque on macOS; force it clear.
    #[cfg(target_os = "macos")]
    apply_macos_transparency(&window);

    let html = crate::read_asset("peptide_overlay.html");
    // the page's own controls (drag, resize, close) come back as messages to the event loop
    let page = || {
        let proxy = proxy.clone();
        WebViewBuilder::new()
            .with_transparent(true)
            // a new webview takes focus by default, which makes its window key and its app active
            .with_focused(false)
            // a press on the overlay is its drag or its button, not a click to wake the window first
            .with_accept_first_mouse(true)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let _ = proxy.send_event(Ev::Ui(req.body().clone()));
            })
            .with_html(&html)
    };
    #[cfg(not(target_os = "linux"))]
    let _webview = {
        let build = || page().build(&window);
        // On Windows the webview cannot start while the one of an overlay that was just ended is
        // still shutting down, which is what a session replacing another runs into. It is tried
        // again for a few seconds (nothing signals that the old one has gone).
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut made = build();
        #[cfg(windows)]
        for _ in 0..40 {
            if made.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
            made = build();
        }
        made.map_err(|e| std::io::Error::other(e.to_string()))?
    };
    #[cfg(target_os = "linux")]
    let _webview = {
        use gtk::traits::{ContainerExt, WidgetExt};
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        if let Some(vbox) = window.default_vbox() {
            vbox.show_all();
            page()
                .build_gtk(vbox)
                .map_err(|e| std::io::Error::other(e.to_string()))?
        } else {
            let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
            window.gtk_window().add(&vbox);
            vbox.show_all();
            page()
                .build_gtk(&vbox)
                .map_err(|e| std::io::Error::other(e.to_string()))?
        }
    };

    // Tail the session log on a background thread; forward each line to the webview.
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || tail_log(&log_path, proxy));
    }

    // Attach to the game: pin the overlay to the Fraymakers window's top-left corner and
    // follow it as it moves. Polls a couple of times a second; no-op until the game appears.
    #[cfg(target_os = "macos")]
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            let mut ever_seen = false;
            let mut gone_polls = 0u32;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                match find_game_window() {
                    Some((gx, gy, gw, gh, win_num)) => {
                        ever_seen = true;
                        gone_polls = 0;
                        // Send every poll (not just on move): the restack must be re-applied as
                        // the user focuses other apps, so the overlay keeps riding just above the
                        // game. set_outer_position is idempotent when unchanged.
                        // The event loop places the overlay inside these bounds, where the user
                        // left it.
                        if proxy.send_event(Ev::Follow(gx, gy, gw, gh, win_num)).is_err() {
                            return;
                        }
                    }
                    None => {
                        // The game window vanished. If we'd already attached to it, the engine
                        // crashed or was closed — tear the overlay down too (the GUI/session
                        // process may still be alive, so the pid watchdog alone won't catch
                        // this). A short grace avoids a transient miss during a fullscreen flip.
                        if ever_seen {
                            gone_polls += 1;
                            if gone_polls >= 4 {
                                std::process::exit(0);
                            }
                        }
                    }
                }
            }
        });
    }

    // The same attachment on Windows: the game's window is looked for twice a second until it is
    // there, and from then on the system says each time it moves, so the overlay moves with it.
    #[cfg(windows)]
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || win::follow(proxy));
    }

    // The same attachment on Linux, through the X server. Each change to the game's window is an
    // event there (moved, resized, minimized, closed), so the overlay waits on those rather than
    // polling; only before the game has a window, and for a moment after it closes one, is the
    // window list read again as it changes.
    #[cfg(target_os = "linux")]
    {
        let proxy = proxy.clone();
        let me = lx::own_window(&window);
        std::thread::spawn(move || lx::follow(me, &proxy));
    }

    // Watchdog: when the spawning session dies (incl. SIGKILL, where its Drop guard never
    // runs), tear the overlay down too so no orphaned window is left floating.
    if let Some(parent) = arg_val(args, "--parent").and_then(|p| p.parse::<u32>().ok()) {
        let proxy = proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(1000));
            if !crate::session::pid_alive(parent) {
                leave(&proxy);
            }
        });
    }

    event_loop.run(move |event, _t, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Ev::Line(line)) => {
                let _ = _webview.evaluate_script(&format!("window.push && push({})", json_str(&line)));
            }
            Event::UserEvent(Ev::Follow(x, y, w, h, win)) => {
                game = Some((x, y, w, h, win));
                if !fitted {
                    fitted = true;
                    layout = Layout::start_in((w / unit(&window), h / unit(&window)));
                }
                if ready {
                    place(&window, layout, game);
                }
            }
            Event::UserEvent(Ev::Ui(msg)) => {
                let mut words = msg.split_whitespace();
                let verb = words.next().unwrap_or("");
                let mut num = || words.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0);
                let area = game.map(|(_, _, w, h, _)| (w / unit(&window), h / unit(&window)));
                match verb {
                    // a drag is measured from where it started, so the overlay comes back under
                    // the pointer after being held at an edge
                    "grab" => grabbed = layout.within(area),
                    "move" => layout = grabbed.moved(num(), num(), area),
                    "size" => layout = grabbed.resized(num(), num(), area),
                    "ready" => ready = true,
                    "done" => layout.save(&kept_for),
                    // to its icon and back; opened, it is brought inside the game from wherever
                    // the icon was left
                    "collapse" => layout.icon = true,
                    "expand" => layout = Layout { icon: false, ..layout }.within(area),
                    "close" => *control_flow = ControlFlow::Exit,
                    _ => {}
                }
                if matches!(verb, "collapse" | "expand") {
                    layout.save(&kept_for);
                }
                // the page draws the icon or the panel as the host says, so the two never differ
                if matches!(verb, "ready" | "collapse" | "expand") {
                    let _ = _webview.evaluate_script(&format!("window.setCollapsed && setCollapsed({})", layout.icon));
                }
                // (the first showing on Windows is the page's "ready", once the game is found)
                if matches!(verb, "move" | "size" | "collapse" | "expand") || (cfg!(windows) && verb == "ready" && game.is_some()) {
                    place(&window, layout, game);
                }
            }
            #[cfg(windows)]
            Event::UserEvent(Ev::Hide) => win::hide(&window),
            #[cfg(target_os = "linux")]
            Event::UserEvent(Ev::Hide) => window.set_visible(false),
            #[cfg(windows)]
            Event::UserEvent(Ev::Quit) => {
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

/// Force the overlay's NSWindow to be genuinely transparent. tao's `with_transparent`
/// doesn't reliably clear the macOS window background on its own, so set it directly:
/// non-opaque + clear background + no shadow. The webview (transparent) then composites
/// over the live desktop/game beneath.
#[cfg(target_os = "macos")]
fn apply_macos_transparency(window: &tao::window::Window) {
    use objc2_app_kit::{NSColor, NSWindow};
    use tao::platform::macos::WindowExtMacOS;
    let ptr = window.ns_window();
    if ptr.is_null() {
        return;
    }
    // SAFETY: tao hands back the live NSWindow pointer; objc2's NSWindow is a transparent
    // wrapper over that objc object, so the cast-and-borrow is valid for the call duration.
    unsafe {
        let nsw: &NSWindow = &*(ptr as *const NSWindow);
        nsw.setOpaque(false);
        nsw.setBackgroundColor(Some(&NSColor::clearColor()));
        nsw.setHasShadow(false);
    }
}

/// Restack the overlay directly above the game window (`win_num` = its CG window number) without
/// activating/raising the game or stealing focus. Re-applied each follow poll so the overlay rides
/// the game's z-order: visible over the game when it's frontmost, and dropping behind whatever app
/// the user switches to. Must run on the main (event-loop) thread — NSWindow ops aren't thread-safe.
#[cfg(target_os = "macos")]
fn order_above_game(window: &tao::window::Window, win_num: i64) {
    use objc2_app_kit::{NSWindow, NSWindowOrderingMode};
    use tao::platform::macos::WindowExtMacOS;
    let ptr = window.ns_window();
    if ptr.is_null() {
        return;
    }
    // SAFETY: tao hands back the live NSWindow pointer; objc2's NSWindow is a transparent wrapper
    // over that objc object, valid for the call duration. `orderWindow:relativeTo:` accepts another
    // process's global window number to position relative to (best-effort cross-process ordering).
    unsafe {
        let nsw: &NSWindow = &*(ptr as *const NSWindow);
        nsw.orderWindow_relativeTo(NSWindowOrderingMode::Above, win_num as isize);
    }
}

/// Find the on-screen bounds (x, y, width, height in screen points) + CG window number of the game
/// window via the CoreGraphics window list. Raw CF FFI to dodge the typed wrappers' generics.
/// Returns the first sufficiently-large window owned by the engine process.
#[cfg(target_os = "macos")]
fn find_game_window() -> Option<(f64, f64, f64, f64, i64)> {
    use core_foundation::array::CFArrayRef;
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::window::{kCGWindowBounds, kCGWindowListOptionOnScreenOnly, kCGWindowNumber, kCGWindowOwnerName};
    use std::ffi::c_void;

    const FLOAT64: i64 = 6; // kCFNumberFloat64Type
    const SINT64: i64 = 4; // kCFNumberSInt64Type
    extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> CFArrayRef;
        fn CFArrayGetCount(arr: CFArrayRef) -> isize;
        fn CFArrayGetValueAtIndex(arr: CFArrayRef, idx: isize) -> *const c_void;
        fn CFDictionaryGetValueIfPresent(d: *const c_void, k: *const c_void, v: *mut *const c_void) -> u8;
        fn CFNumberGetValue(n: *const c_void, ty: i64, out: *mut c_void) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    unsafe fn dict_get(d: *const c_void, key: *const c_void) -> Option<*const c_void> {
        let mut out: *const c_void = std::ptr::null();
        if CFDictionaryGetValueIfPresent(d, key, &mut out) != 0 && !out.is_null() {
            Some(out)
        } else {
            None
        }
    }
    unsafe fn dict_num(d: *const c_void, key_name: &str) -> Option<f64> {
        let key = CFString::new(key_name);
        let v = dict_get(d, key.as_concrete_TypeRef() as *const c_void)?;
        let mut n: f64 = 0.0;
        if CFNumberGetValue(v, FLOAT64, &mut n as *mut f64 as *mut c_void) != 0 {
            Some(n)
        } else {
            None
        }
    }
    // The window number is keyed directly on the window dict (not under Bounds), read as an int.
    unsafe fn dict_int(d: *const c_void, key: *const c_void) -> Option<i64> {
        let v = dict_get(d, key)?;
        let mut n: i64 = 0;
        if CFNumberGetValue(v, SINT64, &mut n as *mut i64 as *mut c_void) != 0 {
            Some(n)
        } else {
            None
        }
    }

    unsafe {
        let arr = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, 0);
        if arr.is_null() {
            return None;
        }
        let mut found = None;
        let count = CFArrayGetCount(arr);
        for i in 0..count {
            let dict = CFArrayGetValueAtIndex(arr, i);
            if dict.is_null() {
                continue;
            }
            // owner name == the engine?
            let owner = match dict_get(dict, kCGWindowOwnerName as *const c_void) {
                Some(s) => CFString::wrap_under_get_rule(s as CFStringRef).to_string().to_lowercase(),
                None => continue,
            };
            // Match either engine's game window: Fraymakers runs as the HashLink binary `hl`
            // (or a "Fraymakers" bundle); SSF2 as its own app.
            if !owner_wanted(&owner) {
                continue;
            }
            let Some(bounds) = dict_get(dict, kCGWindowBounds as *const c_void) else { continue };
            let (Some(x), Some(y), Some(w), Some(h)) = (
                dict_num(bounds, "X"),
                dict_num(bounds, "Y"),
                dict_num(bounds, "Width"),
                dict_num(bounds, "Height"),
            ) else {
                continue;
            };
            if w >= 200.0 && h >= 150.0 {
                let win_num = dict_int(dict, kCGWindowNumber as *const c_void).unwrap_or(0);
                found = Some((x, y, w, h, win_num));
                break;
            }
        }
        CFRelease(arr as *const c_void);
        found
    }
}

/// Finding the game's window on Windows and keeping the overlay on it.
#[cfg(windows)]
mod win {
    use super::{owner_wanted, Ev};
    use std::cell::RefCell;
    use std::ptr::null_mut;
    use std::time::Duration;
    use tao::event_loop::EventLoopProxy;
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, KillTimer, SetTimer, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, MSG,
        OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WM_TIMER,
        EnumWindows, GetClientRect, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible, PostMessageW, SetWindowPos, GWL_EXSTYLE, GW_HWNDPREV, GW_OWNER, HWND_NOTOPMOST,
        HWND_TOP, HWND_TOPMOST, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, WM_CLOSE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };

    /// Where a game window is: its client area on screen in pixels `(x, y, w, h)`, or minimized.
    pub enum Placement {
        At(i32, i32, i32, i32),
        Minimized,
    }

    /// the name of the program a window belongs to, lowercased and without its extension
    unsafe fn owner_name(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
    }

    unsafe fn client_area(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut at = POINT { x: 0, y: 0 };
        if GetClientRect(hwnd, &mut rc) == 0 || ClientToScreen(hwnd, &mut at) == 0 {
            return None;
        }
        Some((at.x, at.y, rc.right, rc.bottom))
    }

    unsafe extern "system" fn each_window(hwnd: HWND, found: LPARAM) -> BOOL {
        // a main window: shown, owned by no other window, and not a tool window
        if IsWindowVisible(hwnd) == 0
            || !GetWindow(hwnd, GW_OWNER).is_null()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        {
            return 1;
        }
        if !owner_name(hwnd).is_some_and(|o| owner_wanted(&o)) {
            return 1;
        }
        // big enough to be the game (a minimized window's size says nothing)
        if IsIconic(hwnd) == 0 && !client_area(hwnd).is_some_and(|(_, _, w, h)| w >= 200 && h >= 150) {
            return 1;
        }
        *(found as *mut HWND) = hwnd;
        0
    }

    /// The handle of the game's window: the frontmost main window of a program this overlay follows.
    pub fn find_game_window() -> Option<isize> {
        let mut found: HWND = null_mut();
        unsafe { EnumWindows(Some(each_window), &mut found as *mut HWND as LPARAM) };
        (!found.is_null()).then_some(found as isize)
    }

    /// Where the game's window is now, or None once the handle no longer names a shown window.
    pub fn placement(game: isize) -> Option<Placement> {
        let game = game as HWND;
        unsafe {
            if IsWindow(game) == 0 || IsWindowVisible(game) == 0 {
                return None;
            }
            if IsIconic(game) != 0 {
                return Some(Placement::Minimized);
            }
            client_area(game).map(|(x, y, w, h)| Placement::At(x, y, w, h))
        }
    }

    thread_local! {
        /// the game window the follow thread is watching, and where to say what it does
        static WATCHED: RefCell<Option<(isize, EventLoopProxy<Ev>)>> = const { RefCell::new(None) };
    }

    /// Say where the game's window is now. None once the overlay's own loop has gone, else
    /// whether the window is still there.
    fn report(game: isize, proxy: &EventLoopProxy<Ev>) -> Option<bool> {
        let sent = match placement(game) {
            Some(Placement::At(x, y, w, h)) => proxy.send_event(Ev::Follow(x as f64, y as f64, w as f64, h as f64, game as i64)),
            Some(Placement::Minimized) => proxy.send_event(Ev::Hide),
            None => return Some(false),
        };
        sent.is_ok().then_some(true)
    }

    /// The system's word that a window moved or was sized, or that another window came to the
    /// front (which is when the overlay has to be put back just above the game).
    unsafe extern "system" fn window_event(_hook: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _child: i32, _thread: u32, _time: u32) {
        WATCHED.with(|w| {
            if let Some((game, proxy)) = &*w.borrow() {
                if event == EVENT_SYSTEM_FOREGROUND || (object == OBJID_WINDOW && hwnd as isize == *game) {
                    let _ = report(*game, proxy);
                }
            }
        });
    }

    /// Watch one game window until it goes. False once the overlay's own loop has gone.
    fn watch(game: isize, proxy: &EventLoopProxy<Ev>) -> bool {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(game as HWND, &mut pid);
            WATCHED.with(|w| *w.borrow_mut() = Some((game, proxy.clone())));
            let moved = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, null_mut(), Some(window_event), pid, 0, WINEVENT_OUTOFCONTEXT);
            let front = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(window_event), 0, 0, WINEVENT_OUTOFCONTEXT);
            // no event says a window was closed or put behind another without a change of the
            // front window: those are read ten times a second
            let timer = SetTimer(null_mut(), 0, 100, None);
            let mut there = report(game, proxy);
            let mut msg: MSG = std::mem::zeroed();
            // (the events above arrive inside GetMessageW, on this thread)
            while there == Some(true) && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.message == WM_TIMER {
                    there = report(game, proxy);
                }
                DispatchMessageW(&msg);
            }
            KillTimer(null_mut(), timer);
            for hook in [moved, front] {
                if !hook.is_null() {
                    UnhookWinEvent(hook);
                }
            }
            WATCHED.with(|w| *w.borrow_mut() = None);
            there.is_some()
        }
    }

    /// Keep the overlay with its game: wait for the game's window, watch it until it goes, and
    /// look again. Gone for a couple of seconds after it had been there, the engine crashed or
    /// was closed, so the overlay goes too (the grace covers a window an engine remakes).
    pub fn follow(proxy: EventLoopProxy<Ev>) {
        let mut ever_seen = false;
        let mut gone_polls = 0u32;
        loop {
            let Some(game) = find_game_window() else {
                if ever_seen {
                    gone_polls += 1;
                    if gone_polls >= 4 {
                        super::leave(&proxy);
                    }
                }
                // no event says another program opened a window: the list is read twice a second
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            ever_seen = true;
            gone_polls = 0;
            if !watch(game, &proxy) {
                return;
            }
        }
    }

    /// Put the overlay at `(x, y, w, h)` on screen, in pixels, and directly above the game in the
    /// z-order, without activating either window. Run on every poll, so the overlay shows over
    /// the game and drops behind whatever the user brings in front of the game.
    pub fn place_over_game(window: &tao::window::Window, (x, y, w, h): (i32, i32, i32, i32), game: isize) {
        let (me, game) = (window.hwnd() as HWND, game as HWND);
        unsafe {
            let topmost = |w: HWND| GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            // the overlay is kept above all other windows exactly when the game is
            let game_top = topmost(game);
            if topmost(me) && !game_top {
                SetWindowPos(me, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            // the overlay goes behind whatever is just in front of the game. when that is a window
            // kept above all others and the game is not one, the game leads the ordinary windows,
            // and the overlay goes to the front of those (behind such a window it would become one).
            let above = GetWindow(game, GW_HWNDPREV);
            let (after, order) = if above == me {
                (null_mut(), SWP_NOZORDER)
            } else if above.is_null() {
                (if game_top { HWND_TOPMOST } else { HWND_TOP }, 0)
            } else if topmost(above) && !game_top {
                (HWND_TOP, 0)
            } else {
                (above, 0)
            };
            SetWindowPos(me, after, x, y, w, h, order | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    unsafe extern "system" fn close_overlay_of(hwnd: HWND, pid: LPARAM) -> BOOL {
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == pid as u32 {
            // the overlay's own window, by its title: the process has other windows that are not
            // ours to close
            let mut title = [0u16; 64];
            let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
            if String::from_utf16_lossy(&title[..n]) == super::TITLE {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        1
    }

    /// Ask a spawned overlay to close its window, and give it a moment to go.
    pub fn close_and_wait(overlay: &std::process::Child) {
        use std::os::windows::io::AsRawHandle;
        unsafe {
            EnumWindows(Some(close_overlay_of), overlay.id() as LPARAM);
            WaitForSingleObject(overlay.as_raw_handle() as _, 2000);
        }
    }

    pub fn hide(window: &tao::window::Window) {
        let flags = SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(window.hwnd() as HWND, null_mut(), 0, 0, 0, 0, flags) };
    }
}

/// The game's window on Linux, through the X server: the one the window manager lists whose
/// program is one this overlay follows (by its process's name or the file it was started from).
#[cfg(target_os = "linux")]
mod lx {
    use super::Ev;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, MapState, PropMode, Window};
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    /// The overlay's own window as the X server knows it.
    pub fn own_window(window: &tao::window::Window) -> Option<Window> {
        use gtk::glib::Cast;
        use gtk::prelude::WidgetExt;
        use tao::platform::unix::WindowExtUnix;
        let gdk = window.gtk_window().window()?;
        Some(gdk.downcast::<gdkx11::X11Window>().ok()?.xid() as Window)
    }

    fn atom(conn: &RustConnection, name: &str) -> Option<u32> {
        Some(conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
    }

    /// The program that owns `w`, lowercased: its process's name and the file it was started from.
    fn owner(conn: &RustConnection, w: Window, pid_atom: u32) -> Option<(String, String)> {
        let pid = conn.get_property(false, w, pid_atom, AtomEnum::CARDINAL, 0, 1).ok()?.reply().ok()?.value32()?.next()?;
        if pid == std::process::id() {
            return None;
        }
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_lowercase();
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default();
        Some((comm, exe))
    }

    /// The game's window: the topmost one listed whose program this overlay follows.
    fn find(conn: &RustConnection, root: Window) -> Option<Window> {
        let pid_atom = atom(conn, "_NET_WM_PID")?;
        let list = atom(conn, "_NET_CLIENT_LIST_STACKING")?;
        let windows: Vec<u32> = conn.get_property(false, root, list, AtomEnum::WINDOW, 0, 4096).ok()?.reply().ok()?.value32()?.collect();
        // (the stacking list runs from the bottom up)
        windows.into_iter().rev().find(|&w| owner(conn, w, pid_atom).is_some_and(|(comm, exe)| super::owner_wanted(&comm) || super::owner_wanted(&exe)))
    }

    /// Where the game's window is on the screen, in pixels; None when it is not shown (minimized).
    /// Err when it is gone.
    fn area(conn: &RustConnection, root: Window, w: Window) -> Result<Option<(f64, f64, f64, f64)>, ()> {
        let attrs = conn.get_window_attributes(w).map_err(|_| ())?.reply().map_err(|_| ())?;
        if attrs.map_state != MapState::VIEWABLE {
            return Ok(None);
        }
        let g = conn.get_geometry(w).map_err(|_| ())?.reply().map_err(|_| ())?;
        let on = conn.translate_coordinates(w, root, 0, 0).map_err(|_| ())?.reply().map_err(|_| ())?;
        Ok(Some((on.dst_x as f64, on.dst_y as f64, g.width as f64, g.height as f64)))
    }

    /// Follow the game's window for as long as there is one, telling the event loop where it is.
    pub fn follow(me: Option<Window>, proxy: &tao::event_loop::EventLoopProxy<Ev>) {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Arc;
        let Ok((conn, screen)) = x11rb::connect(None) else { return };
        let Some(root) = conn.setup().roots.get(screen).map(|s| s.root) else { return };
        // (the window list changing is how a game's window appearing is seen)
        let _ = conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE));
        let _ = conn.flush();
        // (counts each time a window is taken up: a game whose window closes has a moment to make it again, and the
        // overlay leaves only if, by then, it has not)
        let taken = Arc::new(AtomicU64::new(0));
        let mut game: Option<Window> = None;
        loop {
            if game.is_none() {
                if let Some(w) = find(&conn, root) {
                    // (its moves, sizes, minimizing and closing come as events from here on; and the window manager
                    // keeps a window that says it belongs to another just above it)
                    let _ = conn.change_window_attributes(w, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY));
                    if let Some(me) = me {
                        let _ = conn.change_property32(PropMode::REPLACE, me, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, &[w]);
                    }
                    let _ = conn.flush();
                    game = Some(w);
                    taken.fetch_add(1, Ordering::SeqCst);
                }
            }
            let mut lost = false;
            if let Some(w) = game {
                let sent = match area(&conn, root, w) {
                    Ok(Some((x, y, wd, ht))) => proxy.send_event(Ev::Follow(x, y, wd, ht, w as i64)),
                    Ok(None) => proxy.send_event(Ev::Hide),
                    Err(()) => {
                        lost = true;
                        Ok(())
                    }
                };
                if sent.is_err() {
                    return;
                }
            }
            // what changes next: the game's window, or the window list (every event queued is looked at: one look at
            // the window then answers them all)
            let Ok(first) = conn.wait_for_event() else { return };
            let mut events = vec![first];
            while let Ok(Some(e)) = conn.poll_for_event() {
                events.push(e);
            }
            lost |= events.iter().any(|e| matches!(e, Event::DestroyNotify(d) if Some(d.window) == game));
            if lost {
                game = None;
                // (the one wait here is the game's grace to make its window again: nothing says it will not)
                let (proxy, taken, was) = (proxy.clone(), taken.clone(), taken.load(Ordering::SeqCst));
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    if taken.load(Ordering::SeqCst) == was {
                        super::leave(&proxy);
                    }
                });
            }
        }
    }
}

/// Follow `path`, emitting each newly appended line. Polls for the file to appear (the
/// session may create it just after spawning us) and re-opens it if it's truncated/rotated
/// (the session truncates `out.log` on each fresh boot).
fn tail_log(path: &Path, proxy: tao::event_loop::EventLoopProxy<Ev>) {
    loop {
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(_) => {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        // bytes consumed from THIS open (BufReader starts at offset 0), used only to detect
        // a shrink (truncation/rotation). Must start at 0 — seeding it with the current file
        // size double-counts every byte we then read and spuriously trips the shrink check.
        let mut len_seen = 0u64;
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    // EOF — detect truncation (file shrank → fresh session), else wait.
                    if let Ok(m) = std::fs::metadata(path) {
                        if m.len() < len_seen {
                            break; // re-open from the top
                        }
                        len_seen = m.len();
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
                Ok(n) => {
                    len_seen += n as u64;
                    let trimmed = line.trim_end();
                    // Close the overlay the moment the engine/TCP goes away — the session
                    // logs this when the stream ends (engine quit, window closed, or the
                    // socket dropped). (peptide itself closing is covered by the pid watchdog.)
                    if trimmed.contains("[engine stream ended]")
                        || trimmed.contains("engine gone")
                        || trimmed.contains("engine exited")
                        || trimmed.contains("[ssf2-session] exit") // SSF2 session's stop marker
                    {
                        leave(&proxy);
                    }
                    if !trimmed.is_empty() && proxy.send_event(Ev::Line(trimmed.to_string())).is_err() {
                        return; // event loop gone
                    }
                }
                Err(_) => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Option<(f64, f64)> = Some((900.0, 520.0));

    #[test]
    fn a_layout_is_kept_inside_the_game() {
        assert_eq!(Layout::START.within(AREA), Layout::START);
        // a game smaller than the overlay: the overlay is the game's size, at its corner
        let small = Layout::START.within(Some((400.0, 200.0)));
        assert_eq!(small, Layout { x: 0.0, y: 0.0, w: 400.0, h: 200.0, icon: false });
        // one left where a larger game had room for it comes back in
        let far = Layout { x: 1500.0, y: 900.0, w: 300.0, h: 120.0, icon: false }.within(AREA);
        assert_eq!(far, Layout { x: 600.0, y: 400.0, w: 300.0, h: 120.0, icon: false });
    }

    #[test]
    fn a_first_overlay_is_sized_against_its_game() {
        // a large game window: the usual size, at the usual inset
        assert_eq!(Layout::start_in((1920.0, 1080.0)), Layout::START);
        // a small one: half its width and two fifths of its height
        assert_eq!(Layout::start_in((640.0, 360.0)), Layout { w: 320.0, h: 144.0, ..Layout::START });
        // never below the least size, and inside the game
        assert_eq!(Layout::start_in((300.0, 200.0)), Layout { w: MIN_W, h: MIN_H, ..Layout::START });
    }

    #[test]
    fn a_drag_stops_at_the_edges_and_keeps_the_size() {
        let at = Layout { x: 100.0, y: 100.0, w: 300.0, h: 120.0, icon: false };
        assert_eq!(at.moved(50.0, -30.0, AREA), Layout { x: 150.0, y: 70.0, ..at });
        assert_eq!(at.moved(-500.0, -500.0, AREA), Layout { x: 0.0, y: 0.0, ..at });
        assert_eq!(at.moved(5000.0, 5000.0, AREA), Layout { x: 600.0, y: 400.0, ..at });
        // with no game there is no edge but the screen's own corner
        assert_eq!(at.moved(5000.0, -500.0, None), Layout { x: 5100.0, y: 0.0, ..at });
    }

    #[test]
    fn a_resize_stops_at_the_edges_and_the_least_size_and_keeps_the_place() {
        let at = Layout { x: 100.0, y: 100.0, w: 300.0, h: 120.0, icon: false };
        assert_eq!(at.resized(40.0, 20.0, AREA), Layout { w: 340.0, h: 140.0, ..at });
        assert_eq!(at.resized(5000.0, 5000.0, AREA), Layout { w: 800.0, h: 420.0, ..at });
        assert_eq!(at.resized(-5000.0, -5000.0, AREA), Layout { w: MIN_W, h: MIN_H, ..at });
    }

    #[test]
    fn an_icon_reaches_the_edges_and_opens_back_inside_at_the_size_it_had() {
        let icon = Layout { x: 100.0, y: 100.0, w: 300.0, h: 120.0, icon: true };
        assert_eq!(icon.size(), (ICON, ICON));
        // it goes where the open panel could not, and its size is untouched
        let cornered = icon.moved(5000.0, 5000.0, AREA);
        assert_eq!(cornered, Layout { x: 900.0 - ICON, y: 520.0 - ICON, ..icon });
        assert_eq!(icon.resized(50.0, 50.0, AREA), icon);
        let opened = Layout { icon: false, ..cornered }.within(AREA);
        assert_eq!(opened, Layout { x: 600.0, y: 400.0, w: 300.0, h: 120.0, icon: false });
    }
}

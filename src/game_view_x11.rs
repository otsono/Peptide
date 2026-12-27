//! the game's view on Linux (X11; Peptide runs its window through X11 there, under Wayland too).
//!
//! the same as on Windows: while nothing of the page lies over the game, its own window is taken into Peptide's as a
//! child laid over the page, so it draws and takes keys as it always does. while something does (`cover`), it is a
//! window of its own again, laid just under Peptide's at the same place, and the page shows it as it is captured: each
//! time the game draws (the X server says so), its picture is read and handed to the page.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use x11rb::connection::Connection;
use x11rb::protocol::composite::{self, ConnectionExt as _};
use x11rb::protocol::damage::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, ImageFormat, StackMode, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// the game's window while Peptide holds it: where it stood before (on the screen), where it was put (page units), and
/// whether it is out from under the page (covered).
struct Taken { game: Window, at: (i16, i16, u16, u16), place: (f64, f64, f64, f64), covered: bool }
thread_local! {
    static TAKEN: RefCell<Option<Taken>> = const { RefCell::new(None) };
    static X: RefCell<Option<(RustConnection, Window)>> = const { RefCell::new(None) };
}
/// what is called for each frame captured while covered (set by `watch`: it asks the main thread to show it)
static EACH: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);
/// the window being captured (0 for none): the capture ends once this no longer names it
static CAPTURING: AtomicU32 = AtomicU32::new(0);
/// the newest frame captured: its size and RGBA rows, top first
type Frame = (u32, u32, Arc<Vec<u8>>);
static CAPTURED: Mutex<Option<Frame>> = Mutex::new(None);
/// where the view lies on the page (page units), for the capture's crops
static PLACE: Mutex<(f64, f64, f64, f64)> = Mutex::new((0.0, 0.0, 0.0, 0.0));

/// the connection to the X server this thread talks over, and the screen's root window.
fn with_x<T>(f: impl FnOnce(&RustConnection, Window) -> Option<T>) -> Option<T> {
    X.with(|x| {
        let mut x = x.borrow_mut();
        if x.is_none() {
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            *x = Some((conn, root));
        }
        let (conn, root) = x.as_ref()?;
        f(conn, *root)
    })
}

fn atom(conn: &RustConnection, name: &str) -> Option<u32> {
    Some(conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
}

/// Peptide's own window as the X server knows it.
fn own_window(window: &tao::window::Window) -> Option<Window> {
    use gtk::glib::Cast;
    use gtk::prelude::WidgetExt;
    use tao::platform::unix::WindowExtUnix;
    let gdk = window.gtk_window().window()?;
    let x11 = gdk.downcast::<gdkx11::X11Window>().ok()?;
    Some(x11.xid() as Window)
}

/// the folders the games run from: a window whose program was started from one of them is the game's.
fn game_folders() -> Vec<String> {
    let mut v = vec![crate::platform::fraymakers_root_or_default().display().to_string()];
    if let Some(ssf2) = crate::config::Config::load().ssf2_app() {
        // (the copy it runs from, beside the game)
        if let Some(beside) = ssf2.parent() { v.push(beside.join(crate::ssf2::ssf2_patched_name()).display().to_string()); }
        v.push(ssf2.display().to_string());
    }
    // (or where that could not go there)
    for d in dirs::cache_dir().into_iter().chain([std::env::temp_dir()]) { v.push(d.join("peptide").join(crate::ssf2::ssf2_patched_name()).display().to_string()); }
    v.retain(|d| d.len() > 1);
    v
}

/// the game's window: one the window manager lists whose program was started from a game's folder (read from how it
/// was started, so a game run through a compatibility layer is found too).
fn game_window(conn: &RustConnection, root: Window) -> Option<Window> {
    let (list, pid_atom) = (atom(conn, "_NET_CLIENT_LIST")?, atom(conn, "_NET_WM_PID")?);
    let folders = game_folders();
    let windows: Vec<u32> = conn.get_property(false, root, list, AtomEnum::WINDOW, 0, 4096).ok()?.reply().ok()?.value32()?.collect();
    windows.into_iter().find(|&w| {
        let pid = conn.get_property(false, w, pid_atom, AtomEnum::CARDINAL, 0, 1).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().and_then(|mut v| v.next()));
        let Some(pid) = pid else { return false };
        if pid == std::process::id() { return false; }
        let started = std::fs::read(format!("/proc/{pid}/cmdline")).map(|b| String::from_utf8_lossy(&b).replace('\0', " ")).unwrap_or_default();
        folders.iter().any(|d| started.contains(d.as_str()))
    })
}

/// the top-level window that holds `w` (the window manager's frame around Peptide's, where there is one).
fn top_of(conn: &RustConnection, root: Window, mut w: Window) -> Window {
    for _ in 0..16 {
        let Some(tree) = conn.query_tree(w).ok().and_then(|c| c.reply().ok()) else { break };
        if tree.parent == root || tree.parent == 0 { break; }
        w = tree.parent;
    }
    w
}

/// nothing has to be done before a game starts here: its window is taken once it is up.
pub fn arm() -> std::io::Result<()> { Ok(()) }
pub fn disarm() {}
pub fn awake(_on: bool) {}
pub fn frame() -> bool { TAKEN.with(|t| t.borrow().is_some()) }
/// `each` is called for every frame captured while the view is covered (from the capture's own thread).
pub fn watch(each: impl Fn() + Send + 'static) {
    if let Ok(mut e) = EACH.lock() { *e = Some(Box::new(each)); }
}
/// (the game's window sits on top of the page here, so there is nothing under the page's glass to blur)
pub fn surround(_window: &tao::window::Window, _at: Option<(f64, f64, f64, f64)>) {}

/// put the game's window at this place in Peptide's (in the page's own units, from its top left). called again, it
/// moves. true once the game's window is there.
pub fn place(window: &tao::window::Window, x: f64, y: f64, w: f64, h: f64, _whole: bool) -> bool {
    let Some(me) = own_window(window) else { return false };
    let scale = window.scale_factor();
    if let Ok(mut p) = PLACE.lock() { *p = (x, y, w, h); }
    with_x(|conn, root| {
        TAKEN.with(|t| {
            let mut t = t.borrow_mut();
            if t.as_ref().is_some_and(|k| conn.get_geometry(k.game).ok().and_then(|c| c.reply().ok()).is_none()) {
                *t = None;      // (the game went: nothing to give back)
                CAPTURING.store(0, Ordering::SeqCst);
            }
            if t.is_none() {
                let game = game_window(conn, root)?;
                let g = conn.get_geometry(game).ok()?.reply().ok()?;
                let on = conn.translate_coordinates(game, root, 0, 0).ok()?.reply().ok()?;
                conn.reparent_window(game, me, 0, 0).ok()?;
                *t = Some(Taken { game, at: (on.dst_x, on.dst_y, g.width, g.height), place: (x, y, w, h), covered: false });
            }
            let k = t.as_mut()?;
            k.place = (x, y, w, h);
            put(conn, root, me, k, scale);
            Some(true)
        })
    })
    .unwrap_or(false)
}

/// lay the game's window where it goes: as a child at its place over the page, or (covered) on the screen at the same
/// spot just under Peptide's window, out of the window manager's hands so it stays exactly there.
fn put(conn: &RustConnection, root: Window, me: Window, k: &Taken, scale: f64) {
    let (x, y, w, h) = k.place;
    let px = |v: f64| (v * scale).round() as i32;
    let size = |v: f64| (v * scale).round().max(1.0) as u32;
    if k.covered {
        let Some(on) = conn.translate_coordinates(me, root, px(x) as i16, px(y) as i16).ok().and_then(|c| c.reply().ok()) else { return };
        let below = top_of(conn, root, me);
        let _ = conn.configure_window(k.game, &ConfigureWindowAux::new().x(on.dst_x as i32).y(on.dst_y as i32).width(size(w)).height(size(h)).sibling(below).stack_mode(StackMode::BELOW));
    } else {
        let _ = conn.configure_window(k.game, &ConfigureWindowAux::new().x(px(x)).y(px(y)).width(size(w)).height(size(h)).stack_mode(StackMode::ABOVE));
    }
    let _ = conn.map_window(k.game);
    let _ = conn.flush();
}

/// whether something of the page lies over the game: then its window leaves Peptide's (a child is always over the page)
/// and is captured each time it draws, for the page to show; else it comes back in as a child.
pub fn cover(window: &tao::window::Window, on: bool) {
    let Some(me) = own_window(window) else { return };
    let scale = window.scale_factor();
    with_x(|conn, root| {
        TAKEN.with(|t| {
            let mut t = t.borrow_mut();
            let k = t.as_mut()?;
            if k.covered == on { return Some(()); }
            k.covered = on;
            if on {
                // (out of the window manager's hands, so it is not given a frame or moved: it is laid exactly under Peptide's)
                conn.change_window_attributes(k.game, &ChangeWindowAttributesAux::new().override_redirect(1)).ok()?;
                conn.reparent_window(k.game, root, 0, 0).ok()?;
                put(conn, root, me, k, scale);
                capture(k.game);
            } else {
                CAPTURING.store(0, Ordering::SeqCst);
                if let Ok(mut c) = CAPTURED.lock() { *c = None; }
                conn.reparent_window(k.game, me, 0, 0).ok()?;
                conn.change_window_attributes(k.game, &ChangeWindowAttributesAux::new().override_redirect(0)).ok()?;
                put(conn, root, me, k, scale);
            }
            Some(())
        })
    });
}

/// capture `game` each time it draws, until `CAPTURING` names another window. on its own connection: the server tells
/// it when the game's window has changed, and it reads the window's picture as the server keeps it.
fn capture(game: Window) {
    CAPTURING.store(game, Ordering::SeqCst);
    std::thread::spawn(move || {
        let Ok((conn, _)) = x11rb::connect(None) else { return };
        if conn.composite_query_version(0, 4).ok().and_then(|c| c.reply().ok()).is_none() { return; }
        if conn.damage_query_version(1, 1).ok().and_then(|c| c.reply().ok()).is_none() { return; }
        // (kept off screen too, so what lies over it does not cut into its picture)
        let _ = conn.composite_redirect_window(game, composite::Redirect::AUTOMATIC);
        let Ok(watch) = conn.generate_id() else { return };
        if conn.damage_create(watch, game, damage::ReportLevel::NON_EMPTY).is_err() { return; }
        let _ = conn.flush();
        let fd = {
            use std::os::fd::AsRawFd;
            conn.stream().as_raw_fd()
        };
        while CAPTURING.load(Ordering::SeqCst) == game {
            // every change waiting is one frame: take them all, then read the picture once
            let mut drew = false;
            while let Ok(Some(e)) = conn.poll_for_event() { if matches!(e, Event::DamageNotify(_)) { drew = true; } }
            if !drew {
                // (nothing to read yet: wait for the server to say something, looking up now and then only to notice the end)
                let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                // SAFETY: polls the connection's own descriptor.
                unsafe { libc::poll(&mut p, 1, 100) };
                continue;
            }
            let _ = conn.damage_subtract(watch, 0u32, 0u32);
            if let Some(f) = grab(&conn, game) {
                if let Ok(mut c) = CAPTURED.lock() { *c = Some((f.0, f.1, Arc::new(f.2))); }
                if let Ok(e) = EACH.lock() { if let Some(e) = e.as_ref() { e(); } }
            }
        }
        let _ = conn.damage_destroy(watch);
        let _ = conn.composite_unredirect_window(game, composite::Redirect::AUTOMATIC);
        let _ = conn.flush();
    });
}

/// what `game` shows now, as RGBA rows top first (read from the picture the server keeps of it).
fn grab(conn: &RustConnection, game: Window) -> Option<(u32, u32, Vec<u8>)> {
    let g = conn.get_geometry(game).ok()?.reply().ok()?;
    let (w, h) = (g.width, g.height);
    if w == 0 || h == 0 { return None; }
    let pixmap = conn.generate_id().ok()?;
    conn.composite_name_window_pixmap(game, pixmap).ok()?;
    let image = conn.get_image(ImageFormat::Z_PIXMAP, pixmap, 0, 0, w, h, !0).ok().and_then(|c| c.reply().ok());
    let _ = conn.free_pixmap(pixmap);
    let image = image?;
    // (a window 24 or 32 deep comes as four bytes a pixel, blue first)
    if image.data.len() < w as usize * h as usize * 4 { return None; }
    let mut rgba = vec![0u8; w as usize * h as usize * 4];
    for (o, i) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(image.data.as_chunks::<4>().0) { o[0] = i[2]; o[1] = i[1]; o[2] = i[0]; o[3] = 255; }
    Some((w as u32, h as u32, rgba))
}

/// the part of the newest captured frame under `at` (page units), as RGBA rows at most `most` on a side, and where on
/// the page that part lies. none while nothing is captured.
pub fn crop(at: (f64, f64, f64, f64), most: usize) -> Option<crate::game_view::Crop> {
    let (fw, fh, px) = CAPTURED.lock().ok()?.clone()?;
    let place = *PLACE.lock().ok()?;
    crate::game_view::crop_of(&px, fw as usize, fh as usize, place, at, most)
}

/// the whole newest captured frame, at most `most` wide, for the page to show where the game is; and where that is.
pub fn covered_frame(most: usize) -> Option<crate::game_view::Crop> {
    let place = *PLACE.lock().ok()?;
    let (fw, fh, px) = CAPTURED.lock().ok()?.clone()?;
    crate::game_view::crop_of(&px, fw as usize, fh as usize, place, place, most)
}

/// give the game its window back as it was: on the screen, in the window manager's hands, where it stood.
pub fn hide() {
    CAPTURING.store(0, Ordering::SeqCst);
    if let Ok(mut c) = CAPTURED.lock() { *c = None; }
    let Some(k) = TAKEN.with(|t| t.borrow_mut().take()) else { return };
    with_x(|conn, root| {
        conn.get_geometry(k.game).ok()?.reply().ok()?;      // (a game that has gone is left alone)
        conn.reparent_window(k.game, root, k.at.0, k.at.1).ok()?;
        conn.change_window_attributes(k.game, &ChangeWindowAttributesAux::new().override_redirect(0)).ok()?;
        conn.configure_window(k.game, &ConfigureWindowAux::new().x(k.at.0 as i32).y(k.at.1 as i32).width(k.at.2 as u32).height(k.at.3 as u32)).ok()?;
        conn.map_window(k.game).ok()?;
        conn.flush().ok()
    });
}

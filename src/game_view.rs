//! the running game's picture inside Peptide's own window, on the test page.
//!
//! macOS: the game loads a small library as it starts (`src/frametap/`), which copies each
//! frame the game presents into a surface on the graphics card and says in a small file which
//! surface that is. a layer laid over the page shows that surface, redrawn each time the game
//! has presented another frame: the game's own picture at the game's own rate, with nothing
//! copied through the page.
//!
//! Windows and Linux (X11): the game's own window is taken into Peptide's, as a child laid over
//! the page at the place kept for it, and given back as it was when the view goes. it is still
//! the game's window, so it draws and takes keys as it always does. while something of the page
//! lies over it (glass, a menu, a dialog) it steps out to just under Peptide's window and the
//! page shows it as captured, so nothing sits between the player and the game while playing.
//!
//! other systems have no such view yet: there the game keeps its own window.

/// a part of the game's picture handed to the page: its size, RGBA rows top first, and where on the page it lies
pub type Crop = (u32, u32, Vec<u8>, (f64, f64, f64, f64));

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
pub use win::*;
#[cfg(target_os = "linux")]
#[path = "game_view_x11.rs"]
mod lin;
#[cfg(target_os = "linux")]
pub use lin::*;

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, MainThreadMarker};
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[link(name = "IOSurface", kind = "framework")]
    extern "C" {
        fn IOSurfaceLookup(id: u32) -> *mut c_void;
        fn IOSurfaceLock(s: *mut c_void, options: u32, seed: *mut u32) -> i32;
        fn IOSurfaceUnlock(s: *mut c_void, options: u32, seed: *mut u32) -> i32;
        fn IOSurfaceGetBaseAddress(s: *mut c_void) -> *const u8;
        fn IOSurfaceGetBytesPerRow(s: *mut c_void) -> usize;
        fn IOSurfaceGetWidth(s: *mut c_void) -> usize;
        fn IOSurfaceGetHeight(s: *mut c_void) -> usize;
    }
    extern "C" {
        fn CFRelease(cf: *const c_void);
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    /// the clock the game's library stamps each frame with (the same one under Rosetta, in nanoseconds)
    const UPTIME_RAW: u32 = 8;
    fn now_ns() -> u64 {
        // SAFETY: a plain clock read.
        unsafe { clock_gettime_nsec_np(UPTIME_RAW) }
    }

    /// the library the game loads, as it was built (`src/frametap/build.sh`).
    const TAP: &[u8] = include_bytes!("frametap/frametap.dylib");
    /// the one for a game that draws through the system's own OpenGL context (`frametap/airtap.m`).
    const AIR_TAP: &[u8] = include_bytes!("frametap/airtap.dylib");
    static WATCHING: AtomicBool = AtomicBool::new(false);

    /// a colour as Core Graphics has it, only ever pointed at
    #[repr(C)]
    struct CgColor([u8; 0]);
    // SAFETY: named as the system names it, and never read here.
    unsafe impl objc2::RefEncode for CgColor { const ENCODING_REF: objc2::Encoding = objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGColor", &[])); }

    // `view` is the sharp picture; `around`, when the page asks for it, the same frames blurred and enlarged behind it
    // `at` is where the view was put (page units) and whether it shows the whole picture
    struct Shown { view: Retained<NSView>, around: Option<Retained<NSView>>, surface: *mut c_void, id: u32, at: (f64, f64, f64, f64, bool) }
    thread_local! { static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) }; }

    fn home() -> PathBuf {
        std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide")
    }
    static INSTALLED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    fn write_if_changed(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        if path.exists() && INSTALLED.lock().ok().is_some_and(|g| g.iter().any(|p| p == path)) {
            return Ok(());
        }
        if std::fs::read(path).ok().as_deref() != Some(bytes) {
            let tmp = path.with_extension(format!("dylib.{}", std::process::id()));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, path)?;
        }
        if let Ok(mut g) = INSTALLED.lock() {
            let p = path.to_path_buf();
            if !g.iter().any(|x| x == &p) { g.push(p); }
        }
        Ok(())
    }

    /// the file the game's library writes: which surface, its size, how many frames. (the game started for testing
    /// writes this one; a game kept for the editor writes one of its own, in its session's folder)
    pub fn info_path() -> PathBuf { crate::trail_engine::instance_root().join("frametap.bin") }
    static SOURCE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    /// which game's frames the view shows: the file that game's library writes.
    pub fn set_source(file: PathBuf) { if let Ok(mut s) = SOURCE.lock() { *s = Some(file); } }
    fn source() -> PathBuf { SOURCE.lock().ok().and_then(|s| s.clone()).unwrap_or_else(info_path) }
    /// what a game is started with so that it shares its frames into `file`: the library, written out beside
    /// Peptide's own files, and where to write.
    pub fn tap_env(file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> {
        let lib = home().join("frametap.dylib");
        if std::fs::create_dir_all(home()).is_err() { return Vec::new(); }
        if write_if_changed(&lib, TAP).is_err() { return Vec::new(); }
        vec![("PEPTIDE_ENGINE_INSERT", lib.into_os_string()), ("PEPTIDE_FRAMETAP", file.as_os_str().to_os_string()), ("PEPTIDE_FRAMETAP_HIDE", "1".into())]
    }

    /// the same for SSF2: its library, where to write, and its window drawn through the graphics
    /// card (the only way its frames can be taken from it).
    pub fn tap_env_ssf2(file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> {
        let lib = home().join("airtap.dylib");
        if std::fs::create_dir_all(home()).is_err() { return Vec::new(); }
        if write_if_changed(&lib, AIR_TAP).is_err() { return Vec::new(); }
        vec![("PEPTIDE_SSF2_INSERT", lib.into_os_string()), ("PEPTIDE_FRAMETAP", file.as_os_str().to_os_string()), ("PEPTIDE_SSF2_RENDER", "direct".into()), ("PEPTIDE_FRAMETAP_HIDE", "1".into())]
    }

    /// what that file says now: `(surface, width, height, frames)`, once the game has shared a frame.
    pub fn info() -> Option<(u32, u32, u32, u64)> {
        let b = std::fs::read(source()).ok()?;
        if b.len() < 24 || b[0..4] != 0x5045_5054u32.to_le_bytes() { return None; }
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let frames = u64::from_le_bytes(b[16..24].try_into().ok()?);
        (u(4) != 0).then(|| (u(4), u(8), u(12), frames))
    }

    /// when the game's library finished copying its newest frame (its clock, nanoseconds), where it says.
    fn presented_ns() -> Option<u64> {
        let b = std::fs::read(source()).ok()?;
        (b.len() >= 40).then(|| u64::from_le_bytes(b[32..40].try_into().unwrap_or_default())).filter(|&t| t != 0)
    }

    /// with `PEPTIDE_GAME_VIEW_LATENCY` set: how long after the game presented a frame it was noticed here and handed to
    /// the view, summed up every few seconds on stderr.
    struct Lag { noticed: Vec<u64>, shown: Vec<u64> }
    static LAG: std::sync::Mutex<Lag> = std::sync::Mutex::new(Lag { noticed: Vec::new(), shown: Vec::new() });
    static NOTICED_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    fn lag_on() -> bool { std::env::var_os("PEPTIDE_GAME_VIEW_LATENCY").is_some() }
    fn lag_note(shown_ns: u64) {
        let Some(at) = presented_ns() else { return };
        let Ok(mut l) = LAG.lock() else { return };
        let noticed = NOTICED_NS.load(Ordering::SeqCst);
        if noticed >= at { l.noticed.push(noticed - at); }
        if shown_ns >= at { l.shown.push(shown_ns - at); }
        if l.shown.len() >= 240 {
            let sum = |v: &mut Vec<u64>| { v.sort_unstable(); let q = |p: f64| v[((v.len() - 1) as f64 * p) as usize] as f64 / 1e6;
                if v.is_empty() { String::from("-") } else { format!("p50 {:.2} p95 {:.2} max {:.2} ms", q(0.5), q(0.95), q(1.0)) } };
            let (a, b) = (sum(&mut l.noticed), sum(&mut l.shown));
            eprintln!("game view: present -> noticed {a}; present -> handed to the view {b}");
            l.noticed.clear(); l.shown.clear();
        }
    }

    /// have the next game Peptide starts load the library: it is written out beside Peptide's own
    /// files, and the launch is told where it is and where to write what it shares.
    pub fn arm() -> std::io::Result<()> {
        let lib = home().join("frametap.dylib");
        std::fs::create_dir_all(home())?;
        let tap = info_path();
        if let Some(dir) = tap.parent() { std::fs::create_dir_all(dir)?; }
        write_if_changed(&lib, TAP)?;
        std::env::set_var("PEPTIDE_ENGINE_INSERT", &lib);
        std::env::set_var("PEPTIDE_FRAMETAP", tap);
        std::env::set_var("PEPTIDE_FRAMETAP_HIDE", "1");
        Ok(())
    }
    /// the next game starts as it always has.
    pub fn disarm() {
        std::env::remove_var("PEPTIDE_ENGINE_INSERT");
        std::env::remove_var("PEPTIDE_FRAMETAP");
        std::env::remove_var("PEPTIDE_FRAMETAP_HIDE");
    }

    /// put the view at this place in the window (in the page's own units, from its top left), under
    /// the page. called again, it moves. true once there is a frame of the game's to show in it.
    pub fn place(window: &tao::window::Window, x: f64, y: f64, w: f64, h: f64, whole: bool) -> bool {
        use tao::platform::macos::WindowExtMacOS;
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let content = window.ns_view() as *mut AnyObject;
        if content.is_null() { return false; }
        // SAFETY: tao hands back the window's live content view; these are plain AppKit calls on the main thread.
        unsafe {
            let bounds: NSRect = msg_send![content, bounds];
            let flipped: bool = msg_send![content, isFlipped];
            let frame = NSRect::new(NSPoint::new(x, if flipped { y } else { bounds.size.height - y - h }), NSSize::new(w, h));
            SHOWN.with(|s| {
                let mut s = s.borrow_mut();
                if s.is_none() {
                    let view = NSView::initWithFrame(mtm.alloc(), frame);
                    view.setWantsLayer(true);
                    let layer: *mut AnyObject = msg_send![&*view, layer];
                    if !layer.is_null() {
                        // the game's picture fills the place given, keeping its shape (what does not fit is off the edges), and its pixels stay square-edged
                        let _: () = msg_send![layer, setContentsGravity: &*NSString::from_str("resizeAspectFill")];
                        let _: () = msg_send![layer, setMasksToBounds: true];
                        let _: () = msg_send![layer, setMagnificationFilter: &*NSString::from_str("nearest")];
                        // (what of the place a picture of another shape leaves is the Live grid's own colour, as if there were more of it)
                        let part = |by: u32| ((crate::trail_stage::PAPER >> by) & 255) as f64 / 255.0;
                        let paper: *mut AnyObject = msg_send![objc2::class!(NSColor), colorWithSRGBRed: part(16), green: part(8), blue: part(0), alpha: 1.0f64];
                        let paper: *const CgColor = msg_send![paper, CGColor];
                        let _: () = msg_send![layer, setBackgroundColor: paper];
                    }
                    // (under the page, which is see-through where the game shows: the page's own controls stay over the picture)
                    let _: () = msg_send![content, addSubview: &*view, positioned: -1isize, relativeTo: std::ptr::null::<AnyObject>()];
                    *s = Some(Shown { view, around: None, surface: std::ptr::null_mut(), id: 0, at: (x, y, w, h, whole) });
                }
                if let Some(shown) = s.as_mut() {
                    shown.at = (x, y, w, h, whole);
                    shown.view.setFrame(frame);
                    // a place far from the game's own shape shows the whole picture inside it; any other is filled, what does not fit off its edges
                    let layer: *mut AnyObject = msg_send![&*shown.view, layer];
                    if !layer.is_null() { let _: () = msg_send![layer, setContentsGravity: &*NSString::from_str(if whole { "resizeAspect" } else { "resizeAspectFill" })]; }
                }
            });
        }
        frame()
    }

    /// a blurred, enlarged copy of the game's picture filling this place (in the page's units) behind the sharp one, so
    /// the page's glass panels have the game to show through them; `None` takes it away. call after `place`.
    pub fn surround(window: &tao::window::Window, at: Option<(f64, f64, f64, f64)>) {
        use tao::platform::macos::WindowExtMacOS;
        let Some(mtm) = MainThreadMarker::new() else { return };
        let content = window.ns_view() as *mut AnyObject;
        if content.is_null() { return; }
        SHOWN.with(|s| {
            let mut s = s.borrow_mut();
            let Some(shown) = s.as_mut() else { return };
            let Some((x, y, w, h)) = at else { if let Some(v) = shown.around.take() { v.removeFromSuperview(); } return };
            // SAFETY: the window's live content view and views made here, with plain AppKit and Core Animation calls on the main thread.
            unsafe {
                let bounds: NSRect = msg_send![content, bounds];
                let flipped: bool = msg_send![content, isFlipped];
                // (a little past the place on every side, so the blur's soft edge falls outside what is seen)
                let (gx, gy, gw, gh) = (x - 60.0, y - 60.0, w + 120.0, h + 120.0);
                let frame = NSRect::new(NSPoint::new(gx, if flipped { gy } else { bounds.size.height - gy - gh }), NSSize::new(gw, gh));
                if shown.around.is_none() {
                    let view = NSView::initWithFrame(mtm.alloc(), frame);
                    view.setWantsLayer(true);
                    let _: () = msg_send![&*view, setLayerUsesCoreImageFilters: true];
                    let layer: *mut AnyObject = msg_send![&*view, layer];
                    if !layer.is_null() {
                        let _: () = msg_send![layer, setContentsGravity: &*NSString::from_str("resizeAspectFill")];
                        let _: () = msg_send![layer, setMasksToBounds: true];
                        if let Some(ci) = objc2::runtime::AnyClass::get(c"CIFilter") {
                            let blur: *mut AnyObject = msg_send![ci, filterWithName: &*NSString::from_str("CIGaussianBlur")];
                            if !blur.is_null() {
                                let _: () = msg_send![blur, setDefaults];
                                let r: *mut AnyObject = msg_send![objc2::class!(NSNumber), numberWithDouble: 34.0f64];
                                let _: () = msg_send![blur, setValue: r, forKey: &*NSString::from_str("inputRadius")];
                                let list: *mut AnyObject = msg_send![objc2::class!(NSArray), arrayWithObject: blur];
                                let _: () = msg_send![layer, setFilters: list];
                            }
                        }
                    }
                    // (under the sharp picture, which is itself under the page)
                    let _: () = msg_send![content, addSubview: &*view, positioned: -1isize, relativeTo: &*shown.view];
                    shown.around = Some(view);
                }
                if let Some(v) = shown.around.as_ref() { v.setFrame(frame); }
            }
        });
        frame();
    }

    /// the game is asked to draw at this size (the page's units; `scale` of the screen it is on), so that its picture fits the
    /// place it is shown at. written where its library looks, and again for a game that has started since
    pub fn fit(w: f64, h: f64, scale: f64) {
        if let Ok(mut f) = FIT.lock() { *f = Some([w.round() as u32, h.round() as u32, (scale * 100.0).round() as u32]); }
        say_fit();
    }
    static FIT: std::sync::Mutex<Option<[u32; 3]>> = std::sync::Mutex::new(None);
    fn say_fit() { fit_told(&source()); }
    /// the size asked for, told to the game that writes this file (one about to be shown for the first time)
    pub fn fit_told(file: &std::path::Path) {
        use std::os::unix::fs::FileExt;
        let Some(want) = FIT.lock().ok().and_then(|f| *f) else { return };
        let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(file) else { return };
        let bytes: Vec<u8> = want.iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut now = [0u8; 12];
        // (a file of a library from before this has no room for it)
        if f.read_exact_at(&mut now, 40).is_ok() && now[..] != bytes[..] { let _ = f.write_all_at(&bytes, 40); }
    }

    /// show the game's newest frame. true when there was one.
    pub fn frame() -> bool {
        let Some((id, _, _, _)) = info() else { if std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some() { eprintln!("game view: nothing shared yet at {}", source().display()); } return false };
        SHOWN.with(|s| {
            let mut s = s.borrow_mut();
            let Some(shown) = s.as_mut() else { return false };
            // SAFETY: the surface is one the game shares for any process to open; the layer keeps what it is given.
            unsafe {
                if shown.id != id || shown.surface.is_null() {
                    if !shown.surface.is_null() { CFRelease(shown.surface); }
                    shown.surface = IOSurfaceLookup(id);
                    shown.id = id;
                    say_fit();
                }
                if shown.surface.is_null() { if std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some() { eprintln!("game view: surface {id} could not be opened"); } return false; }
                let layer: *mut AnyObject = msg_send![&*shown.view, layer];
                if layer.is_null() { return false; }
                // (a layer redraws a surface it already holds only when it is handed over afresh)
                let _: () = msg_send![layer, setContents: std::ptr::null::<AnyObject>()];
                let _: () = msg_send![layer, setContents: shown.surface as *mut AnyObject];
                if let Some(around) = shown.around.as_ref() {
                    let back: *mut AnyObject = msg_send![&**around, layer];
                    if !back.is_null() { let _: () = msg_send![back, setContents: std::ptr::null::<AnyObject>()]; let _: () = msg_send![back, setContents: shown.surface as *mut AnyObject]; }
                }
                if lag_on() { lag_note(now_ns()); }
            }
            true
        })
    }

    /// the part of the game's newest frame that lies under `at` (page units), as RGBA rows top first at the frame's own
    /// pixels (at most `most` on a side), and where on the page that part lies. none while the view shows no frame there.
    pub fn crop(at: (f64, f64, f64, f64), most: usize) -> Option<crate::game_view::Crop> {
        SHOWN.with(|s| {
            let s = s.borrow();
            let dbg = std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some();
            let shown = s.as_ref()?;
            if shown.surface.is_null() { return None; }
            let surf = shown.surface;
            // SAFETY: the surface was opened by `frame` and stays open while it is shown; it is read only between lock and unlock.
            unsafe {
                let (sw, sh) = (IOSurfaceGetWidth(surf), IOSurfaceGetHeight(surf));
                if sw == 0 || sh == 0 { return None; }
                // where the picture lies: filling the view (its overflow cut off) or whole inside it, centred either way
                let (vx, vy, vw, vh, whole) = shown.at;
                let k = if whole { (vw / sw as f64).min(vh / sh as f64) } else { (vw / sw as f64).max(vh / sh as f64) };
                let (px, py) = (vx + (vw - sw as f64 * k) / 2.0, vy + (vh - sh as f64 * k) / 2.0);
                let (l, t) = (at.0.max(vx).max(px), at.1.max(vy).max(py));
                let (r, b) = ((at.0 + at.2).min(vx + vw).min(px + sw as f64 * k), (at.1 + at.3).min(vy + vh).min(py + sh as f64 * k));
                if r - l < 1.0 || b - t < 1.0 { return None; }
                let (x0, y0) = (((l - px) / k).floor().max(0.0) as usize, ((t - py) / k).floor().max(0.0) as usize);
                let (x1, y1) = ((((r - px) / k).ceil() as usize).min(sw), (((b - py) / k).ceil() as usize).min(sh));
                if x1 <= x0 || y1 <= y0 { return None; }
                let step = ((x1 - x0).max(y1 - y0)).div_ceil(most.max(1)).max(1);
                let (ow, oh) = ((x1 - x0).div_ceil(step), (y1 - y0).div_ceil(step));
                const READ_ONLY: u32 = 1;
                let locked = IOSurfaceLock(surf, READ_ONLY, std::ptr::null_mut());
                if locked != 0 { if dbg { eprintln!("game view: the frame could not be read ({locked})"); } return None; }
                let (base, row) = (IOSurfaceGetBaseAddress(surf), IOSurfaceGetBytesPerRow(surf));
                let mut out = vec![0u8; ow * oh * 4];
                if !base.is_null() {
                    for oy in 0..oh {
                        let line = base.add((y0 + oy * step) * row);
                        for ox in 0..ow {
                            // (the game shares its frames as BGRA; what it leaves in alpha is not meant to be seen through)
                            let p = line.add((x0 + ox * step) * 4);
                            let o = (oy * ow + ox) * 4;
                            out[o] = *p.add(2); out[o + 1] = *p.add(1); out[o + 2] = *p; out[o + 3] = 255;
                        }
                    }
                }
                IOSurfaceUnlock(surf, READ_ONLY, std::ptr::null_mut());
                if base.is_null() { return None; }
                let page = (px + x0 as f64 * k, py + y0 as f64 * k, (x1 - x0) as f64 * k, (y1 - y0) as f64 * k);
                Some((ow as u32, oh as u32, out, page))
            }
        })
    }

    /// the window's own colour, which shows wherever the page paints nothing (the page is see-through
    /// so that the game's picture can lie under it).
    pub fn backdrop(window: &tao::window::Window, rgb: (f64, f64, f64)) {
        use tao::platform::macos::WindowExtMacOS;
        let ptr = window.ns_window() as *mut objc2_app_kit::NSWindow;
        if ptr.is_null() || MainThreadMarker::new().is_none() { return; }
        // SAFETY: tao's live window, on the main thread.
        unsafe { (*ptr).setBackgroundColor(Some(&objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(rgb.0, rgb.1, rgb.2, 1.0))); }
    }

    thread_local! { static AWAKE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) }; }
    /// while a game is being driven from here, the system is asked not to slow the app down when its
    /// window is covered or in the background (it would answer the game late). `false` lets it again.
    pub fn awake(on: bool) {
        if MainThreadMarker::new().is_none() { return; }
        AWAKE.with(|a| {
            let mut a = a.borrow_mut();
            if on == a.is_some() { return; }
            // SAFETY: plain Foundation calls on the main thread; the token is kept until it is handed back.
            unsafe {
                let info: *mut AnyObject = msg_send![objc2::class!(NSProcessInfo), processInfo];
                if info.is_null() { return; }
                match a.take() {
                    Some(token) => { let _: () = msg_send![info, endActivity: &*token]; }
                    None => {
                        // (user-initiated work that must be answered promptly)
                        let options: u64 = 0x00FF_FFFF | 0xFF_0000_0000;
                        let token: *mut AnyObject = msg_send![info, beginActivityWithOptions: options, reason: &*NSString::from_str("driving the game")];
                        *a = Retained::retain(token);
                    }
                }
            }
        });
    }

    /// take the view away.
    pub fn hide() {
        WATCHING.store(false, Ordering::SeqCst);
        SHOWN.with(|s| {
            if let Some(shown) = s.borrow_mut().take() {
                shown.view.removeFromSuperview();
                if let Some(v) = shown.around.as_ref() { v.removeFromSuperview(); }
                // SAFETY: the surface was opened here and is let go of once.
                if !shown.surface.is_null() { unsafe { CFRelease(shown.surface) }; }
            }
        });
    }

    extern "C" {
        fn notify_register_file_descriptor(name: *const std::ffi::c_char, fd: *mut i32, flags: i32, token: *mut i32) -> u32;
        fn notify_cancel(token: i32) -> u32;
        fn pthread_set_qos_class_self_np(class: u32, relative: i32) -> i32;
    }
    /// the system's highest priority for ordinary work, the one it gives what the user is looking at
    const QOS_USER_INTERACTIVE: u32 = 0x21;

    /// watch the game's frame count and call `each` once for every new frame (off the main thread:
    /// `each` is to ask the main thread to redraw). one watcher at a time; `hide` ends it.
    ///
    /// the game's library posts a notification as each frame is copied, and the watcher sleeps until it comes. (until one
    /// has come, as from a game started with an older library that posts none, it looks at the file every couple of
    /// milliseconds instead; once they come, a look now and then only notices `hide`.)
    pub fn watch(each: impl Fn() + Send + 'static) {
        if WATCHING.swap(true, Ordering::SeqCst) { return; }
        std::thread::spawn(move || {
            // (a frame waits on this thread: it runs as promptly as the window it draws in)
            // SAFETY: sets this thread's own priority class.
            unsafe { pthread_set_qos_class_self_np(QOS_USER_INTERACTIVE, 0); }
            let (mut fd, mut token) = (-1i32, 0i32);
            // SAFETY: a plain registration with the system's notification centre; the descriptor is ours until cancelled.
            let ok = unsafe { notify_register_file_descriptor(c"peptide.frametap".as_ptr(), &mut fd, 0, &mut token) } == 0 && fd >= 0;
            let (mut last, mut heard) = (0u64, false);
            while WATCHING.load(Ordering::SeqCst) {
                if ok {
                    let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                    // SAFETY: polls the one descriptor above, then drains what was posted (a token per notification).
                    unsafe {
                        if libc::poll(&mut p, 1, if heard { 100 } else { 2 }) > 0 {
                            let mut buf = [0u8; 64];
                            let _ = libc::read(fd, buf.as_mut_ptr() as *mut c_void, buf.len());
                            heard = true;
                        }
                    }
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                if let Some((_, _, _, frames)) = info() { if frames != last { last = frames; NOTICED_NS.store(now_ns(), Ordering::SeqCst); each(); } }
            }
            // SAFETY: the registration made above, cancelled once.
            if ok { unsafe { notify_cancel(token); } }
        });
    }
}

/// the part of a frame (RGBA rows, top first, `fw` x `fh`) shown stretched over `place` (page units) that lies under `at`,
/// sampled at most `most` on a side; and where on the page that part lies.
#[cfg(any(windows, target_os = "linux"))]
pub fn crop_of(px: &[u8], fw: usize, fh: usize, place: (f64, f64, f64, f64), at: (f64, f64, f64, f64), most: usize) -> Option<crate::game_view::Crop> {
    let (vx, vy, vw, vh) = place;
    if fw == 0 || fh == 0 || vw <= 0.0 || vh <= 0.0 { return None; }
    let (kx, ky) = (vw / fw as f64, vh / fh as f64);
    let (l, t, r, b) = (at.0.max(vx), at.1.max(vy), (at.0 + at.2).min(vx + vw), (at.1 + at.3).min(vy + vh));
    if r - l < 1.0 || b - t < 1.0 { return None; }
    let (x0, y0) = (((l - vx) / kx).floor().max(0.0) as usize, ((t - vy) / ky).floor().max(0.0) as usize);
    let (x1, y1) = ((((r - vx) / kx).ceil() as usize).min(fw), (((b - vy) / ky).ceil() as usize).min(fh));
    if x1 <= x0 || y1 <= y0 { return None; }
    let step = (x1 - x0).max(y1 - y0).div_ceil(most.max(1)).max(1);
    let (ow, oh) = ((x1 - x0).div_ceil(step), (y1 - y0).div_ceil(step));
    let mut out = vec![0u8; ow * oh * 4];
    for oy in 0..oh {
        for ox in 0..ow {
            let i = ((y0 + oy * step) * fw + x0 + ox * step) * 4;
            out[(oy * ow + ox) * 4..][..4].copy_from_slice(&px[i..i + 4]);
        }
    }
    Some((ow as u32, oh as u32, out, (vx + x0 as f64 * kx, vy + y0 as f64 * ky, (x1 - x0) as f64 * kx, (y1 - y0) as f64 * ky)))
}

/// (only macOS has a library for a game to load)
#[cfg(not(target_os = "macos"))]
pub fn tap_env(_file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> { Vec::new() }
#[cfg(windows)]
pub fn awake(_on: bool) {}
#[cfg(not(target_os = "macos"))]
pub fn tap_env_ssf2(_file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> { Vec::new() }

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    use windows_sys::Win32::Graphics::Gdi::{
        ClientToScreen, CombineRgn, CreateRectRgn, SetWindowRgn, RGN_DIFF, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::System::Threading::{GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use std::sync::atomic::AtomicU32;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, SWP_NOSIZE, DispatchMessageW, GetForegroundWindow, GetMessageW, GW_HWNDPREV, GW_CHILD, GW_HWNDNEXT, PostThreadMessageW, MSG, SW_SHOWNOACTIVATE, WM_QUIT,
        EnumWindows, GetClientRect, GetParent, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
        ClipCursor, IsHungAppWindow, SendMessageTimeoutW, ShowWindowAsync, SMTO_ABORTIFHUNG, SMTO_NORMAL, WM_NULL, IsWindowVisible, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow, SW_HIDE, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_TOP, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_POPUP, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
    };

    /// the game's window while Peptide holds it, and what it was before: its style, its extended style and where it stood.
    /// `place` is where it was put (page units); `covered` while something of the page lies over it (see `cover`).
    /// `pid` is whose it is; `hidden` while it is put away (see `stow`), and `out` once it is no part of Peptide's window
    /// for that.
    struct Taken { game: isize, pid: u32, style: isize, ex: isize, at: RECT, place: (f64, f64, f64, f64), covered: bool, hidden: bool, out: bool }
    /// whose windows are part of Peptide's now. windows laid in each other take their keys and focus in turn, whatever
    /// program each is of: one whose program is held still holds up the other.
    static INSIDE: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    fn set_inside(pid: u32, on: bool) { if let Ok(mut l) = INSIDE.lock() { l.retain(|p| *p != pid); if on { l.push(pid); } } }
    pub fn inside(pid: u32) -> bool { INSIDE.lock().is_ok_and(|l| l.contains(&pid)) }
    thread_local! {
        static TAKEN: RefCell<Option<Taken>> = const { RefCell::new(None) };
        /// the window of the editor's other game (it has one of each engine), put away until that one is shown again
        static ASIDE: RefCell<Vec<Taken>> = const { RefCell::new(Vec::new()) };
    }

    /// the game to show: the editor's own (with its process, 0 while it is not up), or whichever is running
    static EDITORS: AtomicBool = AtomicBool::new(false);
    static GAME_PID: AtomicU32 = AtomicU32::new(0);
    /// said before `place`: whether the game to show is the editor's own, and its process. that one game's window is
    /// then the only one taken, never that of a game the player has open beside it.
    pub fn game_is(editors: bool, pid: Option<u32>) {
        EDITORS.store(editors, Ordering::SeqCst);
        GAME_PID.store(pid.unwrap_or(0), Ordering::SeqCst);
    }

    /// whether the game answers for its window now. a change to a window is made by the program it belongs to, and the
    /// call that asks for it waits until it is: asked of a game that is stopped, stuck in a script or busy loading, it
    /// would stop Peptide with it. so no window of a game is changed from Peptide's own thread without this.
    unsafe fn answers(game: HWND) -> bool {
        const PATIENCE_MS: u32 = 250;
        let mut out = 0usize;
        IsHungAppWindow(game) == 0 && SendMessageTimeoutW(game, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, PATIENCE_MS, &mut out) != 0
    }
    unsafe fn pid_of(hwnd: HWND) -> u32 { let mut pid = 0u32; GetWindowThreadProcessId(hwnd, &mut pid); pid }

    /// what is called for each frame captured while covered (set by `watch`: it asks the main thread to show it)
    static EACH: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);
    /// the window being captured (0 for none): the capture ends once this no longer names it
    static CAPTURING: AtomicIsize = AtomicIsize::new(0);
    /// the newest frame captured: its size and RGBA rows, top first
    type Frame = (u32, u32, Arc<Vec<u8>>);
    static CAPTURED: Mutex<Option<Frame>> = Mutex::new(None);
    /// where the view lies on the page (page units), for the capture's crops
    static PLACE: Mutex<(f64, f64, f64, f64)> = Mutex::new((0.0, 0.0, 0.0, 0.0));

    /// where a window's program runs from, lowercased.
    unsafe fn program_of(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() { return None; }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() { return None; }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]).to_lowercase())
    }

    /// the games Peptide itself started, by process: each program started by one of Peptide's own sessions (a process of
    /// this same program that this one started). whichever game it is, and wherever it runs from.
    fn started_here() -> Vec<u32> {
        let me = std::process::id();
        let mine = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default();
        let all = processes();
        let sessions: Vec<u32> = all.iter().filter(|p| p.1 == me && p.2 == mine).map(|p| p.0).collect();
        under(&all, &sessions, &mine)
    }
    /// every process: its id, the one that started it, and its program's name
    fn processes() -> Vec<(u32, u32, String)> {
        let mut all: Vec<(u32, u32, String)> = Vec::new();
        // SAFETY: a snapshot of the process list, read entry by entry and closed.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap as isize == -1 { return Vec::new(); }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase()));
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        all
    }
    /// the processes started by these, and by those (a game may start itself again through a launcher of its own), but
    /// for Peptide's own (`mine`)
    fn under(all: &[(u32, u32, String)], top: &[u32], mine: &str) -> Vec<u32> {
        let mut games: Vec<u32> = Vec::new();
        let mut from = top.to_vec();
        for _ in 0..6 {
            let next: Vec<u32> = all.iter().filter(|p| from.contains(&p.1) && p.2 != mine && !games.contains(&p.0) && !top.contains(&p.0)).map(|p| p.0).collect();
            if next.is_empty() { break; }
            games.extend(&next);
            from = next;
        }
        games
    }
    /// everything this app started, and what that started
    pub fn started_by_app() -> Vec<u32> {
        let me = std::process::id();
        let since = made_at(me);
        // (a process only says the number of the one that started it, and Windows gives numbers out again: one older than
        // the app was not started by it)
        under(&processes(), &[me], "").into_iter().filter(|p| made_at(*p) >= since).collect()
    }
    /// when a process was started (0 when it cannot be asked)
    fn made_at(pid: u32) -> u64 {
        use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
        use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // SAFETY: plain process queries, the handle closed here.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() { return 0; }
            let mut t: [FILETIME; 4] = std::mem::zeroed();
            let [made, ended, kernel, user] = &mut t;
            GetProcessTimes(h, made, ended, kernel, user);
            CloseHandle(h);
            (u64::from(t[0].dwHighDateTime) << 32) | u64::from(t[0].dwLowDateTime)
        }
    }
    /// the processes that are the editor's own game: the one its session started, and any that one started
    fn editors_game() -> Vec<u32> {
        let pid = GAME_PID.load(Ordering::SeqCst);
        if pid == 0 { return Vec::new(); }
        let mut all = under(&processes(), &[pid], "");
        all.push(pid);
        all
    }
    /// whether a window is a game's: its program runs from the game's folder as Peptide is set up with it, or is one
    /// Peptide started.
    unsafe fn of_a_game(hwnd: HWND, under: &str, started: &[u32]) -> bool {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        started.contains(&pid) || (!under.is_empty() && program_of(hwnd).is_some_and(|p| p.starts_with(under)))
    }

    struct Search { under: String, started: Vec<u32>, found: HWND }
    unsafe extern "system" fn each_window(hwnd: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search as *mut Search);
        // a main window (shown, owned by no other) of a game
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() { return 1; }
        if !of_a_game(hwnd, &search.under, &search.started) { return 1; }
        search.found = hwnd;
        0
    }
    /// the window of the game that is running.
    fn game_window() -> Option<HWND> {
        let mut search = if EDITORS.load(Ordering::SeqCst) { Search { under: String::new(), started: editors_game(), found: null_mut() } }
            else { Search { under: crate::platform::fraymakers_root_or_default().display().to_string().to_lowercase(), started: started_here(), found: null_mut() } };
        // SAFETY: the callback only reads the windows it is handed and writes the one it finds into `search`.
        unsafe { EnumWindows(Some(each_window), &mut search as *mut Search as LPARAM) };
        (!search.found.is_null()).then_some(search.found)
    }

    /// nothing has to be done before a game starts here: its window is taken once it is up.
    pub fn arm() -> std::io::Result<()> { Ok(()) }
    pub fn disarm() {}
    pub fn frame() -> bool {
        // (a game that was too busy to be put away whole answers now: see `put_away`)
        // SAFETY: as in `place`.
        ASIDE.with(|a| { for k in a.borrow_mut().iter_mut().filter(|k| k.hidden) { unsafe { put_away(k); } } });
        TAKEN.with(|t| {
            let mut t = t.borrow_mut();
            if let Some(k) = t.as_mut().filter(|k| k.hidden) { unsafe { put_away(k); } }
            t.is_some()
        })
    }
    /// `each` is called for every frame captured while the view is covered (from the capture's own thread).
    pub fn watch(each: impl Fn() + Send + 'static) {
        if let Ok(mut e) = EACH.lock() { *e = Some(Box::new(each)); }
    }

    /// the game's own style with its frame taken off
    fn bare(style: isize, child: bool) -> isize {
        let s = style as u32 & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CHILD);
        (if child { s | WS_CHILD } else { s | WS_POPUP | WS_VISIBLE }) as isize
    }

    /// the game's window becomes Peptide's child, its frame taken off, and what it was is kept
    unsafe fn take(game: HWND, me: HWND, place: (f64, f64, f64, f64)) -> Taken {
        let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(game, &mut at);
        let style = GetWindowLongPtrW(game, GWL_STYLE);
        let ex = GetWindowLongPtrW(game, GWL_EXSTYLE);
        SetWindowLongPtrW(game, GWL_STYLE, bare(style, true));
        SetParent(game, me);
        // (the editor's own game is not given the mouse: a click on it is Peptide's (`clicked`), which passes the controls on.
        // a game that took the mouse holds the pointer in place, and laid in another window it never lets go of it)
        if EDITORS.load(Ordering::SeqCst) { EnableWindow(game, 0); JUST_TAKEN.store(true, Ordering::SeqCst); }
        set_inside(pid_of(game), true);
        Taken { game: game as isize, pid: pid_of(game), style, ex, at, place, covered: false, hidden: false, out: false }
    }

    // a game that is still starting is waited for on a thread of its own, which does nothing else: the system's word of a
    // window being made or shown is acted on within a millisecond or so, where Peptide's own thread (busy with the page)
    // would let the window stand on the desktop until it got to it.
    /// the waiting thread (0 for none)
    static WAITING: AtomicU32 = AtomicU32::new(0);
    /// the windows of the game met as they were made, each with what it was (extended style, place)
    static MADE: Mutex<Vec<(isize, isize, RECT)>> = Mutex::new(Vec::new());
    /// the windows the editor's games showed, hidden as they were, for `place` to take (one for each game started)
    static FOUND: Mutex<Vec<isize>> = Mutex::new(Vec::new());
    /// the games' windows Peptide holds already, for the waiting thread: shown again, they are not new
    static HELD: Mutex<Vec<isize>> = Mutex::new(Vec::new());
    /// the games' windows waited on to be put away, each busy when it was asked
    static BUSY: Mutex<Vec<isize>> = Mutex::new(Vec::new());
    fn in_list(list: &Mutex<Vec<isize>>, hwnd: isize) -> bool { list.lock().is_ok_and(|l| l.contains(&hwnd)) }
    fn drop_from(list: &Mutex<Vec<isize>>, hwnd: isize) { if let Ok(mut l) = list.lock() { l.retain(|k| *k != hwnd); } }
    /// a window put in a list, and those that have gone taken out
    fn add_to(list: &Mutex<Vec<isize>>, hwnd: isize) {
        // SAFETY: only asks whether a handle still names a window.
        if let Ok(mut l) = list.lock() { l.retain(|k| *k != hwnd && unsafe { IsWindow(*k as HWND) } != 0); l.push(hwnd); }
    }
    /// Peptide's own window, for the waiting thread
    static ME: AtomicIsize = AtomicIsize::new(0);
    /// far off every screen: where a window of the starting game is kept until it is taken
    const AWAY: i32 = -32000;
    fn debug() -> bool { std::env::var_os("PEPTIDE_GAME_VIEW_DEBUG").is_some() }

    /// The editor's own game is on its way up: each window it makes is put off the screen and off the taskbar as it is
    /// made, and the one it shows is hidden at once, so that it is never a window of its own on the desktop. `place`
    /// takes it into Peptide's and shows it, once the match is up.
    /// (asked whether or not one is up: a start may end the game there is and make another)
    pub fn wait_for_game(window: &tao::window::Window) {
        if WAITING.load(Ordering::SeqCst) != 0 { return; }
        ME.store(window.hwnd(), Ordering::SeqCst);
        let (said, hear) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: the hook calls `met` on this thread, which runs its messages until it is told to stop.
            unsafe {
                let hook = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, null_mut(), Some(met), 0, 0, WINEVENT_OUTOFCONTEXT);
                let _ = said.send(if hook.is_null() { 0 } else { GetCurrentThreadId() });
                if hook.is_null() { return; }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 { DispatchMessageW(&msg); }
                UnhookWinEvent(hook);
            }
        });
        if let Ok(thread) = hear.recv() { WAITING.store(thread, Ordering::SeqCst); }
    }
    fn wait_end() {
        let thread = WAITING.swap(0, Ordering::SeqCst);
        // SAFETY: a message posted to a thread by its id; one that has gone is not there to take it.
        if thread != 0 { unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0); } }
    }
    fn made(hwnd: HWND) -> Option<(isize, isize, RECT)> { MADE.lock().ok()?.iter().find(|k| k.0 == hwnd as isize).copied() }
    /// the windows met as they were made go back to what they were (all but `kept`, the one taken), and are forgotten
    unsafe fn made_end(kept: HWND) {
        let all = MADE.lock().map(|mut m| std::mem::take(&mut *m)).unwrap_or_default();
        for (hwnd, ex, at) in all {
            let hwnd = hwnd as HWND;
            if hwnd == kept || IsWindow(hwnd) == 0 { continue; }
            // (one of a game held still is left for when that game is shown)
            if !answers(hwnd) { if let Ok(mut m) = MADE.lock() { m.push((hwnd as isize, ex, at)); } continue; }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            SetWindowPos(hwnd, null_mut(), at.left, at.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    unsafe extern "system" fn met(_hook: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _thread: u32, time: u32) {
        if object != OBJID_WINDOW || child != 0 || hwnd.is_null() || (event != EVENT_OBJECT_CREATE && event != EVENT_OBJECT_SHOW) { return; }
        if in_list(&FOUND, hwnd as isize) || in_list(&HELD, hwnd as isize) { return; }
        // a window of its own (owned by no other, in no other) of a game
        if !GetWindow(hwnd, GW_OWNER).is_null() || !GetParent(hwnd).is_null() { return; }
        // (the small windows a game keeps to itself are left alone, as is every small window of any other program)
        let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(hwnd, &mut at);
        if at.right - at.left < 200 || at.bottom - at.top < 150 { return; }
        // (one of the editor's own only: a game the player starts meanwhile is theirs)
        if !of_a_game(hwnd, "", &started_here()) { return; }
        if debug() { eprintln!("game view: window {:x} {} {} ms ago, visible: {}", hwnd as usize, if event == EVENT_OBJECT_CREATE { "made" } else { "shown" }, GetTickCount().wrapping_sub(time), IsWindowVisible(hwnd) != 0); }
        // (a change to a window is made by the thread that owns it, and a game starting up may not get to it for a while:
        // each is asked for from a thread of its own, so this one is free to hear of the next window)
        let window = hwnd as isize;
        if made(hwnd).is_none() {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if let Ok(mut m) = MADE.lock() { m.push((window, ex, at)); }
            std::thread::spawn(move || {
                SetWindowPos(window as HWND, null_mut(), AWAY, AWAY, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                SetWindowLongPtrW(window as HWND, GWL_EXSTYLE, ex | WS_EX_TOOLWINDOW as isize);
                if debug() { eprintln!("game view: window {window:x} put away, {} ms after it was made", GetTickCount().wrapping_sub(time)); }
            });
        }
        if IsWindowVisible(hwnd) == 0 { return; }
        if debug() {
            let me = ME.load(Ordering::SeqCst) as HWND;
            let mut over = false; let mut w = GetWindow(me, GW_HWNDPREV); while !w.is_null() { if w == hwnd { over = true; } w = GetWindow(w, GW_HWNDPREV); }
            eprintln!("game view: window {window:x} shown at {},{} {}x{}, in front: {}, over Peptide: {over}", at.left, at.top, at.right - at.left, at.bottom - at.top, GetForegroundWindow() == hwnd);
        }
        add_to(&FOUND, window);
        std::thread::spawn(move || {
            ShowWindow(window as HWND, SW_HIDE);
            if debug() { eprintln!("game view: window {window:x} hidden, {} ms after it was shown", GetTickCount().wrapping_sub(time)); }
        });
        wait_end();
    }
    /// the game's window to take: the one it showed while it was waited for, else the one it has up now
    unsafe fn game_to_take() -> Option<HWND> {
        let found = FOUND.lock().map(|l| l.clone()).unwrap_or_default();
        let game = if EDITORS.load(Ordering::SeqCst) { Some(editors_game()) } else { None };
        // (the last one first: a game started again shows another)
        found.into_iter().rev().map(|k| k as HWND)
            .find(|k| IsWindow(*k) != 0 && game.as_ref().is_none_or(|g| g.contains(&pid_of(*k))))
            .or_else(game_window)
    }

    /// put the game's window at this place in Peptide's (in the page's own units, from its top left). called again, it
    /// moves. true once the game's window is there (a game too busy to answer is not, yet: the page asks again).
    ///
    /// while nothing of the page lies over it the game's window is Peptide's child, over the page: it draws and takes keys
    /// as it always does, with nothing in between. while something does (`cover`), it is a window of its own again, just
    /// under Peptide's at the same place, and the page shows it as it is captured, so the page can lie over it.
    pub fn place(window: &tao::window::Window, x: f64, y: f64, w: f64, h: f64, _whole: bool) -> bool {
        let me = window.hwnd() as HWND;
        let scale = window.scale_factor();
        if let Ok(mut p) = PLACE.lock() { *p = (x, y, w, h); }
        ME.store(me as isize, Ordering::SeqCst);
        TAKEN.with(|t| {
            let mut t = t.borrow_mut();
            // SAFETY: plain window calls on handles checked to still name windows; done on the thread that owns Peptide's.
            unsafe {
                if t.as_ref().is_some_and(|k| IsWindow(k.game as HWND) == 0) { if let Some(k) = t.take() { set_inside(k.pid, false); } CAPTURING.store(0, Ordering::SeqCst); hole(me, null_mut(), None); }       // (the game went: nothing to give back)
                // (the editor's other game was the one shown: it is put away, and this one comes back if it was)
                if EDITORS.load(Ordering::SeqCst) && t.as_ref().is_none_or(|k| k.pid != GAME_PID.load(Ordering::SeqCst)) {
                    let game = editors_game();
                    ASIDE.with(|a| {
                        let mut a = a.borrow_mut();
                        a.retain(|k| IsWindow(k.game as HWND) != 0);
                        if t.as_ref().is_some_and(|k| !game.contains(&k.pid)) { if let Some(mut k) = t.take() { put_away(&mut k); a.push(k); } }
                        if t.is_none() { if let Some(i) = a.iter().position(|k| game.contains(&k.pid)) { *t = Some(a.remove(i)); } }
                    });
                }
                if t.is_none() {
                    let Some(game) = game_to_take() else { return false };
                    if !answers(game) { return false; }
                    drop_from(&FOUND, game as isize);
                    add_to(&HELD, game as isize);
                    let mut k = take(game, me, (x, y, w, h));
                    // (what it was before it was put away)
                    if let Some(was) = made(game) { k.ex = was.1; k.at = was.2; SetWindowLongPtrW(game, GWL_EXSTYLE, was.1); }
                    *t = Some(k);
                    made_end(game);
                    wait_end();
                    if debug() { eprintln!("game view: window {:x} taken, Peptide in front: {}", game as usize, GetForegroundWindow() == me); }
                }
                let Some(k) = t.as_mut() else { return false };
                if !answers(k.game as HWND) { return false; }
                k.place = (x, y, w, h);
                k.hidden = false;
                if k.out {
                    SetWindowLongPtrW(k.game as HWND, GWL_STYLE, bare(k.style, true));
                    SetParent(k.game as HWND, me);
                    k.out = false;
                    set_inside(k.pid, true);
                }
                put(me, k, scale);
                wait_end();
            }
            true
        })
    }

    /// lay the game's window where it goes: as a child at its place, or (covered) on the screen at the same spot, just
    /// under Peptide's window.
    unsafe fn put(me: HWND, k: &Taken, scale: f64) {
        let (x, y, w, h) = k.place;
        let px = |v: f64| (v * scale).round() as i32;
        if k.covered {
            let mut at = POINT { x: px(x), y: px(y) };
            ClientToScreen(me, &mut at);
            SetWindowPos(k.game as HWND, me, at.x, at.y, px(w), px(h), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            hole(me, k.game as HWND, None);
        } else {
            SetWindowPos(k.game as HWND, HWND_TOP, px(x), px(y), px(w), px(h), SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            hole(me, k.game as HWND, Some((px(x), px(y), px(x + w), px(y + h))));
        }
    }

    /// The page's own window is cut away where the game's lies (`at`, in Peptide's window, in pixels), or made whole
    /// again (none). The page is composed over whatever a window beside it draws in the plain way, so a game that draws
    /// so would be there and never seen: with the page's window gone from that place, any game shows.
    unsafe fn hole(me: HWND, game: HWND, at: Option<(i32, i32, i32, i32)>) {
        let mut c = GetWindow(me, GW_CHILD);
        while !c.is_null() {
            // (the page's window and no other: a game's own is not cut, and is not waited on)
            if c != game && pid_of(c) == std::process::id() {
                match at {
                    Some((l, t, r, b)) => {
                        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        GetClientRect(c, &mut rc);
                        let all = CreateRectRgn(0, 0, rc.right, rc.bottom);
                        let cut = CreateRectRgn(l, t, r, b);
                        CombineRgn(all, all, cut, RGN_DIFF);
                        DeleteObject(cut);
                        // (the window owns the region from here)
                        SetWindowRgn(c, all, 1);
                    }
                    None => { SetWindowRgn(c, null_mut(), 1); }
                }
            }
            c = GetWindow(c, GW_HWNDNEXT);
        }
    }
    /// the page's window made whole again, from wherever: Peptide's window is the one the game was last placed in
    unsafe fn hole_end() {
        let me = ME.load(Ordering::SeqCst) as HWND;
        if !me.is_null() && IsWindow(me) != 0 { hole(me, null_mut(), None); }
    }

    /// whether something of the page lies over the game: then its window leaves Peptide's (a child is always over the page)
    /// and is captured each time the screen is composed, for the page to show; else it comes back in as a child.
    pub fn cover(window: &tao::window::Window, on: bool) {
        let me = window.hwnd() as HWND;
        let scale = window.scale_factor();
        TAKEN.with(|t| {
            let mut t = t.borrow_mut();
            let Some(k) = t.as_mut() else { return };
            let game = k.game as HWND;
            // (put away while covered, its capture ended: it is taken up again)
            if k.covered == on { if on && !k.hidden && CAPTURING.load(Ordering::SeqCst) != k.game { capture(k.game); } return; }
            // SAFETY: as in `place`.
            unsafe {
                if IsWindow(game) == 0 || !answers(game) { return; }
                k.covered = on;
                k.out = false;
                set_inside(k.pid, !on);
                if on {
                    SetParent(game, null_mut());
                    SetWindowLongPtrW(game, GWL_STYLE, bare(k.style, false));
                    // (kept off the taskbar while it is out)
                    SetWindowLongPtrW(game, GWL_EXSTYLE, k.ex | WS_EX_TOOLWINDOW as isize);
                    put(me, k, scale);
                    capture(k.game);
                } else {
                    CAPTURING.store(0, Ordering::SeqCst);
                    if let Ok(mut c) = CAPTURED.lock() { *c = None; }
                    SetWindowLongPtrW(game, GWL_EXSTYLE, k.ex);
                    SetWindowLongPtrW(game, GWL_STYLE, bare(k.style, true));
                    SetParent(game, me);
                    put(me, k, scale);
                }
            }
        });
    }

    /// capture `game` each time the screen is composed, until `CAPTURING` names another window.
    fn capture(game: isize) {
        CAPTURING.store(game, Ordering::SeqCst);
        std::thread::spawn(move || {
            while CAPTURING.load(Ordering::SeqCst) == game {
                // (paced on the screen itself: this returns once the next frame has been composed)
                // SAFETY: a plain call that waits for composition.
                if unsafe { DwmFlush() } < 0 { break; }
                let Some(f) = grab(game as HWND) else { continue };
                if let Ok(mut c) = CAPTURED.lock() { *c = Some((f.0, f.1, Arc::new(f.2))); }
                if let Ok(e) = EACH.lock() { if let Some(e) = e.as_ref() { e(); } }
            }
        });
    }

    /// what `game` shows now, as RGBA rows top first: it is asked to draw itself, as composed, into memory.
    fn grab(game: HWND) -> Option<(u32, u32, Vec<u8>)> {
        // SAFETY: GDI objects made here are selected out and deleted before returning; the bits are read while they live.
        unsafe {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetClientRect(game, &mut rc) == 0 { return None; }
            let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
            if w <= 0 || h <= 0 { return None; }
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut out = None;
            if !dib.is_null() && !bits.is_null() {
                let old = SelectObject(mem, dib);
                // only the client area, as the screen composes it (a game drawing through the graphics card included)
                const PW_CLIENTONLY: u32 = 1;
                const PW_RENDERFULLCONTENT: u32 = 2;
                if PrintWindow(game, mem, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0 {
                    let src = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                    let mut rgba = vec![0u8; src.len()];
                    for (o, i) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) { o[0] = i[2]; o[1] = i[1]; o[2] = i[0]; o[3] = 255; }
                    out = Some((w as u32, h as u32, rgba));
                }
                SelectObject(mem, old);
                DeleteObject(dib);
            }
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            out
        }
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

    /// (the game's window sits on top of the page here, so there is nothing under the page's glass to blur)
    pub fn surround(_window: &tao::window::Window, _at: Option<(f64, f64, f64, f64)>) {}

    static JUST_TAKEN: AtomicBool = AtomicBool::new(false);
    /// whether the editor's game was laid in the window since this was last asked
    pub fn just_taken() -> bool { JUST_TAKEN.swap(false, Ordering::SeqCst) }

    /// whether the game is laid in Peptide's window with its clicks left to Peptide: one there is a click on the game, as
    /// the page's own window is cut away over it and nothing else of Peptide's shows
    pub fn clicked() -> bool { TAKEN.with(|t| t.borrow().as_ref().is_some_and(|k| !k.hidden && !k.covered)) && EDITORS.load(Ordering::SeqCst) }

    /// a window hidden and taken out of Peptide's, once: a game already put away may be held still, and is asked nothing
    /// more. one too busy to answer is only hidden and goes on running (see `inside`), until it answers.
    unsafe fn put_away(k: &mut Taken) {
        let game = k.game as HWND;
        if (k.hidden && (k.out || k.covered)) || IsWindow(game) == 0 { return; }
        // (waited on already: its thread says when to ask again)
        if k.hidden && in_list(&BUSY, k.game) { return; }
        // (a pointer it held is free again: a game held still would keep it)
        ClipCursor(null_mut());
        k.hidden = true;
        if !answers(game) {
            ShowWindowAsync(game, SW_HIDE);
            // (the wait is on a thread of its own, and ends as the game answers or goes)
            let window = k.game;
            if !k.covered && !in_list(&BUSY, window) {
                add_to(&BUSY, window);
                std::thread::spawn(move || {
                    let mut out = 0usize;
                    SendMessageTimeoutW(window as HWND, WM_NULL, 0, 0, SMTO_NORMAL, i32::MAX as u32, &mut out);
                    drop_from(&BUSY, window);
                    if let Ok(each) = EACH.lock() { if let Some(each) = each.as_ref() { each(); } }
                });
            }
            return;
        }
        ShowWindow(game, SW_HIDE);
        if !k.covered {
            SetParent(game, null_mut());
            SetWindowLongPtrW(game, GWL_STYLE, bare(k.style, false) & !(WS_VISIBLE as isize));
            k.out = true;
            set_inside(k.pid, false);
        }
        // (it could not be held while its window was in)
        crate::trail_engine::live_settle();
    }

    /// the editor's own game leaves the page and is not shown: its window is kept, hidden, until it is placed again
    pub fn stow() {
        CAPTURING.store(0, Ordering::SeqCst);
        // (a game still starting is still waited for: its window is taken and kept hidden when it comes)
        if let Ok(mut c) = CAPTURED.lock() { *c = None; }
        TAKEN.with(|t| {
            // SAFETY: as in `place`; a game that has gone is left alone.
            if let Some(k) = t.borrow_mut().as_mut() { unsafe { put_away(k); } }
        });
        // SAFETY: as in `place`.
        unsafe { hole_end(); }
    }

    /// give the game its window back as it was: its own style, no parent, where it stood.
    pub fn hide() {
        CAPTURING.store(0, Ordering::SeqCst);
        wait_end();
        // SAFETY: as in `place`.
        unsafe {
            hole_end();
            made_end(null_mut());
            // (a window hidden as it came up and never taken is the game's own again)
            for found in FOUND.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default() {
                if IsWindow(found as HWND) != 0 { ShowWindowAsync(found as HWND, SW_SHOWNOACTIVATE); }
            }
        }
        if let Ok(mut c) = CAPTURED.lock() { *c = None; }
        TAKEN.with(|t| {
            let Some(k) = t.borrow_mut().take() else { return };
            let game = k.game as HWND;
            drop_from(&HELD, k.game);
            set_inside(k.pid, false);
            // SAFETY: as in `place`; a game that has gone is left alone.
            unsafe {
                if IsWindow(game) == 0 || (!k.covered && !k.out && GetParent(game).is_null()) || !answers(game) { return; }
                if !k.covered && !k.out { SetParent(game, null_mut()); }
                EnableWindow(game, 1);
                ClipCursor(null_mut());
                SetWindowLongPtrW(game, GWL_EXSTYLE, k.ex);
                SetWindowLongPtrW(game, GWL_STYLE, k.style);
                SetWindowPos(game, null_mut(), k.at.left, k.at.top, k.at.right - k.at.left, k.at.bottom - k.at.top, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        });
    }
}

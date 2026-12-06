//! the running game's picture inside Peptide's own window, on the test page.
//!
//! macOS: the game loads a small library as it starts (`src/frametap/`), which copies each
//! frame the game presents into a surface on the graphics card and says in a small file which
//! surface that is. a layer laid over the page shows that surface, redrawn each time the game
//! has presented another frame: the game's own picture at the game's own rate, with nothing
//! copied through the page.
//!
//! Windows: the game's own window is taken into Peptide's, as a child laid over the page at the
//! place kept for it, and given back as it was when the view goes. it is still the game's
//! window, so it draws and takes keys as it always does.
//!
//! other systems have no such view yet: there the game keeps its own window.

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
pub use win::*;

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
    }
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// the library the game loads, as it was built (`src/frametap/build.sh`).
    const TAP: &[u8] = include_bytes!("frametap/frametap.dylib");
    /// the one for a game that draws through the system's own OpenGL context (`frametap/airtap.m`).
    const AIR_TAP: &[u8] = include_bytes!("frametap/airtap.dylib");
    static WATCHING: AtomicBool = AtomicBool::new(false);

    // `view` is the sharp picture; `around`, when the page asks for it, the same frames blurred and enlarged behind it
    struct Shown { view: Retained<NSView>, around: Option<Retained<NSView>>, surface: *mut c_void, id: u32 }
    thread_local! { static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) }; }

    fn home() -> PathBuf {
        std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide")
    }
    /// the file the game's library writes: which surface, its size, how many frames. (the game started for testing
    /// writes this one; a game kept for the editor writes one of its own, in its session's folder)
    pub fn info_path() -> PathBuf { home().join("frametap.bin") }
    static SOURCE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    /// which game's frames the view shows: the file that game's library writes.
    pub fn set_source(file: PathBuf) { if let Ok(mut s) = SOURCE.lock() { *s = Some(file); } }
    fn source() -> PathBuf { SOURCE.lock().ok().and_then(|s| s.clone()).unwrap_or_else(info_path) }
    /// what a game is started with so that it shares its frames into `file`: the library, written out beside
    /// Peptide's own files, and where to write.
    pub fn tap_env(file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> {
        let lib = home().join("frametap.dylib");
        if std::fs::create_dir_all(home()).is_err() { return Vec::new(); }
        if std::fs::read(&lib).ok().as_deref() != Some(TAP) && std::fs::write(&lib, TAP).is_err() { return Vec::new(); }
        vec![("PEPTIDE_ENGINE_INSERT", lib.into_os_string()), ("PEPTIDE_FRAMETAP", file.as_os_str().to_os_string())]
    }

    /// the same for SSF2: its library, where to write, and its window drawn through the graphics
    /// card (the only way its frames can be taken from it).
    pub fn tap_env_ssf2(file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> {
        let lib = home().join("airtap.dylib");
        if std::fs::create_dir_all(home()).is_err() { return Vec::new(); }
        if std::fs::read(&lib).ok().as_deref() != Some(AIR_TAP) && std::fs::write(&lib, AIR_TAP).is_err() { return Vec::new(); }
        vec![("PEPTIDE_SSF2_INSERT", lib.into_os_string()), ("PEPTIDE_FRAMETAP", file.as_os_str().to_os_string()), ("PEPTIDE_SSF2_RENDER", "direct".into())]
    }

    /// what that file says now: `(surface, width, height, frames)`, once the game has shared a frame.
    pub fn info() -> Option<(u32, u32, u32, u64)> {
        let b = std::fs::read(source()).ok()?;
        if b.len() < 24 || b[0..4] != 0x5045_5054u32.to_le_bytes() { return None; }
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let frames = u64::from_le_bytes(b[16..24].try_into().ok()?);
        (u(4) != 0).then(|| (u(4), u(8), u(12), frames))
    }

    /// have the next game Peptide starts load the library: it is written out beside Peptide's own
    /// files, and the launch is told where it is and where to write what it shares.
    pub fn arm() -> std::io::Result<()> {
        let lib = home().join("frametap.dylib");
        std::fs::create_dir_all(home())?;
        if std::fs::read(&lib).ok().as_deref() != Some(TAP) { std::fs::write(&lib, TAP)?; }
        std::env::set_var("PEPTIDE_ENGINE_INSERT", &lib);
        std::env::set_var("PEPTIDE_FRAMETAP", info_path());
        Ok(())
    }
    /// the next game starts as it always has.
    pub fn disarm() {
        std::env::remove_var("PEPTIDE_ENGINE_INSERT");
        std::env::remove_var("PEPTIDE_FRAMETAP");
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
                    }
                    // (under the page, which is see-through where the game shows: the page's own controls stay over the picture)
                    let _: () = msg_send![content, addSubview: &*view, positioned: -1isize, relativeTo: std::ptr::null::<AnyObject>()];
                    *s = Some(Shown { view, around: None, surface: std::ptr::null_mut(), id: 0 });
                }
                if let Some(shown) = s.as_ref() {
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
            }
            true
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

    /// watch the game's frame count and call `each` once for every new frame (off the main thread:
    /// `each` is to ask the main thread to redraw). one watcher at a time; `hide` ends it.
    pub fn watch(each: impl Fn() + Send + 'static) {
        if WATCHING.swap(true, Ordering::SeqCst) { return; }
        std::thread::spawn(move || {
            let mut last = 0u64;
            while WATCHING.load(Ordering::SeqCst) {
                if let Some((_, _, _, frames)) = info() { if frames != last { last = frames; each(); } }
                // (the file has no event to wake on: a look every couple of milliseconds)
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        });
    }
}

/// (only macOS has a library for a game to load)
#[cfg(not(target_os = "macos"))]
pub fn tap_env(_file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> { Vec::new() }
#[cfg(not(target_os = "macos"))]
pub fn awake(_on: bool) {}
#[cfg(not(target_os = "macos"))]
pub fn tap_env_ssf2(_file: &std::path::Path) -> Vec<(&'static str, std::ffi::OsString)> { Vec::new() }

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::ptr::null_mut;
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetParent, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        SetParent, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, GW_OWNER, HWND_TOP, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER,
        SWP_SHOWWINDOW, WS_CAPTION, WS_CHILD, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };

    /// the game's window while it is Peptide's child, and what it was before: its style and where it stood.
    struct Taken { game: isize, style: isize, at: RECT }
    thread_local! { static TAKEN: RefCell<Option<Taken>> = const { RefCell::new(None) }; }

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

    struct Search { under: String, found: HWND }
    unsafe extern "system" fn each_window(hwnd: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search as *mut Search);
        // a main window (shown, owned by no other) of a program that runs from the game's folder
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() { return 1; }
        if !program_of(hwnd).is_some_and(|p| p.starts_with(&search.under)) { return 1; }
        search.found = hwnd;
        0
    }
    /// the window of the game that is running, by where its program is: the game's folder as Peptide is set up with it.
    fn game_window() -> Option<HWND> {
        let under = crate::fraytools::default_fraymakers_root().display().to_string().to_lowercase();
        if under.is_empty() { return None; }
        let mut search = Search { under, found: null_mut() };
        // SAFETY: the callback only reads the windows it is handed and writes the one it finds into `search`.
        unsafe { EnumWindows(Some(each_window), &mut search as *mut Search as LPARAM) };
        (!search.found.is_null()).then_some(search.found)
    }

    /// nothing has to be done before a game starts here: its window is taken once it is up.
    pub fn arm() -> std::io::Result<()> { Ok(()) }
    pub fn disarm() {}
    pub fn frame() -> bool { TAKEN.with(|t| t.borrow().is_some()) }
    pub fn watch(_each: impl Fn() + Send + 'static) {}

    /// put the game's window at this place in Peptide's (in the page's own units, from its top left), over the page.
    /// called again, it moves. true once the game's window is there.
    pub fn place(window: &tao::window::Window, x: f64, y: f64, w: f64, h: f64, _whole: bool) -> bool {
        let me = window.hwnd() as HWND;
        let scale = window.scale_factor();
        let px = |v: f64| (v * scale).round() as i32;
        TAKEN.with(|t| {
            let mut t = t.borrow_mut();
            // SAFETY: plain window calls on handles checked to still name windows; done on the thread that owns Peptide's.
            unsafe {
                if t.as_ref().is_some_and(|k| IsWindow(k.game as HWND) == 0) { *t = None; }       // (the game went: nothing to give back)
                if t.is_none() {
                    let Some(game) = game_window() else { return false };
                    let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    GetWindowRect(game, &mut at);
                    let style = GetWindowLongPtrW(game, GWL_STYLE);
                    let bare = (style as u32 & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)) | WS_CHILD;
                    SetWindowLongPtrW(game, GWL_STYLE, bare as isize);
                    SetParent(game, me);
                    *t = Some(Taken { game: game as isize, style, at });
                }
                let Some(k) = t.as_ref() else { return false };
                SetWindowPos(k.game as HWND, HWND_TOP, px(x), px(y), px(w), px(h), SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            true
        })
    }

    /// (the game's window sits on top of the page here, so there is nothing under the page's glass to blur)
    pub fn surround(_window: &tao::window::Window, _at: Option<(f64, f64, f64, f64)>) {}

    /// give the game its window back as it was: its own style, no parent, where it stood.
    pub fn hide() {
        TAKEN.with(|t| {
            let Some(k) = t.borrow_mut().take() else { return };
            let game = k.game as HWND;
            // SAFETY: as in `place`; a game that has gone is left alone.
            unsafe {
                if IsWindow(game) == 0 || GetParent(game).is_null() { return; }
                SetParent(game, null_mut());
                SetWindowLongPtrW(game, GWL_STYLE, k.style);
                SetWindowPos(game, null_mut(), k.at.left, k.at.top, k.at.right - k.at.left, k.at.bottom - k.at.top, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        });
    }
}

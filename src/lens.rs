//! the page's glass lens: what lies under a piece of glass, as pixels the page can bend.
//!
//! the page draws its own glass, but a web view cannot read back what it has painted, so the app
//! takes a picture of the page when glass appears (a panel lifted, a menu opened) and hands it over
//! at `peptidelens://snap/<n>` as plain RGBA rows, top first. the page lays its own canvases over
//! it (they keep moving under the glass) and bends the lot in one shader, the same on every system.
//! where the game's own picture lies under the page, the part of it under the glass is handed over
//! the same way, at `peptidelens://game/<n>`, for each frame the game shows while glass is over it.

use std::sync::{Arc, Mutex};

/// one picture handed to the page: its number (the page asks for the one it was told of), size, and RGBA rows.
#[derive(Clone)]
pub struct Shot { pub n: u32, pub w: u32, pub h: u32, pub rgba: Arc<Vec<u8>> }

static SNAP: Mutex<Option<Shot>> = Mutex::new(None);
/// the newest few parts of the game's frames: a new frame can come before the page has fetched the one it was told of
static GAME: Mutex<std::collections::VecDeque<Shot>> = Mutex::new(std::collections::VecDeque::new());
static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn next_n() -> u32 { COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 }
pub fn keep_snap(s: Shot) { if let Ok(mut k) = SNAP.lock() { *k = Some(s); } }
pub fn keep_game(s: Shot) { if let Ok(mut k) = GAME.lock() { if k.len() >= 4 { k.pop_front(); } k.push_back(s); } }

/// the part of the page glass is over now (page units), while it lies over the game's picture; none once it has gone.
static GAME_WANT: Mutex<Option<(f64, f64, f64, f64)>> = Mutex::new(None);
/// what `@@lens:game:` says: `{x,y,w,h}` while glass is over the game, anything else once it is not.
pub fn want_game(json: &str) {
    let r = serde_json::from_str::<serde_json::Value>(json).ok().filter(|v| v.is_object());
    let at = r.map(|v| { let n = |k: &str| v[k].as_f64().unwrap_or(0.0); (n("x"), n("y"), n("w"), n("h")) });
    if std::env::var_os("PEPTIDE_LENS_DEBUG").is_some() { eprintln!("lens: glass over the game at {at:?}"); }
    if at.is_none() { if let Ok(mut k) = GAME.lock() { k.clear(); } }
    if let Ok(mut k) = GAME_WANT.lock() { *k = at; }
}
/// the part of the game's newest frame under the glass, kept for the page to fetch; the JS that tells it. called on
/// the main thread for each frame the game shows, and once when the glass moves.
pub fn game_shot() -> Option<String> {
    let at = GAME_WANT.lock().ok().and_then(|k| *k)?;
    let Some((w, h, rgba, page)) = crop(at) else {
        if std::env::var_os("PEPTIDE_LENS_DEBUG").is_some() { eprintln!("lens: no frame of the game under {at:?}"); }
        return None;
    };
    let s = Shot { n: next_n(), w, h, rgba: Arc::new(rgba) };
    let js = format!("window.onLensGame && onLensGame({}, {}, {}, {:.1}, {:.1}, {:.1}, {:.1})", s.n, s.w, s.h, page.0, page.1, page.2, page.3);
    keep_game(s);
    Some(js)
}
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn crop(at: (f64, f64, f64, f64)) -> Option<crate::game_view::Crop> { crate::game_view::crop(at, 768) }
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn crop(_at: (f64, f64, f64, f64)) -> Option<crate::game_view::Crop> { None }

/// the game's whole picture while the page lies over it on a system where the game's own window is otherwise over the
/// page (Windows, Linux): the page shows it where the game is, for as long as it is covered.
static COVER: Mutex<std::collections::VecDeque<Shot>> = Mutex::new(std::collections::VecDeque::new());
/// the newest captured frame, kept for the page to fetch at `peptidelens://cover/<n>`; the JS that tells it.
#[cfg(any(windows, target_os = "linux"))]
pub fn cover_shot() -> Option<String> {
    let (w, h, rgba, page) = crate::game_view::covered_frame(1280)?;
    let s = Shot { n: next_n(), w, h, rgba: Arc::new(rgba) };
    let js = format!("window.onGameCover && onGameCover({}, {}, {}, {:.1}, {:.1}, {:.1}, {:.1})", s.n, s.w, s.h, page.0, page.1, page.2, page.3);
    if let Ok(mut k) = COVER.lock() { if k.len() >= 3 { k.pop_front(); } k.push_back(s); }
    Some(js)
}

/// where the page fetches its script on windows, which takes no page over 2 MB (`ui_page`)
#[cfg(any(windows, test))]
pub const SCRIPT_AT: &str = "http://peptidelens.script/page.js";
static SCRIPT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
#[cfg(windows)]
pub fn keep_script(js: String) { let _ = SCRIPT.set(js.into_bytes()); }

/// the answer to `peptidelens://<what>/<n>`: the picture kept, if it is the one asked for, or the page's script.
pub fn serve(path: &str) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    // (`peptidelens://snap/3` comes as `snap/3`; Windows serves it as `http://peptidelens.snap/3`)
    let mut parts = path.trim_start_matches("peptidelens.").trim_start_matches('/').split('/');
    let (what, n) = (parts.next().unwrap_or(""), parts.next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0));
    if std::env::var_os("PEPTIDE_LENS_DEBUG").is_some() { eprintln!("lens: asked for {path:?} -> {what:?} {n}"); }
    let kept = match what {
        "snap" => SNAP.lock().ok().and_then(|k| k.clone()).filter(|s| s.n == n),
        "game" => GAME.lock().ok().and_then(|k| k.iter().find(|s| s.n == n).cloned()),
        "cover" => COVER.lock().ok().and_then(|k| k.iter().find(|s| s.n == n).cloned()),
        _ => None,
    };
    let builder = wry::http::Response::builder().header("Access-Control-Allow-Origin", "*").header("Cache-Control", "no-store");
    if let (true, Some(js)) = (what == "script", SCRIPT.get()) {
        return builder.header("Content-Type", "text/javascript; charset=utf-8").body(std::borrow::Cow::Borrowed(&js[..])).unwrap_or_default();
    }
    match kept {
        Some(s) => builder.header("Content-Type", "application/octet-stream").body(std::borrow::Cow::Owned(s.rgba.to_vec())).unwrap_or_default(),
        None => builder.status(404).body(std::borrow::Cow::Borrowed(&[][..])).unwrap_or_default(),
    }
}

/// what the page is told once a picture of it is ready: `onLensSnap(n, w, h)`.
pub fn told_snap(s: &Shot) -> String { format!("window.onLensSnap && onLensSnap({}, {}, {})", s.n, s.w, s.h) }

#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use objc2::runtime::AnyObject;
    use objc2::msg_send;
    use std::ffi::c_void;

    #[repr(C)] #[derive(Clone, Copy)] struct CGPoint { x: f64, y: f64 }
    #[repr(C)] #[derive(Clone, Copy)] struct CGSize { w: f64, h: f64 }
    // SAFETY: laid out as Cocoa's own CGRect, a point and a size.
    unsafe impl objc2::Encode for CGRect { const ENCODING: objc2::Encoding = objc2::Encoding::Struct("CGRect", &[objc2::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]), CGSize::ENCODING]); }
    // SAFETY: laid out as Cocoa's own CGSize, two doubles.
    unsafe impl objc2::Encode for CGSize { const ENCODING: objc2::Encoding = objc2::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]); }
    #[repr(C)] #[derive(Clone, Copy)] struct CGRect { o: CGPoint, s: CGSize }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(img: *const c_void) -> usize;
        fn CGImageGetHeight(img: *const c_void) -> usize;
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(cs: *mut c_void);
        fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, cs: *mut c_void, info: u32) -> *mut c_void;
        fn CGContextDrawImage(ctx: *mut c_void, rect: CGRect, img: *const c_void);
        fn CGContextRelease(ctx: *mut c_void);
        fn CGContextSetInterpolationQuality(ctx: *mut c_void, q: i32);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRetain(cf: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    /// RGBA, alpha premultiplied and last, bytes in that order
    const RGBA: u32 = 1 | (4 << 12);

    /// a CGImage's pixels as RGBA rows, top first, `shrink` times smaller each way.
    pub(crate) unsafe fn rgba_of(img: *const c_void, shrink: usize) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h) = (CGImageGetWidth(img) / shrink.max(1), CGImageGetHeight(img) / shrink.max(1));
        if w == 0 || h == 0 { return None; }
        let mut buf = vec![0u8; w * h * 4];
        let cs = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(buf.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, cs, RGBA);
        CGColorSpaceRelease(cs);
        if ctx.is_null() { return None; }
        CGContextSetInterpolationQuality(ctx, 2);
        CGContextDrawImage(ctx, CGRect { o: CGPoint { x: 0.0, y: 0.0 }, s: CGSize { w: w as f64, h: h as f64 } }, img);
        CGContextRelease(ctx);
        Some((w as u32, h as u32, buf))
    }

    /// take a picture of the page as it is on screen now; `done` gets the JS that tells the page, once it is kept.
    pub fn snap(webview: &wry::WebView, done: impl Fn(String) + Send + 'static) {
        let started = std::time::Instant::now();
        // (half the page's size: it is only seen bent at a glass rim, and a whole one held up the first frame of the drag)
        page_picture(webview, 0.5, move |w, h, rgba| {
            let s = Shot { n: next_n(), w, h, rgba: Arc::new(rgba) };
            if std::env::var_os("PEPTIDE_LENS_DEBUG").is_some() { eprintln!("lens: snapshot {}x{} in {:?}", w, h, started.elapsed()); }
            let js = told_snap(&s);
            keep_snap(s);
            done(js);
        });
    }

    /// a picture of the page as it is now, at the page's own size, as RGBA rows top first (alpha premultiplied: the page
    /// is see-through where it paints nothing). WebKit draws it apart from the screen, so a covered window or a locked
    /// screen gives it all the same. `done` runs off the main thread.
    pub fn page_rgba(webview: &wry::WebView, done: impl FnOnce(u32, u32, Vec<u8>) + Send + 'static) { page_picture(webview, 1.0, done) }

    /// the same at this share of the page's size: less than the whole is of the page as last drawn, without waiting for it
    fn page_picture(webview: &wry::WebView, share: f64, done: impl FnOnce(u32, u32, Vec<u8>) + Send + 'static) {
        use wry::WebViewExtMacOS;
        let done = Arc::new(std::sync::Mutex::new(Some(done)));
        let wv = webview.webview();
        let block = block2::RcBlock::new(move |image: *mut AnyObject, _err: *mut AnyObject| {
            if image.is_null() { return; }
            // SAFETY: WebKit hands a live NSImage to its completion handler; its CGImage is retained here so it outlives
            // the image while it is read on another thread.
            let cg = unsafe {
                let cg: *const c_void = msg_send![image, CGImageForProposedRect: std::ptr::null_mut::<c_void>(), context: std::ptr::null_mut::<AnyObject>(), hints: std::ptr::null_mut::<AnyObject>()];
                if cg.is_null() { return; }
                let pt: CGSize = msg_send![image, size];
                let shrink = if pt.w > 0.0 { (CGImageGetWidth(cg) as f64 / pt.w).round().max(1.0) as usize } else { 1 };
                (CFRetain(cg) as usize, shrink)
            };
            let (cg, shrink) = cg;
            // (read at the page's own size rather than the screen's pixels, off the main thread: the glass blurs what it
            // bends, and a full retina picture read here held up the first frames of the drag)
            let done = done.clone();
            std::thread::spawn(move || {
                // SAFETY: `cg` was retained above and is released once read; CGImage is safe to read from any thread.
                let shot = unsafe { let r = rgba_of(cg as *const c_void, shrink); CFRelease(cg as *const c_void); r };
                let Some((w, h, rgba)) = shot else { return };
                if let Some(f) = done.lock().ok().and_then(|mut f| f.take()) { f(w, h, rgba); }
            });
        });
        // SAFETY: plain WebKit calls on the main thread; a nil configuration takes the whole visible page, one made here is let go of after.
        unsafe {
            let how: *mut AnyObject = if share < 1.0 { objc2::runtime::AnyClass::get(c"WKSnapshotConfiguration").map_or(std::ptr::null_mut(), |c| msg_send![c, new]) } else { std::ptr::null_mut() };
            if !how.is_null() {
                let bounds: CGRect = msg_send![&*wv, bounds];
                let wide: *mut AnyObject = msg_send![objc2::class!(NSNumber), numberWithDouble: (bounds.s.w * share).round()];
                let _: () = msg_send![how, setSnapshotWidth: wide];
                let _: () = msg_send![how, setAfterScreenUpdates: false];
            }
            let _: () = msg_send![&*wv, takeSnapshotWithConfiguration: how, completionHandler: &*block];
            if !how.is_null() { let _: () = msg_send![how, release]; }
        }
    }

    /// one frame of the page drawn now, asked for rather than waited on: a page whose screen is locked draws none by
    /// itself, and a picture taken of it draws one (its frame callbacks and all). `done` runs once it is drawn
    pub fn draw_once(webview: &wry::WebView, done: impl FnOnce() + 'static) {
        use wry::WebViewExtMacOS;
        let wv = webview.webview();
        let done = std::cell::RefCell::new(Some(done));
        let block = block2::RcBlock::new(move |_image: *mut AnyObject, _err: *mut AnyObject| { if let Some(f) = done.borrow_mut().take() { f(); } });
        // SAFETY: a plain WebKit call on the main thread; the picture itself is let go of unread.
        unsafe { let _: () = msg_send![&*wv, takeSnapshotWithConfiguration: std::ptr::null_mut::<AnyObject>(), completionHandler: &*block]; }
    }

    /// a run driven from a terminal (`PEPTIDE_GUI_EVAL`) keeps the page's frames coming while its window is covered or
    /// the screen is locked: WebKit otherwise stops a hidden page's frames, and a probe paced on them waits forever
    pub fn keep_frames_when_hidden(webview: &wry::WebView) {
        use wry::WebViewExtMacOS;
        let wv = webview.webview();
        let sel = objc2::sel!(_setWindowOcclusionDetectionEnabled:);
        // SAFETY: a WebKit call on the main thread, made only where this WebKit answers to it.
        unsafe {
            let can: bool = msg_send![&*wv, respondsToSelector: sel];
            if can { let _: () = msg_send![&*wv, _setWindowOcclusionDetectionEnabled: false]; }
        }
    }
}

/// a probe's picture of the window: the game's frame where it lies under the page, the page over it, on the window's
/// own colour where neither paints, written to `path` as a PNG. `game` is a crop as `game_view::crop` gives it.
#[cfg(target_os = "macos")]
pub fn probe_png(path: &std::path::Path, w: u32, h: u32, page: &[u8], game: Option<(u32, u32, Vec<u8>, (f64, f64, f64, f64))>) -> std::io::Result<()> {
    const BACK: [u8; 3] = [38, 38, 36];
    let mut out = vec![0u8; (w * h * 4) as usize];
    for px in out.as_chunks_mut::<4>().0 { px[..3].copy_from_slice(&BACK); px[3] = 255; }
    if let Some((gw, gh, g, (gx, gy, gwp, ghp))) = game {
        let (x0, y0) = (gx.max(0.0) as u32, gy.max(0.0) as u32);
        let (x1, y1) = (((gx + gwp).ceil() as u32).min(w), ((gy + ghp).ceil() as u32).min(h));
        for y in y0..y1 { for x in x0..x1 {
            let sx = (((x as f64 + 0.5 - gx) / gwp * gw as f64) as u32).min(gw - 1);
            let sy = (((y as f64 + 0.5 - gy) / ghp * gh as f64) as u32).min(gh - 1);
            let (s, o) = (((sy * gw + sx) * 4) as usize, ((y * w + x) * 4) as usize);
            out[o..o + 3].copy_from_slice(&g[s..s + 3]);
        } }
    }
    // (the page's alpha is premultiplied: what it paints, plus what lies under it as much as it lets through)
    for (o, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(page.as_chunks::<4>().0) {
        let through = 255 - p[3] as u32;
        for c in 0..3 { o[c] = (p[c] as u32 + o[c] as u32 * through / 255).min(255) as u8; }
    }
    image::RgbaImage::from_raw(w, h, out)
        .ok_or_else(|| std::io::Error::other("picture size"))?
        .save(path).map_err(std::io::Error::other)
}

/// take a picture of the page as it is on screen now (WebView2 hands it over as a PNG); `done` gets the JS that tells
/// the page, once it is kept.
#[cfg(windows)]
pub fn snap(webview: &wry::WebView, done: impl Fn(String) + Send + 'static) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use webview2_com::CapturePreviewCompletedHandler;
    use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
    use windows::Win32::UI::Shell::SHCreateMemStream;
    use wry::WebViewExtWindows;
    let started = std::time::Instant::now();
    let done = Arc::new(std::sync::Mutex::new(done));
    // SAFETY: plain WebView2 calls on the thread that owns the web view; the stream lives until the handler has read it.
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else { return };
        let Some(stream) = SHCreateMemStream(None) else { return };
        let kept: IStream = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            if result.is_err() { return Ok(()); }
            kept.Seek(0, STREAM_SEEK_SET, None)?;
            let mut stat = STATSTG::default();
            kept.Stat(&mut stat, STATFLAG_NONAME)?;
            let mut bytes = vec![0u8; stat.cbSize as usize];
            let mut read = 0u32;
            kept.Read(bytes.as_mut_ptr() as *mut std::ffi::c_void, bytes.len() as u32, Some(&mut read)).ok()?;
            bytes.truncate(read as usize);
            let done = done.clone();
            std::thread::spawn(move || {
                let Ok(img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) else { return };
                let mut img = img.to_rgba8();
                if img.width() > 1920 {
                    img = image::imageops::resize(&img, (img.width() / 2).max(1), (img.height() / 2).max(1), image::imageops::FilterType::Triangle);
                }
                let s = Shot { n: next_n(), w: img.width(), h: img.height(), rgba: Arc::new(img.into_raw()) };
                if std::env::var_os("PEPTIDE_LENS_DEBUG").is_some() { eprintln!("lens: snapshot {}x{} in {:?}", s.w, s.h, started.elapsed()); }
                let js = told_snap(&s);
                keep_snap(s);
                if let Ok(f) = done.lock() { f(js); }
            });
            Ok(())
        }));
        let _ = core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler);
    }
}

/// take a picture of the page as it is on screen now (WebKitGTK hands it over as a cairo surface); `done` gets the JS
/// that tells the page, once it is kept.
#[cfg(target_os = "linux")]
pub fn snap(webview: &wry::WebView, done: impl Fn(String) + Send + 'static) {
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
    use wry::WebViewExtUnix;
    let started = std::time::Instant::now();
    let done = Arc::new(std::sync::Mutex::new(done));
    webview.webview().snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&gtk::gio::Cancellable>, move |result| {
        let Ok(surface) = result else { return };
        let Ok(mut image) = gtk::cairo::ImageSurface::try_from(surface) else { return };
        image.flush();
        let (w, h, stride) = (image.width().max(0) as usize, image.height().max(0) as usize, image.stride().max(0) as usize);
        let Ok(data) = image.data() else { return };
        let raw = data.to_vec();
        let done = done.clone();
        std::thread::spawn(move || {
            // (cairo keeps four bytes a pixel, blue first on this byte order, alpha already multiplied in: as the lens takes it)
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let (i, o) = (y * stride + x * 4, (y * w + x) * 4);
                    rgba[o] = raw[i + 2];
                    rgba[o + 1] = raw[i + 1];
                    rgba[o + 2] = raw[i];
                    rgba[o + 3] = raw[i + 3];
                }
            }
            let s = Shot { n: next_n(), w: w as u32, h: h as u32, rgba: Arc::new(rgba) };
            if std::env::var_os("PEPTIDE_LENS_DEBUG").is_some() { eprintln!("lens: snapshot {}x{} in {:?}", s.w, s.h, started.elapsed()); }
            let js = told_snap(&s);
            keep_snap(s);
            if let Ok(f) = done.lock() { f(js); }
        });
    });
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub fn snap(_webview: &wry::WebView, _done: impl Fn(String) + Send + 'static) {}

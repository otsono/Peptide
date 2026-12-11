//! where the app's window was: its size, its place and whether it filled the screen, kept between runs. a first
//! window opens roomy enough for the editor's three columns, inside the screen it opens on.

use super::prefs_path;

const KEY: &str = "peptide.window";

/// a window's place: its top left on the desktop (in the screen's own pixels), the size of what it shows (in the
/// page's units) and whether it is maximized. the place and size are the ones it has while it is not.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Place { pub x: i32, pub y: i32, pub w: f64, pub h: f64, pub max: bool }

/// the smallest a kept size is believed at
const LEAST: (f64, f64) = (360.0, 400.0);

fn read(v: &serde_json::Value) -> Option<Place> {
    let n = |k: &str| v[k].as_f64();
    let (w, h) = (n("w")?, n("h")?);
    if !(w >= LEAST.0 && h >= LEAST.1 && w.is_finite() && h.is_finite()) { return None; }
    Some(Place { x: n("x")? as i32, y: n("y")? as i32, w, h, max: v["max"] == true })
}

/// the place kept from the run before, if one was.
pub(super) fn kept() -> Option<Place> {
    let all: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(prefs_path()).ok()?).ok()?;
    read(&all[KEY])
}

/// keep this place for the next run (beside what the page keeps, in the same file).
pub(super) fn keep(p: Place) {
    let path = prefs_path();
    let mut all = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
    let now = serde_json::json!({ "x": p.x, "y": p.y, "w": p.w.round(), "h": p.h.round(), "max": p.max });
    if all[KEY] == now { return; }
    all[KEY] = now;
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    let _ = crate::platform::write_atomic(&path, all.to_string());
}

/// whether a window is maximized, and whether it is minimized, as it is this moment (asked of the system itself on
/// Windows: there a window is told it moved before it is told it was maximized).
pub(super) fn shape(window: &tao::window::Window) -> (bool, bool) {
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed};
        let hwnd = window.hwnd() as windows_sys::Win32::Foundation::HWND;
        // SAFETY: plain questions about a window this program owns.
        unsafe { (IsZoomed(hwnd) != 0, IsIconic(hwnd) != 0) }
    }
    #[cfg(not(windows))]
    { (window.is_maximized(), window.is_minimized()) }
}

/// where a window is now, if it is neither maximized nor minimized.
pub(super) fn of(window: &tao::window::Window) -> Option<Place> {
    if shape(window) != (false, false) { return None; }
    let at = window.outer_position().ok()?;
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    Some(Place { x: at.x, y: at.y, w: size.width, h: size.height, max: false })
}

/// the size a first window opens at, on a screen this large (in the page's units): wide enough for a column either
/// side of the stage to be widened, and never more than the screen has.
pub(super) fn first_size(screen: Option<(f64, f64)>) -> (f64, f64) {
    // (most of the screen, short of filling it)
    match screen {
        Some((sw, sh)) if sw > 0.0 && sh > 0.0 => ((sw * 0.9).round().max(LEAST.0), (sh * 0.88).round().max(LEAST.1)),
        _ => (940.0, 720.0),
    }
}

/// whether a window kept at `p` can still be reached: a stretch of its title bar lies on one of the `screens` (each
/// its left, top, width and height, in pixels). a screen unplugged since must not leave the window out of sight.
pub(super) fn on_a_screen(p: Place, screens: &[(i32, i32, i32, i32)]) -> bool {
    let (x, y) = (p.x + 80, p.y + 16);
    screens.iter().any(|&(l, t, w, h)| x >= l && x < l + w && y >= t && y < t + h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_window_fits_the_screen_it_opens_on() {
        assert_eq!(first_size(Some((1920.0, 1080.0))), (1728.0, 950.0));
        let (w, h) = first_size(Some((1366.0, 768.0)));
        assert!(w < 1366.0 && w > 1200.0 && h < 768.0 && h > 600.0, "{w}x{h}");
        assert_eq!(first_size(None), (940.0, 720.0));
    }

    #[test]
    fn a_kept_place_is_read_back_and_a_broken_one_is_not() {
        let p = read(&serde_json::json!({ "x": -1200, "y": 40, "w": 1100.0, "h": 700.0, "max": true })).unwrap();
        assert_eq!(p, Place { x: -1200, y: 40, w: 1100.0, h: 700.0, max: true });
        assert!(read(&serde_json::json!({ "x": 0, "y": 0, "w": 10.0, "h": 700.0 })).is_none());
        assert!(read(&serde_json::json!({ "w": 900.0, "h": 700.0 })).is_none());
        assert!(read(&serde_json::Value::Null).is_none());
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_not_used() {
        let screens = [(0, 0, 1920, 1080), (-1920, 0, 1920, 1080)];
        let at = |x, y| Place { x, y, w: 900.0, h: 700.0, max: false };
        assert!(on_a_screen(at(100, 100), &screens));
        assert!(on_a_screen(at(-1500, 300), &screens));
        assert!(!on_a_screen(at(2500, 100), &screens));
        assert!(!on_a_screen(at(100, -32000), &screens));
    }
}

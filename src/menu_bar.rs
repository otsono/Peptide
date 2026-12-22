//! Peptide's menu bar on Windows and Linux: the system's own, under the window's title bar, with
//! File, Edit and View. the page says what each holds (`[{ key, items: [{ id, label, hint, off,
//! on, sep }] }]`, the rows its own menus are drawn from), and a choice is handed back by its id.
//! macOS has `app_menu.rs`.
#![cfg(any(windows, target_os = "linux"))]

use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::cell::RefCell;

thread_local! {
    /// the bar and its menus by key, kept for as long as the window is
    static BAR: RefCell<Option<(Menu, Vec<(&'static str, Submenu)>)>> = const { RefCell::new(None) };
}

/// put the bar on `window`. `send` is handed the id of each item chosen
pub fn install(window: &tao::window::Window, send: impl Fn(String) + Send + Sync + 'static) {
    let bar = Menu::new();
    let menus: Vec<(&'static str, Submenu)> = [("file", "File"), ("edit", "Edit"), ("view", "View")].into_iter().map(|(key, title)| (key, Submenu::new(title, true))).collect();
    for (_, menu) in &menus { if let Err(e) = bar.append(menu) { eprintln!("peptide: no menu bar: {e}"); return; } }
    #[cfg(windows)]
    let up = {
        use tao::platform::windows::WindowExtWindows;
        // SAFETY: the handle is this window's own, alive for as long as the bar is.
        unsafe { bar.init_for_hwnd_with_theme(window.hwnd() as _, muda::MenuTheme::Dark) }
    };
    #[cfg(target_os = "linux")]
    let up = {
        use tao::platform::unix::WindowExtUnix;
        bar.init_for_gtk_window(window.gtk_window(), window.default_vbox())
    };
    if let Err(e) = up { eprintln!("peptide: no menu bar: {e}"); return; }
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| send(e.id().0.clone())));
    BAR.with(|b| *b.borrow_mut() = Some((bar, menus)));
}

/// what the menus hold now, as the page says it. false: there is no bar to hold them
pub fn set(json: &str) -> bool {
    let said: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    BAR.with(|b| {
        let b = b.borrow();
        let Some((_, menus)) = b.as_ref() else { return false };
        for one in &said {
            let Some((_, menu)) = menus.iter().find(|(key, _)| one["key"].as_str() == Some(key)) else { continue };
            while menu.remove_at(0).is_some() {}
            for row in one["items"].as_array().into_iter().flatten() {
                if row["sep"].as_bool() == Some(true) { let _ = menu.append(&PredefinedMenuItem::separator()); continue; }
                // (an `&` in a name is the name's own, not the mark of the letter to press)
                let mut text = row["label"].as_str().unwrap_or("").replace('&', "&&");
                // (the keys are the page's to answer: here they are only shown, and Windows has a column for them)
                if let (true, Some(hint)) = (cfg!(windows), row["hint"].as_str()) { text = format!("{text}\t{hint}"); }
                let (id, on) = (row["id"].as_str().unwrap_or(""), row["off"].as_bool() != Some(true) && !row["id"].is_null());
                let _ = match row["on"].as_bool() {
                    Some(ticked) => menu.append(&CheckMenuItem::with_id(id, text, on, ticked, None)),
                    None => menu.append(&MenuItem::with_id(id, text, on, None)),
                };
            }
        }
        true
    })
}

//! Peptide's own menu bar on macOS: the usual app and Edit menus (so copy, paste and undo have
//! their keys in the page's text boxes), a File menu with the editor's Save and Export and their
//! keys, and a View menu that lists the animation editor's panels
//! with a tick on each one showing, the same list the editor's own View button gives. choosing
//! one tells the page, and the page says back what is showing now.
//!
//! Windows and Linux have `menu_bar.rs`, the system's bar filled from the page's own menus; where
//! that bar cannot be made the editor's own bar carries File and Edit (the page's `appMenu`).
#![cfg(target_os = "macos")]

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::cell::RefCell;

type Send = Box<dyn Fn(String)>;

thread_local! {
    /// what a chosen View item is handed to (the panel's id), and the menu and its target, kept alive
    static SEND: RefCell<Option<Send>> = const { RefCell::new(None) };
    static VIEW: RefCell<Option<(Retained<NSMenu>, Retained<Target>, Vec<String>)>> = const { RefCell::new(None) };
}

const RESET: isize = 1000;
const SAVE: isize = 1001;
const EXPORT: isize = 1002;
const UNDO: isize = 1003;
const REDO: isize = 1004;
const PROJECT: isize = 1005;
const SETUP: isize = 1006;
const INJECTIONS: isize = 1007;
const OPEN: isize = 1008;
const NEW: isize = 1009;
const PUBLISH: isize = 1010;
const RELOAD: isize = 1011;
const QUIT: isize = 1012;
const SHOW_LOG: isize = 1013;
const QUICK: isize = 1014;

/// set once the app is on its way out by its own choice: a quit asked of it from then on goes ahead
pub static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Target does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PeptideMenuTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            let id = if tag == RESET { Some("reset".to_string()) } else if tag == SAVE { Some("save".to_string()) } else if tag == EXPORT { Some("export".to_string()) } else if tag == QUICK { Some("quick".to_string()) }
                else if tag == PROJECT { Some("project".to_string()) } else if tag == SETUP { Some("setup".to_string()) } else if tag == INJECTIONS { Some("injections".to_string()) } else if tag == OPEN { Some("open".to_string()) } else if tag == NEW { Some("new".to_string()) } else if tag == PUBLISH { Some("publish".to_string()) } else if tag == RELOAD { Some("reload".to_string()) } else if tag == QUIT { Some("quit".to_string()) } else if tag == SHOW_LOG { Some("show-log".to_string()) } else if tag == UNDO { Some("undo".to_string()) } else if tag == REDO { Some("redo".to_string()) } else { VIEW.with(|v| v.borrow().as_ref().and_then(|(_, _, ids)| ids.get(tag as usize).cloned())) };
            if let Some(id) = id { SEND.with(|s| { if let Some(send) = s.borrow().as_ref() { send(id); } }); }
        }
    }

    unsafe impl NSObjectProtocol for Target {}
);

fn item(mtm: MainThreadMarker, title: &str, action: Option<objc2::runtime::Sel>, key: &str) -> Retained<NSMenuItem> {
    let it = NSMenuItem::new(mtm);
    it.setTitle(&NSString::from_str(title));
    it.setKeyEquivalent(&NSString::from_str(key));
    // SAFETY: the action is a selector the responder chain (or the item's target) answers to.
    unsafe { it.setAction(action) };
    it
}

fn submenu(mtm: MainThreadMarker, bar: &NSMenu, title: &str) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(title));
    let holder = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    menu
}

/// put the menu bar up. `send` is handed the id of a panel chosen in View (or "reset").
pub fn install(send: impl Fn(String) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    SEND.with(|s| *s.borrow_mut() = Some(Box::new(send)));
    let bar = NSMenu::new(mtm);
    let app = submenu(mtm, &bar, "Peptide");
    // SAFETY: a plain `init` of an NSObject subclass with no instance variables.
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    let target_obj: &AnyObject = &target;
    for (title, key, tag) in [("Settings…", ",", SETUP), ("Injections…", "", INJECTIONS), ("Show Log", "", SHOW_LOG)] {
        let it = item(mtm, title, Some(sel!(pick:)), key);
        // SAFETY: the target is kept alive in VIEW below and answers `pick:`.
        unsafe { it.setTarget(Some(target_obj)) };
        it.setTag(tag);
        app.addItem(&it);
    }
    app.addItem(&NSMenuItem::separatorItem(mtm));
    app.addItem(&item(mtm, "Hide Peptide", Some(sel!(hide:)), "h"));
    app.addItem(&NSMenuItem::separatorItem(mtm));
    {
        let it = item(mtm, "Quit Peptide", Some(sel!(pick:)), "q");
        // SAFETY: the target is kept alive in VIEW below and answers `pick:`.
        unsafe { it.setTarget(Some(target_obj)) };
        it.setTag(QUIT);
        app.addItem(&it);
    }
    ask_before_quit(mtm);
    let file = submenu(mtm, &bar, "File");
    for (title, key, tag) in [("New Project…", "n", NEW), ("Open Project…", "o", OPEN)] {
        let it = item(mtm, title, Some(sel!(pick:)), key);
        // SAFETY: the target is kept alive in VIEW below and answers `pick:`.
        unsafe { it.setTarget(Some(target_obj)) };
        it.setTag(tag);
        file.addItem(&it);
    }
    file.addItem(&NSMenuItem::separatorItem(mtm));
    for (title, key, tag) in [("Save", "s", SAVE), ("Export", "e", EXPORT), ("Quick Export", "\r", QUICK), ("Publish", "", PUBLISH)] {
        let it = item(mtm, title, Some(sel!(pick:)), key);
        // SAFETY: the target is kept alive in VIEW below and answers `pick:`.
        unsafe { it.setTarget(Some(target_obj)) };
        if tag == QUICK { it.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Control); }
        it.setTag(tag);
        file.addItem(&it);
    }
    file.addItem(&NSMenuItem::separatorItem(mtm));
    for (title, key, tag) in [("Reload", "", RELOAD), ("Project Settings", "", PROJECT)] {
        let it = item(mtm, title, Some(sel!(pick:)), key);
        // SAFETY: the target is kept alive in VIEW below and answers `pick:`.
        unsafe { it.setTarget(Some(target_obj)) };
        it.setTag(tag);
        file.addItem(&it);
    }
    let edit = submenu(mtm, &bar, "Edit");
    // (undo and redo are the page's to do: in a box being typed in they are the typing's, anywhere else the editor's own)
    for (title, key, tag) in [("Undo", "z", UNDO), ("Redo", "Z", REDO)] {
        let it = item(mtm, title, Some(sel!(pick:)), key);
        // SAFETY: as for Save and Export above.
        unsafe { it.setTarget(Some(target_obj)) };
        it.setTag(tag);
        edit.addItem(&it);
    }
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    for (title, action, key) in [("Cut", sel!(cut:), "x"), ("Copy", sel!(copy:), "c"), ("Paste", sel!(paste:), "v"), ("Select All", sel!(selectAll:), "a")] {
        edit.addItem(&item(mtm, title, Some(action), key));
    }
    // (the app's windows are never tabs of each other, so the View menu holds only the panels)
    objc2_app_kit::NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
    let view = submenu(mtm, &bar, "View");
    view.setAutoenablesItems(false);
    VIEW.with(|v| *v.borrow_mut() = Some((view, target, Vec::new())));
    set_panels("[]");
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}

/// what the View menu lists: `[{ id, name, on }]` as the page says it (none: the editor is not open).
pub fn set_panels(json: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let rows: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let Some((menu, target, ids)) = v.as_mut() else { return };
        menu.removeAllItems();
        ids.clear();
        if rows.is_empty() {
            let none = item(mtm, "No Panels", None, "");
            none.setEnabled(false);
            menu.addItem(&none);
            return;
        }
        let target_obj: &AnyObject = target;
        for row in &rows {
            let it = item(mtm, row["name"].as_str().unwrap_or(""), Some(sel!(pick:)), "");
            // SAFETY: the target outlives the menu (both are kept in VIEW) and answers `pick:`.
            unsafe { it.setTarget(Some(target_obj)) };
            it.setTag(ids.len() as isize);
            it.setState(if row["on"].as_bool() == Some(true) { 1 } else { 0 });
            ids.push(row["id"].as_str().unwrap_or("").to_string());
            menu.addItem(&it);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let reset = item(mtm, "Reset Panel Layout", Some(sel!(pick:)), "");
        // SAFETY: as above.
        unsafe { reset.setTarget(Some(target_obj)) };
        reset.setTag(RESET);
        menu.addItem(&reset);
    });
}

/// with `PEPTIDE_MENU_CHECK=1`: fill the View menu with two sample panels, say what it then holds,
/// and choose its first item the way a click does, so a run from a terminal shows the whole path
/// working without anyone at the mouse.
pub fn check() {
    if std::env::var("PEPTIDE_MENU_CHECK").ok().as_deref() != Some("1") { return; }
    set_panels(r#"[{"id":"timeline","name":"Timeline","on":true},{"id":"console","name":"Console","on":false}]"#);
    VIEW.with(|v| {
        let v = v.borrow();
        let Some((menu, _, _)) = v.as_ref() else { return };
        let rows: Vec<String> = (0..menu.numberOfItems()).filter_map(|i| menu.itemAtIndex(i)).map(|it| format!("{}{}", it.title(), if it.state() == 1 { " [on]" } else { "" })).collect();
        eprintln!("menu check: View holds {rows:?}");
        menu.performActionForItemAtIndex(1);
    });
    set_panels("[]");
}

/// a quit from outside the window (the Dock's Quit, logging out, a restart) asks the page first, as closing the window
/// does, so changes not yet saved are saved or dropped by choice. the app's own delegate is taught to answer it
fn ask_before_quit(mtm: MainThreadMarker) {
    extern "C" fn should_terminate(_this: *mut AnyObject, _cmd: objc2::runtime::Sel, _sender: *mut AnyObject) -> usize {
        if QUITTING.load(std::sync::atomic::Ordering::SeqCst) { return 1; }      // (NSTerminateNow)
        SEND.with(|s| { if let Some(send) = s.borrow().as_ref() { send("quit".to_string()); } });
        0      // (NSTerminateCancel: the page's answer quits, once it is given)
    }
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: reads the app's delegate on the main thread; a method is only added where the class has none of that
    // name, so a delegate that already answers keeps its own answer.
    unsafe {
        let delegate: *mut AnyObject = msg_send![&*app, delegate];
        if delegate.is_null() { return; }
        let cls = objc2::ffi::object_getClass(delegate as *const _) as *mut objc2::runtime::AnyClass;
        let sel = sel!(applicationShouldTerminate:);
        let imp: objc2::runtime::Imp = std::mem::transmute(should_terminate as extern "C" fn(_, _, _) -> usize);
        let _ = objc2::ffi::class_addMethod(cls, sel, imp, c"Q@:@".as_ptr());
    }
}

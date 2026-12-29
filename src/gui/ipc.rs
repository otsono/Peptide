use super::*;

pub(super) fn io(msg: &str) -> std::io::Error {
    std::io::Error::other(msg.to_string())
}

/// Parse the optional `:<char>` suffix off a boot verb (`@@boot:quick:mario` ->
/// `Some("mario")`, `@@boot:quick` -> `None`).
pub(super) fn boot_char(verb: &str, prefix: &str) -> Option<String> {
    verb.strip_prefix(prefix)
        .and_then(|r| r.strip_prefix(':'))
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// A small JSON blob describing the current config + setup state, passed to the
/// page's `bootRoute` so it can open the Setup wizard (first run) or Home, with each game's
/// location and whether it is really there.
pub(super) fn config_json() -> String {
    let cfg = crate::config::Config::load();
    let s = |v: &str| js_str(v);
    // (what is typed in Settings, else what is found on this computer; nothing where there is neither)
    let shown = |p: Option<std::path::PathBuf>| p.map(|p| p.display().to_string()).unwrap_or_default();
    let ssf2 = if cfg.ssf2_app.is_empty() { shown(cfg.ssf2_app()) } else { cfg.ssf2_app.clone() };
    format!(
        "{{\"configured\":{},\"currentChar\":{},\"stage\":{},\"assist\":{},\
          \"fraymakersRoot\":{},\"fraymakersFound\":{},\"bootName\":{},\"ssf2App\":{},\"ssf2Ready\":{},\
          \"outputDir\":{},\"miscSsf\":{}}}",
        cfg.configured,
        s(&cfg.char_name()),
        s(&cfg.stage()),
        s(&cfg.assist()),
        s(&shown(cfg.fraymakers_root())),
        cfg.fraymakers_installed().is_some(),
        s(&cfg.boot_name),
        s(&ssf2),
        cfg.ssf2_installed().is_some(),
        s(&cfg.output_dir().display().to_string()),
        s(&cfg.misc_ssf),
    )
}

/// Dispatch a screen-router control message. Everything that blocks (file
/// dialogs, conversion, publishing) runs on a worker thread that posts results
/// back via Ev::Js — the tao event loop must never block.
/// Whether anything in the app wants what the game's scripts tell Peptide: a panel, or an
/// injection's own Peptide-side code. With neither, the game is not asked.
pub(super) fn injections_listen() -> bool {
    !crate::injections::panels().is_empty() || !crate::injections::peptide_scripts().is_empty()
}

/// The panels this launch's injections add to the app, as the page draws them.
pub(super) fn panels_json() -> serde_json::Value {
    serde_json::Value::Array(crate::injections::panels().iter()
        .map(|panel| serde_json::json!({ "title": panel.title, "listen": panel.listen })).collect())
}

/// The code this launch's injections run in the app itself, as the page loads it.
pub(super) fn peptide_scripts_json() -> serde_json::Value {
    serde_json::Value::Array(crate::injections::peptide_scripts().iter()
        .map(|(id, code)| serde_json::json!({ "id": id, "code": code })).collect())
}

/// The game's answer to script an injection's Peptide-side code asked it to run
/// (`<request number>|<answer>`): back to the page, which hands it to the code that asked.
pub(super) fn send_ran(payload: &str, proxy: &EventLoopProxy<Ev>) {
    let (request, answer) = payload.split_once('|').unwrap_or((payload, ""));
    let _ = proxy.send_event(Ev::Js(format!("window.onInjectionRan && onInjectionRan({}, {})", js_str(request), js_str(answer))));
}

/// What injections told Peptide since the last poll (`<channel>|<text>`, tab-separated): each
/// goes to the page, which shows it in the panel listening on that channel.
pub(super) fn send_told(payload: &str, proxy: &EventLoopProxy<Ev>) {
    for told in payload.split('\t').filter(|t| !t.is_empty()) {
        let (channel, text) = told.split_once('|').unwrap_or((told, ""));
        let _ = proxy.send_event(Ev::Js(format!("window.onTold && onTold({}, {})", js_str(channel), js_str(text))));
    }
}

/// The installed injections as the page's table lists them: what each says about itself.
pub(super) fn injections_json() -> serde_json::Value {
    serde_json::Value::Array(crate::injections::installed().iter().map(|s| serde_json::json!({
        "id": s.id, "name": s.name, "version": s.version, "author": s.author, "category": s.category,
        "description": s.description, "engines": s.engines, "online_safe": s.online_safe.json(),
        "built_in": s.built_in, "needs_newer": crate::injections::too_old_for(&s.needs_peptide).unwrap_or_default(),
        "needs_peptide": s.needs_peptide, "on_by_default": s.on_by_default, "adds": s.adds(),
        "files": s.file_names(), "native": s.native,
    })).collect())
}

/// Tell the page what is installed now.
pub(super) fn send_installed_injections(proxy: &EventLoopProxy<Ev>) {
    let dir = crate::injections::injections_dir().display().to_string();
    let _ = proxy.send_event(Ev::Js(format!("window.onInjections && onInjections({}, {})", injections_json(), js_str(&dir))));
}

/// Tell the page what the registry lists, or why it could not be read. Off the message thread:
/// this waits on the network.
pub(super) fn send_listed_injections(proxy: &EventLoopProxy<Ev>) {
    let proxy = proxy.clone();
    thread::spawn(move || {
        let (rows, error) = match crate::injections::fetch_index() {
            Ok(listed) => (listed.iter().map(|l| serde_json::json!({
                "id": l.id, "name": l.name, "version": l.version, "author": l.author, "category": l.category,
                "description": l.description, "engines": l.engines, "online_safe": l.online_safe.json(),
                "needs_newer": crate::injections::too_old_for(&l.needs_peptide).unwrap_or_default(),
                "needs_peptide": l.needs_peptide, "adds": l.adds, "files": l.file_names(),
                "newest": l.held_back.as_ref().map(|h| &h.0), "newest_needs": l.held_back.as_ref().map(|h| &h.1),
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
pub(super) static LINK_ASKED: Mutex<Option<String>> = Mutex::new(None);

/// an SSF2 file or a project Peptide was asked to open, kept until the page is there to be told
pub(super) static FILE_ASKED: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// a file Peptide opens: an SSF2 package (asked to be converted first) or a project
pub fn opens_file(path: &std::path::Path) -> bool {
    path.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["ssf", "swf", "fraytools"].contains(&e.to_ascii_lowercase().as_str()))
}

/// A file Peptide was started with: remembered for the page to open once it has loaded.
pub fn open_file_at_start(path: &std::path::Path) { *FILE_ASKED.lock().unwrap() = Some(path.to_path_buf()); }

/// What the page is told when it is asked to open a file.
pub(super) fn open_file_js(path: &std::path::Path) -> String {
    format!("window.onOpenFile && onOpenFile({})", js_str(&path.display().to_string()))
}

/// a file Peptide is asked to open, told to the page: a project as it is, an SSF2 file once it is
/// checked to be one (the page then asks to convert it), anything else turned away with what it is
pub(super) fn ask_open(path: std::path::PathBuf, proxy: EventLoopProxy<Ev>) {
    thread::spawn(move || {
        let project = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fraytools"));
        let js = match if project { Ok(()) } else { ssf2_converter::classify::check_package(&path) } {
            Ok(()) => open_file_js(&path),
            Err(why) => format!("window.onOpenRefused && onOpenRefused({}, {})", js_str(&path.display().to_string()), js_str(&why)),
        };
        let _ = proxy.send_event(Ev::Js(js));
    });
}

/// The injection id a link asks to install, if the link is one of ours and the id is one.
pub(super) fn install_asked_by(link: &str) -> Option<String> {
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
pub(super) fn install_link_js(id: &str) -> String {
    format!("window.onInstallLink && onInstallLink({})", js_str(id))
}

/// What Windows is told of Peptide, as (key, value name, value), the empty name being the key's own: it
/// opens peptide:// links, and is one of the apps a project or an SSF2 file can be opened with. which
/// app opens those by itself stays the user's to pick.
#[cfg(any(target_os = "windows", test))]
fn windows_keys(exe: &str) -> Vec<(String, String, String)> {
    let (classes, open) = (r"HKCU\Software\Classes", format!("\"{exe}\" \"%1\""));
    let mut keys = vec![
        (format!(r"{classes}\peptide"), String::new(), "URL:Peptide".to_string()),
        (format!(r"{classes}\peptide"), "URL Protocol".to_string(), String::new()),
        (format!(r"{classes}\peptide\shell\open\command"), String::new(), open.clone()),
    ];
    for (ext, what) in [("fraytools", "Fraymakers Project"), ("ssf", "SSF2 Character"), ("swf", "SSF2 Package")] {
        let id = format!("Peptide.{ext}");
        keys.push((format!(r"{classes}\{id}"), String::new(), what.to_string()));
        keys.push((format!(r"{classes}\{id}\DefaultIcon"), String::new(), format!("\"{exe}\",0")));
        keys.push((format!(r"{classes}\{id}\shell\open"), "FriendlyAppName".to_string(), "Peptide".to_string()));
        keys.push((format!(r"{classes}\{id}\shell\open\command"), String::new(), open.clone()));
        keys.push((format!(r"{classes}\.{ext}\OpenWithProgids"), id, String::new()));
    }
    keys
}

/// Make this copy of Peptide the one the system opens for peptide:// links, and offers for the
/// files it opens. macOS reads both from the app bundle; Windows and Linux (links alone) are told
/// here, each time the app starts, so a copy that was moved still works.
pub(super) fn register_link_scheme() {
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(target_os = "windows")]
    {
        for (key, name, value) in windows_keys(&exe.display().to_string()) {
            let mut add = std::process::Command::new("reg");
            add.args(["add", &key]);
            if name.is_empty() { add.arg("/ve"); } else { add.args(["/v", &name]); }
            let _ = crate::platform::no_console(add.args(["/d", &value, "/f"])).output();
        }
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

pub(super) fn handle_injections_verb(verb: &str, proxy: &EventLoopProxy<Ev>) -> bool {
    let Some(what) = verb.strip_prefix("@@injections:") else { return false };
    if what == "link" {
        // the page has loaded: tell it the link Peptide was started with, if there was one
        if let Some(id) = LINK_ASKED.lock().unwrap().take() {
            eprintln!("peptide: started by a link asking to install {id}");
            let _ = proxy.send_event(Ev::Js(install_link_js(&id)));
        }
        if let Some(path) = FILE_ASKED.lock().unwrap().take() {
            eprintln!("peptide: started on {}", path.display());
            ask_open(path, proxy.clone());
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

pub(super) fn handle_screen_verb(verb: &str, proxy: &EventLoopProxy<Ev>) {
    if let Some(json) = verb.strip_prefix("@@prefs:") {
        // one thing the page wants kept: `{ k, v }` (v null forgets it)
        if let Ok(one) = serde_json::from_str::<serde_json::Value>(json) {
            if let Some(key) = one["k"].as_str() {
                let path = prefs_path();
                let mut all = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
                if one["v"].is_null() { if let Some(o) = all.as_object_mut() { o.remove(key); } } else { all[key] = one["v"].clone(); }
                if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
                let _ = crate::platform::write_atomic(&path, all.to_string());
            }
        }
        return;
    }
    if let Some(json) = verb.strip_prefix("@@recovery:") {
        // a project's unsaved edits, kept in a file of their own: `{ do: "save", path, snap }`, `{ do: "clear", path }`,
        // `{ do: "get", path }` (answered as `onRecovery(path, snap or null)`)
        let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let path = req["path"].as_str().unwrap_or("");
        if path.is_empty() { return; }
        match req["do"].as_str().unwrap_or("") {
            "save" => { let _ = recovery_save(path, req["snap"].as_str().unwrap_or("")); }
            "clear" => recovery_clear(path),
            "get" => {
                let snap = recovery_get(path);
                let _ = proxy.send_event(Ev::Js(format!("window.onRecovery && onRecovery({}, {})", js_str(path), snap.as_deref().map(js_str).unwrap_or_else(|| "null".into()))));
            }
            _ => {}
        }
        return;
    }
    if verb == "@@lens:snap" { let _ = proxy.send_event(Ev::LensSnap); return; }
    // (only a run driven from a terminal: a picture written to any path asked for is for probes, not for the page at large)
    if verb == "@@probe:frame" { if std::env::var_os("PEPTIDE_GUI_EVAL").is_some() { let _ = proxy.send_event(Ev::ProbeFrame); } return; }
    if let Some(path) = verb.strip_prefix("@@probe:shot:") { if std::env::var_os("PEPTIDE_GUI_EVAL").is_some() { let _ = proxy.send_event(Ev::ProbeShot(path.to_string())); } return; }
    if let Some(at) = verb.strip_prefix("@@lens:game:") { crate::lens::want_game(at); let _ = proxy.send_event(Ev::LensGame); return; }
    #[cfg(target_os = "macos")]
    if let Some(r) = verb.strip_prefix("@@game:fit:").and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok()) {
        let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
        if n("w") > 0.0 && n("h") > 0.0 { crate::game_view::fit(n("w"), n("h"), n("scale")); }
        return;
    }
    if let Some(rest) = verb.strip_prefix("@@game:view:") { let _ = proxy.send_event(Ev::GameView(rest.to_string())); return; }
    if let Some(on) = verb.strip_prefix("@@game:tap:") {
        // whether the next game started loads the library that shares its frames (macOS)
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        { if on == "1" { if let Err(e) = crate::game_view::arm() { eprintln!("peptide: the game view's library could not be written: {e}"); } } else { crate::game_view::disarm(); } }
        let _ = on;
        return;
    }
    if let Some(title) = verb.strip_prefix("@@title:") { let _ = proxy.send_event(Ev::Title(title.chars().take(120).collect())); return; }
    if verb == "@@about" { let _ = proxy.send_event(Ev::Js(format!("window.onAbout && onAbout({})", about::about_json()))); return; }
    if let Some(url) = verb.strip_prefix("@@about:open:") { about::open(url); return; }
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
                let project = std::path::Path::new(path);
                if crate::places::sealed(project.parent().unwrap_or(project)).is_err() { continue; }
                if let Some((thumb, wears)) = home_thumb(project) {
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
            let project = std::path::Path::new(&path);
            let json = crate::places::sealed(project.parent().unwrap_or(project)).ok().and_then(|_| sprite_json(project)).unwrap_or_else(|| "null".into());
            let _ = px.send_event(Ev::Js(format!("window.onSprite && onSprite({}, {json})", js_str(&path))));
        });
        return;
    }
    if verb == "@@app:quit" {
        let _ = proxy.send_event(Ev::Quit);
        return;
    }
    if verb == "@@app:show-log" { crate::crash_log::reveal(); return; }
    if let Some(path) = verb.strip_prefix("@@app:open:") { ask_open(std::path::PathBuf::from(path), proxy.clone()); return; }
    if verb == "@@app:cancel-close" {
        let _ = proxy.send_event(Ev::CancelClose);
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
    } else if let Some(rest) = verb.strip_prefix("@@pick:files:") {
        // <replyFn>:<ext,ext>: several files at once, answered as a list
        let (reply, ext) = rest.split_once(':').unwrap_or((rest, ""));
        let (reply, ext, px) = (reply.to_string(), ext.to_string(), proxy.clone());
        thread::spawn(move || {
            let exts: Vec<&str> = ext.split(',').filter(|e| !e.is_empty()).collect();
            let mut d = rfd::FileDialog::new();
            if !exts.is_empty() { d = d.add_filter(exts.join("/"), &exts); }
            let paths: Vec<String> = d.pick_files().unwrap_or_default().iter().map(|p| p.display().to_string()).collect();
            if reply.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !reply.is_empty() {
                let _ = px.send_event(Ev::Js(format!("window.{reply} && {reply}({})", serde_json::to_string(&paths).unwrap_or_else(|_| "[]".into()))));
            }
        });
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
    } else if let Some((game, path)) = verb.strip_prefix("@@setup:check:").and_then(|v| v.split_once(':')) {
        // whether what is typed in Settings holds the game, for its badge, and both of its builds to pick from
        let (game, path, px) = (game.to_string(), path.to_string(), proxy.clone());
        thread::spawn(move || {
            let cfg = crate::config::Config::load();
            let (found, picks) = (cfg.holds(&game, &path), game != "ssf2" && cfg.picks_graphics(&path));
            let _ = px.send_event(Ev::Js(format!("window.onSetupChecked && onSetupChecked({}, {}, {found}, {picks})", js_str(&game), js_str(&path))));
        });
    } else if verb == "@@setup:look" {
        // the page came back to the front with a game missing: it may have been installed meanwhile
        let px = proxy.clone();
        thread::spawn(move || { let _ = px.send_event(Ev::Js(format!("window.onGamesLooked && onGamesLooked({})", config_json()))); });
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
    } else if let Some(json) = verb.strip_prefix(PLACES_PREFIX) {
        let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let folders: Vec<String> = v["folders"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect();
        if let Some(dir) = v["project"].as_str().map(std::path::Path::new).and_then(std::path::Path::parent) {
            if let Err(e) = crate::places::answered(dir, &folders, v["yes"] == true) { eprintln!("peptide: the answer was not kept: {e:#}"); }
        }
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
    } else if verb == "@@trail:new-ssf2" {
        // a new project kept in SSF2's code starts from an SSF2 file: the one picked, checked and converted keeping its code
        let px = proxy.clone();
        thread::spawn(move || {
            let mut d = rfd::FileDialog::new().set_title("Choose SSF2 File").add_filter("SSF2 File", &["ssf", "swf"]);
            if let Some(start) = resolved_project_dir() { d = d.set_directory(start); }
            if let Some(path) = d.pick_file() { ask_open(path, px); }
        });
    } else if let Some(json) = verb.strip_prefix("@@trail:new:") {
        // a new project: the official template of the kind asked for, made where the user picks
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || {
            let req: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
            let (kind, name) = (req["kind"].as_str().unwrap_or("character").to_string(), req["name"].as_str().unwrap_or("").to_string());
            // (the format the project is kept in, as `peptide.json` spells it)
            let in_ssf2 = req["native"].as_str() == Some(crate::native_project::Native::Ssf2.name());
            // (the picker starts in the projects folder, made if it isn't there yet)
            let projects = crate::config::Config::load().output_dir();
            let _ = std::fs::create_dir_all(&projects);
            let mut dialog = rfd::FileDialog::new().set_title("Choose Location");
            if projects.is_dir() { dialog = dialog.set_directory(&projects); }
            let Some(parent) = dialog.pick_folder() else {
                let _ = px.send_event(Ev::Js("window.onTrailNewCancel && onTrailNewCancel()".into()));
                return;
            };
            // (one for SSF2: the template written as an SSF2 package and opened keeping its code)
            let made = if in_ssf2 { crate::ssf2_new::create(&kind, &name, &parent) } else { crate::new_project::create(&kind, &name, &parent) };
            let js = match made.and_then(|p| crate::trail_view::view_json(&p)) {
                Ok(view) => format!("window.onTrailView && onTrailView({view})"),
                Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if let Some(json) = verb.strip_prefix("@@trail:anim:") {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || anim_trail_view(&json, &px));
    } else if let Some(json) = verb.strip_prefix(TRAIL_RELOAD_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || edit_trail_view(&json, false, &px));
    } else if let Some(project) = verb.strip_prefix("@@trail:kit:") {
        // the first trail of a project: the kit goes into its library, and the project is read again
        let (project, px) = (std::path::PathBuf::from(project), proxy.clone());
        thread::spawn(move || {
            let _saving = SAVE_LOCK.lock();
            let put = project.parent().ok_or_else(|| "no project is open".to_string()).and_then(|d| crate::plugins::trail_into_library(d).map_err(|e| format!("{e:#}")));
            let js = match put.and_then(|()| crate::trail_view::view_json(&project)) {
                Ok(view) => format!("window.onTrailView && onTrailView({view}, {{ keep: true }}); window.onTrailKit && onTrailKit()"),
                Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if let Some(project) = verb.strip_prefix("@@trail:texture:") {
        // a picture made a texture of the project's, for the look being made
        let (project, px) = (std::path::PathBuf::from(project), proxy.clone());
        thread::spawn(move || {
            let Some(file) = rfd::FileDialog::new().set_title("Choose Texture").add_filter("Texture", &["png", "jpg", "jpeg", "gif", "webp"]).pick_file() else { return };
            let _saving = SAVE_LOCK.lock();
            let js = match crate::trail_view::texture_added(&project, &file) {
                Ok(t) => format!("window.onTrailTexture && onTrailTexture({t})"),
                Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if verb == "@@trail:texture-sample" {
        // the built-in texture saved where the user likes, to draw over
        let px = proxy.clone();
        thread::spawn(move || {
            let Some(to) = rfd::FileDialog::new().set_title("Download Template").set_file_name("trail_texture.png").add_filter("PNG", &["png"]).save_file() else { return };
            let js = match std::fs::write(&to, crate::trail_textures::fire()) {
                Ok(()) => format!("window.onTrailNote && onTrailNote({})", js_str(&format!("saved {}", to.display()))),
                Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&format!("{}: {e}", to.display()))),
            };
            let _ = px.send_event(Ev::Js(js));
        });
    } else if verb == "@@trail:live-stop" {
        // (Live left: its game stops where it is until Live, or Game, wants it again. its window is put away first, while
        // the game can still do it)
        #[cfg(windows)]
        if super::EDITOR_VIEW.load(Ordering::SeqCst) { crate::game_view::stow(); }
        crate::trail_engine::live_stop();
        crate::trail_engine::live_pause(true);
    } else if verb == "@@trail:left" {
        crate::trail_engine::live_leave();
    } else if let Some(json) = verb.strip_prefix("@@trail:live-opt:") {
        crate::trail_engine::live_options(&serde_json::from_str(json).unwrap_or(serde_json::Value::Null));
    } else if let Some(on) = verb.strip_prefix("@@trail:live-play:") {
        crate::trail_engine::live_by_hand(on == "1");
    } else if let Some(mask) = verb.strip_prefix("@@trail:live-hold:") {
        crate::trail_engine::live_hold(mask.parse().unwrap_or(0));
    } else if let Some(key) = verb.strip_prefix("@@trail:live-key:") {
        // "<1 down | 0 up>:<key code>:<location>"
        let mut f = key.split(':').map(|t| t.parse::<u32>().unwrap_or(0));
        let (down, code, location) = (f.next().unwrap_or(0) == 1, f.next().unwrap_or(0), f.next().unwrap_or(0));
        if code != 0 { crate::trail_engine::live_key(code, location, down); }
    } else if let Some(json) = verb.strip_prefix("@@trail:live-ask:") {
        // a line typed in the editor's console (or its hits watch) for the game Live plays in
        let req: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
        crate::trail_engine::live_ask(req["line"].as_str().unwrap_or(""), req["move"] == true);
    } else if let Some(on) = verb.strip_prefix("@@trail:live-rec:") {
        crate::trail_engine::live_record(on == "1");
    } else if verb == "@@trail:live-clip:clear" {
        crate::trail_engine::live_clip_clear();
    } else if verb == "@@trail:live-again" {
        crate::trail_engine::live_again();
    } else if verb == "@@trail:live-test" {
        crate::trail_engine::live_test();
    } else if let Some(json) = verb.strip_prefix("@@trail:live-draft:") {
        // the project as it is by now, edits not saved yet and all, for the match in play
        crate::trail_engine::live_draft(serde_json::from_str(json).unwrap_or(serde_json::Value::Null));
    } else if let Some(json) = verb.strip_prefix("@@trail:live-start:") {
        // the open animation played for real in the editor's own game, over and over (the stage's Live)
        let (json, px) = (json.to_string(), proxy.clone());
        #[cfg(windows)]
        let _ = proxy.send_event(Ev::GameComing);
        thread::spawn(move || {
            let req: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
            let (project, name, file) = (
                req["project"].as_str().unwrap_or(""),
                req["move"].as_str().unwrap_or(""),
                req["file"].as_str().unwrap_or(""),
            );
            let mut note = |m: &str| { let _ = px.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(m)))); };
            let px2 = px.clone();
            let each = Box::new(move |what: &str, m: &str| {
                if what == "dead" {
                    let _ = px2.send_event(Ev::Js(format!("window.onTrailLive && onTrailLive(false, {})", js_str(m))));
                    return;
                }
                if what == "errors" {
                    let _ = px2.send_event(Ev::Js(format!("window.onTrailErrors && onTrailErrors({})", crate::trail_engine::script_errors())));
                    return;
                }
                let call = match what { "rec" => "onTrailRec", "roll" => "onTrailRoll", "line" => "onTrailLine", "hand" => "onTrailHand", "hit" => "onTrailHit", "clip" => "onTrailClip", "tags" => "onTrailTags", "draft" => "onTrailDraft", "left" => "onTrailLeft", _ => "onTrailNote" };
                let _ = px2.send_event(Ev::Js(format!("window.{call} && {call}({})", js_str(m))));
            });
            match crate::trail_engine::live_start(std::path::Path::new(project), &req["batch"], name, file, &mut note, each) {
                Ok(Some(_)) => { let _ = px.send_event(Ev::Js(format!("window.onTrailLive && onTrailLive(true, {})", js_str(name)))); }
                Ok(None) => {} // cancelled or superseded before activation
                Err(e) => { let _ = px.send_event(Ev::Js(format!("window.onTrailLive && onTrailLive(false, {})", js_str(&e)))); }
            }
        });
    } else if let Some(json) = verb.strip_prefix(TRAIL_FILEOP_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || library_trail_view(&json, &px));
    } else if let Some(json) = verb.strip_prefix(GITHUB_PREFIX) {
        let (json, px) = (json.to_string(), proxy.clone());
        thread::spawn(move || github_op(&json, &px));
    } else if let Some(json) = verb.strip_prefix(PANE_OPEN_PREFIX) {
        let _ = proxy.send_event(Ev::PaneOpen(json.to_string()));
    } else if let Some(json) = verb.strip_prefix(PANE_SHOW_PREFIX) {
        let _ = proxy.send_event(Ev::PaneShow(json.to_string()));
    } else if let Some(id) = verb.strip_prefix(PANE_CLOSE_PREFIX) {
        let _ = proxy.send_event(Ev::PaneClose(id.to_string()));
    } else if let Some(json) = verb.strip_prefix(PEER_PREFIX) {
        let _ = proxy.send_event(Ev::Peer { from: "main".into(), json: json.to_string() });
    } else if let Some(json) = verb.strip_prefix(APP_MENUS_PREFIX) {
        let _ = proxy.send_event(Ev::Menus(json.to_string()));
    } else if let Some(json) = verb.strip_prefix(TRAIL_PANELS_PREFIX) {
        let _ = proxy.send_event(Ev::Panels(json.to_string()));
    } else if verb == TRAIL_ERRORS || verb == TRAIL_ERRORS_CLEAR {
        let px = proxy.clone();
        if verb == TRAIL_ERRORS_CLEAR { crate::trail_engine::clear_script_errors(); }
        thread::spawn(move || {
            let js = format!("window.onTrailErrors && onTrailErrors({})", crate::trail_engine::script_errors());
            let _ = px.send_event(Ev::Js(js));
        });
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
        thread::spawn(move || if edit_trail_view(&json, true, &px) { github_after(&json, &px); });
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

/// where a project's unsaved edits are kept: one file a project, named for its path, under `~/.peptide/recovery`
fn recovery_file(project: &str) -> std::path::PathBuf {
    use sha2::Digest;
    let name: String = sha2::Sha256::digest(project.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    prefs_path().with_file_name("recovery").join(format!("{name}.json"))
}

/// the key a project's unsaved edits were kept under among the preferences, before they had files of their own
fn recovery_pref(project: &str) -> String { format!("peptide.recovery:{project}") }

fn recovery_save(project: &str, snap: &str) -> std::io::Result<()> {
    let file = recovery_file(project);
    if let Some(dir) = file.parent() { std::fs::create_dir_all(dir)?; }
    crate::platform::write_atomic(&file, serde_json::json!({ "path": project, "snap": snap }).to_string())
}

fn recovery_clear(project: &str) {
    let _ = std::fs::remove_file(recovery_file(project));
    recovery_unpref(project);
}

/// a project's unsaved edits, if any are kept. ones still among the preferences move to their own file as they are read
fn recovery_get(project: &str) -> Option<String> {
    let kept = std::fs::read_to_string(recovery_file(project)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .filter(|v| v["path"] == project).and_then(|v| v["snap"].as_str().map(str::to_string));
    if kept.is_some() { return kept; }
    let prefs: serde_json::Value = std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str(&t).ok())?;
    let old = prefs[recovery_pref(project)].as_str().filter(|s| !s.is_empty() && *s != "null")?.to_string();
    if recovery_save(project, &old).is_ok() { recovery_unpref(project); }
    Some(old)
}

/// the preferences without a project's old unsaved edits in them
fn recovery_unpref(project: &str) {
    let path = prefs_path();
    let Some(mut all) = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return };
    if all.as_object_mut().and_then(|o| o.remove(&recovery_pref(project))).is_some() { let _ = crate::platform::write_atomic(&path, all.to_string()); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// every file Peptide opens is offered on Windows by a name that says how to open it, and no
    /// file is taken from the app that opens it now
    #[test]
    fn windows_offers_peptide_for_its_files_and_takes_none() {
        let keys = windows_keys(r"C:\Peptide\peptide.exe");
        let value = |key: &str| keys.iter().find(|(k, name, _)| k == key && name.is_empty()).map(|(_, _, v)| v.as_str());
        for ext in ["fraytools", "ssf", "swf"] {
            let id = format!("Peptide.{ext}");
            assert!(keys.iter().any(|(k, name, _)| *k == format!(r"HKCU\Software\Classes\.{ext}\OpenWithProgids") && *name == id));
            assert_eq!(value(&format!(r"HKCU\Software\Classes\{id}\shell\open\command")), Some(r#""C:\Peptide\peptide.exe" "%1""#));
            assert_eq!(value(&format!(r"HKCU\Software\Classes\.{ext}")), None);
        }
    }
}

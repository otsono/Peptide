use super::*;

/// The configured project folder (`output_dir`) as an absolute, existing
/// directory — for defaulting file pickers there. `None` if it doesn't exist.
pub(super) fn resolved_project_dir() -> Option<std::path::PathBuf> {
    let d = crate::config::Config::load().output_dir();
    d.is_dir().then_some(d)
}

/// Resolve the `.fraytools` project FILE for a converted character, so the
/// "isn't built yet" modal can publish it inline. Looks for the conversion's
/// `<output>/<char>/<char>.fraytools`, then a top-level `<output>/<char>.fraytools`.
/// `None` when no project exists (then we fall back to the generic boot-failed prompt).
pub(super) fn project_file_for(char_name: &str) -> Option<String> {
    crate::platform::find_project_for(&crate::config::Config::load().output_dir(), char_name)
        .map(|p| p.display().to_string())
}

/// what a boot names: a project's path (from the launch list or Browse) launches the fighter that
/// project's manifest declares, and a bare id launches that fighter. returns the fighter id and the
/// project that builds it, when one is known.
pub(super) fn launch_target_for(chosen: &str, kind: &str) -> (String, Option<String>) {
    let p = std::path::Path::new(chosen);
    if p.extension().is_some_and(|x| x == "fraytools") {
        let id = crate::platform::project_content_id(p, kind)
            .or_else(|| crate::platform::project_content(p).map(|c| c.primary_id().to_string()))
            .unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        return (id, Some(chosen.to_string()));
    }
    (chosen.to_string(), (kind == "character").then(|| project_file_for(chosen)).flatten())
}

pub(super) fn launch_target(chosen: &str) -> (String, Option<String>) {
    launch_target_for(chosen, "character")
}

/// Open a native folder/file picker (rfd) and call back the named JS function with
/// the chosen path (or empty string if cancelled).
/// `start` is what the field already holds: the dialog opens on it (or the nearest folder of
/// it that exists), so Browse continues from the entered location.
pub(super) fn pick_path(dir: bool, reply_fn: &str, ext: &str, start: &str, proxy: &EventLoopProxy<Ev>) {
    let start = start.trim().trim_matches(|c| c == '"' || c == '\'');
    let from = (!start.is_empty())
        .then(|| crate::platform::nearest_existing_dir(std::path::Path::new(start)))
        .flatten();
    let chosen = if dir {
        let mut d = rfd::FileDialog::new();
        if let Some(f) = &from { d = d.set_directory(f); }
        d.pick_folder()
    } else {
        let mut d = rfd::FileDialog::new();
        if let Some(f) = &from { d = d.set_directory(f); }
        // `ext` may be a comma-separated list (e.g. "ssf,swf,dat") so a single
        // picker can accept every supported input type, matching what the
        // converter reads. Empty = no filter (any file).
        let exts: Vec<&str> = ext.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !exts.is_empty() { d = d.add_filter(exts.join("/"), &exts); }
        // A `.fraytools` pick (launch / the editor) opens in the configured
        // project folder by default, since that's where projects live.
        if ext == "fraytools" && from.is_none() {
            if let Some(start) = resolved_project_dir() {
                d = d.set_directory(start);
            }
        }
        d.pick_file()
    };
    let path = chosen.map(|p| p.display().to_string()).unwrap_or_default();
    // Guard the reply-fn name to a safe identifier so we never inject arbitrary JS.
    if reply_fn.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !reply_fn.is_empty() {
        let _ = proxy.send_event(Ev::Js(format!(
            "window.{f} && {f}({p})", f = reply_fn, p = js_str(&path))));
    }
}

/// Persist the setup wizard form (`{fraymakersRoot, bootName, ssf2App, outputDir,
/// miscSsf}`) and report back whether setup is now complete. Marks the config as
/// `configured` so the first-run wizard doesn't reappear. The character is no
/// longer a setup field — it's chosen at launch by picking a `.fraytools` project.
pub(super) fn save_setup(json: &str, proxy: &EventLoopProxy<Ev>) {
    let mut cfg = crate::config::Config::load();
    if let Some(v) = json_str_field(json, "fraymakersRoot") { cfg.fraymakers_root = v; }
    if let Some(v) = json_str_field(json, "bootName")       { cfg.boot_name = v; }
    if let Some(v) = json_str_field(json, "ssf2App")        { cfg.ssf2_app = v; }
    if let Some(v) = json_str_field(json, "outputDir")      { cfg.output_dir = v; }
    if let Some(v) = json_str_field(json, "miscSsf")        { cfg.misc_ssf = v; }
    cfg.configured = true;
    cfg.save();
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onSetupSaved && onSetupSaved({})", config_json())));
}

/// Clear the persisted config and re-route the page to the first-run wizard with
/// freshly autodetected defaults (the Setup screen's "Reset to defaults" button).
pub(super) fn reset_setup(proxy: &EventLoopProxy<Ev>) {
    crate::config::Config::reset();
    let _ = proxy.send_event(Ev::Js(format!(
        "window.bootRoute && bootRoute({})", config_json())));
}

pub(super) fn fra_is_stale(project_file: &std::path::Path, fra_path: &std::path::Path) -> bool {
    let Ok(fra_mtime) = std::fs::metadata(fra_path).and_then(|m| m.modified()) else { return true };
    if std::fs::metadata(project_file).and_then(|m| m.modified()).is_ok_and(|t| t > fra_mtime) {
        return true;
    }
    let Some(dir) = project_file.parent() else { return false };
    if crate::places::sealed(dir).is_err() { return true; }      // (building it says why)
    fn newer_in(dir: &std::path::Path, since: std::time::SystemTime) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else { return false };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if newer_in(&p, since) { return true; }
            } else if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t > since) {
                return true;
            }
        }
        false
    }
    newer_in(&dir.join("library"), fra_mtime)
}

/// The launch screen's match: player 1 and 2 (a fighter id, a `.fraytools` path, or empty for
/// the default fighter), each player's assist, the stage, and whether to remember
/// them. Resolves each fighter, offers to publish a picked project that isn't built, sets the
/// stage and assists for this boot (FRAY_STAGE / FRAY_ASSIST), and quick-boots the two of them.
pub(super) fn boot_match(json: &str, w: SharedWriter, cl: SharedCleanup, cn: SharedConn, px: EventLoopProxy<Ev>) {
    // (looked for first: a game that is running is not closed for one that isn't there)
    if let Err(e) = crate::config::Config::load().fraymakers_needed() {
        let _ = px.send_event(Ev::Js(format!("window.onBootFailed && onBootFailed({})", js_str(&e))));
        return;
    }
    static TEST_MUSIC_OWNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let pick = |k: &str| json_str_field(json, k).unwrap_or_default().trim().to_string();
    let (p1, p2, a1, a2, stage, music) = (pick("p1"), pick("p2"), pick("a1"), pick("a2"), pick("stage"), pick("music"));
    let remember = serde_json::from_str::<serde_json::Value>(json).ok()
        .and_then(|v| v["remember"].as_bool()).unwrap_or(false);
    let mut cfg = crate::config::Config::load();
    let pick_slot = |v: &str, kind: &str, def: &str| -> (String, Option<String>) {
        if v.is_empty() { (def.to_string(), None) } else { launch_target_for(v, kind) }
    };
    let ((id1, proj1), (id2, proj2)) = (
        pick_slot(&p1, "character", crate::config::DEFAULT_FIGHTER),
        pick_slot(&p2, "character", crate::config::DEFAULT_FIGHTER),
    );
    let (a1_id, proj_a1) = pick_slot(&a1, "assist", crate::config::DEFAULT_ASSIST);
    let (a2_id, proj_a2) = pick_slot(&a2, "assist", crate::config::DEFAULT_ASSIST);
    let (mut stage_id, proj_stage) = if stage.is_empty() {
        (String::new(), None)
    } else {
        launch_target_for(&stage, "stage")
    };
    if let Some(root) = cfg.fraymakers_root() {
        for (id, proj, kind) in [
            (&id1, &proj1, "character"),
            (&id2, &proj2, "character"),
            (&stage_id, &proj_stage, "stage"),
            (&a1_id, &proj_a1, "assist"),
            (&a2_id, &proj_a2, "assist"),
        ] {
            let Some(project) = proj else { continue };
            let missing_or_stale = match crate::platform::find_custom_package(&root.join("custom"), id, kind) {
                Some(fra) => fra_is_stale(std::path::Path::new(project), &fra),
                None => true,
            };
            if missing_or_stale {
                let _ = px.send_event(Ev::Js(format!(
                    "window.onNotBuilt && onNotBuilt({}, {})", js_str(id), js_str(project))));
                return;
            }
        }
    }
    if !music.is_empty() && std::path::Path::new(&music).extension().is_some_and(|x| x == "fraytools") {
        match crate::trail_engine::pack_music_for_test(std::path::Path::new(&music), &mut stage_id) {
            Ok(pkg_dir) => {
                std::env::set_var("PEPTIDE_TEST_PACKAGES", pkg_dir);
                TEST_MUSIC_OWNED.store(true, Ordering::SeqCst);
            }
            Err(e) => {
                let _ = px.send_event(Ev::Js(format!("window.onBootFailed && onBootFailed({})", js_str(&e))));
                return;
            }
        }
    } else if TEST_MUSIC_OWNED.swap(false, Ordering::SeqCst) {
        std::env::remove_var("PEPTIDE_TEST_PACKAGES");
    }
    let assists = if a1.is_empty() && a2.is_empty() { String::new() } else { format!("{a1_id},{a2_id}") };
    for (var, val) in [("FRAY_STAGE", &stage_id), ("FRAY_ASSIST", &assists)] {
        if val.is_empty() { std::env::remove_var(var); } else { std::env::set_var(var, val); }
    }
    cfg.remember_launch = remember;
    let keep = |v: &str| if remember { v.to_string() } else { String::new() };
    (cfg.launch_p1, cfg.launch_p2, cfg.launch_a1, cfg.launch_a2) = (keep(&p1), keep(&p2), keep(&a1), keep(&a2));
    (cfg.stage, cfg.assist) = (keep(&stage), keep(&assists));
    cfg.save();
    boot_new(w, cl, cn, px, format!("{id1},{id2}"), true);
}

/// The launch screen's stage and assist choices: every custom stage and assist installed in the
/// game's custom folder (found by what each package declares), the defaults, and the remembered
/// picks. Posts `onLaunchContent({...})` back to the page.
pub(super) fn list_launch_content(proxy: &EventLoopProxy<Ev>) {
    let cfg = crate::config::Config::load();
    let installed = cfg.fraymakers_root()
        .map(|r| crate::platform::custom_packages(&r.join("custom"))).unwrap_or_default();
    let ids = |kind: &str| -> Vec<String> {
        let mut v: Vec<String> = installed.iter().filter(|(_, k, _)| k == kind).map(|(id, _, _)| id.clone()).collect();
        v.sort(); v.dedup(); v
    };
    let list = |v: Vec<String>| format!("[{}]", v.iter().map(|s| js_str(s)).collect::<Vec<_>>().join(","));
    let json = format!(
        "{{\"stages\":{},\"assists\":{},\"defaultStage\":{},\"defaultAssist\":{},\"defaultFighter\":{},\"stage\":{},\"p1\":{},\"p2\":{},\"a1\":{},\"a2\":{},\"remember\":{}}}",
        list(ids("stage")), list(ids("assist")),
        js_str(crate::config::DEFAULT_STAGE), js_str(crate::config::DEFAULT_ASSIST), js_str(crate::config::DEFAULT_FIGHTER),
        js_str(if cfg.remember_launch { &cfg.stage } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_p1 } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_p2 } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_a1 } else { "" }),
        js_str(if cfg.remember_launch { &cfg.launch_a2 } else { "" }),
        cfg.remember_launch);
    let _ = proxy.send_event(Ev::Js(format!("window.onLaunchContent && onLaunchContent({json})")));
}

/// Enumerate the `.fraytools` projects in the output dir and its folders for the launch modal.
/// Posts `onProjects([{char, path}, …])` back to the page.
pub(super) fn list_projects(proxy: &EventLoopProxy<Ev>) {
    let dir = crate::config::Config::load().output_dir();
    let mut items: Vec<(String, String, &'static str, String, String)> = Vec::new();
    for proj in crate::native_project::projects_in(&dir) {
        let Some(stem) = proj.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty()) else { continue };
        // Show the folder that holds the .fraytools, not the full path to the file.
        let folder = proj.parent().unwrap_or(&proj).display().to_string();
        let (id, kind) = match crate::platform::project_content(&proj) {
            Some(c) => (c.primary_id().to_string(), c.kind_str()),
            None => (stem.clone(), "character"),
        };
        items.push((stem, id, kind, folder, proj.display().to_string()));
    }
    items.sort();
    items.dedup();
    let mut json = String::from("[");
    for (i, (c, id, kind, path, project)) in items.iter().enumerate() {
        if i > 0 { json.push(','); }
        json.push_str(&format!(
            "{{\"char\":{},\"id\":{},\"kind\":{},\"path\":{},\"project\":{}}}",
            js_str(c), js_str(id), js_str(kind), js_str(path), js_str(project)
        ));
    }
    json.push(']');
    let _ = proxy.send_event(Ev::Js(format!("window.onProjects && onProjects({json})")));
}

/// Run an in-process conversion (`{input, output?, name?, miscSsf?, game?}`) on this
/// worker thread, reporting progress + the result back to the convert screen.
pub(super) fn run_convert(json: &str, proxy: &EventLoopProxy<Ev>) {
    use ssf2_converter::ConvertOptions;
    let Some(input) = json_str_field(json, "input").filter(|s| !s.is_empty()) else {
        let _ = proxy.send_event(Ev::Js(
            "window.onConvertError && onConvertError(\"no input file selected\")".into()));
        return;
    };
    let cfg = crate::config::Config::load();
    let mut opts = ConvertOptions::new(&input);
    opts.output = json_str_field(json, "output").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from).unwrap_or_else(|| cfg.output_dir());
    opts.name = json_str_field(json, "name").filter(|s| !s.is_empty());
    opts.id = json_str_field(json, "id").filter(|s| !s.is_empty());
    opts.display_name = json_str_field(json, "displayName").filter(|s| !s.is_empty());
    opts.misc_ssf = json_str_field(json, "miscSsf").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| if cfg.misc_ssf.is_empty() { None } else { Some(std::path::PathBuf::from(&cfg.misc_ssf)) });
    // the installed game, whose shared packages hold the items, sounds and effects a fighter
    // borrows: the convert screen's own field, else the SSF2 path the settings keep
    opts.game = json_str_field(json, "game").filter(|s| !s.is_empty())
        .map(|s| crate::platform::ssf2_install(&s)).or_else(|| cfg.ssf2_app());
    // (the files picked for what an earlier run found missing)
    opts.packages = serde_json::from_str::<serde_json::Value>(json).ok()
        .and_then(|j| j["packages"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(std::path::PathBuf::from)).collect()))
        .unwrap_or_default();

    if let Err(e) = crate::convert::refuse_output_in_game(&opts.output) {
        send_convert_error(&e, proxy);
        return;
    }

    let _ = proxy.send_event(Ev::Js(format!(
        "window.onConvertProgress && onConvertProgress({})",
        js_str(&format!("Reading {}…", std::path::Path::new(&input).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())))));

    // (an import keeps the package's own code; a conversion translates it now)
    let native = json_str_field(json, "native").as_deref() != Some("fraymakers");
    let replace = json.contains("\"replace\":true");
    let project = opts.input.extension().is_some_and(|e| e.eq_ignore_ascii_case("fraytools"));
    if !project {
        if let Err(why) = ssf2_converter::classify::check_package(&opts.input) {
            let name = opts.input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            send_convert_error(&anyhow::anyhow!("{name} isn't an SSF2 file: {why}"), proxy);
            return;
        }
    }
    // (the loader hears how far it has got and what it is on)
    let tell = proxy.clone();
    let _watch = ssf2_converter::progress::watch(move |at, what| { let _ = tell.send_event(Ev::Js(format!(
        "window.onConvertProgress && onConvertProgress({}, {at:.4})", js_str(what)))); });
    let ran = if project { crate::native_project::convert_project(&opts.input.clone(), &opts.output, replace, &opts.packages) } else { crate::native_project::convert_new(opts, native, replace) };
    match ran {
        Ok(summary) => {
            // Build a JSON result: project dir, chars, .fraytools files, warnings, what is left out.
            let files: Vec<String> = summary.fraytools_files.iter()
                .map(|p| p.display().to_string()).collect();
            let result = format!(
                "{{\"projectDir\":{},\"characters\":{},\"files\":{},\"warnings\":{},\"leftOut\":{},\"missing\":{}}}",
                js_str(&summary.project_dir.display().to_string()),
                js_array(&summary.characters),
                js_array(&files),
                js_array(&summary.warnings),
                js_array(&summary.left_out),
                serde_json::to_string(&summary.missing).unwrap_or_else(|_| "{}".into()),
            );
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onConvertDone && onConvertDone({result})")));
        }
        Err(e) => send_convert_error(&e, proxy),
    }
}

/// a failed conversion to the page: the first line of the error on its own, and the whole chain
/// (every cause) as its details.
fn send_convert_error(e: &anyhow::Error, proxy: &EventLoopProxy<Ev>) {
    let top = e.to_string();
    let first = top.lines().next().unwrap_or("").trim().to_string();
    let detail = format!("{e:?}");
    eprintln!("peptide: convert: {e:#}");
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onConvertError && onConvertError({}, {})", js_str(&first), js_str(&detail))));
}

/// Add the Fraymakers `custom/<Char>` folder to a converted character's
/// `.fraytools` publishFolders (`{char, output}`), reporting the result.
pub(super) fn add_publish_folder(json: &str, proxy: &EventLoopProxy<Ev>) {
    let cfg = crate::config::Config::load();
    let char_name = json_str_field(json, "char").filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.char_name());
    let output = json_str_field(json, "output").filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from).unwrap_or_else(|| cfg.output_dir());
    let char_dir = output.join(&char_name);
    match crate::platform::ensure_fraymakers_publish_folder(&char_name, &char_dir) {
        Ok(rel) => {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onPublishResult && onPublishResult(true, {})",
                js_str(&format!("Added publish folder: {rel}")))));
        }
        Err(e) => {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onPublishResult && onPublishResult(false, {})", js_str(&e))));
        }
    }
}

// Sets an environment variable to a given value if unset
//
// * `key` - The environment variable key 
// * `value` - The value to be set to the environment variable
// * `unset_if_empty` - When true, the environment variable is unset if the value is empty
#[cfg(target_os = "linux")]
pub(super) fn set_default_env_var(key:&str, value:&str, unset_if_empty:bool) {
    let env_var = std::env::var_os(key);
    if env_var.is_none() {
        std::env::set_var(key, value);
    } else if let Some(v) = env_var {
        if unset_if_empty && v.is_empty() {
            std::env::remove_var(key);
        }
    }
}

// Setting default environment variables to fix rendering issues on linux
#[cfg(target_os = "linux")]
pub(crate) fn apply_default_linux_env_vars() {
    // Using x11 by default
    set_default_env_var("GDK_BACKEND", "x11", true);
    // Hopefully should deal with rendering issues on nvidia gpus
    set_default_env_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1", true);
    set_default_env_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1", true);
}

fn kept_in_ssf2(project: &std::path::Path) -> bool {
    project.parent().is_some_and(|d| crate::native_project::native_of(d) == crate::native_project::Native::Ssf2)
}

/// a project's package written to its publish folders, and what to say of it: of a project kept in SSF2's format its own
/// package, with the edits it could not take. `boot`: the package Fraymakers is about to start with, whatever it is kept in
fn published(project: &std::path::Path, boot: bool) -> anyhow::Result<Vec<String>> {
    if boot || !kept_in_ssf2(project) {
        return crate::pack::pack(&["--project".to_string(), project.display().to_string()]);
    }
    let out = crate::native_project::export_ssf(project, false)?;
    Ok(out.skipped.into_iter().chain(out.built.not_written()).collect())
}

/// `@@pack:<json>`: the package built from the project's library, in-process, and written to
/// every publish folder the project names (the game's custom folder among them). the same
/// packer the verify gates publish with.
pub(super) fn run_pack(json: &str, proxy: &EventLoopProxy<Ev>) {
    let Some(project) = json_str_field(json, "project").filter(|s| !s.is_empty()) else {
        let _ = proxy.send_event(Ev::Js("window.onPackResult && onPackResult(false, \"Pick a .fraytools project first.\")".into()));
        return;
    };
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onPackProgress && onPackProgress({})", js_str(&format!("Publishing {project}…")))));
    // an absolute path, whatever the page was handed: the packer resolves the library beside it
    let project = std::path::absolute(&project).map(|p| p.display().to_string()).unwrap_or(project);
    let at = std::path::Path::new(&project);
    crate::native_project::opened(at);
    let boot = serde_json::from_str::<serde_json::Value>(json).is_ok_and(|v| v["boot"] == true);
    let js = match published(at, boot) {
        Ok(warnings) => {
            let mut msg = format!("Published {project} to its publish folders");
            for w in &warnings { msg.push_str(&format!("\nWarning: {w}")); }
            format!("window.onPackResult && onPackResult(true, {})", js_str(&msg))
        }
        Err(e) => format!("window.onPackResult && onPackResult(false, {})", js_str(&e.to_string())),
    };
    let _ = proxy.send_event(Ev::Js(js));
    // (the folders of its own package had nothing to do with that boot)
    if !(boot && kept_in_ssf2(at)) { publish_ask(at, proxy); }
}

/// the publish folders outside the project and the game, asked about once a publish has skipped them
pub(super) fn publish_ask(project: &std::path::Path, proxy: &EventLoopProxy<Ev>) {
    let ask = crate::pack::to_ask(project);
    if ask.is_empty() { return; }
    let _ = proxy.send_event(Ev::Js(format!("window.onPublishAsk && onPublishAsk({}, {})", js_str(&project.display().to_string()), js_array(&ask))));
}

/// JSON array of strings for evaluate_script payloads.
pub(super) fn js_array(items: &[String]) -> String {
    let mut s = String::from("[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 { s.push(','); }
        s.push_str(&js_str(it));
    }
    s.push(']');
    s
}

/// Try to TCP back into the running session: re-bind the last port + token and wait a few
/// seconds for the engine to dial in again (no relaunch). Succeeds only if a Fraymakers is
/// alive and reconnects; otherwise the page advances its reconnect flow.
pub(super) fn reconnect_existing(writer: SharedWriter, cleanup: SharedCleanup, conn: SharedConn, proxy: EventLoopProxy<Ev>, char_name: String) {
    let (port, token) = conn.lock().ok().map(|g| g.clone()).unwrap_or((0, String::new()));
    if port == 0 {
        let _ = proxy.send_event(Ev::Js("window.onReconnectFailed && onReconnectFailed(\"no_session\")".into()));
        return;
    }
    match crate::ui::reawait(port, &token, 4) {
        Some((reader, w)) => {
            if let Ok(mut g) = writer.lock() { *g = Some(w); }
            // reconnecting to a live match -> don't auto-spawn (the character already exists)
            spawn_reader(reader, proxy.clone(), writer.clone(), cleanup, None);
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onReconnected && onReconnected({}, {}, false)", port, js_str(&char_name))));
            let _ = proxy.send_event(Ev::Overlay(true));
        }
        None => {
            let _ = proxy.send_event(Ev::Js("window.onReconnectFailed && onReconnectFailed(\"no_session\")".into()));
        }
    }
}

pub(super) static BOOTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(super) struct BootGuard;
impl Drop for BootGuard {
    fn drop(&mut self) { BOOTING.store(false, Ordering::SeqCst); }
}

/// Launch a fresh patched engine and wait (bounded) for it to connect. `quick` auto-spawns
/// the test character on the page; regular boots clean for normal play. On failure the page
/// returns to the "Fraymakers doesn't seem to be open" prompt.
pub(super) fn boot_new(writer: SharedWriter, cleanup: SharedCleanup, conn: SharedConn,
            proxy: EventLoopProxy<Ev>, chosen: String, quick: bool) {
    if BOOTING.swap(true, Ordering::SeqCst) { return; }
    let _boot_guard = BootGuard;
    if let Err(e) = crate::config::Config::load().fraymakers_needed() {
        let _ = proxy.send_event(Ev::Js(format!("window.onBootFailed && onBootFailed({})", js_str(&e))));
        return;
    }
    let (char_name, project) = launch_target(&chosen);
    // a project that was never published has nothing for the game to load: offer to publish it
    // rather than boot into a match that crashes as it spawns the fighter
    if quick && !char_name.is_empty() {
        if let (Some(project), Some(root)) = (&project, crate::config::Config::load().fraymakers_root()) {
            let missing_or_stale = match crate::platform::find_custom_package(&root.join("custom"), &char_name, "character") {
                Some(fra) => fra_is_stale(std::path::Path::new(project), &fra),
                None => true,
            };
            if missing_or_stale {
                let _ = proxy.send_event(Ev::Js(format!(
                    "window.onNotBuilt && onNotBuilt({}, {})", js_str(&char_name), js_str(project))));
                return;
            }
        }
    }
    // switching (back) to Fraymakers: flip the console engine (the SSF2 poll branch
    // is gated on GUI_ENGINE, so this also stops it).
    GUI_ENGINE.store(0, Ordering::Relaxed);
    // tear down whatever was there (dead engine + temp files), then patch + launch anew.
    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) {
        c.dispose();
    }
    if let Ok(mut g) = writer.lock() { *g = None; }

    // Stream the bytecode preflight progress into the boot modal as a real bar.
    let pp = proxy.clone();
    let on_progress = move |done: usize, total: usize, label: &str| {
        let _ = pp.send_event(Ev::Js(format!(
            "window.onPatchProgress && onPatchProgress({}, {}, {})",
            done, total, js_str(label))));
    };
    // Quick boot = HEADLESS fast-boot (skip Title, bake the picked custom char); the page
    // sends `spawn <char>` on READY. Regular boot = full (non-headless) Title/UGC boot that
    // is just a live TCP link with no auto-spawn. Both keep active TCP.
    let bake = if quick && !char_name.is_empty() { Some(char_name.as_str()) } else { None };
    match crate::ui::patch_and_launch_with_progress(Some(&on_progress), bake, None) {
        // 60s (was 30): a cold fast-boot can take longer than 30s to dial in, and a timeout
        // here disposes the guard — which KILLS the just-launched engine (looks like a crash).
        // The CLI session uses 45s; give the GUI even more headroom.
        Ok((port, token, guard, listener)) => {
            if let Ok(mut g) = cleanup.lock() { *g = Some(guard); }
            match crate::ui::reawait_listener(listener, &token, 60) {
                Some((reader, w)) => {
                    if let Ok(mut g) = writer.lock() { *g = Some(w); }
                    if let Ok(mut g) = conn.lock() { *g = (port, token); }
                    // Quick boot fires the shared fastboot launch on READY (host-side, same
                    // policy as the CLI); a regular boot doesn't auto-launch.
                    let autostart = if quick {
                        crate::fastboot::command(crate::fastboot::Engine::Fraymakers,
                            &crate::fastboot::BootOptions { char_name: Some(char_name.clone()), ..Default::default() })
                    } else { None };
                    spawn_reader(reader, proxy.clone(), writer.clone(), cleanup.clone(), autostart);
                    let _ = proxy.send_event(Ev::Js(format!(
                        "window.onReconnected && onReconnected({}, {}, {})",
                        port, js_str(&char_name), if quick { "true" } else { "false" })));
                    let _ = proxy.send_event(Ev::Overlay(true));
                }
                None => {
                    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }
                    // It may have crashed during boot — show the crash modal if it left a log.
                    thread::sleep(Duration::from_millis(450));
                    match read_crash_log() {
                        Some(log) => { let _ = proxy.send_event(Ev::Js(crash_js(&log, &[]))); }
                        None => { let _ = proxy.send_event(Ev::Js(
                            "window.onBootFailed && onBootFailed(\"Fraymakers didn’t connect.\")".into())); }
                    }
                }
            }
        }
        Err(e) => {
            let msg = e.to_string();
            // The character has never been published — its `.fra` doesn't exist yet.
            // This isn't a "Fraymakers isn't open" situation, so route it to a dedicated
            // modal that can publish the project inline (Export Now) and then re-boot,
            // but only when we can locate the `.fraytools` to publish.
            match (msg.contains("isn't built yet"), project.or_else(|| project_file_for(&char_name))) {
                (true, Some(project)) => {
                    let _ = proxy.send_event(Ev::Js(format!(
                        "window.onNotBuilt && onNotBuilt({}, {})",
                        js_str(&char_name), js_str(&project))));
                }
                _ => {
                    let _ = proxy.send_event(Ev::Js(format!(
                        "window.onBootFailed && onBootFailed({})", js_str(&msg))));
                }
            }
        }
    }
}

/// Boot the patched SSF2 app and attach the live console to it — the SSF2 analogue
/// of `boot_new`. Patches + launches SSF2, waits for the reflection handler, flips
/// the console to SSF2 mode, then auto-spawns the chosen character so the user lands
/// in a live match exactly like the Fraymakers quick-boot. Commands, replies and the
/// matchStatus widget then route through the SSF2 backend (same Command vocabulary).
pub(super) fn boot_ssf2(cleanup: SharedCleanup, proxy: EventLoopProxy<Ev>, char_name: Option<String>) {
    if BOOTING.swap(true, Ordering::SeqCst) { return; }
    let _boot_guard = BootGuard;
    if let Err(e) = crate::config::Config::load().ssf2_needed() {
        let _ = proxy.send_event(Ev::Js(format!("window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&e))));
        return;
    }
    // tear down whatever engine was running (Fraymakers or a prior SSF2).
    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }

    let pp = proxy.clone();
    let progress = move |done: usize, total: usize, label: &str| {
        let _ = pp.send_event(Ev::Js(format!(
            "window.onPatchProgress && onPatchProgress({}, {}, {})", done, total, js_str(label))));
    };
    progress(1, 4, "patching SSF2…");

    // Bind the loopback server BEFORE launch (the engine dials in from its ctor),
    // patch the app to connect to that port, then launch + accept.
    let port = crate::ssf2_link::pick_port();
    crate::ssf2_link::disconnect();
    let listener = match crate::ssf2_link::bind(port) {
        Ok(l) => l,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("Couldn’t open the SSF2 link port: {e}"))))); return; }
    };
    // Quick boot: bake the chosen char + stage so SSF2 skips the disclaimer/menus and loads
    // straight toward the match (see inject_quickboot). No char chosen → a normal boot.
    let fastboot: Option<(String, String)> = char_name.clone()
        .filter(|c| !c.is_empty())
        .map(|c| (c, crate::config::Config::load().ssf2_stage()));
    let app = match crate::ssf2::install_patched(
        port, fastboot.as_ref().map(|(c, s)| (c.as_str(), s.as_str()))) {
        Ok(a) => a,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("Couldn’t patch SSF2: {e}"))))); return; }
    };
    progress(2, 4, "launching SSF2…");
    let exe = crate::ssf2::ssf2_exe_path(&app);
    let child = match crate::platform::spawn_tied(std::process::Command::new(&exe)
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())) {
        Ok(c) => c,
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("Couldn’t launch SSF2: {e}"))))); return; }
    };
    // register the process immediately so a timeout or app quit kills the spawned SSF2.
    if let Ok(mut g) = cleanup.lock() { *g = Some(crate::ui::Cleanup::for_engine(child)); }
    // accept the engine's dial-in over TCP (bounded so a no-show can't hang the boot).
    if let Err(e) = crate::ssf2_link::accept_engine(&listener, 30) {
        if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }
        let _ = proxy.send_event(Ev::Js(format!(
            "window.onSsf2BootFailed && onSsf2BootFailed({})", js_str(&format!("SSF2 didn’t connect: {e}"))))); return;
    }

    // Wait for SSF2's event-driven READY (injected at the boot disclaimer — see
    // inject_ready_signal) before the quick-boot spawn, so it isn't fired into the loading
    // hook (which crashes). Falls back to the responsiveness settle if READY never comes.
    progress(3, 4, "waiting for SSF2 to finish loading…");
    // Quick boot skips the disclaimer (no event READY) → responsiveness heuristic; a normal
    // boot waits for the disclaimer READY. Generous timeout for a cold boot either way.
    let settled = if fastboot.is_some() {
        crate::ssf2_link::wait_ready(10, Duration::from_secs(60))
    } else {
        crate::ssf2_link::wait_ready_signal(Duration::from_secs(60))
    };
    // SSF2 is already connected (accept_engine passed). The responsiveness probe can be
    // flakier under the GUI's event loop than in the CLI, so don't HARD-FAIL on it the way
    // we used to (that's the "stuck then fails at 3/4" report) — match the CLI session, which
    // proceeds and accepts commands anyway. A genuinely-not-ready engine surfaces at spawn.
    if !settled {
        let _ = proxy.send_event(Ev::Js(
            "window.onLine && onLine(\"SYS:SSF2 connected but slow to settle — continuing…\")".into()));
    }
    progress(4, 4, "ready");

    let label = char_name.clone().unwrap_or_default();

    // Auto-spawn (if a character was chosen) happens BEFORE flipping GUI_ENGINE to
    // SSF2 — otherwise the matchStatus poll (gated on GUI_ENGINE) would run during
    // the spawn's resource load and its per-frame file IO would contend with SSF2's
    // async loader, making the spawn flaky. So: spawn with the link to ourselves,
    // THEN turn the console (and its poll) on.
    if let Some(ch) = char_name.filter(|c| !c.is_empty()) {
        // Same shared fastboot policy as the CLI + the Fraymakers GUI — only the transport
        // differs (SSF2 is synchronous RPC, so we fire it inline here rather than on a
        // READY line). `wait_ready` above is the SSF2 analogue of Fraymakers' READY.
        let opts = crate::fastboot::BootOptions { char_name: Some(ch.clone()), ..Default::default() };
        if let Some(cmd) = crate::fastboot::command(crate::fastboot::Engine::Ssf2, &opts) {
            let _ = proxy.send_event(Ev::Line(format!("SYS:Engine ready — spawning {ch}…")));
            let mut target = crate::ssf2_target::Ssf2Target::new();
            match crate::debug_target::run_command(&mut target, &cmd) {
                Ok(Some(reply)) => { let _ = proxy.send_event(Ev::Line(reply)); }
                Ok(None) => {}
                Err(e) => { let _ = proxy.send_event(Ev::Line(format!("SYS:ERR:{e}"))); }
            }
        }
    } else {
        let _ = proxy.send_event(Ev::Line("SYS:SSF2 ready — type `spawn <char>` to start a match.".into()));
    }

    // Now flip the console to SSF2 and drop the page into it. autospawn=false: the
    // spawn already happened here, so the page must not fire a READY auto-spawn.
    GUI_ENGINE.store(1, Ordering::Relaxed);
    let _ = proxy.send_event(Ev::Js(format!(
        "window.onReconnected && onReconnected(0, {}, false, \"SSF2\")", js_str(&label))));
    let _ = proxy.send_event(Ev::Overlay(true));
}

/// Tear down the live engine on request (the status-button "Disconnect"). Fraymakers
/// gets a clean `x` exit (closes the socket) before the process is killed; SSF2's
/// process is killed via its Cleanup. Resets the console to Fraymakers/disconnected
/// and notifies the page WITHOUT triggering the auto-reconnect flow.
pub(super) fn disconnect_engine(writer: SharedWriter, cleanup: SharedCleanup, proxy: EventLoopProxy<Ev>) {
    attached(&writer, &proxy).disconnect();
    if let Some(mut c) = cleanup.lock().ok().and_then(|mut g| g.take()) { c.dispose(); }
    tee_overlay("[engine stream ended]"); // the overlay closes with the engine it was over
    GUI_ENGINE.store(0, Ordering::Relaxed);
    let _ = proxy.send_event(Ev::Js("window.onManualDisconnect && onManualDisconnect()".into()));
}

/// Route one reply a target gave back to the page the same way `spawn_reader` routes the
/// Fraymakers socket: matchStatus → the status widget, everything else → the chat.
/// (a reply given back never carries the charIcon feed: that one streams.)
pub(super) fn route_reply(line: &str, proxy: &EventLoopProxy<Ev>) {
    if let Some((ch, payload)) = crate::interpreter::channel_payload(line) {
        if ch == "matchStatus" {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onMatchStatus && onMatchStatus({})", js_str(payload))));
        } else if ch == "told" {
            send_told(payload, proxy);
        } else if ch == "ran" {
            send_ran(payload, proxy);
        }
        return; // other channels (charIcon) only stream
    }
    let _ = proxy.send_event(Ev::Line(line.to_string()));
}

#[cfg(test)]
mod publish_tests {
    /// Publish on a project kept in SSF2's format writes the package it is, not one converted for Fraymakers, and says
    /// what that package has not got
    #[test]
    fn an_ssf2_project_publishes_its_own_package() {
        let mine = crate::native_project::tests::hero().copy("publish-own");
        let not = |said: Vec<String>| said.into_iter().filter(|w| w.starts_with("not written")).collect::<Vec<_>>();
        assert!(not(super::published(&mine.project, false).unwrap()).is_empty());
        let made: Vec<_> = std::fs::read_dir(mine.dir.join("build")).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        assert!(matches!(&made[..], [one] if one.extension().is_some_and(|x| x == "ssf")), "{made:?}");
        assert!(!mine.dir.join("build/translated").exists());
        // (its shot's file taken out, which the package keeps)
        let shot = crate::native_project::frame_scripts(&mine.dir).into_iter().find(|s| s.class == "hero_fla.Flying_40").expect("the shot's clip").entity;
        std::fs::remove_file(mine.dir.join(&shot)).unwrap();
        assert!(not(super::published(&mine.project, false).unwrap()).iter().any(|w| w.contains(&format!("{}: taken out", shot.display()))));
    }
}


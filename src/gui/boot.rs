use super::*;

/// The configured project folder (`output_dir`) as an absolute, existing
/// directory — for defaulting file pickers there. `None` if it doesn't exist.
pub(super) fn resolved_project_dir() -> Option<std::path::PathBuf> {
    let d = crate::config::Config::load().output_dir();
    let abs = if d.is_absolute() { d } else { std::env::current_dir().ok()?.join(d) };
    abs.is_dir().then_some(abs)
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

/// Persist the setup wizard form (`{fraymakersRoot, ssf2App, outputDir,
/// miscSsf}`) and report back whether setup is now complete. Marks the config as
/// `configured` so the first-run wizard doesn't reappear. The character is no
/// longer a setup field — it's chosen at launch by picking a `.fraytools` project.
pub(super) fn save_setup(json: &str, proxy: &EventLoopProxy<Ev>) {
    let mut cfg = crate::config::Config::load();
    if let Some(v) = json_str_field(json, "fraymakersRoot") { cfg.fraymakers_root = v; }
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

/// The launch screen's match: player 1 and 2 (a fighter id, a `.fraytools` path, or empty for
/// the default fighter), each player's assist, the stage, and whether to remember
/// them. Resolves each fighter, offers to publish a picked project that isn't built, sets the
/// stage and assists for this boot (FRAY_STAGE / FRAY_ASSIST), and quick-boots the two of them.
pub(super) fn run_convert(json: &str, proxy: &EventLoopProxy<Ev>) {
    use ssf2_converter::{run_conversion, ConvertOptions};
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
        .map(std::path::PathBuf::from).or_else(|| cfg.ssf2_app());

    if let Err(e) = crate::convert::refuse_output_in_game(&opts.output) {
        let _ = proxy.send_event(Ev::Js(format!(
            "window.onConvertError && onConvertError({})", js_str(&e.to_string()))));
        return;
    }

    let _ = proxy.send_event(Ev::Js(format!(
        "window.onConvertProgress && onConvertProgress({})",
        js_str(&format!("Converting {}…", input)))));

    // (an import keeps the package's own code; a conversion translates it now)
    let (native, from) = (json_str_field(json, "native").as_deref() != Some("fraymakers"), opts.input.clone());
    let ran = if native { crate::native_project::import(opts) } else { run_conversion(opts).inspect(|s| crate::native_project::mark_fraymakers(&crate::native_project::project_folder(s), &from)) };
    match ran {
        Ok(summary) => {
            // Build a JSON result: project dir, chars, .fraytools files, warnings.
            let files: Vec<String> = summary.fraytools_files.iter()
                .map(|p| p.display().to_string()).collect();
            let result = format!(
                "{{\"projectDir\":{},\"characters\":{},\"files\":{},\"warnings\":{}}}",
                js_str(&summary.project_dir.display().to_string()),
                js_array(&summary.characters),
                js_array(&files),
                js_array(&summary.warnings),
            );
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onConvertDone && onConvertDone({result})")));
        }
        Err(e) => {
            let _ = proxy.send_event(Ev::Js(format!(
                "window.onConvertError && onConvertError({})", js_str(&e.to_string()))));
        }
    }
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
    let project = std::fs::canonicalize(&project).map(|p| p.display().to_string()).unwrap_or(project);
    let argv = vec!["--project".to_string(), project.clone()];
    let js = match crate::pack::pack(&argv) {
        Ok(warnings) => {
            let mut msg = format!("Published {project} to its publish folders");
            for w in &warnings { msg.push_str(&format!("\nWarning: {w}")); }
            format!("window.onPackResult && onPackResult(true, {})", js_str(&msg))
        }
        Err(e) => format!("window.onPackResult && onPackResult(false, {})", js_str(&e.to_string())),
    };
    let _ = proxy.send_event(Ev::Js(js));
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

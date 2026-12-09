use super::*;


/// a project's picture for its card: the preview its first palette file names (found by the guid in the pictures' own
/// bookkeeping, the ones named as previews looked at first), where it is small enough to hand over. with it, what the
/// palette's base costume turns each stored colour into (`[[from, to], ...]`): art is kept in stored colours, and the
/// page shows it as it is worn.
pub(super) fn home_thumb(project: &std::path::Path) -> Option<(String, serde_json::Value)> {
    use base64::Engine;
    let (all, guid, wears) = base_costume(project)?;
    let needle = format!("\"{guid}\"");
    let mut metas: Vec<&std::path::PathBuf> = all.iter().filter(|p| p.to_string_lossy().ends_with(".png.meta")).collect();
    metas.sort_by_key(|p| !p.to_string_lossy().to_lowercase().contains("preview"));
    let meta = metas.into_iter().find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains(&needle)))?;
    let bytes = std::fs::read(meta.to_string_lossy().trim_end_matches(".meta")).ok().filter(|b| b.len() <= 400_000)?;
    Some((format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)), serde_json::json!(wears)))
}

/// the project's first palette file: every file of its library, the picture the palette is for, and what its base costume
/// turns each stored colour into (`[[from, to], ...]`)
pub(super) type Costume = (Vec<std::path::PathBuf>, String, Vec<serde_json::Value>);
pub(super) fn base_costume(project: &std::path::Path) -> Option<Costume> {
    let lib = project.parent()?.join("library");
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) { for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else { out.push(p); } } }
    let mut all = Vec::new();
    walk(&lib, &mut all);
    all.sort();
    let palette = all.iter().filter(|p| p.extension().is_some_and(|e| e == "palettes")).find_map(|p| read(p).filter(|v| v["imageAsset"].is_string()))?;
    let guid = palette["imageAsset"].as_str()?.to_string();
    // the costume marked as the base one (the first, where none is)
    let maps: Vec<&serde_json::Value> = palette["maps"].as_array().into_iter().flatten().collect();
    let base = maps.iter().find(|m| m["pluginMetadata"].as_object().is_some_and(|o| o.values().any(|v| v["isBase"] == true))).or(maps.first());
    let wears: Vec<serde_json::Value> = base.into_iter().flat_map(|m| m["colors"].as_array().into_iter().flatten()).filter_map(|c| {
        let from = palette["colors"].as_array()?.iter().find(|x| x["$id"] == c["paletteColorId"])?["color"].as_str()?;
        let to = c["targetColor"].as_str()?;
        (from != to).then(|| serde_json::json!([from, to]))
    }).collect();
    Some((all, guid, wears))
}

/// one animation of a project, to play by itself: the main entity's (the first character, else the first entity) `stand`,
/// the animation Fraymakers plays while a fighter stands, else its first. its frames and placed pictures as the editor reads
/// them, only the pictures it shows, and the base costume's colours (as the card's picture wears them). none when the project
/// has no animation with pictures, or they are too big to hand over.
pub(super) fn sprite_json(project: &std::path::Path) -> Option<String> {
    let bare: serde_json::Value = serde_json::from_str(&crate::trail_view::view(project, false, &[]).ok()?).ok()?;
    let ents = bare["entities"].as_array()?;
    if !ents.iter().any(|e| e["kind"] == "CHARACTER") {
        if let Some(stage) = ents.iter().find(|e| e["kind"] == "STAGE") { return stage_scene(project, &bare, stage); }
    }
    let e = ents.iter().find(|e| e["kind"] == "CHARACTER").or_else(|| ents.iter().find(|e| e["animations"].as_array().is_some_and(|a| !a.is_empty())))?;
    let stem = e["file"].as_str()?;
    let anims: Vec<&str> = e["animations"].as_array()?.iter().filter_map(|a| a.as_str()).collect();
    let anim = anims.iter().find(|a| **a == "stand").or(anims.first())?;
    let key = format!("{stem}::{anim}");
    let full: serde_json::Value = serde_json::from_str(&crate::trail_view::view(project, true, std::slice::from_ref(&key)).ok()?).ok()?;
    let mv = full["moves"].get(&key)?.clone();
    let mut images = serde_json::Map::new();
    let mut size = 0usize;
    for sym in mv["syms"].as_array().into_iter().flatten() {
        let Some(g) = sym["img"].as_str() else { continue };
        if images.contains_key(g) { continue; }
        let Some(url) = full["images"][g].as_str() else { continue };
        size += url.len();
        images.insert(g.to_string(), serde_json::json!(url));
    }
    if images.is_empty() || size > 8_000_000 { return None; }
    let wears = base_costume(project).map(|c| serde_json::json!(c.2)).unwrap_or_else(|| serde_json::json!([]));
    Some(serde_json::json!({ "name": anim, "move": { "total": mv["total"], "syms": mv["syms"], "frames": mv["frames"] }, "images": images, "wears": wears }).to_string())
}

/// a stage project's picture, as the game opens on it: the animation its manifest shows the stage by (its content's
/// `metadata.ui.render.animation`, else the entity's first), with its camera box, and every animation its stats name as a
/// background (looked up on the entity the background's content names, else the stage's own), with the stats' text for the
/// page to read the backgrounds' placing from. none when it has no pictures, or they are too big to hand over.
pub(super) fn stage_scene(project: &std::path::Path, bare: &serde_json::Value, stage: &serde_json::Value) -> Option<String> {
    let (stem, id) = (stage["file"].as_str()?, stage["id"].as_str().unwrap_or_default());
    let anims = |e: &serde_json::Value| -> Vec<String> { e["animations"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_string)).collect() };
    let manifest: serde_json::Value = bare["manifestText"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let content = manifest["content"].as_array().and_then(|a| a.iter().find(|c| c["id"] == id && c["objectStatsId"].is_string()).cloned()).unwrap_or_default();
    let own = anims(stage);
    let anim = content["metadata"]["ui"]["render"]["animation"].as_str().filter(|a| own.iter().any(|x| x == a)).map(str::to_string).or_else(|| own.first().cloned())?;
    let stats = content["objectStatsId"].as_str().and_then(|s| bare["scriptIds"][s].as_str())
        .and_then(|rel| std::fs::read_to_string(project.parent().unwrap_or(project).join(rel)).ok()).unwrap_or_default();
    // the backgrounds: each `{ … }` after `backgrounds:` that names an animation, on the entity of the content it names
    let mut keys = vec![format!("{stem}::{anim}")];
    if let Some(at) = stats.find("backgrounds") {
        let ents = bare["entities"].as_array().cloned().unwrap_or_default();
        for block in stats[at..].split('{').skip(1) {
            let field = |k: &str| block.split(k).nth(1).and_then(|r| r.split('"').nth(1)).map(str::to_string);
            let Some(bg) = field("animationId") else { continue };
            let on = field("getContent(").and_then(|c| ents.iter().find(|e| e["id"] == c.as_str())).unwrap_or(stage);
            let Some(file) = on["file"].as_str() else { continue };
            let key = format!("{file}::{bg}");
            if anims(on).contains(&bg) && !keys.contains(&key) { keys.push(key); }
        }
    }
    let full: serde_json::Value = serde_json::from_str(&crate::trail_view::view(project, true, &keys).ok()?).ok()?;
    let (mut images, mut size, mut bgs) = (serde_json::Map::new(), 0usize, serde_json::Map::new());
    let mut take = |mv: &serde_json::Value| -> serde_json::Value {
        for sym in mv["syms"].as_array().into_iter().flatten() {
            let Some(g) = sym["img"].as_str() else { continue };
            if images.contains_key(g) { continue; }
            let Some(url) = full["images"][g].as_str() else { continue };
            size += url.len();
            images.insert(g.to_string(), serde_json::json!(url));
        }
        serde_json::json!({ "total": mv["total"], "syms": mv["syms"], "frames": mv["frames"], "cam": mv["raw"]["CAMERA"] })
    };
    let main = take(full["moves"].get(&keys[0])?);
    for k in &keys[1..] { if let Some(mv) = full["moves"].get(k) { bgs.insert(k.rsplit("::").next().unwrap_or(k).to_string(), take(mv)); } }
    if images.is_empty() || size > 12_000_000 { return None; }
    Some(serde_json::json!({ "name": anim, "move": main, "bgs": bgs, "stats": stats, "images": images, "wears": [] }).to_string())
}

/// the home screen's projects: the ones opened lately (from the page's kept list) and every one in the projects folder
/// and beside those, each with its name, what it is (the type of the first thing its manifest declares) and the game it is kept for.
pub(super) fn home_cards() -> serde_json::Value {
    fn card(project: &std::path::Path) -> serde_json::Value {
        let dir = project.parent().unwrap_or(project);
        let kind = std::fs::read_to_string(dir.join("library").join("manifest.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|m| m["content"].as_array().and_then(|a| a.first().and_then(|c| c["type"].as_str().map(str::to_string))));
        serde_json::json!({ "path": project.display().to_string(), "name": project.file_stem().map(|s| s.to_string_lossy().into_owned()),
            "folder": dir.file_name().map(|s| s.to_string_lossy().into_owned()), "kind": kind, "native": crate::native_project::native_of(dir).name(), "thumb": null, "exists": project.is_file() })
    }
    let kept: Vec<String> = std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["peptide.recent"].as_str().and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())).unwrap_or_default();
    let recent: Vec<serde_json::Value> = kept.iter().map(|p| card(std::path::Path::new(p))).filter(|c| c["exists"] == true).collect();
    // the projects folder, and the folders the projects opened lately sit in (their neighbours are projects too)
    let mut dirs: Vec<std::path::PathBuf> = resolved_project_dir().into_iter().collect();
    for p in &kept { if let Some(d) = std::path::Path::new(p).parent().and_then(|d| d.parent()) { if d.is_dir() && !dirs.iter().any(|x| x == d) { dirs.push(d.to_path_buf()); } } }
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for dir in dirs {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = entry.path();
            let one = if p.is_dir() { crate::platform::find_project_file(&p) } else if p.extension().is_some_and(|x| x == "fraytools") { Some(p) } else { None };
            if let Some(f) = one { if !found.contains(&f) { found.push(f); } }
        }
    }
    found.sort();
    serde_json::json!({ "recent": recent, "found": found.iter().map(|p| card(p.as_path())).collect::<Vec<_>>() })
}

/// where the page's own preferences are kept between runs.
pub(super) fn prefs_path() -> std::path::PathBuf {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide").join("ui-prefs.json")
}

/// Pick a stage `.fraytools` and recreate its layers (art + per-layer parallax rate) for the
/// in-GUI parallax preview. Reads the emitted package back (entity + StageStats + sprite PNGs),
/// sends the layer list to the page as `onStagePreview(json)`.
pub(super) fn open_stage_preview(proxy: &EventLoopProxy<Ev>) {
    let mut d = rfd::FileDialog::new().add_filter("Fraymakers stage", &["fraytools"]);
    if let Some(start) = resolved_project_dir() { d = d.set_directory(start); }
    let Some(path) = d.pick_file() else { return };
    match stage_preview_json(&path) {
        Ok(json) => { let _ = proxy.send_event(Ev::Js(format!("window.onStagePreview && onStagePreview({json})"))); }
        Err(e) => { let _ = proxy.send_event(Ev::Js(format!(
            "window.onStagePreviewError && onStagePreviewError({})", js_str(&e.to_string())))); }
    }
}

/// Pull a game engine's camera-background parallax parameters LIVE out of its executable, so
/// the preview is driven by the real engines (not the converter's ported constants). SSF2:
/// read the logical view size (`Main.m_width`/`m_height`) from `SSF2.swf`; its `Vcam`
/// auto-derives each layer's pan rate `(w-viewW)/(2w)`. Fraymakers: confirm the `ParallaxBG`
/// engine class in `hlboot`; it has no auto-pan (it applies the explicit per-layer multiplier
/// the converter wrote, computed via SSF2's formula) and reads the view from each stage's
/// `GameCameraConfig` (the 640x360 default), so the rate is the same — the switch verifies the
/// conversion is 1:1.
pub(super) fn engine_params_json(engine: &str) -> Result<String, String> {
    let cfg = crate::config::Config::load();
    match engine {
        "ssf2" => {
            let app = cfg.ssf2_app().ok_or_else(|| "SSF2 app not configured (Setup → SSF2 path)".to_string())?;
            let swf = [app.join("Contents/Resources/SSF2.swf"), app.join("SSF2.swf"), app.clone()]
                .into_iter().find(|p| p.is_file())
                .ok_or_else(|| format!("SSF2.swf not found under {}", app.display()))?;
            let bytes = std::fs::read(&swf).map_err(|e| e.to_string())?;
            let e = ssf2_converter::engine_probe::ssf2_engine(&bytes)
                .ok_or_else(|| "could not read engine params from SSF2.swf".to_string())?;
            // The mode the camera-background uses is the string value the engine stores (panMode).
            let modes: Vec<String> = e.modes.iter().map(|(_, v)| v.clone()).collect();
            Ok(serde_json::json!({
                "engine": "ssf2", "label": "SSF2", "view_w": e.view_w, "view_h": e.view_h,
                "auto": true, "divisor": 2, "formula": format!("(w - {}) / (2·w)", e.view_w),
                "fps": e.fps, "modes": modes, "config_fields": e.config_fields,
                "source": format!("{} · Vcam / Main", swf.display()),
            }).to_string())
        }
        "fraymakers" => {
            let root = cfg.fraymakers_root().ok_or_else(|| "Fraymakers not configured (Setup → Fraymakers path)".to_string())?;
            let hlboot = crate::config::Config::load().boot_file(&root);
            let fm = fm_engine(&hlboot)
                .ok_or_else(|| format!("could not read parallax params from {}", hlboot.display()))?;
            let present = !fm.config_fields.is_empty();
            Ok(serde_json::json!({
                "engine": "fraymakers", "label": "Fraymakers", "view_w": 640, "view_h": 360,
                "auto": false, "divisor": 2, "formula": "explicit xPanMultiplier (inherits the SSF2 rate)",
                "modes": fm.modes, "config_fields": fm.config_fields,
                "source": format!("{} · ParallaxBG{}", hlboot.display(), if present { " ✓" } else { " (class not found)" }),
            }).to_string())
        }
        other => Err(format!("unknown engine {other:?}")),
    }
}

/// Parallax params pulled live from the Fraymakers `hlboot` bytecode.
pub(super) struct FmEngine {
    /// `ParallaxMode` modes (e.g. BOUNDS / PAN / DEPTH).
    modes: Vec<String>,
    /// `ParallaxBGConfig` author-facing fields (the camera-background config schema).
    config_fields: Vec<String>,
}

/// Read the Fraymakers camera-background parallax schema out of `hlboot` (the engine class +
/// its mode enum), so the preview is driven by the real engine, not the converter's ported
/// constants. `None` if the bytecode can't be read or the parallax class is absent.
pub(super) fn fm_engine(hlboot: &std::path::Path) -> Option<FmEngine> {
    use std::io::BufReader;
    let mut r = BufReader::new(std::fs::File::open(hlboot).ok()?);
    let code = hlbc::Bytecode::deserialize(&mut r).ok()?;
    crate::find_type(&code, "pxf.core.camera.ParallaxBG")?; // confirm the engine class is present
    let config_fields = fm_config_fields(&code);
    let modes = fm_mode_constants(&code, "pxf.core.camera.$ParallaxMode");
    Some(FmEngine { modes, config_fields })
}

/// Author-facing fields of `ParallaxBGConfig` (its own declared fields, not the inherited
/// disposable/serialization base-class plumbing), the camera-background config schema.
pub(super) fn fm_config_fields(code: &hlbc::Bytecode) -> Vec<String> {
    let Some(ti) = crate::find_type(code, "pxf.core.camera.ParallaxBGConfig") else { return Vec::new() };
    let Some(o) = code.types[ti].get_type_obj() else { return Vec::new() };
    o.own_fields.iter().filter_map(|f| {
        let n = code.strings[f.name.0].as_str();
        (!n.is_empty() && !n.starts_with("__")).then(|| n.to_string())
    }).collect()
}

/// Mode names of an abstract-enum statics type (`@:enum abstract`, compiled to a statics Obj
/// whose members are `Int` constants like `BOUNDS`/`PAN`/`DEPTH`). Selects by FIELD TYPE (the
/// members are the `Int` slots), which survives a recompile and any added modes, while dropping
/// the reflection plumbing by type (`CONSTANT_MAP`/`CONSTANT_MAP_NAME` are maps, `constToString`
/// is a function) and the `__`-prefixed base slots.
pub(super) fn fm_mode_constants(code: &hlbc::Bytecode, statics_name: &str) -> Vec<String> {
    let Some(ti) = crate::find_type(code, statics_name) else { return Vec::new() };
    let Some(o) = code.types[ti].get_type_obj() else { return Vec::new() };
    o.own_fields.iter().filter_map(|f| {
        let n = code.strings[f.name.0].as_str();
        let is_int = matches!(code.types.get(f.t.0), Some(hlbc::types::Type::I32));
        (is_int && !n.starts_with("__")).then(|| n.to_string())
    }).collect()
}

/// Pick a character `.fraytools` and read its trails for the trail viewer: the list in its script,
/// the modes and fallbacks in its settings script, and each listed move's poses and boxes. sent to
/// the page as `onTrailView(json)`.
pub(super) fn open_trail_view(proxy: &EventLoopProxy<Ev>) {
    let mut d = rfd::FileDialog::new().add_filter("Fraymakers project", &["fraytools"]);
    if let Some(start) = resolved_project_dir() { d = d.set_directory(start); }
    let Some(path) = d.pick_file() else { return };
    let js = match crate::trail_view::view_json(&path) {
        Ok(json) => format!("window.onTrailView && onTrailView({json})"),
        Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
    };
    let _ = proxy.send_event(Ev::Js(js));
}

/// The trail viewer's Game button: the game draws one listed move frame by frame on a blank
/// stage (`trail_engine`) and the frames go to the page as pictures. One at a time: a second
/// ask while one runs is turned away, since both would drive the same game.
pub(super) fn engine_trail_view(json: &str, proxy: &EventLoopProxy<Ev>) {
    use base64::Engine;
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let name = req["move"].as_str().unwrap_or("").to_string();
    let filed = req["as"].as_str().unwrap_or(&name).to_string();        // (what the page files the frames under: the name it knows the animation by)
    let entry = js_str(&filed);
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailEngineError && onTrailEngineError({entry}, {})", js_str(&e)))); };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) { return fail("the game is still drawing the last one asked for".into()); }
    let (first, last) = (req["first"].as_u64().unwrap_or(1) as usize, req["last"].as_u64().unwrap_or(u64::MAX) as usize);
    let mut note = |n: &str| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailEngineNote && onTrailEngineNote({entry}, {})", js_str(n)))); };
    let after = req["after"].as_u64().unwrap_or(0) as usize;
    let result = crate::trail_engine::render(&project, &name, first, last, after, &req["edits"], &mut note);
    BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    match result {
        Ok(r) => {
            let frames: Vec<serde_json::Value> = r.frames.iter().map(|f| serde_json::json!({ "frame": f.frame, "foot": [f.foot.0, f.foot.1],
                "png": format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&f.png)) })).collect();
            let js = serde_json::json!({ "move": filed, "frames": frames, "notes": r.notes }).to_string();
            let _ = proxy.send_event(Ev::Js(format!("window.onTrailEngine && onTrailEngine({js})")));
        }
        Err(e) => fail(e),
    }
}

/// The trail viewer's Save and Reload: write the edit the page sent into the open project (Save
/// only), then read the project again so the page shows what the files now say.
/// A change to the library's own files from the editor (`trail_view::library_op`), then the
/// project read again. Asking how many places name a file answers with that count instead, and
/// an import with no files named asks which.
pub(super) fn library_trail_view(json: &str, proxy: &EventLoopProxy<Ev>) {
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)))); };
    let Ok(req) = serde_json::from_str::<serde_json::Value>(json) else { return fail("the page sent a change that could not be read".into()) };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    let mut op = req["op"].clone();
    if op["op"] == "refs" {
        let path = op["path"].as_str().unwrap_or("");
        match crate::trail_view::file_references(&project, path) {
            Ok(n) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailRefs && onTrailRefs({}, {n})", js_str(path)))); }
            Err(e) => fail(e),
        }
        return;
    }
    if op["op"] == "clipnested" {
        let sub: Vec<(u16, u16)> = op["sub"].as_array().into_iter().flatten().filter_map(|v| Some((v[0].as_u64()? as u16, v[1].as_u64()? as u16))).collect();
        match crate::trail_view::clip_nested(&project, op["folder"].as_str().unwrap_or(""), &sub) {
            Ok(info) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailClipNested && onTrailClipNested({info})"))); }
            Err(e) => fail(e),
        }
        return;
    }
    if op["op"] == "import" && !op["files"].is_array() {
        let Some(files) = rfd::FileDialog::new().pick_files() else { return };
        op["files"] = serde_json::json!(files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>());
    }
    let _save_guard = SAVE_LOCK.lock();
    match crate::trail_view::library_op(&project, &op) {
        Ok(said) => {
            let also: Vec<String> = req["also"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
            match crate::trail_view::view(&project, true, &also) {
                Ok(view) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailView && onTrailView({view}, {{ keep: true }}); window.onTrailNote && onTrailNote({})", js_str(&said)))); }
                Err(e) => fail(e),
            }
        }
        Err(e) => fail(e),
    }
}

/// what github says back to the page: `onGithub({ op, project, ... })`
pub(super) fn github_say(proxy: &EventLoopProxy<Ev>, op: &str, project: &str, more: serde_json::Value) {
    let mut v = serde_json::json!({ "op": op, "project": project });
    if let (Some(o), Some(m)) = (v.as_object_mut(), more.as_object()) { o.extend(m.clone()); }
    let _ = proxy.send_event(Ev::Js(format!("window.onGithub && onGithub({v})")));
}

/// a save or a file change made: the project sent to github, where it is kept there with sync on
pub(super) fn github_after(json: &str, proxy: &EventLoopProxy<Ev>) {
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let Some(project) = req["project"].as_str().map(str::to_string) else { return };
    let Some(dir) = std::path::Path::new(&project).parent().map(std::path::Path::to_path_buf) else { return };
    let px = proxy.clone();
    crate::github::sync_soon(&dir, false, move |v| github_say(&px, "sync", &project, v));
}

/// the github settings: the account (signing in and out), how new repositories are made and whether saves
/// are sent, and each project's repository: made, made public or private, synced now, let go of
pub(super) fn github_op(json: &str, proxy: &EventLoopProxy<Ev>) {
    use crate::github as gh;
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let project = req["project"].as_str().unwrap_or("").to_string();
    let dir = std::path::Path::new(&project).parent().filter(|_| !project.is_empty()).map(std::path::Path::to_path_buf);
    // (the projects the settings list: their folders, from the project files the page names)
    let dirs: Vec<std::path::PathBuf> = req["projects"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).filter_map(|p| std::path::Path::new(p).parent().map(std::path::Path::to_path_buf)).collect();
    let remote = || gh::Curl { token: gh::signed_in().map(|(t, _)| t) };
    let status = |px: &EventLoopProxy<Ev>| github_say(px, "status", &project, gh::status(&dirs));
    let fail = |px: &EventLoopProxy<Ev>, e: String| github_say(px, "error", &project, serde_json::json!({ "message": e }));
    let syncing = |d: &std::path::Path| { let (px, p) = (proxy.clone(), project.clone()); gh::sync_soon(d, true, move |v| github_say(&px, "sync", &p, v)); };
    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
    match req["op"].as_str().unwrap_or("") {
        "status" => status(proxy),
        "signin" => {
            let (px, p) = (proxy.clone(), project.clone());
            match gh::sign_in(move |code, page| {
                github_say(&px, "code", &p, serde_json::json!({ "code": code, "page": page }));
                let _ = std::process::Command::new(opener).arg(page).spawn();
            }) { Ok(_) => status(proxy), Err(e) => { fail(proxy, e); status(proxy); } }
        }
        "signout" => { gh::sign_out(); status(proxy); }
        // (github's sign-in page again, for the code: that page and no other)
        "page" => if req["page"].as_str().is_some_and(|p| p.starts_with("https://github.com/")) { let _ = std::process::Command::new(opener).arg(req["page"].as_str().unwrap_or("")).spawn(); },
        "prefs" => match gh::set_prefs(req["private"].as_bool(), req["sync"].as_bool()) { Ok(_) => status(proxy), Err(e) => fail(proxy, e) },
        "create" => match &dir {
            Some(d) => match gh::create(&remote(), d, req["name"].as_str().unwrap_or(""), req["private"].as_bool().unwrap_or(true)) {
                Ok(_) => { status(proxy); syncing(d); }
                Err(e) => { fail(proxy, e); status(proxy); }
            },
            None => fail(proxy, "no project was named".into()),
        },
        "private" => match dir.as_deref().map(|d| gh::set_private(&remote(), d, req["private"].as_bool().unwrap_or(true))) {
            Some(Ok(_)) => status(proxy), Some(Err(e)) => { fail(proxy, e); status(proxy); } None => fail(proxy, "no project was named".into()),
        },
        "sync" => if let Some(d) = &dir { syncing(d); },
        // (a project opened: what changed while it was shut goes up, where saves are sent)
        "opened" => if let Some(d) = &dir { let (px, p) = (proxy.clone(), project.clone()); gh::sync_soon(d, false, move |v| github_say(&px, "sync", &p, v)); },
        "psync" => { if let Some(d) = &dir { if let Err(e) = gh::set_sync(d, req["on"].as_bool()) { fail(proxy, e); } } status(proxy); }
        "unlink" => { if let Some(d) = &dir { if let Err(e) = gh::unlink(d) { fail(proxy, e); } } status(proxy); }
        // its versions: the list, what one changed, and the project (or one file of it) put back as one was
        "history" => if let Some(d) = &dir { match gh::history(&remote(), d) {
            Ok(v) => github_say(proxy, "history", &project, serde_json::json!({ "list": v })),
            Err(e) => github_say(proxy, "history", &project, serde_json::json!({ "error": e })),
        } },
        "version" => if let (Some(d), Some(sha)) = (&dir, req["sha"].as_str()) { match gh::version(&remote(), d, sha) {
            Ok(v) => github_say(proxy, "version", &project, v),
            Err(e) => github_say(proxy, "version", &project, serde_json::json!({ "sha": sha, "error": e })),
        } },
        "restore" => if let (Some(d), Some(sha)) = (&dir, req["sha"].as_str()) {
            match gh::restore(&remote(), d, sha, req["path"].as_str()) {
                Ok(v) => github_say(proxy, "restored", &project, v),
                Err(e) => github_say(proxy, "restored", &project, serde_json::json!({ "error": e })),
            }
            status(proxy);
        },
        "open" => if let Some(g) = dir.as_deref().and_then(gh::link) {
            let _ = std::process::Command::new(opener).arg(format!("https://github.com/{}/{}", g["owner"].as_str().unwrap_or(""), g["repo"].as_str().unwrap_or(""))).spawn();
        },
        _ => {}
    }
}

pub(super) static SAVE_LOCK: Mutex<()> = Mutex::new(());

pub(super) fn edit_trail_view(json: &str, save: bool, proxy: &EventLoopProxy<Ev>) {
    let _save_guard = SAVE_LOCK.lock();
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)))); };
    let Ok(req) = serde_json::from_str::<serde_json::Value>(json) else { return fail("the page sent an edit that could not be read".into()) };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    let saved = if save {
        match crate::trail_view::save(&project, &req) { Ok(file) => js_str(&file), Err(e) => return fail(e) }
    } else { "null".to_string() };
    // Export: the project as it now is on disk, packed into its publish folders (the game's own among them)
    // (a project native to SSF2 exports as the package the game reads, with its edits written into it)
    let ssf2 = project.parent().is_some_and(|d| crate::native_project::native_of(d) == crate::native_project::Native::Ssf2);
    let mut exported = "null".to_string();
    if req["export"].as_bool() == Some(true) && ssf2 {
        let said = match crate::native_project::export_ssf(&project) {
            Ok((at, built)) => format!("exported {}{}{}{}", at.display(),
                if built.played.is_empty() { String::new() } else { format!(", {} nested clip(s) set to play or blend as set", built.played.len()) },
                if built.code.is_empty() { String::new() } else { format!(", its own code: {}", built.code.join(", ")) },
                if built.written.not_written.is_empty() { String::new() } else { format!(" ({} change(s) the package has no value of its own for: {})", built.written.not_written.len(), built.written.not_written.join(", ")) }),
            Err(e) => return fail(format!("export: {e}")),
        };
        exported = js_str(&said);
        let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&said))));
    } else if req["export"].as_bool() == Some(true) {
        let said = match crate::pack::pack(&["--project".to_string(), project.display().to_string()]) {
            Ok(warnings) => format!("exported {} to its publish folders{}", project.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                if warnings.is_empty() { String::new() } else { format!(" ({} warnings: {})", warnings.len(), warnings.join("; ")) }),
            Err(e) => return fail(format!("export: {e}")),
        };
        exported = js_str(&said);
        let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&said))));
    }
    // the animations being looked at beside the listed ones come back too
    let also: Vec<String> = req["also"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
    match crate::trail_view::view(&project, true, &also) {
        Ok(view) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailView && onTrailView({view}, {{ keep: true, saved: {saved}, exported: {exported} }})"))); }
        Err(e) => fail(e),
    }
}

pub(super) fn trail_live_gui_or_session(json: &str, writer: SharedWriter, proxy: EventLoopProxy<Ev>) {
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let quiet = req["quiet"].as_bool() == Some(true);
    let said = match (req["id"].as_str(), req["animation"].as_str()) {
        (Some(id), Some(animation)) => {
            let respawn = req["respawn"].as_bool() == Some(true);
            let stream = (!engine_is_ssf2())
                .then(|| writer.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.try_clone().ok())))
                .flatten();
            match stream {
                Some(mut s) => live_play_over_socket(&mut s, id, animation, respawn),
                None => crate::trail_engine::live_play(id, animation, respawn, None),
            }
        }
        _ => Err("no animation was named".into()),
    };
    let text = match said {
        Ok(t) => t,
        Err(e) if quiet && e.starts_with("no game session") => return,
        Err(e) => e,
    };
    let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&text))));
}

pub(super) fn live_play_over_socket(stream: &mut TcpStream, id: &str, animation: &str, respawn: bool) -> Result<String, String> {
    let _one = GUI_HOST.lock();
    eval_settle();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    if let Ok(mut g) = GUI_EVAL.lock() { *g = Some(tx); }
    struct ResetEval;
    impl Drop for ResetEval {
        fn drop(&mut self) {
            if let Ok(mut g) = GUI_EVAL.lock() { *g = None; }
        }
    }
    let _reset = ResetEval;

    let send_raw = |s: &mut TcpStream, line: &str| -> Result<(), String> {
        writeln!(s, "{line}").and_then(|_| s.flush()).map_err(|_| "engine socket closed".to_string())
    };
    let eval_top = |s: &mut TcpStream, code: &str| -> Result<String, String> {
        while rx.try_recv().is_ok() {}
        send_raw(s, &format!("e {code}"))?;
        let reply = rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "the game did not reply".to_string())?;
        if reply.starts_with("ERR") { Err(format!("the game refused `{code}`: {reply}")) } else { Ok(reply.trim().to_string()) }
    };
    let eval_p0 = |s: &mut TcpStream, code: &str| -> Result<String, String> {
        if code.len() >= 430 { return Err("the line for the game is too long".into()); }
        while rx.try_recv().is_ok() {}
        send_raw(s, &format!("j0{code}"))?;
        let mut reply = rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "the game did not reply".to_string())?;
        if reply.contains("script is compiled") {
            let bound = crate::debug_target::bind_self("p0", code);
            send_raw(s, &format!("e {bound}"))?;
            reply = rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "the game did not reply".to_string())?;
        }
        if reply.starts_with("ERR") { Err(format!("the game refused `{code}`: {reply}")) } else { Ok(reply.trim().to_string()) }
    };

    if respawn {
        if let Translated::Wire(wire) = translate(&format!("spawn {id}")) {
            if !wire.is_empty() {
                send_raw(stream, &wire)?;
            }
        }
        thread::sleep(Duration::from_millis(150));
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            match eval_top(stream, "match != null && match.getCharacters().length > 0 ? 1 : 0") {
                Ok(v) if v == "1" => break,
                _ if std::time::Instant::now() < deadline => thread::sleep(Duration::from_millis(80)),
                _ => return Err("timed out waiting for respawn".into()),
            }
        }
    }

    let (form, plain) = match animation.split_once("__") { Some((f, a)) => (Some(f), a), None => (None, animation) };
    if let Some(form) = form {
        eval_p0(stream, &format!("if (self.exports.__formSwitch != null) {{ self.exports.__formSwitch(\"{form}\", null, null); }} 1"))?;
        thread::sleep(Duration::from_millis(350));
    }
    let upper = plain.to_uppercase();
    let mut names = vec![upper.clone(), upper.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()];
    while let Some((head, _)) = names.last().cloned().unwrap_or_default().rsplit_once('_') { names.push(head.to_string()); }
    let mut state = None;
    for name in names.iter().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        match eval_p0(stream, &format!("CState.{name}")) {
            Ok(r) if r.parse::<i64>().is_ok() => { state = Some(name.clone()); break; }
            Ok(_) => {}
            Err(e) if e.contains("refused") => {}
            Err(e) => return Err(e),
        }
    }
    let state = state.ok_or_else(|| format!("the game has no state that {plain} is played in"))?;
    eval_p0(stream, &format!("self.toState(CState.{state}, \"{animation}\"); 1"))?;
    Ok(format!("playing {animation} in the running game"))
}

/// Reconstruct a stage's preview layers from its emitted Fraymakers project: each IMAGE layer's
/// placement (x/y/scale) from the `.entity`, its sprite as a base64 data URL (matched by the
/// `imageAsset` guid), and its parallax rate (`xPanMultiplier` from the StageStats camera
/// backgrounds; fixed stage layers get rate 1). Returns the JSON the page renders.
pub(super) fn stage_preview_json(fraytools: &std::path::Path) -> Result<String, String> {
    use std::collections::HashMap;
    let err = |m: String| m;
    let dir = fraytools.parent().ok_or_else(|| "stage path has no parent".to_string())?;
    let lib = dir.join("library");
    // the single .entity under library/entities/
    let ent_dir = lib.join("entities");
    let entity_path = std::fs::read_dir(&ent_dir).map_err(|e| err(format!("read {}: {e}", ent_dir.display())))?
        .filter_map(|e| e.ok()).map(|e| e.path())
        .find(|p| p.extension().and_then(|x| x.to_str()) == Some("entity"))
        .ok_or_else(|| "no .entity in the project's library/entities".to_string())?;
    let id = entity_path.file_stem().and_then(|s| s.to_str()).unwrap_or("stage").to_string();
    let entity: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&entity_path).map_err(|e| err(e.to_string()))?
    ).map_err(|e| err(format!("parse entity: {e}")))?;

    // guid -> data URL, from the sprite .meta (guid) + sibling .png.
    let sprites = lib.join("sprites").join("Stage");
    let mut guid_url: HashMap<String, String> = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(&sprites) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("meta") { continue; }
            let Ok(meta) = serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&p).unwrap_or_default()) else { continue };
            let Some(guid) = meta["guid"].as_str() else { continue };
            let png = p.with_extension(""); // strip ".meta" -> "<name>.png"
            if let Ok(bytes) = std::fs::read(&png) {
                guid_url.insert(guid.to_string(), format!("data:image/png;base64,{}", base64_encode(&bytes)));
            }
        }
    }

    // parallax rates: scan the StageStats for each `animationId: "parallaxN" … xPanMultiplier: v`.
    let stats = std::fs::read_to_string(lib.join("scripts").join("stage").join(format!("{id}StageStats.hx"))).unwrap_or_default();
    let rates = parse_parallax_rates(&stats);

    // index the entity pools.
    let arr = |v: &serde_json::Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
    let id_of = |v: &serde_json::Value| v["$id"].as_str().unwrap_or("").to_string();
    let layers_by_id: HashMap<String, serde_json::Value> = arr(&entity, "layers").into_iter().map(|l| (id_of(&l), l)).collect();
    let kf_sym: HashMap<String, String> = arr(&entity, "keyframes").into_iter()
        .map(|k| (id_of(&k), k["symbol"].as_str().unwrap_or("").to_string())).collect();
    let sym_by_id: HashMap<String, serde_json::Value> = arr(&entity, "symbols").into_iter().map(|s| (id_of(&s), s)).collect();

    // collect IMAGE layers, parallax animations first (drawn farthest-back), then the stage
    // animation (the fixed backdrop / stage art / foreground, in order).
    let anims = arr(&entity, "animations");
    let ordered: Vec<&serde_json::Value> = anims.iter().filter(|a| a["name"].as_str().unwrap_or("").starts_with("parallax"))
        .chain(anims.iter().filter(|a| a["name"].as_str() == Some("stage"))).collect();
    let mut out: Vec<serde_json::Value> = Vec::new();
    for a in ordered {
        let aname = a["name"].as_str().unwrap_or("");
        let parallax = aname.starts_with("parallax");
        let rate = if parallax { rates.get(aname).copied().unwrap_or(0.5) } else { 1.0 };
        for lid in a["layers"].as_array().cloned().unwrap_or_default() {
            let Some(layer) = layers_by_id.get(lid.as_str().unwrap_or("")) else { continue };
            if layer["type"].as_str() != Some("IMAGE") { continue; }
            let Some(kf) = layer["keyframes"].as_array().and_then(|k| k.first()).and_then(|k| k.as_str()) else { continue };
            let Some(sym) = kf_sym.get(kf).and_then(|s| sym_by_id.get(s)) else { continue };
            let Some(url) = sym["imageAsset"].as_str().and_then(|g| guid_url.get(g)) else { continue };
            out.push(serde_json::json!({
                "name": layer["name"], "url": url,
                "x": sym["x"], "y": sym["y"], "scale": sym["scaleX"],
                "rate": rate, "parallax": parallax,
            }));
        }
    }
    Ok(serde_json::json!({ "id": id, "layers": out }).to_string())
}

/// Map each `parallaxN` camera background to its `xPanMultiplier`, scanned from the StageStats.
pub(super) fn parse_parallax_rates(stats: &str) -> std::collections::HashMap<String, f64> {
    let mut out = std::collections::HashMap::new();
    let mut cur: Option<String> = None;
    for line in stats.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("animationId:") {
            let name = rest.trim().trim_matches([' ', '"', ',']).to_string();
            cur = name.starts_with("parallax").then_some(name);
        } else if let Some(rest) = t.strip_prefix("xPanMultiplier:") {
            if let Some(a) = &cur {
                if let Ok(v) = rest.trim().trim_end_matches(',').trim().parse::<f64>() {
                    out.insert(a.clone(), v);
                }
            }
        }
    }
    out
}

/// A string field of the flat object the page sends (`{"k":"v",...}`), unescaped.
pub(super) fn json_str_field(json: &str, key: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(json).ok()?.get(key)?.as_str().map(str::to_string)
}


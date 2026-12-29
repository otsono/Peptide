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

/// the project's first palette file: every file of its library, the picture the palette is for, which costume is the
/// base one, and every costume (`{ name, swatch, wears }`: its name, the colour that shows it best, and what it turns
/// each stored colour into, `[[from, to], ...]`)
pub(super) type AllCostumes = (Vec<std::path::PathBuf>, String, usize, Vec<serde_json::Value>);
pub(super) fn all_costumes(project: &std::path::Path) -> Option<AllCostumes> {
    let lib = project.parent()?.join("library");
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) { for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else { out.push(p); } } }
    let mut all = Vec::new();
    walk(&lib, &mut all);
    all.sort();
    let palette = all.iter().filter(|p| p.extension().is_some_and(|e| e == "palettes")).find_map(|p| read(p).filter(|v| v["imageAsset"].is_string()))?;
    let guid = palette["imageAsset"].as_str()?.to_string();
    let maps: Vec<&serde_json::Value> = palette["maps"].as_array().into_iter().flatten().collect();
    // the costume marked as the base one (the first, where none is)
    let base = maps.iter().position(|m| m["pluginMetadata"].as_object().is_some_and(|o| o.values().any(|v| v["isBase"] == true))).unwrap_or(0);
    // (a colour as `#rrggbb`, with how far apart its channels are: the most colourful is the one a swatch shows)
    let swatch_of = |s: &str| -> Option<(String, u8)> {
        let h = s.trim_start_matches("0x").trim_start_matches('#');
        let rgb = h.get(h.len().checked_sub(6)?..)?;
        let c: Vec<u8> = (0..3).map(|i| u8::from_str_radix(rgb.get(i * 2..i * 2 + 2)?, 16).ok()).collect::<Option<_>>()?;
        Some((format!("#{}", rgb.to_ascii_lowercase()), c.iter().max()? - c.iter().min()?))
    };
    // (the palette colour the costumes disagree on most, then the one the most costumes repaint, then the most
    // colourful: each costume's own version of it is the swatch that tells the costumes apart)
    fn target<'a>(m: &'a serde_json::Value, id: &serde_json::Value) -> Option<&'a str> { m["colors"].as_array().into_iter().flatten().find(|c| c["paletteColorId"] == *id).and_then(|c| c["targetColor"].as_str()) }
    let key = palette["colors"].as_array().into_iter().flatten().filter_map(|c| {
        let (id, own) = (&c["$id"], c["color"].as_str()?);
        let wears: std::collections::BTreeSet<String> = maps.iter().filter_map(|m| swatch_of(target(m, id).unwrap_or(own))).map(|s| s.0).collect();
        let repainted = maps.iter().filter(|m| target(m, id).is_some_and(|t| t != own)).count();
        let colourful: u32 = maps.iter().filter_map(|m| swatch_of(target(m, id).unwrap_or(own))).map(|s| s.1 as u32).sum();
        Some(((wears.len(), repainted, colourful), id, own))
    }).max_by_key(|k| k.0);
    let costumes = maps.iter().enumerate().map(|(i, m)| {
        let pairs: Vec<(&str, &str)> = m["colors"].as_array().into_iter().flatten().filter_map(|c| {
            let from = palette["colors"].as_array()?.iter().find(|x| x["$id"] == c["paletteColorId"])?["color"].as_str()?;
            Some((from, c["targetColor"].as_str()?))
        }).collect();
        let changed: Vec<(&str, &str)> = pairs.iter().copied().filter(|(from, to)| from != to).collect();
        let swatch = key.and_then(|k| swatch_of(target(m, k.1).unwrap_or(k.2))).map(|s| s.0).unwrap_or_else(|| "#888888".into());
        let name = m["name"].as_str().filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| format!("Alt {}", i + 1));
        serde_json::json!({ "name": name, "swatch": swatch, "adjust": m["pluginMetadata"][fra_pack::PEPTIDE_META]["adjust"], "wears": changed.iter().map(|(from, to)| serde_json::json!([from, to])).collect::<Vec<_>>() })
    }).collect();
    Some((all, guid, base, costumes))
}

/// the project's first palette file: every file of its library, the picture the palette is for, and what its base costume
/// turns each stored colour into (`[[from, to], ...]`)
pub(super) type Costume = (Vec<std::path::PathBuf>, String, Vec<serde_json::Value>);
pub(super) fn base_costume(project: &std::path::Path) -> Option<Costume> {
    let (all, guid, base, costumes) = all_costumes(project)?;
    let wears = costumes.get(base).and_then(|c| c["wears"].as_array()).cloned().unwrap_or_default();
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
    let full: serde_json::Value = serde_json::from_str(&crate::trail_view::anim_json(project, &key, &Default::default()).ok()?).ok()?;
    let mv = full["move"].clone();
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
    let (base, costumes) = all_costumes(project).map(|c| (c.2, c.3)).unwrap_or_default();
    let wears = costumes.get(base).map(|c| c["wears"].clone()).unwrap_or_else(|| serde_json::json!([]));
    Some(serde_json::json!({
        "name": anim, "move": { "total": mv["total"], "syms": mv["syms"], "frames": mv["frames"] },
        "images": images, "wears": wears, "costumes": costumes, "baseCostume": base, "fps": bare["fps"]
    }).to_string())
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
        // (the camera box is whichever layer has that type, whatever it is named: its corners' bounds, frame by frame)
        let cam: Vec<serde_json::Value> = mv["boxes"]["CAMERA"].as_array().into_iter().flatten().map(|k| {
            let at = |i: usize| k.as_array().into_iter().flatten().filter_map(move |p| p[i].as_f64());
            let (Some(x0), Some(y0)) = (at(0).reduce(f64::min), at(1).reduce(f64::min)) else { return serde_json::Value::Null };
            let (x1, y1) = (at(0).fold(x0, f64::max), at(1).fold(y0, f64::max));
            serde_json::json!({ "x": x0, "y": y0, "width": x1 - x0, "height": y1 - y0 })
        }).collect();
        serde_json::json!({ "total": mv["total"], "syms": mv["syms"], "frames": mv["frames"], "cam": cam })
    };
    let main = take(full["moves"].get(&keys[0])?);
    for k in &keys[1..] { if let Some(mv) = full["moves"].get(k) { bgs.insert(k.rsplit("::").next().unwrap_or(k).to_string(), take(mv)); } }
    if images.is_empty() || size > 12_000_000 { return None; }
    Some(serde_json::json!({ "name": anim, "move": main, "bgs": bgs, "stats": stats, "images": images, "wears": [], "fps": bare["fps"] }).to_string())
}

/// the home screen's projects: the ones opened lately (from the page's kept list) and every one in the projects folder
/// and beside those, each with its name, what it is (the type of the first thing its manifest declares) and the game it is kept for.
pub(super) fn home_cards() -> serde_json::Value {
    fn card(project: &std::path::Path) -> serde_json::Value {
        let dir = project.parent().unwrap_or(project);
        // (nothing is read through a link that leads out of it)
        if !crate::places::sealed_card(dir) { return serde_json::json!({ "path": project.display().to_string(), "name": project.file_stem().map(|s| s.to_string_lossy().into_owned()),
            "folder": dir.file_name().map(|s| s.to_string_lossy().into_owned()), "kind": null, "native": crate::native_project::Native::Fraymakers.name(), "thumb": null, "exists": project.symlink_metadata().is_ok() }); }
        let kind = crate::library_manifest::Manifest::of_project(dir)
            .and_then(|m| m.content().first().and_then(|c| c["type"].as_str().map(str::to_string)));
        serde_json::json!({ "path": project.display().to_string(), "name": project.file_stem().map(|s| s.to_string_lossy().into_owned()),
            "folder": dir.file_name().map(|s| s.to_string_lossy().into_owned()), "kind": kind, "native": crate::native_project::native_of(dir).name(), "thumb": null, "exists": project.is_file() })
    }
    let kept: Vec<String> = std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["peptide.recent"].as_str().and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())).unwrap_or_default();
    let recent: Vec<serde_json::Value> = kept.iter().map(|p| card(std::path::Path::new(p))).filter(|c| c["exists"] == true).collect();
    // the projects folder, and the folders the projects opened lately sit in (their neighbours are projects too)
    let home = resolved_project_dir();
    let mut dirs: Vec<std::path::PathBuf> = home.iter().cloned().collect();
    for p in &kept { if let Some(d) = std::path::Path::new(p).parent().and_then(|d| d.parent()) { if d.is_dir() && !dirs.iter().any(|x| x == d) { dirs.push(d.to_path_buf()); } } }
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for dir in dirs {
        crate::native_project::put_back(&dir);
        if home.as_ref() == Some(&dir) { found = crate::native_project::projects_in(&dir); continue }
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') { continue }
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
/// read the logical view size from `SSF2.swf`; its camera auto-derives each layer's pan rate
/// `(w-viewW)/(2w)`. Fraymakers: confirm the parallax background is in the game; it has no
/// auto-pan (it applies the explicit per-layer multiplier the converter wrote, computed via
/// SSF2's formula) and reads the view from each stage's camera settings (the 640x360 default), so the rate is the same — the switch verifies the
/// conversion is 1:1.
pub(super) fn engine_params_json(engine: &str) -> Result<String, String> {
    let cfg = crate::config::Config::load();
    match engine {
        "ssf2" => {
            // (another system's build of the game reads just as well)
            let swf = match cfg.ssf2_app().map(|a| a.join("SSF2.swf")).filter(|f| f.is_file()) { Some(f) => f, None => crate::ssf2::ssf2_swf_path(&cfg.ssf2_needed()?) };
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
            // (its view is the same with no game to read the rest from)
            let hlboot = cfg.fraymakers_installed().map(|root| cfg.boot_file(&root));
            let fm = match &hlboot {
                Some(f) => fm_engine(f).ok_or_else(|| format!("could not read parallax params from {}", f.display()))?,
                None => FmEngine { modes: Vec::new(), config_fields: Vec::new() },
            };
            let present = !fm.config_fields.is_empty();
            Ok(serde_json::json!({
                "engine": "fraymakers", "label": "Fraymakers", "view_w": 640, "view_h": 360,
                "auto": false, "divisor": 2, "formula": "explicit xPanMultiplier (inherits the SSF2 rate)",
                "modes": fm.modes, "config_fields": fm.config_fields,
                "source": hlboot.map_or("Fraymakers not found".to_string(), |f| format!("{} · ParallaxBG{}", f.display(), if present { " ✓" } else { " (class not found)" })),
            }).to_string())
        }
        other => Err(format!("unknown engine {other:?}")),
    }
}

/// Parallax params pulled live from the Fraymakers `hlboot` bytecode.
pub(super) struct FmEngine {
    /// `ParallaxMode` modes (e.g. BOUNDS / PAN / DEPTH).
    modes: Vec<String>,
    /// the parallax background's author-facing fields (the camera-background config schema).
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

/// Author-facing fields of the parallax background's config (its own declared fields, not the inherited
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
    let mut d = rfd::FileDialog::new().add_filter("Project or SSF2 File", &["fraytools", "ssf", "swf"]);
    if let Some(start) = resolved_project_dir() { d = d.set_directory(start); }
    let Some(path) = d.pick_file() else { return };
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fraytools")) {
        ask_open(path, proxy.clone());
        return;
    }
    let updated = trail_updated(&path);
    let js = match crate::trail_view::view_json(&path) {
        Ok(json) => format!("window.onTrailView && onTrailView({json}, {{ updated: {updated} }})"),
        Err(e) => format!("window.onTrailViewError && onTrailViewError({})", js_str(&e)),
    };
    let _ = proxy.send_event(Ev::Js(js));
}

/// a project being opened has its older copy of the trail brought up to date first. what to tell the page: null when
/// nothing was changed, else `{ said }` or `{ error }`
fn trail_updated(project: &std::path::Path) -> serde_json::Value {
    let Some(dir) = project.parent() else { return serde_json::Value::Null };
    // (before anything is written: what reads the project next says why)
    if crate::places::sealed(dir).is_err() { return serde_json::Value::Null; }
    if let Err(e) = crate::trail_textures::refresh(dir) { return serde_json::json!({ "error": format!("a trail texture could not be cut: {e}") }); }
    match crate::trail_update::update(dir) {
        Ok(true) => serde_json::json!({ "said": format!("Trail updated to version {}", crate::trail_update::VERSION) }),
        Ok(false) => serde_json::Value::Null,
        Err(e) => serde_json::json!({ "error": format!("the trail could not be updated: {e}") }),
    }
}

/// The trail viewer's Save and Reload: write the edit the page sent into the open project (Save
/// only), then read the project again so the page shows what the files now say.
/// A change to the library's own files from the editor (`trail_view::library_op`), then the
/// project read again. Asking how many places name a file, or for every script to check, answers with
/// that instead, and an import with no files named asks which.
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
    if op["op"] == "scripts" {
        match crate::trail_view::scripts_json(&project) {
            Ok(all) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailScripts && onTrailScripts({all})"))); }
            Err(e) => fail(e),
        }
        return;
    }
    if op["op"] == "trash" {
        let list = crate::trail_view::trash_list(project.parent().unwrap_or(std::path::Path::new(".")));
        let _ = proxy.send_event(Ev::Js(format!("window.onTrailTrash && onTrailTrash({list})")));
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
            match crate::trail_view::view_have(&project, true, &also, &have_of(&req)) {
                Ok(view) => { let _ = proxy.send_event(Ev::Js(format!("window.onTrailView && onTrailView({view}, {{ keep: true }}); window.onTrailNote && onTrailNote({})", js_str(&said)))); }
                Err(e) => fail(e),
            }
            drop(_save_guard);
            github_after(json, proxy);
        }
        Err(e) => fail(e),
    }
}

/// the pictures the page already holds, by guid, each with the stamp it was sent with (`have` in a request): those are
/// not sent again while they are as they were
pub(super) fn have_of(req: &serde_json::Value) -> std::collections::HashMap<String, String> {
    req["have"].as_object().map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default()
}

/// one animation not read yet, read alone with its pictures (`@@trail:anim:<json{project, key, have}>`): sent to the page as
/// `onTrailAnim(json)`
pub(super) fn anim_trail_view(json: &str, proxy: &EventLoopProxy<Ev>) {
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let (project, key) = (req["project"].as_str().unwrap_or(""), req["key"].as_str().unwrap_or(""));
    let js = match crate::trail_view::anim_json(std::path::Path::new(project), key, &have_of(&req)) {
        Ok(one) => format!("window.onTrailAnim && onTrailAnim({one})"),
        Err(e) => format!("window.onTrailAnimError && onTrailAnimError({}, {})", js_str(key), js_str(&e)),
    };
    let _ = proxy.send_event(Ev::Js(js));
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
        "repos" => match gh::repos(&remote()) { Ok(list) => github_say(proxy, "repos", &project, serde_json::json!({ "repos": list })), Err(e) => fail(proxy, e) },
        "adopt" => match &dir {
            Some(d) => match gh::adopt(&remote(), d, req["repo"].as_str().unwrap_or("")) {
                Ok(_) => { status(proxy); syncing(d); }
                Err(e) => { fail(proxy, e); status(proxy); }
            },
            None => fail(proxy, "no project was named".into()),
        },
        "private" => match dir.as_deref().map(|d| gh::set_private(&remote(), d, req["private"].as_bool().unwrap_or(true))) {
            Some(Ok(_)) => status(proxy), Some(Err(e)) => { fail(proxy, e); status(proxy); } None => fail(proxy, "no project was named".into()),
        },
        "sync" => if let Some(d) = &dir { syncing(d); },
        // what both sides changed, chosen, and the project put together with the choice
        "choose" => if let (Some(d), Some(path), Some(item)) = (&dir, req["path"].as_str(), req["item"].as_str()) {
            match gh::choose(d, path, item, req["theirs"].as_bool().unwrap_or(false)) { Ok(()) => syncing(d), Err(e) => fail(proxy, e) }
        },
        // what is on github and not here yet (asked quietly: a failure says nothing)
        "incoming" => if let Some(d) = dir.as_deref().filter(|d| gh::link(d).is_some()) {
            if let Ok(v) = gh::incoming(&remote(), d) { github_say(proxy, "incoming", &project, v); }
        },
        // a repository's project brought into a folder of its own under the projects folder, and opened
        "fetch" => {
            let full = req["repo"].as_str().unwrap_or("");
            let home = crate::config::Config::load().output_dir();
            let name = gh::repo_name(full.rsplit('/').next().unwrap_or(full));
            // (a folder of that name with files in it is someone else's: the next free name is taken)
            let to = (1..).map(|n| home.join(if n == 1 { name.clone() } else { format!("{name}-{n}") })).find(|p| !std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_some())).unwrap_or_else(|| home.join(&name));
            let px = proxy.clone();
            match gh::fetch(&remote(), full, &to, move |n, of| if n % 10 == 0 { github_say(&px, "fetching", "", serde_json::json!({ "at": n, "of": of })) }) {
                Ok(v) => github_say(proxy, "fetched", "", v),
                Err(e) => fail(proxy, e),
            }
        },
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

/// held while the project's files are written: by a save, a library change, and a sync or a restore for as long as it
/// writes (never while it talks to github). taken after github's own lock, so nothing holding this waits on a sync.
/// a thread that holds it can take it again: opening a project under it can bring the project's files up to date
pub(crate) static SAVE_LOCK: SaveLock = SaveLock(Mutex::new(()));

pub(crate) struct SaveLock(Mutex<()>);
pub(crate) struct Saving { _held: Option<std::sync::MutexGuard<'static, ()>> }
thread_local! { static SAVING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

impl SaveLock {
    pub(crate) fn lock(&'static self) -> Saving {
        let _held = (SAVING.get() == 0).then(|| self.0.lock().unwrap_or_else(|e| e.into_inner()));
        SAVING.set(SAVING.get() + 1);
        Saving { _held }
    }
}
impl Drop for Saving { fn drop(&mut self) { SAVING.set(SAVING.get() - 1); } }

/// what the export of an SSF2 project did, and a line for each folder it left out and each edit its package has not got
fn ssf_exported(out: &crate::native_project::Exported) -> (String, Vec<String>) {
    let built = &out.built;
    (format!("exported {}{}{}{}{}{}{}", out.wrote.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", "),
        if built.labels.is_empty() { String::new() } else { format!(", label(s) renamed: {}", built.labels.join(", ")) },
        if built.played.is_empty() { String::new() } else { format!(", {} nested clip(s) set to play or blend as set", built.played.len()) },
        if built.code.is_empty() { String::new() } else { format!(", its own code: {}", built.code.join(", ")) },
        if built.boxes.is_empty() { String::new() } else { format!(", {} box(es) put back", built.boxes.len()) },
        match &built.costumes { Some(t) => format!(", {} colour(s) put in the costume table beside it ({})", built.colours.len(), t.file_name().and_then(|n| n.to_str()).unwrap_or("")), None => String::new() },
        if built.media.is_empty() { String::new() } else { format!(", {} picture(s) and sound(s) put in", built.media.len()) }),
     out.skipped.iter().cloned().chain(built.not_written()).collect())
}

/// returns whether the project's files were saved
pub(super) fn edit_trail_view(json: &str, save: bool, proxy: &EventLoopProxy<Ev>) -> bool {
    let _save_guard = SAVE_LOCK.lock();
    let wrote = std::cell::Cell::new(false);
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    // (which project it was for, and whether it was a save or an export: the page may have another open by now)
    let from = serde_json::json!({ "project": req["project"], "save": save || req["export"].as_bool() == Some(true) });
    let fail = |e: String| { let _ = proxy.send_event(Ev::Js(format!("window.onTrailViewError && onTrailViewError({}, {from})", js_str(&e)))); wrote.get() };
    let Some(project) = req["project"].as_str().map(std::path::PathBuf::from) else { return fail("no project is open".into()) };
    if let Err(e) = crate::places::sealed(project.parent().unwrap_or(&project)) { return fail(e.to_string()); }
    let saved = if save {
        match crate::trail_view::save(&project, &req) { Ok(file) => { wrote.set(true); js_str(&file) } Err(e) => return fail(e) }
    } else { "null".to_string() };
    // Export: the project as it now is on disk, packed into its publish folders (the game's own among them)
    // (a project native to SSF2 exports as the package the game reads, with its edits written into it)
    crate::native_project::opened(&project);
    let ssf2 = project.parent().is_some_and(|d| crate::native_project::native_of(d) == crate::native_project::Native::Ssf2);
    let mut exported = "null".to_string();
    // (what of the project the export has not got, a line each)
    let mut warnings: Vec<String> = Vec::new();
    // (an export that fails after its save went through answers with the project all the same, as it was saved)
    let mut export_error = "null".to_string();
    // (a quick export goes to every folder the project lists, and asks nothing)
    let everywhere = req["everywhere"] == true;
    if req["export"].as_bool() == Some(true) && ssf2 {
        let said = match crate::native_project::export_ssf(&project, everywhere) {
            Ok(out) => { let (said, left) = ssf_exported(&out); warnings = left; said }
            Err(e) => { export_error = js_str(&e.to_string()); String::new() }
        };
        if !said.is_empty() {
            exported = js_str(&said);
            let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&said))));
        }
    } else if req["export"].as_bool() == Some(true) {
        let mut argv = vec!["--project".to_string(), project.display().to_string()];
        if everywhere { argv.push("--everywhere".into()); }
        let said = match crate::pack::pack(&argv) {
            Ok(warned) => { warnings = warned; format!("exported {} to its publish folders", project.file_name().and_then(|n| n.to_str()).unwrap_or("")) }
            Err(e) => { export_error = js_str(&e.to_string()); String::new() }
        };
        if !said.is_empty() {
            exported = js_str(&said);
            let _ = proxy.send_event(Ev::Js(format!("window.onTrailNote && onTrailNote({})", js_str(&said))));
        }
    }
    if req["export"].as_bool() == Some(true) && !everywhere { super::boot::publish_ask(&project, proxy); }
    // the animations being looked at beside the listed ones come back too
    let also: Vec<String> = req["also"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
    // (a request with no `also` is not from the project the page has open: it is one being opened)
    let keep = from["save"] == true || req["also"].is_array();
    let updated = if keep { serde_json::Value::Null } else { trail_updated(&project) };
    match crate::trail_view::view_have(&project, true, &also, &have_of(&req)) {
        Ok(view) => {
            let _ = proxy.send_event(Ev::Js(format!("window.onTrailView && onTrailView({view}, {{ keep: {keep}, saved: {saved}, exported: {exported}, exportWarnings: {}, exportError: {export_error}, updated: {updated} }})", serde_json::json!(warnings))));
            wrote.get()
        }
        Err(e) => fail(e),
    }
}

pub(super) fn trail_live_gui_or_session(json: &str, writer: SharedWriter, proxy: EventLoopProxy<Ev>) {
    let req: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let quiet = req["quiet"].as_bool() == Some(true);
    let said = match (req["id"].as_str(), req["animation"].as_str()) {
        (Some(id), Some(animation)) => {
            let respawn = req["respawn"].as_bool() == Some(true);
            attached(&writer, &proxy).live_play(id, animation, respawn)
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
    crate::trail_engine::sayable(id, animation)?;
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
        // (asked again each frame of the game's own clock, for up to 15 seconds of its frames)
        let mut frames = 0;
        loop {
            match eval_top(stream, "match != null && match.getCharacters().length > 0 ? 1 : 0") {
                Ok(v) if v == "1" => break,
                _ if frames < 900 => {
                    let ran = crate::session::frame_wait(1, Duration::from_secs(2));
                    if ran == 0 { return Err("the game stopped while the fighter came back".into()); }
                    frames += ran;
                }
                _ => return Err("timed out waiting for respawn".into()),
            }
        }
    }

    let (form, plain) = match animation.split_once("__") { Some((f, a)) => (Some(f), a), None => (None, animation) };
    if let Some(form) = form {
        eval_p0(stream, &format!("if (self.exports.__formSwitch != null) {{ self.exports.__formSwitch(\"{form}\", null, null); }} 1"))?;
        crate::session::frame_wait(20, Duration::from_secs(5));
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

/// a stage's preview layers, read from its Fraymakers project as the format declares it: the manifest's stage content, the
/// stats script it names (its `objectStatsId`), the entity those stats name as their sprite, and the camera backgrounds the
/// stats list, each an animation of an entity panning at its own `xPanMultiplier`. every IMAGE layer gives its first
/// keyframe's placement and picture (found by guid anywhere in the library). what cannot be found is left out and said in
/// `problems`, and the rest still shows. returns the JSON the page renders.
pub(super) fn stage_preview_json(fraytools: &std::path::Path) -> Result<String, String> {
    use std::collections::HashMap;
    use serde_json::{json, Value};
    let dir = fraytools.parent().ok_or_else(|| "stage path has no parent".to_string())?;
    crate::places::sealed(dir).map_err(|e| e.to_string())?;
    let lib = dir.join("library");
    let mut problems: Vec<String> = Vec::new();
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    // every entity, read once, by the id it declares
    let mut entities: Vec<(String, Value)> = Vec::new();
    for (key, path) in crate::trail_view::library_entities(&lib) {
        match read(&path) { Some(v) => entities.push((key, v)), None => problems.push(format!("{} did not read", crate::trail_view::rel_of(dir, &path))) }
    }
    if entities.is_empty() { return Err("the project's library has no entity that reads".into()); }
    let by_id = |id: &str| entities.iter().find(|(_, e)| e["id"].as_str() == Some(id));
    // the stage content the manifest declares, and its stats script
    let manifest = read(&lib.join("manifest.json")).unwrap_or(Value::Null);
    let stage = manifest["content"].as_array().and_then(|a| a.iter().find(|c| c["type"] == "stage").or_else(|| a.first())).cloned().unwrap_or(Value::Null);
    let scripts = crate::trail_view::content_scripts(&lib, dir);
    let stats = stage["objectStatsId"].as_str().and_then(|s| scripts["ids"][s].as_str()).and_then(|rel| std::fs::read_to_string(dir.join(rel)).ok());
    if stats.is_none() { problems.push("the stage's stats script was not found, so its camera backgrounds are unread".into()); }
    let stats = stats.unwrap_or_default();
    let declared = stage_sprites(&stats);
    // the stage's own entity: the one its stats name, else the one its content's id or listing names, else the first
    let main = declared.first().and_then(|(sprite, _, _)| sprite.as_deref()).and_then(by_id)
        .or_else(|| stage["metadata"]["ui"]["entityId"].as_str().and_then(by_id))
        .or_else(|| stage["id"].as_str().and_then(by_id))
        .unwrap_or(&entities[0]);
    let id = main.0.clone();
    let (index, _) = crate::trail_view::picture_index(&lib);
    let mut urls: HashMap<String, Option<String>> = HashMap::new();
    let mut url_of = |guid: &str| -> Option<String> {
        urls.entry(guid.to_string()).or_insert_with(|| index.get(guid).and_then(|p| std::fs::read(p).ok()).map(|b| format!("data:image/png;base64,{}", base64_encode(&b)))).clone()
    };
    // the backgrounds first (drawn farthest back), in the order the stats list them, then the stage itself
    let main_anim = declared.first().and_then(|(_, a, _)| a.clone())
        .or_else(|| stage["metadata"]["ui"]["render"]["animation"].as_str().map(str::to_string))
        .or_else(|| main.1["animations"].as_array().and_then(|a| a.first()).and_then(|a| a["name"].as_str()).map(str::to_string));
    let mut order: Vec<(&Value, String, f64, bool)> = Vec::new();
    for (sprite, anim, rate) in declared.iter().skip(1) {
        let Some(anim) = anim else { continue };
        let owner = sprite.as_deref().and_then(by_id).unwrap_or(main);
        order.push((&owner.1, anim.clone(), rate.unwrap_or(0.5), true));
    }
    match main_anim { Some(a) => order.push((&main.1, a, 1.0, false)), None => problems.push(format!("{id} has no animation to show")) }
    let mut out: Vec<Value> = Vec::new();
    for (entity, aname, rate, parallax) in order {
        let arr = |k: &str| entity[k].as_array().cloned().unwrap_or_default();
        let id_of = |v: &Value| v["$id"].as_str().unwrap_or("").to_string();
        let layers: HashMap<String, Value> = arr("layers").into_iter().map(|l| (id_of(&l), l)).collect();
        let kf_sym: HashMap<String, String> = arr("keyframes").into_iter().map(|k| (id_of(&k), k["symbol"].as_str().unwrap_or("").to_string())).collect();
        let syms: HashMap<String, Value> = arr("symbols").into_iter().map(|s| (id_of(&s), s)).collect();
        let Some(a) = arr("animations").into_iter().find(|a| a["name"].as_str() == Some(aname.as_str())) else {
            problems.push(format!("{} has no animation named {aname}", entity["id"].as_str().unwrap_or("the stage"))); continue
        };
        for lid in a["layers"].as_array().cloned().unwrap_or_default() {
            let Some(layer) = layers.get(lid.as_str().unwrap_or("")) else { continue };
            if layer["type"].as_str() != Some("IMAGE") { continue; }
            let Some(kf) = layer["keyframes"].as_array().and_then(|k| k.first()).and_then(|k| k.as_str()) else { continue };
            let Some(sym) = kf_sym.get(kf).and_then(|s| syms.get(s)) else { continue };
            let Some(guid) = sym["imageAsset"].as_str() else { continue };
            let Some(url) = url_of(guid) else { problems.push(format!("the picture {guid} of {aname} is not in the library")); continue };
            out.push(json!({ "name": layer["name"], "url": url, "x": sym["x"], "y": sym["y"], "scale": sym["scaleX"], "rate": rate, "parallax": parallax }));
        }
    }
    Ok(json!({ "id": id, "layers": out, "problems": problems }).to_string())
}

/// what a stage's stats script shows, in the order it says it: each object in it that names an `animationId`, with the
/// entity its `spriteContent` names (`getContent("id")`) and its `xPanMultiplier`. the first is the stats' own (the stage
/// itself), the rest its camera backgrounds.
pub(super) fn stage_sprites(stats: &str) -> Vec<(Option<String>, Option<String>, Option<f64>)> {
    let b = stats.as_bytes();
    let mut out = Vec::new();
    // each object's own fields: what is written at its own depth, not inside objects nested in it
    let mut stack: Vec<(Option<String>, Option<String>, Option<f64>)> = Vec::new();
    let quoted = |rest: &str| -> Option<String> {
        let rest = rest.trim_start();
        let q = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        rest[1..].find(q).map(|e| rest[1..1 + e].to_string())
    };
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
            b'"' | b'\'' => { let q = b[i]; i += 1; while i < b.len() && b[i] != q { if b[i] == b'\\' { i += 1; } i += 1; } }
            b'{' => stack.push((None, None, None)),
            b'}' => { if let Some(o) = stack.pop() { if o.1.is_some() { out.push(o); } } }
            c if c.is_ascii_alphabetic() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'.')) => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1; }
                let word = &stats[start..i];
                let rest = stats[i..].trim_start();
                let Some(value) = rest.strip_prefix(':') else { continue };
                let Some(top) = stack.last_mut() else { continue };
                match word {
                    "animationId" => top.1 = quoted(value),
                    "spriteContent" => { let line = value.split('\n').next().unwrap_or(""); top.0 = line.find("getContent(").and_then(|at| quoted(&line[at + 11..])); }
                    "xPanMultiplier" => top.2 = value.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next().and_then(|n| n.parse().ok()),
                    _ => {}
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    // (an object closes after the ones inside it: the stage's own comes last, and goes first)
    if let Some(own) = out.pop() { out.insert(0, own); }
    out
}

/// A string field of the flat object the page sends (`{"k":"v",...}`), unescaped.
pub(super) fn json_str_field(json: &str, key: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(json).ok()?.get(key)?.as_str().map(str::to_string)
}


#[cfg(test)]
mod stage_tests {
    use super::*;

#[test]
    fn a_stage_stats_names_its_sprite_and_backgrounds() {
        let stats = "{\n\tspriteContent: self.getResource().getContent(\"bf\"),\n\tanimationId: \"stage\",\n\tcamera: {\n\t\tbackgrounds: [{\n\t\t\tspriteContent: self.getResource().getContent(\"sky\"),\n\t\t\tanimationId: \"far\",\n\t\t\txPanMultiplier: 0.25\n\t\t}]\n\t}\n}";
        let found = stage_sprites(stats);
        assert_eq!(found, vec![(Some("bf".into()), Some("stage".into()), None), (Some("sky".into()), Some("far".into()), Some(0.25))]);
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;

    /// what an export has not got is told apart from what it did, and an unedited project has nothing of the kind
    #[test]
    fn what_an_export_leaves_out_is_a_line_each() {
        let mine = crate::native_project::tests::hero().copy("export-said");
        let mut out = crate::native_project::Exported { wrote: vec!["hero.ssf".into()], skipped: vec![], built: crate::native_project::for_ssf2(&mine.project).unwrap() };
        let (as_it_was, none) = ssf_exported(&out);
        assert!(as_it_was.starts_with("exported hero.ssf") && none.is_empty(), "{as_it_was} {none:?}");
        out.skipped.push("./build was skipped".into());
        out.built.boxes_not.push("jab: hurtbox0".into());
        out.built.media_not.push("hit.png".into());
        let (said, left) = ssf_exported(&out);
        assert_eq!((said, left.len()), (as_it_was, 3));
        for (line, named) in left.iter().zip(["./build", "jab: hurtbox0", "hit.png"]) { assert!(line.contains(named), "{left:?}"); }
    }
}

#[cfg(test)]
mod costume_tests {
    use super::*;

    #[test]
    fn all_costumes_extracts_multiple_swatches_and_base() {
        let dir = std::env::temp_dir().join(format!("peptide-costumes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pal_dir = dir.join("library/palettes");
        std::fs::create_dir_all(&pal_dir).unwrap();
        let pal = serde_json::json!({
            "imageAsset": "guid-hero",
            "colors": [
                { "$id": "c1", "color": "0xFFE07A5F" },
                { "$id": "c2", "color": "0xFF222222" }
            ],
            "maps": [
                {
                    "name": "Red",
                    "pluginMetadata": { "fm": { "isBase": false } },
                    "colors": [
                        { "paletteColorId": "c1", "targetColor": "0xFFCC3344" },
                        { "paletteColorId": "c2", "targetColor": "0xFF222222" }
                    ]
                },
                {
                    "name": "Cobalt",
                    "pluginMetadata": { "fm": { "isBase": true } },
                    "colors": [
                        { "paletteColorId": "c1", "targetColor": "0xFF38BDF8" },
                        { "paletteColorId": "c2", "targetColor": "0xFF222222" }
                    ]
                }
            ]
        });
        std::fs::write(pal_dir.join("Hero.palettes"), pal.to_string()).unwrap();
        let proj = dir.join("hero.fraytools");
        std::fs::write(&proj, "{}").unwrap();
        let (_, guid, base_idx, list) = all_costumes(&proj).unwrap();
        assert_eq!(guid, "guid-hero");
        assert_eq!(base_idx, 1);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["swatch"], "#cc3344");
        assert_eq!(list[1]["swatch"], "#38bdf8");
        assert_eq!(list[1]["wears"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_swatch_is_the_colour_the_costumes_differ_on_not_one_they_share() {
        let dir = std::env::temp_dir().join(format!("peptide-costumes-apart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library")).unwrap();
        // every costume turns c1 the same bright blue; only c2 (a duller colour) changes from costume to costume
        let map = |hat: &str| serde_json::json!({ "colors": [
            { "paletteColorId": "c1", "targetColor": "0xFF0073FF" }, { "paletteColorId": "c2", "targetColor": hat } ] });
        let pal = serde_json::json!({ "imageAsset": "g", "colors": [{ "$id": "c1", "color": "0xFF00FF00" }, { "$id": "c2", "color": "0xFF808080" }],
            "maps": [map("0xFFC04040"), map("0xFF40A040"), map("0xFFEDEDED")] });
        std::fs::write(dir.join("library/Hero.palettes"), pal.to_string()).unwrap();
        let (_, _, _, list) = all_costumes(&dir.join("hero.fraytools")).unwrap();
        let swatches: Vec<&str> = list.iter().map(|c| c["swatch"].as_str().unwrap()).collect();
        assert_eq!(swatches, ["#c04040", "#40a040", "#ededed"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_base_costume_late_in_the_list_is_still_the_base() {
        let dir = std::env::temp_dir().join(format!("peptide-costumes-late-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library")).unwrap();
        let maps: Vec<serde_json::Value> = (0..10).map(|i| serde_json::json!({
            "pluginMetadata": { "fm": { "isBase": i == 9 } },
            "colors": [{ "paletteColorId": "c1", "targetColor": format!("0xFF0000{i:02X}") }] })).collect();
        let pal = serde_json::json!({ "imageAsset": "g", "colors": [{ "$id": "c1", "color": "0xFF000000" }], "maps": maps });
        std::fs::write(dir.join("library/Hero.palettes"), pal.to_string()).unwrap();
        let proj = dir.join("hero.fraytools");
        let (_, _, base, list) = all_costumes(&proj).unwrap();
        assert_eq!((base, list.len()), (9, 10));
        assert_eq!(list[9]["name"], "Alt 10");
        assert_eq!(base_costume(&proj).unwrap().2, vec![serde_json::json!(["0xFF000000", "0xFF000009"])]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

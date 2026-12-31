//! the trail viewer's reader. a trail is drawn by two scripts a project carries (a settings
//! script and a drawer) from custom collision boxes its animations place. this reads what the
//! project's own files say and hands it to the GUI page as JSON: the trail list in the
//! character's script, each mode's settings and every setting's fallback in the settings script,
//! each listed move's poses and boxes in the entity, and the scripts themselves with the
//! pictures they draw with, so the page can run them. nothing about a trail is assumed here:
//! a mode, a setting or a box type that the files don't state is reported as unread.

use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// `peptide trail-view <project.fraytools> [out.json]`: the viewer's JSON, printed or written.
pub fn cli(args: &[String]) -> std::io::Result<()> {
    let Some(project) = args.first() else {
        eprintln!("usage: peptide trail-view <project.fraytools> [out.json] [--also <animation>]");
        return Ok(());
    };
    // `--file <path>`: one file of the library, as the editor is handed it
    if let Some(rel) = args.iter().position(|a| a == "--file").and_then(|i| args.get(i + 1)) {
        match file_json(Path::new(project), rel) { Ok(json) => println!("{json}"), Err(e) => eprintln!("trail-view: {e}") }
        return Ok(());
    }
    // `--also <animation>`: its poses and boxes too, though no trail is listed for it
    let also: Vec<String> = args.iter().position(|a| a == "--also").and_then(|i| args.get(i + 1)).map(|t| t.split(',').map(str::to_string).collect()).unwrap_or_default();
    match view(Path::new(project), true, &also) {
        Ok(json) => match args.get(1).filter(|a| !a.starts_with("--")) {
            Some(out) => std::fs::write(out, json)?,
            None => println!("{json}"),
        },
        Err(e) => eprintln!("trail-view: {e}"),
    }
    Ok(())
}

/// everything the viewer shows for one project, as JSON.
pub fn view_json(fraytools: &Path) -> Result<String, String> { view(fraytools, true, &[]) }

/// the same, with or without the pictures (reading and recolouring them is most of the work,
/// and a reader that only wants the moves and scripts does not need them), and with the poses
/// and boxes of `also`: animations to look at that no trail is listed for.
pub fn view(fraytools: &Path, pictures: bool, also: &[String]) -> Result<String, String> { view_have(fraytools, pictures, also, &Default::default()) }

/// the same, less the pictures the page already holds as they are on disk (`have`: guid -> the stamp it was sent with).
/// every picture shown is still named in `imageStamps`, so the page knows which of its own to keep.
pub fn view_have(fraytools: &Path, pictures: bool, also: &[String], have: &HashMap<String, String>) -> Result<String, String> {
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    crate::places::sealed(dir).map_err(|e| e.to_string())?;
    crate::native_project::opened(fraytools);
    let lib = dir.join("library");
    let mut problems: Vec<String> = Vec::new();
    // (a project native to SSF2 from before its animations carried their clips' own frame code gets it now)
    // (and one laid out as an earlier Peptide did has its scripts moved to where they are kept now)
    if let Err(e) = crate::native_project::notes_move(dir) { problems.push(format!("{e:#}")); }
    if let Err(e) = crate::native_project::layout_ensure(dir) { problems.push(format!("{e:#}")); }
    if let Err(e) = crate::native_project::frame_scripts_ensure(dir) { problems.push(format!("the package's frame code is not on the animations: {e:#}")); }
    // each file the page can be handed as text, with a mark of what it says: taken before anything is read, so a file
    // changed while it is read is one a save asks about
    let mut marks = serde_json::Map::new();
    let mut texts = Vec::new();
    texts.par_extend(["hx", "as", "json", "palettes"].into_par_iter().flat_map_iter(|ext| { let mut of = Vec::new(); walk(&lib, ext, &mut of); of }));
    let texts: Vec<String> = texts.iter().map(|p| rel_of(dir, p)).chain([rel_of(dir, fraytools), "peptide.json".to_string()]).collect();
    marks.extend(texts.into_par_iter().map(|rel| { let mark = save::stamp_of(fraytools, &rel); (rel, json!(mark)) }).collect::<Vec<_>>());
    let (scripts, controller, lister) = trail_scripts(&lib);
    // (a project with no trails listed is still a project: its entities, animations and files open the same)
    let (lister_path, lister_code) = lister.map(|(p, c)| (Some(p), c)).unwrap_or_default();
    // (an SSF2 project keeps only its list: the settings script is the built-in one its package is given)
    let built_in = (controller.is_none() && lister_path.is_some() && crate::native_project::native_of(dir) == crate::native_project::Native::Ssf2)
        .then(|| crate::plugins::file("trail/ssf2/peptide/trail/TrailController.as")).flatten().map(|b| String::from_utf8_lossy(b).into_owned());
    let settings_code = controller.as_ref().map(|(_, c)| c.clone()).or_else(|| built_in.as_deref().map(strip_comments)).unwrap_or_default();
    let (modes, fallbacks, controller_path) = match &controller {
        Some((path, code)) => (parse_modes(code), parse_fallbacks(code), Some(path.clone())),
        // (a picture smeared along a trail comes from a Fraymakers entity, which a package has none of)
        None if built_in.is_some() => (parse_modes(&settings_code).into_iter().filter(|(_, row)| !fields(row).iter().any(|(k, _)| k == "sprite")).collect(), parse_fallbacks(&settings_code), None),
        None => {
            if lister_path.is_some() { problems.push("no settings script found (one defining modeChanges), so modes and fallbacks are unread".into()); }
            (BTreeMap::new(), BTreeMap::new(), None)
        }
    };
    let ssf2_kit = built_in.is_some();
    let defaults = object_after(&lister_code, "exports.trailDefaults").map(|t| fields(&t)).unwrap_or_default();
    let listed = list_after(&lister_code, "exports.trails").unwrap_or_default();
    // the project's own looks, each a mode with some of its settings, and whether its settings script reads them
    let looks: Vec<Vec<(String, String)>> = list_after(&lister_code, "exports.trailLooks").unwrap_or_default().iter().map(|l| fields(l)).collect();
    let textures = crate::trail_textures::all(dir);
    let look = |name: &str| looks.iter().find(|l| l.iter().any(|(k, v)| k == "name" && unquote(v) == name));
    let known = parse_settings(&settings_code);
    let lister_text = lister_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.replace("\r\n", "\n"));
    // (each entry as the script writes it, comments and all, which is what an edit to it is matched with)
    let written = lister_text.as_ref().map(|t| save::items(t, "exports.trails")).filter(|w| w.len() == listed.len()).unwrap_or_else(|| listed.clone());
    let defaults_text = lister_text.as_ref().and_then(|t| save::defaults_span(t).map(|(a, b)| t[a..b].to_string())).unwrap_or_default();
    let looks_text = lister_text.as_ref().and_then(|t| save::looks_span(t).map(|(a, b)| t[a..b].to_string())).unwrap_or_default();

    // every entity of the library, wherever it is kept, by the key the page and the saves name it by
    let mut parsed: Vec<(String, Arc<Value>)> = Vec::new();
    let mut ent_paths: HashMap<String, PathBuf> = HashMap::new();
    // (one that does not read is still listed, marked with why, so it does not just vanish)
    let mut broken: Vec<(String, PathBuf, String)> = Vec::new();
    for (key, path, read) in entities_read(&lib) {
        match read {
            Ok((v, mark)) => { marks.insert(rel_of(dir, &path), json!(mark)); ent_paths.insert(key.clone(), path); parsed.push((key, v)); }
            Err(e) => {
                problems.push(format!("{}: {e}", rel_of(dir, &path)));
                broken.push((key, path, e));
            }
        }
    }

    let mut entries = Vec::new();
    let mut moves: BTreeMap<String, Value> = BTreeMap::new();
    // each picture shown, with the costume colours of the entity that shows it
    let mut used_images: Vec<(String, Option<(String, String)>)> = Vec::new();
    // (and which entity each picture is one of: the page colours it for the costume that entity wears)
    let mut image_entity = serde_json::Map::new();
    for (index, text) in listed.iter().enumerate() {
        let own = fields(text);
        let get = |key: &str| own.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        let move_name = get("move").map(|v| unquote(&v)).unwrap_or_default();
        let mode_name = get("mode").or_else(|| defaults.iter().find(|(k, _)| k == "mode").map(|(_, v)| v.clone())).map(|v| unquote(&v));
        let worn: Vec<(String, String)> = mode_name.as_ref().and_then(|m| look(m)).cloned().unwrap_or_default();
        // (a look with a recipe of its own is that in place of its mode's row)
        let follows = settings_code.contains("all.recipe") && !own.iter().any(|(k, _)| k == "mode");      // (one with no mode of its own has the defaults' recipe, and their settings over their look's)
        let recipe = own.iter().chain(defaults.iter().filter(|_| follows)).chain(worn.iter()).find(|(k, _)| k == "recipe").map(|(_, v)| fields(v));
        let base = worn.iter().find(|(k, _)| k == "mode").map(|(_, v)| unquote(v)).or_else(|| mode_name.clone());
        let worn: Vec<(String, String)> = worn.into_iter().filter(|(k, _)| known.is_empty() || known.contains_key(k) || LOOK_COLORS.contains(&k.as_str())).collect();      // (all a look can hold beside its mode)
        let mode_fields: Vec<(String, String)> = recipe.or_else(|| base.as_ref().and_then(|m| modes.get(m)).map(|t| fields(t))).unwrap_or_default();
        let mut notes: Vec<String> = Vec::new();
        if let Some(m) = &base {
            if (controller.is_some() || built_in.is_some()) && !modes.contains_key(m) { notes.push(format!("mode {m} is not one the settings script defines")); }
        }
        // each setting, from the nearest place that states it: the entry, the character's
        // defaults, the mode, the settings script's fallback
        let mut keys: Vec<String> = Vec::new();
        for (k, _) in own.iter().chain(worn.iter()).chain(defaults.iter()).chain(mode_fields.iter()) {
            if !keys.contains(k) { keys.push(k.clone()); }
        }
        for k in ["frontBox", "backBox", "shape"] {
            if !keys.iter().any(|x| x == k) { keys.push(k.to_string()); }
        }
        // (a trail's boxes are its entry's own: the kit reads them nowhere else)
        let own_only = |key: &str| key == "frontBox" || key == "backBox";
        let resolve = |key: &str| -> Option<(String, &'static str)> {
            let own_value = own.iter().find(|(k, _)| k == key).map(|(_, v)| (v.clone(), "entry"));
            if own_only(key) { return own_value; }
            own_value
                .or_else(|| defaults.iter().find(|(k, _)| follows && k == key).map(|(_, v)| (v.clone(), "defaults")))
                .or_else(|| worn.iter().find(|(k, _)| k == key).map(|(_, v)| (v.clone(), "look")))
                .or_else(|| defaults.iter().find(|(k, _)| k == key).map(|(_, v)| (v.clone(), "defaults")))
                .or_else(|| mode_fields.iter().find(|(k, _)| k == key).map(|(_, v)| (v.clone(), "mode")))
                .or_else(|| fallbacks.get(key).map(|v| (v.clone(), "fallback")))
        };
        let settings: Vec<Value> = keys.iter().filter(|k| k.as_str() != "move").map(|k| match resolve(k) {
            Some((value, from)) => json!({ "key": k, "value": value, "from": from }),
            None => json!({ "key": k, "value": null, "from": "unread" }),
        }).collect();
        let front = resolve("frontBox").map(|(v, _)| v);
        let back = resolve("backBox").map(|(v, _)| v);
        if front.is_none() { notes.push("it names no frontBox, so it draws nothing: give it the custom box it draws from".into()); }

        if !move_name.is_empty() && !moves.contains_key(&move_name) {
            match move_data(&parsed, &move_name) {
                Some((data, images, costume)) => {
                    for g in &images { image_entity.entry(g.clone()).or_insert(data["entity"].clone()); }
                    for g in images { if !used_images.iter().any(|(u, _)| *u == g) { used_images.push((g, costume.clone())); } }
                    moves.insert(move_name.clone(), data);
                }
                None => notes.push(format!("no entity in this project has an animation named {move_name}")),
            }
        }
        // a box layer of the trail's kind that the game will not read, for its name
        if let Some(layers) = moves.get(&move_name).and_then(|m| m["layers"].as_array()) {
            for asked in [&front, &back].into_iter().flatten() {
                let ofs: Vec<&Value> = layers.iter().filter(|l| l["type"] == "COLLISION_BOX" && l["kind"].as_str().is_some_and(|k| box_key(k) == box_key(asked))).collect();
                if let Some(l) = ofs.iter().find(|l| !game_reads(l["kind"].as_str().unwrap_or(""), l["name"].as_str().unwrap_or(""))) {
                    let kind = l["kind"].as_str().unwrap_or("");
                    notes.push(format!("the game reads no boxes from the layer \"{}\": a {} layer's name starts with {}", l["name"].as_str().unwrap_or(""), kind, kind.to_lowercase().replace('_', "")));
                }
            }
        }
        entries.push(json!({
            "index": index, "text": written[index], "move": move_name, "mode": mode_name,
            "modeText": base.as_ref().and_then(|m| modes.get(m)),
            "front": front.as_deref().map(box_key), "back": back.as_deref().map(box_key),
            "frames": get("frames"), "settings": settings, "notes": notes,
        }));
    }

    // animations asked for beside the listed ones
    for name in also {
        if moves.contains_key(name) { continue; }
        // `Entity::animation` is that entity's own animation (two entities can share a name)
        let found = match name.split_once("::") {
            Some((stem, anim)) => parsed.iter().find(|(k, _)| k == stem).and_then(|(key, entity)| one_animation(key, entity, anim)),
            None => move_data(&parsed, name),
        };
        match found {
            Some((data, images, costume)) => {
                for g in &images { image_entity.entry(g.clone()).or_insert(data["entity"].clone()); }
                for g in images { if !used_images.iter().any(|(u, _)| *u == g) { used_images.push((g, costume.clone())); } }
                moves.insert(name.clone(), data);
            }
            None => problems.push(format!("no entity in this project has an animation named {name}")),
        }
    }
    // every animation of the entities the listed moves are in: what there is to look at
    let mut animations: Vec<&str> = Vec::new();
    for (_, e) in &parsed {
        let names: Vec<&str> = e["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect();
        if names.iter().any(|n| moves.contains_key(*n)) { for n in names { if !animations.contains(&n) { animations.push(n); } } }
    }
    // every entity of the project and its animations, as a library to open them from
    let mut listing: Vec<Value> = parsed.iter().map(|(key, e)| json!({
        "file": key, "name": ent_paths.get(key).and_then(|p| p.file_stem()).and_then(|s| s.to_str()), "path": ent_paths.get(key).map(|p| rel_of(dir, p)), "id": e["id"],
        "kind": e["pluginMetadata"].as_object().and_then(|m| m.values().find_map(|v| v["objectType"].as_str())),
        "palette": { "collection": e["paletteMap"]["paletteCollection"], "map": e["paletteMap"]["paletteMap"] },
        "animations": e["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>(),
        "customBoxes": custom_kinds(e),
    })).collect();
    for (key, path, e) in &broken {
        listing.push(json!({ "file": key, "name": path.file_stem().and_then(|s| s.to_str()), "path": rel_of(dir, path), "id": null, "kind": null,
            "palette": {}, "animations": [], "customBoxes": {}, "broken": e }));
    }
    listing.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
    // the library itself: every file the project keeps, by its path from the project's folder
    // (the .meta beside each is its own bookkeeping, not a thing to open)
    let mut files: Vec<Value> = Vec::new();
    fn list(dir: &Path, root: &Path, out: &mut Vec<Value>) {
        let mut inside: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        inside.sort();
        for path in inside {
            if path.is_dir() { list(&path, root, out); continue; }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if ext == "meta" || path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) { continue; }
            let kind = match ext.as_str() { "entity" => "entity", "hx" | "as" => "script", "png" | "jpg" | "jpeg" => "picture", "wav" | "ogg" | "mp3" => "sound", "palettes" => "palettes", _ => "file" };
            // a script's own bookkeeping says what kind of object runs it, which is what `self` is inside it
            let script_meta = (kind == "script").then(|| std::fs::read_to_string(format!("{}.meta", path.display())).ok()).flatten()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok());
            let object = script_meta.as_ref()
                .and_then(|m| m["pluginMetadata"].as_object().and_then(|p| p.values().find_map(|v| v["objectType"].as_str().map(str::to_string))));
            // (and what language it is written in: only hscript gets the hscript check. a `.meta` that does not say leaves it to the file's name)
            let language = script_meta.as_ref().and_then(|m| m["language"].as_str().map(str::to_string)).or_else(|| (ext == "as").then(|| crate::native_frames::LANGUAGE.to_string()));
            // (a sound is played by the id its own bookkeeping gives it)
            let id = (kind == "sound").then(|| std::fs::read_to_string(format!("{}.meta", path.display())).ok()).flatten()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|m| m["id"].as_str().map(str::to_string));
            out.push(json!({ "path": path.strip_prefix(root).unwrap_or(&path).display().to_string().replace('\\', "/"), "kind": kind,
                "size": std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0), "object": object, "id": id, "language": language }));
        }
    }
    list(&lib, dir, &mut files);
    // what the settings script says each setting is for: the note written beside it
    let notes: BTreeMap<String, String> = controller.as_ref().and_then(|(p, _)| std::fs::read_to_string(p).ok()).or(built_in).map(|t| setting_notes(&t)).unwrap_or_default();

    let (mut run, run_images, run_problems) = run_data(&lib, &scripts, controller.as_ref().map(|(p, _)| p.as_path()), lister_path.as_deref(), &listed.iter().cloned().chain(textures.iter().map(|(n, _)| format!("\"{n}\""))).collect::<Vec<_>>(), &moves, &parsed);
    problems.extend(run_problems);
    for g in run_images { if !used_images.iter().any(|(u, _)| *u == g) { used_images.push((g, None)); } }

    // the costumes the project defines: each palette file's own colours, and for each of its maps what
    // every one of those colours becomes. the art is stored in a palette's own colours and the page
    // colours it for the map its entity wears, so a colour changed there shows at once
    let mut palette_files = Vec::new();
    walk(&lib, "palettes", &mut palette_files);
    let mut palettes: Vec<Value> = Vec::new();
    for path in palette_files {
        let v = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
            Ok(v) => v,
            Err(e) => { problems.push(format!("{}: {e}", rel_of(dir, &path))); continue }
        };
        let Some(collection) = v["guid"].as_str() else { problems.push(format!("{}: it has no guid, so no entity can wear it", rel_of(dir, &path))); continue };
        // the picture the file names as its preview goes with the rest, so the panel can show a costume on it
        if let Some(g) = v["imageAsset"].as_str() { if !used_images.iter().any(|(u, _)| u == g) { used_images.push((g.to_string(), None)); } }
        palettes.push(json!({ "path": path.strip_prefix(dir).unwrap_or(&path).display().to_string().replace('\\', "/"), "guid": collection, "id": v["id"], "image": v["imageAsset"],
            "colors": v["colors"].as_array().into_iter().flatten().map(|c| json!([c["$id"], c["color"], c["name"]])).collect::<Vec<_>>(),
            "maps": v["maps"].as_array().into_iter().flatten().map(|m| json!({ "id": m["$id"], "name": m["name"], "adjust": m["pluginMetadata"][fra_pack::PEPTIDE_META]["adjust"],
                "colors": m["colors"].as_array().into_iter().flatten().map(|c| json!([c["paletteColorId"], c["targetColor"]])).collect::<Vec<_>>() })).collect::<Vec<_>>() }));
    }

    // the pictures the listed moves show, by asset id, wherever in the library they are kept
    let (index, bad_metas) = picture_index(&lib);
    for (path, e) in &bad_metas { problems.push(format!("{}: {e}", rel_of(dir, path))); }
    let (mut images, mut stamps) = (serde_json::Map::new(), serde_json::Map::new());
    if pictures {
        let used: Vec<&str> = used_images.iter().map(|(g, _)| g.as_str()).collect();
        pictures_json(&index, &used, have, &mut images, &mut stamps);
    }
    // the trail's scripts as they come, for each the project has a copy of
    run["stock"] = run["objects"].as_object().into_iter().flatten().filter_map(|(id, code)| Some((id.clone(), json!(crate::trail_update::stock(code.as_str()?)?)))).collect::<serde_json::Map<_, _>>().into();
    // (an SSF2 project keeps no trail scripts to run: its trails are drawn here by the built-in kit's other half)
    if ssf2_kit { run["kit"] = built_in_kit(have, pictures, &textures, &mut images, &mut stamps); }

    let rel = |p: &Path| p.strip_prefix(dir).unwrap_or(p).display().to_string().replace('\\', "/");
    let scripts_of = content_scripts(&lib, dir);
    // (a read for the game or a card shows no problems, so it looks for none)
    let check: Vec<_> = if pictures { crate::project_check::check_read(fraytools, &parsed.iter().filter_map(|(k, v)| Some((ent_paths.get(k)?.as_path(), &**v))).collect()).into_iter().chain(crate::trail_update::issues(dir)).collect() } else { Vec::new() };
    let fallbacks_has_texture = pictures && fallbacks.contains_key("texture");
    let mut out = json!({
        "project": fraytools.file_name().and_then(|n| n.to_str()).unwrap_or(""), "path": fraytools.display().to_string(),
        "script": lister_path.as_deref().map(rel), "controller": controller_path.as_deref().map(rel),
        "defaults": defaults.iter().map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>(),
        "modes": modes.keys().collect::<Vec<_>>(), "modeTexts": modes, "fallbacks": fallbacks, "notes": notes, "animations": animations, "entities": listing, "palettes": palettes, "files": files, "contentScripts": scripts_of["scripts"].clone(), "scriptRoles": scripts_of["roles"].clone(), "scriptNames": scripts_of["names"].clone(), "hitboxStats": scripts_of["hitboxStats"].clone(), "animationStats": scripts_of["animationStats"].clone(), "scriptIds": scripts_of["ids"].clone(),
        "native": crate::native_project::native_of(dir).name(), "fps": crate::native_project::fps_of(dir), "clips": package_clips(dir), "clipFolders": crate::native_project::clip_defs(dir), "clipFrames": clip_frames(dir),
        "can": crate::native_project::can(dir), "format": crate::native_project::format_of(dir),
        // (what the format's own files hold, for the script editor's json help)
        "formatKeys": serde_json::from_str::<serde_json::Value>(&ssf2_converter::mappings::strip_jsonc(include_str!("../fraytools_format.jsonc"))).unwrap_or_default(),
        "contentNames": crate::native_project::content_names(dir),
        "frameClasses": crate::native_project::frame_scripts(dir).iter().map(|s| json!({ "entity": s.entity, "anim": s.anim, "class": s.class })).collect::<Vec<_>>(),
        "projectFile": fraytools.file_name().and_then(|n| n.to_str()), "projectText": std::fs::read_to_string(fraytools).ok(), "manifestText": std::fs::read_to_string(lib.join("manifest.json")).ok(), "peptideText": crate::native_project::notes_text(dir),
        "check": check, "entries": entries, "moves": moves, "images": images, "imageStamps": stamps, "imageEntity": image_entity, "run": run, "problems": problems,
    });
    out["resourceId"] = scripts_of["resource"].clone();
    out["defaultsText"] = json!(defaults_text);
    out["defaultsCan"] = json!(lister_text.as_deref().is_some_and(save::defaults_can));
    out["looks"] = json!(looks_text);
    out["looksRead"] = json!(settings_code.contains("exports.trailLooks"));
    // (the settings it takes from a look by name: any other is one the look's recipe carries)
    let read_of = |what: &str| settings_code.split(what).skip(1).map(|r| r.chars().take_while(|c| c.is_alphanumeric()).collect::<String>()).collect::<std::collections::BTreeSet<_>>();
    out["defaultReads"] = json!(read_of("all."));
    out["lookReads"] = json!(read_of("look."));
    out["recipeReads"] = json!(read_of("mode."));
    out["settings"] = Value::Object(known);
    out["fighterEntity"] = json!(crate::native_project::fighter_entity(dir));
    // (the entities of an SSF2 package a new animation can go in. null where that takes reading the package again: the library says then)
    out["takesAnimations"] = json!(crate::native_project::takes_animations(dir));
    // (what the wizard for a new look offers: only a kit that reads them has them)
    out["textures"] = if fallbacks_has_texture { crate::trail_textures::shown(dir) } else { Value::Null };
    out["stamps"] = Value::Object(marks);
    Ok(out.to_string())
}

/// how many frames each clip of a project's source package has, by its name
fn clip_frames(dir: &Path) -> serde_json::Map<String, Value> {
    if crate::native_project::native_of(dir) != crate::native_project::Native::Ssf2 { return Default::default(); }
    crate::native_project::package_clips(dir).unwrap_or_default().into_iter().map(|c| (c.name, json!(c.frames))).collect()
}

/// the clips nested in the one brought in as `folder`, one level below the placements `sub` leads to, as the page lists them.
pub fn clip_nested(fraytools: &Path, folder: &str, sub: &[(u16, u16)]) -> Result<String, String> {
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    let def = crate::native_project::clip_defs(dir).remove(folder).ok_or("that folder is not a clip brought in from the package")?;
    let (frames, list) = crate::native_project::package_nested(dir, &def, sub).map_err(|e| e.to_string())?;
    Ok(json!({ "folder": folder, "sub": sub, "def": def, "frames": frames, "nested": list }).to_string())
}

/// the movie clips of a project's source package not yet brought into its library: each one's name, the folder it would come
/// in as, and its frame count. none for a project that has no package of its own
fn package_clips(dir: &Path) -> Vec<Value> {
    if crate::native_project::native_of(dir) != crate::native_project::Native::Ssf2 { return Vec::new(); }
    let clips = crate::native_project::package_clips(dir).unwrap_or_default();
    let defs = crate::native_project::clip_defs(dir);
    clips.iter().filter_map(|c| {
        let path = crate::native_project::clip_home(&defs, &c.name);
        (!dir.join(&path).exists()).then(|| json!({ "name": c.name, "path": path, "frames": c.frames }))
    }).collect()
}

/// every file under `dir` with that extension, sorted so a read is the same every time. hidden files and folders
/// (a name starting with a dot) are not the project's.
pub(crate) fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    // (the folder's own listing says what each thing in it is: only a link has to be asked about)
    let mut paths: Vec<(PathBuf, bool)> = rd.filter_map(|e| e.ok()).filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| { let p = e.path(); let folder = e.file_type().is_ok_and(|t| if t.is_symlink() { p.is_dir() } else { t.is_dir() }); (p, folder) }).collect();
    paths.sort();
    for (p, folder) in paths {
        if folder { walk(&p, ext, out); } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case(ext)) { out.push(p); }
    }
}

/// a path by its name from `base`, with forward slashes.
pub(crate) fn rel_of(base: &Path, p: &Path) -> String { p.strip_prefix(base).unwrap_or(p).display().to_string().replace('\\', "/") }

/// every entity of the library, wherever in it the file is kept, with the key the page, the saves and the library's
/// changes all name it by: its file's name less `.entity`, or, where two files share that name, its path from the
/// library less `.entity` (`characters/Main`, `effects/Main`). sorted by path.
pub(crate) fn library_entities(lib: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    walk(lib, "entity", &mut files);
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut count: HashMap<String, usize> = HashMap::new();
    for p in &files { *count.entry(stem(p)).or_default() += 1; }
    files.into_iter().map(|p| {
        let s = stem(&p);
        let key = if count.get(&s).copied().unwrap_or(0) > 1 { rel_of(lib, &p).trim_end_matches(".entity").to_string() } else { s };
        (key, p)
    }).collect()
}

/// an entity as last read: the stamp of its file then (and of what says its boxes, `own_boxes_stamp`), and what it held with its mark, or why it did not read
type EntitySeen = HashMap<PathBuf, ((std::time::SystemTime, u64, Option<(std::time::SystemTime, u64)>), Result<(Arc<Value>, String), String>)>;
static ENTITIES: std::sync::Mutex<Option<EntitySeen>> = std::sync::Mutex::new(None);

/// every entity of `library_entities`, in its order, with what it holds. only the ones changed since are read again, and only one
/// project's are kept (a second read of a project while the first is going waits for it, and has its work)
pub(crate) fn entities_read(lib: &Path) -> Vec<(String, PathBuf, Result<(Arc<Value>, String), String>)> {
    let mut held = ENTITIES.lock().unwrap_or_else(|e| e.into_inner());
    let was = held.take().unwrap_or_default();
    let files = library_entities(lib);
    // (its boxes only SSF2 has said on each layer, read once and only for an entity read again)
    let dir = lib.parent().unwrap_or(lib);
    let own_at = crate::native_project::own_boxes_stamp(dir);
    let own = std::sync::OnceLock::new();
    let now: Vec<_> = files.par_iter().map(|(_, path)| {
        let stamp = std::fs::metadata(path).map(|m| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), own_at)).unwrap_or((std::time::UNIX_EPOCH, 0, own_at));
        if let Some(e) = was.get(path).filter(|e| e.0 == stamp && e.1.is_ok()) { return e.clone(); }
        (stamp, std::fs::read_to_string(path).map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map(|mut v| {
                say_own(&mut v["layers"], own.get_or_init(|| crate::native_project::own_boxes(dir)).as_ref());
                (Arc::new(v), staged::hash(t.as_bytes()))
            }).map_err(|e| e.to_string())))
    }).collect();
    *held = Some(files.iter().map(|(_, p)| p.clone()).zip(now.iter().cloned()).collect());
    files.into_iter().zip(now).map(|((key, path), (_, read))| (key, path, read)).collect()
}

/// the entity file the key names (as `library_entities` keys it).
pub(crate) fn find_entity(lib: &Path, key: &str) -> Option<PathBuf> {
    library_entities(lib).into_iter().find(|(k, _)| k == key).map(|(_, p)| p)
}

/// what each picture `.meta` of the library said when last read: its stamp (when it changed, its size) and its guid or
/// why it did not read. a reload reads again only the ones that changed since
type MetaSeen = HashMap<PathBuf, ((std::time::SystemTime, u64), Result<Option<String>, String>)>;
static META_SEEN: std::sync::Mutex<Option<MetaSeen>> = std::sync::Mutex::new(None);

const PICTURE_EXTS: [&str; 3] = ["png", "jpg", "jpeg"];

/// every picture of the library by the guid its `.meta` gives it, wherever it is kept, and the picture metas that did
/// not read (each with why).
pub(crate) fn picture_index(lib: &Path) -> (HashMap<String, PathBuf>, Vec<(PathBuf, String)>) {
    let mut metas = Vec::new();
    walk(lib, "meta", &mut metas);
    let mut seen = META_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_with(HashMap::new);
    let (mut index, mut bad) = (HashMap::new(), Vec::new());
    metas.retain(|m| m.with_extension("").extension().and_then(|x| x.to_str()).is_some_and(|x| PICTURE_EXTS.contains(&x.to_lowercase().as_str())));
    let known = &*seen;
    let fresh: Vec<_> = metas.par_iter().filter_map(|meta| {
        let m = std::fs::metadata(meta).ok()?;
        let stamp = (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len());
        if known.get(meta).is_some_and(|(s, _)| *s == stamp) { return None; }
        let read = std::fs::read_to_string(meta).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
            .map(|v| v["guid"].as_str().map(str::to_string));
        Some((meta.clone(), (stamp, read)))
    }).collect();
    seen.extend(fresh);
    for meta in metas {
        let picture = meta.with_extension("");
        if !seen.contains_key(&meta) { continue; }
        match &seen[&meta].1 {
            Ok(Some(guid)) => { index.entry(guid.clone()).or_insert(picture); }
            Ok(None) => bad.push((meta.clone(), "it has no guid, so nothing can show the picture".to_string())),
            Err(e) => bad.push((meta.clone(), e.clone())),
        }
    }
    (index, bad)
}

/// a picture's stamp: when it last changed and how big it is. the page keeps a picture it was sent while the stamp holds
fn picture_stamp(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Some(format!("{t}-{}", m.len()))
}

/// the pictures `used` names, as data URLs (`images`) unless the page already has them as they are (`have`), and every
/// one's stamp (`stamps`).
fn pictures_json(index: &HashMap<String, PathBuf>, used: &[&str], have: &HashMap<String, String>, images: &mut serde_json::Map<String, Value>, stamps: &mut serde_json::Map<String, Value>) {
    use base64::Engine;
    for guid in used {
        let Some(path) = index.get(*guid) else { continue };
        let Some(stamp) = picture_stamp(path) else { continue };
        if have.get(*guid) != Some(&stamp) {
            let Ok(bytes) = std::fs::read(path) else { continue };
            let kind = if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")) { "png" } else { "jpeg" };
            images.insert(guid.to_string(), json!(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))));
        }
        stamps.insert(guid.to_string(), json!(stamp));
    }
}

/// one animation of one entity, read alone: what opening an animation not read yet asks for, so browsing a project's
/// animations reads one entity file and that animation's pictures each time, not the whole project. `key` is
/// `Entity::animation` with the entity's key; `have` as `view_have` takes it.
pub fn anim_json(fraytools: &Path, key: &str, have: &HashMap<String, String>) -> Result<String, String> {
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    let lib = dir.join("library");
    let (stem, anim) = key.split_once("::").ok_or_else(|| format!("{key} does not name an entity's animation"))?;
    let (_, path, read) = entities_read(&lib).into_iter().find(|(k, _, _)| k == stem).ok_or_else(|| format!("there's no entity called {stem} in this project"))?;
    let (entity, _) = read.map_err(|e| format!("{}: {e}", rel_of(dir, &path)))?;
    let (data, images, _) = one_animation(stem, &entity, anim).ok_or_else(|| format!("{stem} has no animation called {anim}"))?;
    let (index, _) = picture_index(&lib);
    let (mut urls, mut stamps) = (serde_json::Map::new(), serde_json::Map::new());
    let used: Vec<&str> = images.iter().map(String::as_str).collect();
    pictures_json(&index, &used, have, &mut urls, &mut stamps);
    let owners: serde_json::Map<String, Value> = images.iter().map(|g| (g.clone(), json!(stem))).collect();
    Ok(json!({ "key": key, "move": data, "images": urls, "imageStamps": stamps, "imageEntity": owners }).to_string())
}

/// one animation of an entity as the page draws it, with the pictures it shows and the costume the entity wears.
fn one_animation(key: &str, entity: &Value, anim: &str) -> Option<(Value, Vec<String>, Option<(String, String)>)> {
    let a = entity["animations"].as_array()?.iter().find(|a| a["name"].as_str() == Some(anim))?;
    let (mut data, images) = animation_data(entity, a)?;
    data["entity"] = json!(key);
    data["entityId"] = entity["id"].clone();
    data["name"] = json!(anim);
    let costume = entity["paletteMap"]["paletteCollection"].as_str().zip(entity["paletteMap"]["paletteMap"].as_str()).map(|(c, m)| (c.to_string(), m.to_string()));
    Some((data, images, costume))
}

/// a script with its `//` and `/* */` comments blanked, strings left alone.
pub(crate) fn strip_comments(text: &str) -> String {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '"' || c == '\'' {
            out.push(c); i += 1;
            while i < b.len() {
                out.push(b[i]);
                if b[i] == '\\' && i + 1 < b.len() { out.push(b[i + 1]); i += 2; continue; }
                if b[i] == c { i += 1; break; }
                i += 1;
            }
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' { i += 1; }
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            // (its line ends are kept, so that a line is the same line without it)
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') { if b[i] == '\n' { out.push('\n'); } i += 1; }
            i += 2;
        } else { out.push(c); i += 1; }
    }
    out
}

/// the text from an opening bracket at `open` to its match, both included.
fn bracketed(code: &str, open: usize) -> Option<&str> {
    let bytes = code.as_bytes();
    let (mut depth, mut i, mut quote) = (0i32, open, 0u8);
    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            if c == b'\\' { i += 1; } else if c == quote { quote = 0; }
        } else if c == b'"' || c == b'\'' { quote = c; }
        else if c == b'{' || c == b'[' || c == b'(' { depth += 1; }
        else if c == b'}' || c == b']' || c == b')' {
            depth -= 1;
            if depth == 0 { return Some(&code[open..=i]); }
        }
        i += 1;
    }
    None
}

/// the bracketed value assigned to `name` (`name = [` or `name = {`), if the code assigns one.
fn assigned(code: &str, name: &str, open: char) -> Option<String> {
    let mut from = 0;
    while let Some(at) = code[from..].find(name) {
        let after = from + at + name.len();
        let rest = code[after..].trim_start();
        if let Some(value) = rest.strip_prefix('=') {
            let value = value.trim_start();
            if value.starts_with(open) {
                let start = code.len() - value.len();
                return bracketed(code, start).map(|s| s.to_string());
            }
        }
        from = after;
    }
    None
}

/// the entries of the list assigned to `name`, each as its own `{ ... }` text.
pub(crate) fn list_after(code: &str, name: &str) -> Option<Vec<String>> {
    let list = assigned(code, name, '[')?;
    Some(split_top(&list[1..list.len() - 1]).into_iter().filter(|p| p.starts_with('{')).collect())
}

pub(crate) fn object_after(code: &str, name: &str) -> Option<String> { assigned(code, name, '{') }

/// the pieces of `text` between its top-level commas, trimmed, empty ones dropped.
fn split_top(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let (mut depth, mut quote, mut start, mut out) = (0i32, 0u8, 0usize, Vec::new());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            if c == b'\\' { i += 1; } else if c == quote { quote = 0; }
        } else if c == b'"' || c == b'\'' { quote = c; }
        else if c == b'{' || c == b'[' || c == b'(' { depth += 1; }
        else if c == b'}' || c == b']' || c == b')' { depth -= 1; }
        else if c == b',' && depth == 0 { out.push(text[start..i].trim().to_string()); start = i + 1; }
        i += 1;
    }
    out.push(text[start.min(text.len())..].trim().to_string());
    out.into_iter().filter(|p| !p.is_empty()).collect()
}

/// an object literal's `key: value` pairs, in the order written.
pub(crate) fn fields(object: &str) -> Vec<(String, String)> {
    let t = object.trim();
    let inner = t.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(t);
    split_top(inner).into_iter().filter_map(|pair| {
        let colon = pair.find(':')?;
        let key = pair[..colon].trim().trim_matches(['"', '\'']);
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') { return None; }
        let value = pair[colon + 1..].split_whitespace().collect::<Vec<_>>().join(" ");
        Some((key.to_string(), value))
    }).collect()
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    let Some(inner) = ['"', '\''].iter().find_map(|q| v.strip_prefix(*q)?.strip_suffix(*q)) else { return v.to_string() };
    let (mut out, mut raw) = (String::new(), false);
    for c in inner.chars() { if c == '\\' && !raw { raw = true } else { out.push(c); raw = false } }
    out
}

/// what a look can set beside its mode and the settings: its parts' colours, each by itself
const LOOK_COLORS: [&str; 4] = ["innerColor", "rimColor", "glowColor", "tailColor"];

/// where the scripts of the project's fighter are: the folder its content's own script is in
pub(crate) fn fighter_folder(lib: &Path) -> Option<PathBuf> {
    let manifest = crate::library_manifest::Manifest::load(lib)?;
    let own: Vec<&str> = manifest.content().iter().filter(|c| c["type"] == "character").filter_map(|c| c["scriptId"].as_str()).collect();
    let mut metas = Vec::new();
    walk(lib, "meta", &mut metas);
    metas.iter().find(|m| std::fs::read_to_string(m).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v["id"].as_str().is_some_and(|i| own.contains(&i))))?.parent().map(Path::to_path_buf)
}

/// each mode the settings script defines, with the object it returns: `case "NAME": return { ... }`.
fn parse_modes(code: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(start) = code.find("function modeChanges(") else { return out };
    let Some(body_open) = code[start..].find('{').map(|i| start + i) else { return out };
    let Some(body) = bracketed(code, body_open) else { return out };
    let mut from = 0;
    while let Some(at) = body[from..].find("case ") {
        let rest = &body[from + at + 5..];
        from += at + 5;
        let name_end = rest.find(':').unwrap_or(0);
        let name = unquote(&rest[..name_end]);
        let after = rest[name_end..].trim_start_matches(':').trim_start();
        let Some(value) = after.strip_prefix("return") else { continue };
        let value = value.trim_start();
        if !value.starts_with('{') { continue; }
        let open = body.len() - value.len();
        if let Some(object) = bracketed(body, open) {
            out.insert(name, object.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    out
}

/// the settings a move is meant to set, as the settings script declares them: `setting("name", asked.name, all.name,
/// mode.name, <starts as>, <least>, <most>)`. a script that declares none has only the older `pick(asked...)` lines, read
/// below.
fn parse_settings(code: &str) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for line in code.lines() {
        let Some((key, rest)) = line.trim_start().split_once(':') else { continue };
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') { continue; }
        let rest = rest.trim_start();
        let (whole, call) = rest.strip_prefix("Math.round(").map_or((false, rest), |r| (true, r));
        if !call.starts_with("setting(") { continue; }
        let Some(args) = bracketed(call, "setting".len()).map(|c| split_top(&c[1..c.len() - 1])) else { continue };
        if args.len() < 7 || unquote(&args[0]) != key { continue; }
        out.insert(key.to_string(), json!({ "at": out.len(), "start": args[4], "least": args[5].parse::<f64>().ok(), "most": hex_or_number(&args[6]), "color": args[6] == "0xFFFFFF",
            "whole": whole }));
    }
    out
}
/// what a settings script has: the settings a move is meant to set, each mode's row, everything an entry may name, and
/// what it reads from `trailDefaults`
pub(crate) struct TrailKit { pub settings: serde_json::Map<String, Value>, pub modes: BTreeMap<String, Vec<(String, String)>>, pub names: HashSet<String>, pub defaults: HashSet<String> }
impl TrailKit {
    pub fn read(text: &str) -> Self {
        let code = strip_comments(text);
        TrailKit { settings: parse_settings(&code), modes: parse_modes(&code).into_iter().map(|(k, row)| (k, fields(&row))).collect(),
            names: parse_fallbacks(&code).into_keys().chain(["move", "mode", "frontBox", "backBox", "frames"].map(String::from)).collect(),
            defaults: code.split("all.").skip(1).map(|r| r.chars().take_while(|c| c.is_alphanumeric()).collect()).collect() }
    }
}
pub(crate) fn hex_or_number(t: &str) -> Option<f64> { t.strip_prefix("0x").map_or_else(|| t.parse().ok(), |h| i64::from_str_radix(h, 16).ok().map(|n| n as f64)) }

/// each setting's fallback, as the settings script writes it: what `setting` starts it as, or the last argument of
/// `pick(asked.<setting>, mode.<setting>, <fallback>)`.
fn parse_fallbacks(code: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = parse_settings(code).iter().filter_map(|(k, s)| Some((k.clone(), s["start"].as_str()?.to_string()))).collect();
    let mut from = 0;
    while let Some(at) = code[from..].find("pick(asked.") {
        let open = from + at + 4;
        from = open + 1;
        let Some(call) = bracketed(code, open) else { continue };
        let args = split_top(&call[1..call.len() - 1]);
        let (Some(first), Some(last)) = (args.first(), args.last()) else { continue };
        if args.len() < 3 { continue; }
        let key = first.trim_start_matches("asked.").to_string();
        out.entry(key).or_insert_with(|| last.clone());
    }
    out
}

/// the note beside each setting in the settings script: the comment on the line that reads
/// the setting (`name: pick(asked.name, ...),   // what it is for`, or `name: asked.name,` for one
/// each move must give itself), or on the lines under it.
fn setting_notes(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        let Some((key, rest)) = t.split_once(':') else { continue };
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') || !["pick(asked.", "asked.", "setting(", "Math.round("].iter().any(|s| rest.trim_start().starts_with(s)) { continue; }
        let mut note = rest.split_once("//").map(|(_, n)| n.trim().to_string()).unwrap_or_default();
        if note.is_empty() {
            let under: Vec<&str> = lines[i + 1..].iter().map(|l| l.trim()).take_while(|l| l.starts_with("//")).map(|l| l.trim_start_matches('/').trim()).collect();
            note = under.join(" ");
        }
        if !note.is_empty() { out.entry(key.to_string()).or_insert(note); }
    }
    out
}

/// a box type as either file writes it (`CollisionBoxType.CUSTOMB`, `CUSTOM_BOX_B`), reduced to
/// the letters they share.
/// one file of the project's library for the editor to show: a script or other text as its
/// text, a picture or a sound as a data URL. only ever a file inside the library.
pub fn file_json(fraytools: &Path, rel: &str) -> Result<String, String> {
    use base64::Engine;
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    let lib = std::fs::canonicalize(dir.join("library")).map_err(|e| e.to_string())?;
    let path = std::fs::canonicalize(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
    if !path.starts_with(&lib) { return Err(format!("{rel} isn't in this project's library")); }
    let bytes = std::fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let media = match ext.as_str() { "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "wav" => Some("audio/wav"), "ogg" => Some("audio/ogg"), "mp3" => Some("audio/mpeg"), _ => None };
    let meta: Value = std::fs::read_to_string(format!("{}.meta", path.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut out = json!({ "path": rel, "size": bytes.len(), "id": meta["id"], "guid": meta["guid"], "stamp": staged::hash(&bytes) });
    // a sound also comes with what the page draws and plays it from: its shape, its length, and (for a kind the page
    // may not play itself) the same sound as plain PCM
    if media.is_some_and(|m| m.starts_with("audio/")) {
        if let Ok(pcm) = ssf2_converter::sound_extractor::decode_file(&path) { sound_json(&pcm, ext == "ogg", &mut out); }
    }
    match media {
        Some(kind) => out["url"] = json!(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes))),
        // (an entity is megabytes of structure: it is opened as its animations, not read as text)
        None if ext == "entity" => out["text"] = Value::Null,
        // (with plain line endings, as the page's own text has: a save puts the file's own back)
        None => out["text"] = json!(String::from_utf8_lossy(&bytes).replace("\r\n", "\n")),
    }
    Ok(out.to_string())
}

/// how many columns a sound's shape is given in at least (about a screen's width), and at most: one a game frame between,
/// so the timeline, which counts a sound in frames, has a column for each of them
const SOUND_PEAKS: usize = 1600;
const SOUND_PEAKS_MAX: usize = 60_000;
/// past this, a sound's plain copy is not sent (the page plays the file as it is): a long piece of music as PCM is tens of megabytes
const SOUND_PLAIN_MAX: usize = 48 << 20;

/// a decoded sound's length, rate, channels and shape (the loudest and quietest sample in each of `SOUND_PEAKS` columns,
/// the channels mixed), and with `plain` the sound as a WAV the page can play whatever it can decode.
fn sound_json(pcm: &ssf2_converter::sound_extractor::Pcm, plain: bool, out: &mut Value) {
    use base64::Engine;
    let ch = pcm.channels.max(1) as usize;
    let frames = pcm.samples.len() / ch;
    let mono = |f: usize| -> f32 { (0..ch).map(|c| pcm.samples[f * ch + c] as f32).sum::<f32>() / (ch as f32 * 32768.0) };
    let game_frames = (frames as f64 / pcm.sample_rate.max(1) as f64 * 60.0).ceil() as usize;
    let cols = game_frames.clamp(SOUND_PEAKS, SOUND_PEAKS_MAX).min(frames.max(1));
    let mut peaks = Vec::with_capacity(cols * 2);
    for i in 0..cols {
        let (a, b) = (i * frames / cols, ((i + 1) * frames / cols).max(i * frames / cols + 1).min(frames));
        let (mut lo, mut hi) = (0f32, 0f32);
        for f in a..b { let v = mono(f); lo = lo.min(v); hi = hi.max(v); }
        peaks.push((lo * 1000.0).round() / 1000.0);
        peaks.push((hi * 1000.0).round() / 1000.0);
    }
    out["sound"] = json!({ "seconds": frames as f64 / pcm.sample_rate.max(1) as f64, "rate": pcm.sample_rate, "channels": pcm.channels, "peaks": peaks });
    if plain && pcm.samples.len() * 2 <= SOUND_PLAIN_MAX {
        // (a 16-bit PCM WAV: the 44-byte header, then the samples as they are)
        let data = pcm.samples.len() * 2;
        let mut w = Vec::with_capacity(44 + data);
        let (rate, chans) = (pcm.sample_rate, pcm.channels.max(1));
        w.extend_from_slice(b"RIFF"); w.extend_from_slice(&((36 + data) as u32).to_le_bytes()); w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes()); w.extend_from_slice(&chans.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes()); w.extend_from_slice(&(rate * chans as u32 * 2).to_le_bytes());
        w.extend_from_slice(&(chans * 2).to_le_bytes()); w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data"); w.extend_from_slice(&(data as u32).to_le_bytes());
        for s in &pcm.samples { w.extend_from_slice(&s.to_le_bytes()); }
        out["play"] = json!(format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(&w)));
    }
}

/// the project's scripts, and of them the settings script (the one that defines the modes) and
/// the one that lists the trails, each with its code less its comments.
pub(crate) type Found = Option<(PathBuf, String)>;
pub(crate) fn trail_scripts(lib: &Path) -> (Vec<PathBuf>, Found, Found) {
    let mut scripts = Vec::new();
    walk(lib, "hx", &mut scripts);
    let (mut controller, mut lister): (Found, Found) = (None, None);
    for path in &scripts {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let code = strip_comments(&text);
        if code.contains("function modeChanges(") {
            controller.get_or_insert((path.clone(), code));
        } else if code.contains("exports.trails") && list_after(&code, "exports.trails").is_some() {
            lister.get_or_insert((path.clone(), code));
        }
    }
    (scripts, controller, lister)
}


/// a guid of its own for a new file.
pub(crate) fn fresh_guid(seed: &str) -> String {
    use sha2::Digest;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let h: String = sha2::Sha256::digest(format!("{seed}|{now}|{}", std::process::id())).iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
}

/// a path of the project's, by its name from the project's folder: inside `library`, nowhere else.
pub(super) fn library_path(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim_matches('/');
    if rel.split('/').any(|p| p.is_empty() || p == "." || p == ".." || p.contains('\\')) || !(rel == "library" || rel.starts_with("library/")) {
        return Err(format!("{rel} is not a place in this project's library"));
    }
    Ok(dir.join(rel))
}

pub(super) fn every_file(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { every_file(&p, out); } else { out.push(p); } }
}

/// the `.meta` a new file at `path` gets: one of a file of the same kind (its own folder's first, then
/// any in the library), with a guid of its own and the id given.

fn box_key(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_uppercase().replace("BOX", "").replace('_', "")
}

/// a listed move as the entity holds it: per frame, the pictures shown and every collision
/// box, by box type. also the asset ids of the pictures it shows.
pub(crate) fn move_data(entities: &[(String, Arc<Value>)], name: &str) -> Option<(Value, Vec<String>, Option<(String, String)>)> {
    // the entity whose animation of this name places custom boxes, else the first with the name
    let has = |e: &Value| e["animations"].as_array().is_some_and(|a| a.iter().any(|x| x["name"].as_str() == Some(name)));
    // (of two alike, as a copy is, the fighter's, else the first)
    let fighter = |e: &Value| e["pluginMetadata"].as_object().is_some_and(|m| m.values().any(|v| v["objectType"] == "CHARACTER"));
    let (key, entity) = entities.iter().rev().filter(|(_, e)| has(e))
        .max_by_key(|(_, e)| (custom_boxes(e, name), fighter(e)))?;
    one_animation(key, entity, name)
}

/// one animation of an entity. per frame: the pictures shown (`frames`, indexing `syms`), each
/// collision box's corners (`boxes`) and the box as the entity states it (`raw`), by box type,
/// and the top of its hurt boxes (`hurtTop`).
fn animation_data(entity: &Value, anim: &Value) -> Option<(Value, Vec<String>)> {
    let by_id = |key: &str| -> HashMap<&str, &Value> {
        entity[key].as_array().map(|a| a.iter().filter_map(|v| v["$id"].as_str().map(|id| (id, v))).collect()).unwrap_or_default()
    };
    let (layers, keyframes, symbols) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
    // (an animation of more frames than any could play is a broken file, and would take all the memory there is)
    let long = |l: &str| layers.get(l).into_iter().flat_map(|l| l["keyframes"].as_array().into_iter().flatten()).filter_map(|k| keyframes.get(k.as_str()?)?["length"].as_u64()).fold(0u64, u64::saturating_add);
    if anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).fold(0u64, |all, l| all.saturating_add(long(l))) > 2_000_000 { return None; }
    let mut syms: Vec<Value> = Vec::new();
    let mut frames: Vec<Vec<usize>> = Vec::new();
    // (and the layer each picture of a frame is on, for the masks)
    let mut lays: Vec<Vec<Value>> = Vec::new();
    let mut boxes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut raw: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut images: Vec<String> = Vec::new();
    // the top of each frame's hurt boxes: where the game puts the fighter's head on that frame
    let mut hurt_top: Vec<Option<f64>> = Vec::new();
    let mut total = 0usize;
    // every layer as the file has it, in the file's order: its keyframes (where each starts, how
    // long it holds, the symbol it shows, a label's name, a frame script's code) for the timeline
    let mut all_layers: Vec<Value> = Vec::new();
    // (the symbols this animation shows that other keyframes of the entity show too, and how many
    // keyframes show each: an edit to one keyframe's is made to a copy of its own)
    let mut uses: HashMap<&str, u64> = HashMap::new();
    for k in entity["keyframes"].as_array().into_iter().flatten() { if let Some(s) = k["symbol"].as_str() { *uses.entry(s).or_default() += 1; } }
    let mut shared: BTreeMap<String, u64> = BTreeMap::new();
    for lid in anim["layers"].as_array()? {
        let Some(layer) = lid.as_str().and_then(|id| layers.get(id)) else { continue };
        let mut start = 0u64;
        let frames_of: Vec<Value> = layer["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str().and_then(|id| keyframes.get(id))).map(|kf| {
            let length = kf["length"].as_u64().unwrap_or(1);
            let symbol = kf["symbol"].as_str().and_then(|id| symbols.get(id)).map(|s| (*s).clone()).unwrap_or(Value::Null);
            if let Some(n) = kf["symbol"].as_str().and_then(|id| uses.get(id)).filter(|n| **n > 1) { shared.insert(kf["symbol"].as_str().unwrap_or("").to_string(), *n); }
            let one = json!({ "id": kf["$id"], "start": start, "length": length, "symbol": symbol, "name": kf["name"], "code": kf["code"], "tweened": kf["tweened"], "tweenType": kf["tweenType"], "pluginMetadata": kf["pluginMetadata"] });
            start += length;
            one
        }).collect();
        let meta = layer["pluginMetadata"].as_object().and_then(|m| m.values().next());
        let kind = layer_kind(layer).or_else(|| meta.and_then(|m| ["containerType", "lineSegmentType"].iter().find_map(|k| m[*k].as_str())));
        all_layers.push(json!({ "id": layer["$id"], "name": layer["name"], "type": layer["type"], "hidden": layer["hidden"].as_bool().unwrap_or(false),
            "locked": layer["locked"].as_bool().unwrap_or(false), "kind": kind, "index": meta.and_then(|m| m["index"].as_u64()), "keyframes": frames_of,
            "language": layer["language"].as_str().filter(|l| !l.is_empty()), "pluginMetadata": layer["pluginMetadata"] }));
        let kind = layer["type"].as_str().unwrap_or("");
        let box_type = layer_kind(layer).filter(|_| kind == "COLLISION_BOX");
        let mut at = 0usize;
        let kfs: Vec<&Value> = layer["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str().and_then(|id| keyframes.get(id)).copied()).collect();
        for (n, kf) in kfs.iter().enumerate() {
            let length = kf["length"].as_u64().unwrap_or(1) as usize;
            let sym = kf["symbol"].as_str().and_then(|id| symbols.get(id)).copied();
            // a tweened keyframe moves its symbol toward the one the next keyframe shows (the
            // layer's first, after its last), a step at a time, as the packer writes it
            let toward = (kf["tweened"].as_bool() == Some(true) && length > 1 && fra_pack::tweens(kind))
                .then(|| kfs.get(n + 1).or(kfs.first()).and_then(|k| k["symbol"].as_str()).and_then(|id| symbols.get(id)).copied()).flatten();
            let step = fra_pack::tween_step(kf) as usize;
            let num = |s: &Value, k: &str, d: f64| s[k].as_f64().unwrap_or(d);
            if let Some(first) = sym {
                let mut held: Option<usize> = None;
                for i in 0..length {
                    let moved = toward.filter(|_| i >= step).map(|to| fra_pack::tween_frame(first, to, kind, kf["tweenType"].as_str().unwrap_or("LINEAR"), i as u64, length as u64, step as u64));
                    let s = moved.as_ref().unwrap_or(first);
                    let f = at + i;
                    if kind == "IMAGE" && layer["hidden"].as_bool() != Some(true) {
                        let Some(guid) = s["imageAsset"].as_str() else { break };
                        if !images.iter().any(|g| g == guid) { images.push(guid.to_string()); }
                        if held.is_none() || (moved.is_some() && i % step == 0) {
                            syms.push(json!({ "img": guid, "x": num(s, "x", 0.0), "y": num(s, "y", 0.0), "sx": num(s, "scaleX", 1.0),
                                "sy": num(s, "scaleY", 1.0), "rot": num(s, "rotation", 0.0), "alpha": num(s, "alpha", 1.0) }));
                            held = Some(syms.len() - 1);
                        }
                        if frames.len() <= f { frames.resize(f + 1, Vec::new()); lays.resize(f + 1, Vec::new()); }
                        frames[f].push(held.unwrap());
                        lays[f].push(layer["$id"].clone());
                    } else if kind == "COLLISION_BOX" {
                        let Some(t) = box_type else { break };
                        let corners = box_corners(s);
                        let list = boxes.entry(box_key(t)).or_default();
                        if list.len() <= f { list.resize(f + 1, Value::Null); }
                        list[f] = corners.clone();
                        if t == "HURT_BOX" {
                            let top = corners.as_array().into_iter().flatten().filter_map(|c| c[1].as_f64()).fold(f64::INFINITY, f64::min);
                            if hurt_top.len() <= f { hurt_top.resize(f + 1, None); }
                            hurt_top[f] = Some(hurt_top[f].map_or(top, |was| was.min(top)));
                        }
                        // (the game reads a box only from a layer named for its kind, so the stand-in fighter does too)
                        if !game_reads(t, layer["name"].as_str().unwrap_or("")) { continue; }
                        let list = raw.entry(box_key(t)).or_default();
                        if list.len() <= f { list.resize(f + 1, Value::Null); }
                        list[f] = json!({ "x": num(s, "x", 0.0), "y": num(s, "y", 0.0), "width": num(s, "scaleX", 0.0), "height": num(s, "scaleY", 0.0),
                            "pivotX": num(s, "pivotX", 0.0), "pivotY": num(s, "pivotY", 0.0), "rotation": num(s, "rotation", 0.0) });
                    } else { break }
                }
            }
            at += length;
        }
        total = total.max(at);
    }
    frames.resize(total, Vec::new());
    lays.resize(total, Vec::new());
    hurt_top.resize(total, None);
    for list in boxes.values_mut().chain(raw.values_mut()) { list.resize(total, Value::Null); }
    Some((json!({ "total": total, "syms": syms, "frames": frames, "lays": lays, "boxes": boxes, "raw": raw, "hurtTop": hurt_top, "layers": all_layers, "symbolUses": shared }), images))
}

/// the entity a thing the manifest declares is drawn from, by id: the one its stats name as their sprite, else the one of its own id
pub(crate) fn content_sprite(project: &Path, id: &str) -> Option<String> {
    let lib = project.join("library");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(lib.join("manifest.json")).ok()?).ok()?;
    let c = manifest["content"].as_array()?.iter().find(|c| c["id"].as_str() == Some(id))?;
    let stats = c["objectStatsId"].as_str().and_then(|s| content_scripts(&lib, project)["ids"][s].as_str().map(|p| project.join(p)));
    Some(stats.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| sprite_named(&t)).unwrap_or_else(|| id.to_string()))
}

/// what the page needs to run the project's own trail scripts instead of guessing what they
/// draw: every scripted object the manifest declares (by content id, as written), which of
/// them the settings script is, the pictures of each entity those scripts name, and the
/// numbers in the stats script of the fighter whose script lists the trails.
/// what the manifest says of the project's scripts. `scripts`: which script each thing it declares
/// is run by, content id -> the script's path from the project's folder (an error the game reports
/// names the content it happened in). `roles`: what each script is to its content, path ->
/// `{ type, role }`, the role being the manifest's own key for it without its "Id" (script,
/// objectStats, animationStats, hitboxStats ...), which says what the fields of a stats script are.
pub(crate) fn content_scripts(lib: &Path, project: &Path) -> Value {
    let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut by_id: BTreeMap<String, String> = BTreeMap::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().is_some_and(|x| x == "hx" || x == "as") { out.push(p); } }
    }
    let mut scripts = Vec::new();
    walk(lib, &mut scripts);
    for path in scripts {
        if let Some(id) = read(&PathBuf::from(format!("{}.meta", path.display()))).and_then(|m| m["id"].as_str().map(str::to_string)) {
            by_id.insert(id, path.strip_prefix(project).unwrap_or(&path).display().to_string().replace('\\', "/"));
        }
    }
    let manifest = read(&lib.join("manifest.json")).unwrap_or(Value::Null);
    let (mut out, mut roles, mut hits, mut anim_stats) = (serde_json::Map::new(), serde_json::Map::new(), serde_json::Map::new(), serde_json::Map::new());
    for c in manifest["content"].as_array().into_iter().flatten() {
        // whose animations a hitbox or animation stats script is for: the entity its content's stats name as their sprite, else the one of its own id
        let (hit, anim) = (c["hitboxStatsId"].as_str().and_then(|s| by_id.get(s)), c["animationStatsId"].as_str().and_then(|s| by_id.get(s)));
        if hit.is_some() || anim.is_some() {
            let named = c["objectStatsId"].as_str().and_then(|s| by_id.get(s)).and_then(|p| std::fs::read_to_string(project.join(p)).ok()).and_then(|t| sprite_named(&t));
            if let Some(id) = named.or_else(|| c["id"].as_str().map(str::to_string)) {
                if let Some(path) = hit { hits.entry(id.clone()).or_insert(json!(path)); }
                if let Some(path) = anim { anim_stats.entry(id).or_insert(json!(path)); }
            }
        }
        if let (Some(id), Some(path)) = (c["id"].as_str(), c["scriptId"].as_str().and_then(|s| by_id.get(s))) { out.insert(id.to_string(), json!(path)); }
        for (key, value) in c.as_object().into_iter().flatten() {
            let (Some(role), Some(path)) = (key.strip_suffix("Id"), value.as_str().and_then(|s| by_id.get(s))) else { continue };
            roles.entry(path.clone()).or_insert(json!({ "type": c["type"], "role": role }));
        }
    }
    // (an SSF2 project's own record says which its fighter's are, and its export goes by that)
    if let Some(f) = crate::native_project::fighter_stats(project) {
        for (path, by, role) in [(f.hitboxes, &mut hits, "hitboxStats"), (f.attacks, &mut anim_stats, "animationStats")] {
            let Some(path) = path else { continue };
            by.insert(f.id.clone(), json!(path));
            roles.entry(path).or_insert(json!({ "type": "character", "role": role }));
        }
    }
    // the names each script makes at its own top (a frame script of an entity runs among its main script's)
    let mut names = serde_json::Map::new();
    for path in by_id.values() {
        let Ok(text) = std::fs::read_to_string(project.join(path)) else { continue };
        let mut made: Vec<&str> = Vec::new();
        for line in text.lines() {
            let line = line.trim_start();
            for word in ["var ", "function ", "final "] {
                if let Some(rest) = line.strip_prefix(word) {
                    let name = rest.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).next().unwrap_or("");
                    if !name.is_empty() { made.push(name); }
                }
            }
        }
        made.sort_unstable();
        made.dedup();
        names.insert(path.clone(), json!(made));
    }
    json!({ "scripts": out, "roles": roles, "names": names, "hitboxStats": hits, "animationStats": anim_stats, "ids": by_id, "resource": manifest["resourceId"].as_str().unwrap_or("") })
}

fn run_data(lib: &Path, scripts: &[PathBuf], controller: Option<&Path>, lister: Option<&Path>, listed: &[String], moves: &BTreeMap<String, Value>,
            entities: &[(String, Arc<Value>)]) -> (Value, Vec<String>, Vec<String>) {
    let mut problems: Vec<String> = Vec::new();
    let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let meta_id = |p: &Path| read(&PathBuf::from(format!("{}.meta", p.display()))).and_then(|m| m["id"].as_str().map(str::to_string));
    let script_of = |id: &str| scripts.iter().find(|p| meta_id(p).as_deref() == Some(id));
    let manifest = read(&lib.join("manifest.json")).unwrap_or(Value::Null);
    let content: Vec<&Value> = manifest["content"].as_array().into_iter().flatten().collect();

    let mut objects = serde_json::Map::new();
    let mut paths = serde_json::Map::new();
    let project = lib.parent().unwrap_or(lib);
    for c in content.iter().filter(|c| c["type"].as_str() == Some("customApiObject")) {
        let (Some(id), Some(path)) = (c["id"].as_str(), c["scriptId"].as_str().and_then(script_of)) else { continue };
        if let Ok(code) = std::fs::read_to_string(path).map(|c| c.replace("\r\n", "\n")) {
            objects.insert(id.to_string(), json!(code));
            paths.insert(id.to_string(), json!(path.strip_prefix(project).unwrap_or(path).display().to_string().replace('\\', "/")));
        }
    }
    let content_of = |path: &Path| meta_id(path).and_then(|sid| content.iter().find(|c| c["scriptId"].as_str() == Some(sid.as_str())).copied());
    let start = controller.and_then(content_of).and_then(|c| c["id"].as_str().map(str::to_string));
    if start.is_none() && lister.is_some() && controller.is_some() { problems.push("the manifest declares no object for the settings script, so the trails are not run".into()); }

    let mut stats = serde_json::Map::new();
    match lister.and_then(content_of).and_then(|c| c["objectStatsId"].as_str()).and_then(script_of).and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(text) => for line in strip_comments(&text).lines() {
            let Some((key, value)) = line.split_once(':') else { continue };
            let key = key.trim();
            if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') { continue; }
            if let Ok(n) = value.trim().trim_end_matches(',').trim().parse::<f64>() { stats.insert(key.to_string(), json!(n)); }
        },
        None if lister.is_none() || controller.is_none() => {}
        None => problems.push("the stats of the fighter whose script lists the trails are unread, so it is run at scale 1 with no body height".into()),
    }

    // an entity is one the scripts draw with when they (or the list) name its id in quotes
    let mut named = listed.join("\n");
    for code in objects.values() { named.push_str(&strip_comments(code.as_str().unwrap_or(""))); }
    let mut sprites = serde_json::Map::new();
    let mut images: Vec<String> = Vec::new();
    for (_, entity) in entities {
        let Some(id) = entity["id"].as_str() else { continue };
        if id.is_empty() || !named.contains(&format!("\"{id}\"")) { continue; }
        let all: Vec<&Value> = entity["animations"].as_array().into_iter().flatten().collect();
        // an entity that holds listed moves is drawn with those; any other, with all it has
        let is_move = |a: &&Value| a["name"].as_str().is_some_and(|n| moves.contains_key(n));
        let shown: Vec<&Value> = if all.iter().any(&is_move) { all.iter().copied().filter(&is_move).collect() } else { all };
        let mut animations = serde_json::Map::new();
        for anim in shown {
            let (Some(name), Some((data, used))) = (anim["name"].as_str(), animation_data(entity, anim)) else { continue };
            for g in used { if !images.contains(&g) { images.push(g); } }
            animations.insert(name.to_string(), data);
        }
        sprites.insert(id.to_string(), Value::Object(animations));
    }
    // the fighter whose script lists the trails, by the id the game knows it by
    let fighter = lister.and_then(content_of).and_then(|c| c["id"].as_str());
    (json!({ "objects": objects, "paths": paths, "start": start, "fighter": fighter, "stats": stats, "sprites": sprites }), images, problems)
}

/// a texture as the page draws one from an entity, and its slices by the names it knows them by
type Cut = Vec<(String, Vec<u8>)>;
fn texture_sprite(name: &str, img: &image::RgbaImage) -> Option<(Value, Cut)> {
    let id = |part: &str| format!("texture:{name}:{part}");
    let entity = crate::trail_textures::entity(name, img, &id).ok()?;
    let cut = crate::trail_textures::slices(img).iter().enumerate().filter_map(|(i, s)| Some((id(&format!("picture{i}")), crate::trail_textures::png(s).ok()?))).collect();
    Some((json!({ "slices": animation_data(&entity, &entity["animations"][0])?.0 }), cut))
}

/// a picture made a texture of the project's, and what the page needs to draw with it
pub fn texture_added(fraytools: &Path, file: &Path) -> Result<Value, String> {
    use base64::Engine;
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    let before: Vec<String> = crate::trail_textures::all(dir).into_iter().map(|(n, _)| n).collect();
    library_op(fraytools, &json!({ "op": "texture", "file": file.display().to_string() }))?;
    let (name, path) = crate::trail_textures::all(dir).into_iter().find(|(n, _)| !before.contains(n)).ok_or("the texture was not added")?;
    let img = crate::trail_textures::read(&std::fs::read(&path).map_err(|e| e.to_string())?)?;
    let (sprite, cut) = texture_sprite(&name, &img).ok_or("the texture could not be cut")?;
    let images: serde_json::Map<String, Value> = cut.into_iter().map(|(g, b)| (g, json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))))).collect();
    Ok(json!({ "project": fraytools.display().to_string(), "name": name, "textures": crate::trail_textures::shown(dir), "sprite": sprite, "images": images }))
}

/// the built-in trail kit's Fraymakers half as the page runs one: its two scripts and its pictures, which join the project's.
fn built_in_kit(have: &HashMap<String, String>, pictures: bool, textures: &[(String, PathBuf)], images: &mut serde_json::Map<String, Value>, stamps: &mut serde_json::Map<String, Value>) -> Value {
    use base64::Engine;
    let text = |p: &str| crate::plugins::file(p).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    let mut sprites = serde_json::Map::new();
    for (_, bytes) in crate::plugins::files_under("trail/fraymakers/entities/").filter(|(p, _)| p.ends_with(".entity")) {
        let Ok(entity) = serde_json::from_slice::<Value>(bytes) else { continue };
        let shown = entity["animations"].as_array().into_iter().flatten().filter_map(|a| Some((a["name"].as_str()?.to_string(), animation_data(&entity, a)?.0))).collect();
        if let Some(id) = entity["id"].as_str() { sprites.insert(id.to_string(), Value::Object(shown)); }
    }
    let stamp = crate::plugins::digest();
    for (path, bytes) in crate::plugins::files_under("trail/fraymakers/sprites/").filter(|(p, _)| pictures && p.ends_with(".png")) {
        let meta = serde_json::from_str::<Value>(&text(&format!("{path}.meta"))).unwrap_or(Value::Null);
        let Some(guid) = meta["guid"].as_str() else { continue };
        if have.get(guid) != Some(&stamp) { images.insert(guid.to_string(), json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))); }
        stamps.insert(guid.to_string(), json!(stamp));
    }
    // (the project's own textures, cut as Fraymakers has them)
    for (name, path) in textures {
        let Some(img) = std::fs::read(path).ok().and_then(|b| crate::trail_textures::read(&b).ok()) else { continue };
        let Some((sprite, cut)) = texture_sprite(name, &img) else { continue };
        for (guid, bytes) in cut {
            let stamp = staged::hash(&bytes);
            if pictures && have.get(&guid) != Some(&stamp) { images.insert(guid.clone(), json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))); }
            stamps.insert(guid, json!(stamp));
        }
        sprites.insert(name.clone(), sprite);
    }
    json!({ "start": "trail", "sprites": sprites, "objects": { "trail": text("trail/fraymakers/scripts/TrailController.hx"), "trailDrawer": text("trail/fraymakers/scripts/Trail.hx") } })
}

/// whether the game reads a box layer of this kind under this name: it takes the boxes of a layer
/// whose name starts with the kind as FrayTools names it (`customboxb0` for CUSTOM_BOX_B), no other.
pub fn game_reads(kind: &str, name: &str) -> bool {
    name.starts_with(&kind.to_lowercase().replace('_', ""))
}

/// the kind of a box or point layer: one only SSF2 has, in a project kept in it, else the one its Fraymakers type says
pub(crate) fn layer_kind(layer: &Value) -> Option<&str> {
    ssf2_converter::box_map::own_kind(layer)
        .or_else(|| layer["pluginMetadata"].as_object().and_then(|m| m.values().find_map(|v| v["collisionBoxType"].as_str().or(v["pointType"].as_str()))))
}

/// an entity's layers with which of them are boxes only SSF2 has said on each: the ones a project imported before that
/// was kept has them by its import (`own`, by layer id) or its name, and a project that can have none (`None`) says none
pub(super) fn say_own(layers: &mut Value, own: Option<&HashMap<String, &'static str>>) {
    for l in layers.as_array_mut().into_iter().flatten() {
        let said = ssf2_converter::box_map::own_kind(l).is_some();
        let kind = own.and_then(|own| l["$id"].as_str().and_then(|i| own.get(i)).copied().or_else(|| ssf2_converter::box_map::own_kind_named(l).and_then(ssf2_converter::sprite_parser::own_kind_of)));
        let Some(meta) = l["pluginMetadata"].as_object_mut().filter(|_| said != kind.is_some()) else { continue };
        match kind {
            Some(kind) => { meta.entry(ssf2_converter::image_map::META).or_insert_with(|| json!({}))["box"] = json!(kind); }
            None => { if let Some(m) = meta.get_mut(ssf2_converter::image_map::META).and_then(Value::as_object_mut) { m.remove("box"); } }
        }
    }
}

/// the custom box kinds each animation of an entity has a layer of (a box or a point), by the animation's name:
/// what the editor needs to tell a box a trail may take from one something else already uses.
fn custom_kinds(entity: &Value) -> Value {
    let kind_of = |l: &Value| layer_kind(l)
        .filter(|t| t.contains("CUSTOM")).map(str::to_string);
    let mut out = serde_json::Map::new();
    for anim in entity["animations"].as_array().into_iter().flatten() {
        let Some(name) = anim["name"].as_str() else { continue };
        let ids: Vec<&str> = anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).collect();
        let mut kinds: Vec<String> = entity["layers"].as_array().into_iter().flatten()
            .filter(|l| l["$id"].as_str().is_some_and(|id| ids.contains(&id))).filter_map(kind_of).collect();
        kinds.sort(); kinds.dedup();
        if !kinds.is_empty() { out.insert(name.to_string(), json!(kinds)); }
    }
    Value::Object(out)
}

/// how many frames of the animation carry a custom box, for choosing between entities.
fn custom_boxes(entity: &Value, name: &str) -> usize {
    let Some(anim) = entity["animations"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(name))) else { return 0 };
    let ids: Vec<&str> = anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).collect();
    entity["layers"].as_array().into_iter().flatten()
        .filter(|l| l["$id"].as_str().is_some_and(|id| ids.contains(&id)))
        .filter(|l| l["type"] == "COLLISION_BOX" && layer_kind(l).is_some_and(|t| t.contains("CUSTOM")))
        .map(|l| l["keyframes"].as_array().map_or(0, |k| k.len())).sum()
}

/// a collision box's four corners in animation units: its rectangle turned about (x, y), where it is drawn from.
/// the kinds of tween a keyframe can name
pub const TWEENS: [&str; 13] = ["LINEAR", "EASE_IN_QUAD", "EASE_OUT_QUAD", "EASE_IN_OUT_QUAD", "EASE_IN_CUBIC", "EASE_OUT_CUBIC", "EASE_IN_OUT_CUBIC",
    "EASE_IN_QUART", "EASE_OUT_QUART", "EASE_IN_OUT_QUART", "EASE_IN_QUINT", "EASE_OUT_QUINT", "EASE_IN_OUT_QUINT"];

fn box_corners(s: &Value) -> Value {
    let n = |k: &str, d: f64| s[k].as_f64().unwrap_or(d);
    let (x, y, w, h) = (n("x", 0.0), n("y", 0.0), n("scaleX", 0.0), n("scaleY", 0.0));
    let (sin, cos) = n("rotation", 0.0).to_radians().sin_cos();
    let corner = |cx: f64, cy: f64| json!([((x + cx * cos - cy * sin) * 100.0).round() / 100.0, ((y + cx * sin + cy * cos) * 100.0).round() / 100.0]);
    json!([corner(0.0, 0.0), corner(w, 0.0), corner(w, h), corner(0.0, h)])
}


mod aseprite;
pub mod library;
pub mod save;
pub mod staged;
#[cfg(test)]
mod tests;

use library::sprite_named;
pub(crate) use library::frame_codes;
pub use library::{file_references, library_op, place_json, scripts_json};
pub use save::save;
#[cfg(test)] pub(crate) use save::prepare_entity;
pub use staged::trash_list;

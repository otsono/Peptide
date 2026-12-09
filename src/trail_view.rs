//! the trail viewer's reader. a trail is drawn by two scripts a project carries (a settings
//! script and a drawer) from custom collision boxes its animations place. this reads what the
//! project's own files say and hands it to the GUI page as JSON: the trail list in the
//! character's script, each mode's settings and every setting's fallback in the settings script,
//! each listed move's poses and boxes in the entity, and the scripts themselves with the
//! pictures they draw with, so the page can run them. nothing about a trail is assumed here:
//! a mode, a setting or a box type that the files don't state is reported as unread.

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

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
pub fn view(fraytools: &Path, pictures: bool, also: &[String]) -> Result<String, String> {
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    let lib = dir.join("library");
    let mut problems: Vec<String> = Vec::new();
    // (a project native to SSF2 from before its animations carried their clips' own frame code gets it now)
    if let Err(e) = crate::native_project::frame_scripts_ensure(dir) { problems.push(format!("the package's frame code is not on the animations: {e:#}")); }
    let (scripts, controller, lister) = trail_scripts(&lib);
    // (a project with no trails listed is still a project: its entities, animations and files open the same)
    let (lister_path, lister_code) = lister.map(|(p, c)| (Some(p), c)).unwrap_or_default();
    let (modes, fallbacks, controller_path) = match &controller {
        Some((path, code)) => (parse_modes(code), parse_fallbacks(code), Some(path.clone())),
        None => {
            if lister_path.is_some() { problems.push("no settings script found (one defining modeChanges), so modes and fallbacks are unread".into()); }
            (BTreeMap::new(), BTreeMap::new(), None)
        }
    };
    let defaults = object_after(&lister_code, "exports.trailDefaults").map(|t| fields(&t)).unwrap_or_default();
    let listed = list_after(&lister_code, "exports.trails").unwrap_or_default();

    let mut entities = Vec::new();
    walk(&lib.join("entities"), "entity", &mut entities);
    let mut parsed: Vec<(PathBuf, Value)> = Vec::new();
    for path in entities {
        if let Ok(v) = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
            parsed.push((path, v));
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
        let mode_fields: Vec<(String, String)> = mode_name.as_ref().and_then(|m| modes.get(m)).map(|t| fields(t)).unwrap_or_default();
        let mut notes: Vec<String> = Vec::new();
        if let Some(m) = &mode_name {
            if controller.is_some() && !modes.contains_key(m) { notes.push(format!("mode {m} is not one the settings script defines")); }
        }
        // each setting, from the nearest place that states it: the entry, the character's
        // defaults, the mode, the settings script's fallback
        let mut keys: Vec<String> = Vec::new();
        for (k, _) in own.iter().chain(defaults.iter()).chain(mode_fields.iter()) {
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
                let ofs: Vec<&Value> = layers.iter().filter(|l| l["kind"].as_str().is_some_and(|k| box_key(k) == box_key(asked))).collect();
                if let Some(l) = ofs.iter().find(|l| !game_reads(l["kind"].as_str().unwrap_or(""), l["name"].as_str().unwrap_or(""))) {
                    let kind = l["kind"].as_str().unwrap_or("");
                    notes.push(format!("the game reads no boxes from the layer \"{}\": a {} layer's name starts with {}", l["name"].as_str().unwrap_or(""), kind, kind.to_lowercase().replace('_', "")));
                }
            }
        }
        entries.push(json!({
            "index": index, "text": text, "move": move_name, "mode": mode_name,
            "modeText": mode_name.as_ref().and_then(|m| modes.get(m)),
            "front": front.as_deref().map(box_key), "back": back.as_deref().map(box_key),
            "frames": get("frames"), "settings": settings, "notes": notes,
        }));
    }

    // animations asked for beside the listed ones
    for name in also {
        if moves.contains_key(name) { continue; }
        // `Entity::animation` is that entity's own animation (two entities can share a name)
        let found = match name.split_once("::") {
            Some((stem, anim)) => parsed.iter().find(|(p, _)| p.file_stem().and_then(|s| s.to_str()) == Some(stem)).and_then(|(path, entity)| {
                let a = entity["animations"].as_array()?.iter().find(|a| a["name"].as_str() == Some(anim))?;
                let (mut data, images) = animation_data(entity, a)?;
                data["entity"] = json!(path.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
                data["entityId"] = entity["id"].clone();
                data["name"] = json!(anim);
                let costume = entity["paletteMap"]["paletteCollection"].as_str().zip(entity["paletteMap"]["paletteMap"].as_str()).map(|(c, m)| (c.to_string(), m.to_string()));
                Some((data, images, costume))
            }),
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
    let mut listing: Vec<Value> = parsed.iter().map(|(path, e)| json!({
        "file": path.file_stem().and_then(|s| s.to_str()).unwrap_or(""), "id": e["id"],
        "kind": e["pluginMetadata"].as_object().and_then(|m| m.values().find_map(|v| v["objectType"].as_str())),
        "palette": { "collection": e["paletteMap"]["paletteCollection"], "map": e["paletteMap"]["paletteMap"] },
        "animations": e["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>(),
        "customBoxes": custom_kinds(e),
    })).collect();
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
            let kind = match ext.as_str() { "entity" => "entity", "hx" => "script", "png" | "jpg" | "jpeg" => "picture", "wav" | "ogg" | "mp3" => "sound", "palettes" => "palettes", _ => "file" };
            // a script's own bookkeeping says what kind of object runs it, which is what `self` is inside it
            let script_meta = (kind == "script").then(|| std::fs::read_to_string(format!("{}.meta", path.display())).ok()).flatten()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok());
            let object = script_meta.as_ref()
                .and_then(|m| m["pluginMetadata"].as_object().and_then(|p| p.values().find_map(|v| v["objectType"].as_str().map(str::to_string))));
            // (and what language it is written in: only hscript gets the hscript check)
            let language = script_meta.as_ref().and_then(|m| m["language"].as_str().map(str::to_string));
            // (a sound is played by the id its own bookkeeping gives it)
            let id = (kind == "sound").then(|| std::fs::read_to_string(format!("{}.meta", path.display())).ok()).flatten()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|m| m["id"].as_str().map(str::to_string));
            out.push(json!({ "path": path.strip_prefix(root).unwrap_or(&path).display().to_string().replace('\\', "/"), "kind": kind,
                "size": std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0), "object": object, "id": id, "language": language }));
        }
    }
    list(&lib, dir, &mut files);
    // what the settings script says each setting is for: the note written beside it
    let notes: BTreeMap<String, String> = controller.as_ref().and_then(|(p, _)| std::fs::read_to_string(p).ok()).map(|t| setting_notes(&t)).unwrap_or_default();

    let (run, run_images, run_problems) = run_data(&lib, &scripts, controller.as_ref().map(|(p, _)| p.as_path()), lister_path.as_deref(), &listed, &moves, &parsed);
    problems.extend(run_problems);
    for g in run_images { if !used_images.iter().any(|(u, _)| *u == g) { used_images.push((g, None)); } }

    // the costumes the project defines: each palette file's own colours, and for each of its maps what
    // every one of those colours becomes. the art is stored in a palette's own colours and the page
    // colours it for the map its entity wears, so a colour changed there shows at once
    let mut palette_files = Vec::new();
    walk(&lib, "palettes", &mut palette_files);
    let mut palettes: Vec<Value> = Vec::new();
    for path in palette_files {
        let Ok(v) = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) else { continue };
        let Some(collection) = v["guid"].as_str() else { continue };
        // the picture the file names as its preview goes with the rest, so the panel can show a costume on it
        if let Some(g) = v["imageAsset"].as_str() { if !used_images.iter().any(|(u, _)| u == g) { used_images.push((g.to_string(), None)); } }
        palettes.push(json!({ "path": path.strip_prefix(dir).unwrap_or(&path).display().to_string().replace('\\', "/"), "guid": collection, "id": v["id"], "image": v["imageAsset"],
            "colors": v["colors"].as_array().into_iter().flatten().map(|c| json!([c["$id"], c["color"], c["name"]])).collect::<Vec<_>>(),
            "maps": v["maps"].as_array().into_iter().flatten().map(|m| json!({ "id": m["$id"], "name": m["name"],
                "colors": m["colors"].as_array().into_iter().flatten().map(|c| json!([c["paletteColorId"], c["targetColor"]])).collect::<Vec<_>>() })).collect::<Vec<_>>() }));
    }

    // the pictures the listed moves show, by asset id
    let mut metas = Vec::new();
    if pictures { walk(&lib.join("sprites"), "meta", &mut metas); }
    let mut images = serde_json::Map::new();
    for meta in metas {
        let Ok(v) = std::fs::read_to_string(&meta).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) else { continue };
        let Some(guid) = v["guid"].as_str() else { continue };
        if !used_images.iter().any(|(g, _)| g == guid) { continue; }
        if let Ok(bytes) = std::fs::read(meta.with_extension("")) {
            use base64::Engine;
            images.insert(guid.to_string(), json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))));
        }
    }

    let rel = |p: &Path| p.strip_prefix(dir).unwrap_or(p).display().to_string();
    let scripts_of = content_scripts(&lib, dir);
    Ok(json!({
        "project": fraytools.file_name().and_then(|n| n.to_str()).unwrap_or(""), "path": fraytools.display().to_string(),
        "script": lister_path.as_deref().map(rel), "controller": controller_path.as_deref().map(rel),
        "defaults": defaults.iter().map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>(),
        "modes": modes.keys().collect::<Vec<_>>(), "modeTexts": modes, "fallbacks": fallbacks, "notes": notes, "animations": animations, "entities": listing, "palettes": palettes, "files": files, "contentScripts": scripts_of["scripts"].clone(), "scriptRoles": scripts_of["roles"].clone(), "scriptNames": scripts_of["names"].clone(), "hitboxStats": scripts_of["hitboxStats"].clone(), "animationStats": scripts_of["animationStats"].clone(), "scriptIds": scripts_of["ids"].clone(),
        "native": crate::native_project::native_of(dir).name(), "clips": package_clips(dir), "clipFolders": crate::native_project::clip_defs(dir), "clipFrames": clip_frames(dir),
        "can": crate::native_project::can(dir), "format": crate::native_project::format_of(dir),
        "contentNames": crate::native_project::content_names(dir),
        "frameClasses": crate::native_project::frame_scripts(dir).iter().map(|s| json!({ "entity": s.entity, "anim": s.anim, "class": s.class })).collect::<Vec<_>>(),
        "projectFile": fraytools.file_name().and_then(|n| n.to_str()), "projectText": std::fs::read_to_string(fraytools).ok(), "manifestText": std::fs::read_to_string(lib.join("manifest.json")).ok(),
        "entries": entries, "moves": moves, "images": images, "imageEntity": image_entity, "run": run, "problems": problems,
    }).to_string())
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
    clips.iter().filter_map(|c| {
        let path = format!("{}/{}", crate::native_project::CLIPS_DIR, crate::native_project::clip_folder(&c.name));
        (!dir.join(&path).exists()).then(|| json!({ "name": c.name, "path": path, "frames": c.frames }))
    }).collect()
}

/// every file under `dir` with that extension, sorted so a read is the same every time.
pub(crate) fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() { walk(&p, ext, out); } else if p.extension().and_then(|x| x.to_str()) == Some(ext) { out.push(p); }
    }
}

/// a script with its `//` and `/* */` comments blanked, strings left alone.
fn strip_comments(text: &str) -> String {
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
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') { i += 1; }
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
fn fields(object: &str) -> Vec<(String, String)> {
    let inner = object.trim().trim_start_matches('{').trim_end_matches('}');
    split_top(inner).into_iter().filter_map(|pair| {
        let colon = pair.find(':')?;
        let key = pair[..colon].trim();
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') { return None; }
        let value = pair[colon + 1..].split_whitespace().collect::<Vec<_>>().join(" ");
        Some((key.to_string(), value))
    }).collect()
}

fn unquote(v: &str) -> String { v.trim().trim_matches(|c| c == '"' || c == '\'').to_string() }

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

/// each setting's fallback, as the settings script writes it: the last argument of
/// `pick(asked.<setting>, mode.<setting>, <fallback>)`.
fn parse_fallbacks(code: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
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
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') || !(rest.trim_start().starts_with("pick(asked.") || rest.trim_start().starts_with("asked.")) { continue; }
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
    if !path.starts_with(&lib) { return Err(format!("{rel} is not in this project's library")); }
    let bytes = std::fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let media = match ext.as_str() { "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "wav" => Some("audio/wav"), "ogg" => Some("audio/ogg"), "mp3" => Some("audio/mpeg"), _ => None };
    let meta: Value = std::fs::read_to_string(format!("{}.meta", path.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut out = json!({ "path": rel, "size": bytes.len(), "id": meta["id"], "guid": meta["guid"] });
    // a sound also comes with what the page draws and plays it from: its shape, its length, and (for a kind the page
    // may not play itself) the same sound as plain PCM
    if media.is_some_and(|m| m.starts_with("audio/")) {
        if let Ok(pcm) = ssf2_converter::sound_extractor::decode_file(&path) { sound_json(&pcm, ext == "ogg", &mut out); }
    }
    match media {
        Some(kind) => out["url"] = json!(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes))),
        // (an entity is megabytes of structure: it is opened as its animations, not read as text)
        None if ext == "entity" => out["text"] = Value::Null,
        None => out["text"] = json!(String::from_utf8_lossy(&bytes)),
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
    walk(&lib.join("scripts"), "hx", &mut scripts);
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

/// the text with every comment blanked out, byte for byte, so a place found in it is the same
/// place in the text itself.
fn blank_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c { if b[i] == b'\\' { i += 1; } i += 1; }
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' { out[i] = b' '; i += 1; }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) { if b[i] != b'\n' { out[i] = b' '; } i += 1; }
            for slot in out.iter_mut().take(i + 2).skip(i) { *slot = b' '; }
            i += 2;
        } else { i += 1; }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// the script with one more entry at the end of its trail list, set out like the entries
/// already there. None when the list is not found.
fn with_entry_added(text: &str, entry: &str) -> Option<String> {
    let code = blank_comments(text);
    let at = code.find("exports.trails")?;
    let open = at + code[at..].find('[')?;
    if !code[at + "exports.trails".len()..open].trim().starts_with('=') || code[at + "exports.trails".len()..open].trim() != "=" { return None; }
    let close = open + bracketed(&code, open)?.len() - 1;
    // after the last thing written in the list (an entry, or the bracket of an empty list)
    let last = code[..close].rfind(|c: char| !c.is_whitespace())?;
    let line = &text[text[..last].rfind('\n').map_or(0, |n| n + 1)..];
    let indent: String = if last == open { "\t\t".into() } else { line.chars().take_while(|c| *c == ' ' || *c == '\t').collect() };
    let lead = if last == open || code.as_bytes()[last] == b',' { "" } else { "," };
    Some(format!("{}{lead}\n{indent}{entry}{}", &text[..=last], &text[last + 1..]))
}

/// the script with one entry of its trail list taken out, with the comma that parted it from the
/// next one (or, for the last, the one before), and its line when nothing else is left on it.
/// None unless the entry is written once.
fn with_entry_removed(text: &str, old: &str) -> Option<String> {
    if old.is_empty() || text.matches(old).count() != 1 { return None; }
    let b = text.as_bytes();
    let (mut start, mut end) = (text.find(old)?, 0);
    end += start + old.len();
    let mut j = end;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') { j += 1; }
    if j < b.len() && b[j] == b',' { end = j + 1; } else {
        let mut k = start;
        while k > 0 && b[k - 1].is_ascii_whitespace() { k -= 1; }
        if k > 0 && b[k - 1] == b',' { start = k - 1; }
    }
    let from = text[..start].rfind('\n').map_or(0, |n| n + 1);
    let to = text[end..].find('\n').map_or(text.len(), |n| end + n);
    if text[from..start].trim().is_empty() && text[end..to].trim().is_empty() {
        return Some(format!("{}{}", &text[..from], &text[(to + 1).min(text.len())..]));
    }
    Some(format!("{}{}", &text[..start], &text[end..]))
}

/// a collision body's own fields: where its head, foot and hips are
const BODY_FIELDS: &[&str] = &["head", "foot", "hipWidth", "hipXOffset", "hipYOffset"];

/// the fields the editor may set, by the list they are in: only ones an entity file already
/// holds for that kind of thing, so a saved file is one the editor reads as its own.
fn settable(list: &str, key: &str, value: &Value) -> bool {
    match (list, key) {
        ("layers", "hidden" | "locked") => value.is_boolean(),
        ("layers", "name") => value.is_string(),
        ("keyframes", "length") => value.as_u64().is_some_and(|n| n >= 1),
        ("keyframes", "code") => value.is_string(),
        ("keyframes", "tweened") => value.is_boolean(),
        ("keyframes", "tweenType") => value.as_str().is_some_and(|t| TWEENS.contains(&t)),
        ("keyframes", "pluginMetadata") => value.is_object(),
        ("symbols", "imageAsset") => value.is_string(),
        ("symbols", "x" | "y" | "scaleX" | "scaleY" | "rotation" | "pivotX" | "pivotY" | "alpha") => value.is_number(),
        ("symbols", "head" | "foot" | "hipWidth" | "hipXOffset" | "hipYOffset") => value.is_number(),
        // a line segment's corners, two numbers each, at least two of them
        ("symbols", "points") => value.as_array().is_some_and(|a| a.len() >= 4 && a.len() % 2 == 0 && a.iter().all(Value::is_number)),
        ("symbols", "pluginMetadata") => value.is_object(),
        _ => false,
    }
}

/// where the object that holds `"$id": "<id>"` starts and ends in an entity's text.
fn object_span(text: &str, id: &str) -> Option<(usize, usize)> {
    let at = [format!("\"$id\": \"{id}\""), format!("\"$id\":\"{id}\"")].iter().find_map(|k| text.find(k.as_str()))?;
    let b = text.as_bytes();
    // the brace that opens it is the nearest one before the id that is still open at the id
    let mut open = at;
    for _ in 0..64 {
        open = text[..open].rfind('{')?;
        let (mut depth, mut i, mut at_id) = (0i32, open, -1i32);
        while i < b.len() {
            if i == at { at_id = depth; }
            match b[i] {
                b'"' => { i += 1; while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; } }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => { depth -= 1; if depth == 0 { break; } }
                _ => {}
            }
            i += 1;
        }
        if at_id == 1 && i < b.len() { return Some((open, i + 1)); }
    }
    None
}

/// an object's text with one of its own fields set to `value` (already written as JSON): the
/// value is swapped where the field is, or the field is added at the object's end. everything
/// else in the text stays as it is.
fn with_field(object: &str, key: &str, value: &str) -> String {
    let b = object.as_bytes();
    let (mut depth, mut i) = (0i32, 0usize);
    let name = format!("\"{key}\"");
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; }
                if depth == 1 && &object[start..=i.min(b.len() - 1)] == name.as_str() {
                    let after = &object[i + 1..];
                    if after.trim_start().starts_with(':') {
                        // the value runs from after the colon to the comma or brace that ends the field
                        let from = i + 1 + after.find(':').unwrap_or(0) + 1;
                        let from = from + object[from..].len() - object[from..].trim_start().len();
                        let (mut d, mut j) = (0i32, from);
                        while j < b.len() {
                            match b[j] {
                                b'"' => { j += 1; while j < b.len() && b[j] != b'"' { if b[j] == b'\\' { j += 1; } j += 1; } }
                                b'{' | b'[' => d += 1,
                                b'}' | b']' if d == 0 => break,
                                b'}' | b']' => d -= 1,
                                b',' if d == 0 => break,
                                _ => {}
                            }
                            j += 1;
                        }
                        let end = from + object[from..j].trim_end().len();
                        return format!("{}{value}{}", &object[..from], &object[end..]);
                    }
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    // not there: after the last field, set out as the others are
    let close = object.rfind('}').unwrap_or(object.len());
    let last = object[..close].trim_end().len();
    let spaced = object.contains("\": ");
    let indent: String = object.find('"').map(|q| object[..q].rsplit('\n').next().unwrap_or("").to_string()).filter(|w| w.chars().all(char::is_whitespace)).unwrap_or_default();
    let lead = if object.contains('\n') { format!(",\n{indent}") } else { ",".to_string() };
    format!("{}{lead}\"{key}\":{}{value}{}", &object[..last], if spaced { " " } else { "" }, &object[last..])
}

// ── the library's files themselves: a new one, a rename, a delete, an import ───────────────────
// each file of a library has a `.meta` beside it (its id and its guid, which is what everything
// else names it by, so a rename breaks nothing). a new or imported file gets one written as a
// file of its kind already in the library has it, with a guid of its own. a delete moves the
// file out of the library into `.peptide-trash` beside the project, where it can be had back.

/// a guid of its own for a new file.
fn fresh_guid(seed: &str) -> String {
    use sha2::Digest;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let h: String = sha2::Sha256::digest(format!("{seed}|{now}|{}", std::process::id())).iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
}

/// a path of the project's, by its name from the project's folder: inside `library`, nowhere else.
fn library_path(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim_matches('/');
    if rel.split('/').any(|p| p.is_empty() || p == "." || p == ".." || p.contains('\\')) || !(rel == "library" || rel.starts_with("library/")) {
        return Err(format!("{rel} is not a place in this project's library"));
    }
    Ok(dir.join(rel))
}

fn every_file(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { every_file(&p, out); } else { out.push(p); } }
}

/// the `.meta` a new file at `path` gets: one of a file of the same kind (its own folder's first, then
/// any in the library), with a guid of its own and the id given.
fn meta_for(lib: &Path, path: &Path, id: &str) -> Value {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut all = Vec::new();
    every_file(lib, &mut all);
    let like = |p: &&PathBuf| p.to_string_lossy().to_lowercase().ends_with(&format!(".{ext}.meta"));
    let near = all.iter().filter(like).find(|p| p.parent() == path.parent()).or_else(|| all.iter().find(like));
    let mut meta = near.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_else(|| json!({ "export": false, "id": "", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2 }));
    meta["guid"] = json!(fresh_guid(&path.display().to_string()));
    if meta["id"].as_str().is_some_and(|i| !i.is_empty()) || ext == "hx" { meta["id"] = json!(id); }
    // (what kind of object runs a script is that script's own to say: a new one says nothing yet)
    if let Some(plugins) = meta["pluginMetadata"].as_object_mut() { for (_, v) in plugins.iter_mut() { if let Some(o) = v.as_object_mut() { o.remove("objectType"); } } }
    meta
}

/// how many places in the project name the file at `rel` (by its guid, or its id in the manifest).
pub fn file_references(fraytools: &Path, rel: &str) -> Result<usize, String> {
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    let path = library_path(dir, rel)?;
    let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let meta = read(&PathBuf::from(format!("{}.meta", path.display()))).or_else(|| read(&path)).unwrap_or(Value::Null);
    let (guid, id) = (meta["guid"].as_str().unwrap_or(""), meta["id"].as_str().unwrap_or(""));
    let mut all = Vec::new();
    every_file(&dir.join("library"), &mut all);
    let mut count = 0;
    for p in all.iter().filter(|p| **p != path && !p.to_string_lossy().ends_with(".meta")) {
        let name = p.to_string_lossy().to_lowercase();
        if !(name.ends_with(".entity") || name.ends_with(".json") || name.ends_with(".hx") || name.ends_with(".palettes")) { continue; }
        let Ok(text) = std::fs::read_to_string(p) else { continue };
        if !guid.is_empty() { count += text.matches(guid).count(); }
        if !id.is_empty() && name.ends_with("manifest.json") { count += text.matches(&format!("\"{id}\"")).count(); }
        if !id.is_empty() && name.ends_with(".hx") { count += text.matches(&format!("getContent(\"{id}\")")).count(); }
    }
    Ok(count)
}

/// the folder a file usually lives in, by its kind: where a file brought into the library as a whole goes
fn kind_folder(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "wav" | "ogg" | "mp3" => "library/audio",
        "png" | "jpg" | "jpeg" | "gif" => "library/sprites",
        "hx" => "library/scripts",
        "entity" => "library/entities",
        _ => "library",
    }
}

/// a GIF's frames as PNGs in a folder named after it inside `into` (`spark/spark_00.png`, ...): each the whole picture as it
/// shows at that frame, and for each how many of the game's frames (60 a second) it is shown for
fn gif_frames(src: &Path, into: &Path) -> Result<(Vec<PathBuf>, Vec<u32>), String> {
    use image::AnimationDecoder;
    let stem: String = src.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-').collect()).unwrap_or_else(|| "gif".into());
    let folder = into.join(&stem);
    if folder.exists() { return Err(format!("{stem} is already there")); }
    let file = std::io::BufReader::new(std::fs::File::open(src).map_err(|e| e.to_string())?);
    let frames = image::codecs::gif::GifDecoder::new(file).map_err(|e| format!("{stem}: {e}"))?.into_frames().collect_frames().map_err(|e| format!("{stem}: {e}"))?;
    if frames.is_empty() { return Err(format!("{stem} has no frames")); }
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let width = frames.len().to_string().len().max(2);
    let (mut out, mut shown) = (Vec::new(), Vec::new());
    for (i, f) in frames.into_iter().enumerate() {
        let (num, den) = f.delay().numer_denom_ms();
        let ms = if den == 0 { 100.0 } else { num as f64 / den as f64 };
        // (a GIF frame with no delay is shown for a tenth of a second, as browsers show it)
        let ms = if ms <= 10.0 { 100.0 } else { ms };
        shown.push(((ms * 60.0 / 1000.0).round() as u32).max(1));
        let png = folder.join(format!("{stem}_{:0width$}.png", i));
        f.into_buffer().save(&png).map_err(|e| e.to_string())?;
        out.push(png);
    }
    Ok((out, shown))
}

/// a picture's own bookkeeping notes how many of the game's frames it is shown for (`frames:4` among its tags), which
/// is what placing it on the timeline goes by
fn tag_frames(meta: &Path, frames: u32) -> Result<(), String> {
    let mut m: Value = std::fs::read_to_string(meta).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or("its bookkeeping did not read")?;
    let mut tags: Vec<Value> = m["tags"].as_array().cloned().unwrap_or_default();
    tags.retain(|t| !t.as_str().is_some_and(|s| s.starts_with("frames:")));
    tags.push(json!(format!("frames:{frames}")));
    m["tags"] = json!(tags);
    std::fs::write(meta, serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// pictures of the library as the page places them on the timeline: each one's guid, the picture itself, and how many
/// of the game's frames it is shown for when its bookkeeping says (a GIF's frames do)
pub fn place_json(fraytools: &Path, paths: &[String]) -> Result<String, String> {
    let mut out = Vec::new();
    for rel in paths {
        let f: Value = serde_json::from_str(&file_json(fraytools, rel)?).map_err(|e| e.to_string())?;
        if !f["url"].as_str().is_some_and(|u| u.starts_with("data:image/")) || f["guid"].is_null() { continue; }
        let dir = fraytools.parent().ok_or("project path has no parent")?;
        let meta: Value = std::fs::read_to_string(dir.join(format!("{rel}.meta"))).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let frames = meta["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).find_map(|t| t.strip_prefix("frames:").and_then(|n| n.parse::<u32>().ok()));
        out.push(json!({ "path": rel, "guid": f["guid"], "url": f["url"], "frames": frames }));
    }
    Ok(Value::Array(out).to_string())
}

/// every id and guid the library's files already have
fn library_ids(lib: &Path) -> (std::collections::HashSet<String>, std::collections::HashSet<String>) {
    let (mut ids, mut guids) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    fn walk(dir: &Path, ids: &mut std::collections::HashSet<String>, guids: &mut std::collections::HashSet<String>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, ids, guids); continue; }
            if p.extension().is_some_and(|x| x == "meta") || p.extension().is_some_and(|x| x == "entity") {
                if let Some(m) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                    if let Some(i) = m["id"].as_str() { ids.insert(i.to_string()); }
                    if let Some(g) = m["guid"].as_str() { guids.insert(g.to_string()); }
                }
            }
        }
    }
    walk(lib, &mut ids, &mut guids);
    (ids, guids)
}

/// `base` if no file of the library has it as its id yet; else with the folder it is in before it (`sheik_jump`), else numbered
fn unique_id(base: &str, path: &Path, ids: &std::collections::HashSet<String>) -> String {
    if !ids.contains(base) { return base.to_string(); }
    let folder: String = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()).unwrap_or_default();
    let with = format!("{folder}_{base}");
    if !folder.is_empty() && !ids.contains(&with) { return with; }
    (2..).map(|n| format!("{base}_{n}")).find(|i| !ids.contains(i)).unwrap_or_else(|| base.to_string())
}

/// one change to the library's files: `{ op: "new", path }` (a script, or with `folder: true` a
/// folder), `{ op: "rename", from, to }`, `{ op: "delete", path }`, `{ op: "import", into, files }`
/// (files from anywhere, copied in). says what it did.
pub fn library_op(fraytools: &Path, op: &Value) -> Result<String, String> {
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    let lib = dir.join("library");
    let io = |e: std::io::Error| e.to_string();
    let meta_of = |p: &Path| PathBuf::from(format!("{}.meta", p.display()));
    let plain_id = |p: &Path| -> String { p.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()).unwrap_or_default() };
    let write_meta = |p: &Path, id: &str| -> Result<(), String> {
        let text = serde_json::to_string_pretty(&meta_for(&lib, p, id)).map_err(|e| e.to_string())?;
        std::fs::write(meta_of(p), text).map_err(io)
    };
    match op["op"].as_str().unwrap_or("") {
        "new" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a new file needs its path")?)?;
            if path.exists() { return Err(format!("{} is already there", path.file_name().unwrap_or_default().to_string_lossy())); }
            if op["folder"].as_bool() == Some(true) { std::fs::create_dir_all(&path).map_err(io)?; return Ok("made the folder".into()); }
            if path.extension().is_none_or(|e| e != "hx") { return Err("a new file here is a script: its name ends in .hx".into()); }
            if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
            std::fs::write(&path, "").map_err(io)?;
            write_meta(&path, &plain_id(&path))?;
            Ok(format!("made {}", path.file_name().unwrap_or_default().to_string_lossy()))
        }
        "rename" => {
            let from = library_path(dir, op["from"].as_str().ok_or("a rename needs what to rename")?)?;
            let to = library_path(dir, op["to"].as_str().ok_or("a rename needs the new name")?)?;
            if !from.exists() { return Err("that file is not there any more".into()); }
            if to.exists() { return Err(format!("{} is already there", to.file_name().unwrap_or_default().to_string_lossy())); }
            if from == lib { return Err("the library itself keeps its name".into()); }
            if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
            std::fs::rename(&from, &to).map_err(io)?;
            if meta_of(&from).exists() { std::fs::rename(meta_of(&from), meta_of(&to)).map_err(io)?; }
            Ok(format!("renamed to {}", to.file_name().unwrap_or_default().to_string_lossy()))
        }
        "delete" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a delete needs what to delete")?)?;
            if !path.exists() || path == lib { return Err("that file is not there".into()); }
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let bin = dir.join(".peptide-trash").join(stamp.to_string());
            let rel = path.strip_prefix(dir).map_err(|e| e.to_string())?;
            let to = bin.join(rel);
            if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
            std::fs::rename(&path, &to).map_err(io)?;
            if meta_of(&path).exists() { std::fs::rename(meta_of(&path), meta_of(&to)).map_err(io)?; }
            Ok(format!("moved {} to .peptide-trash", rel.display()))
        }
        "import" => {
            let asked = op["into"].as_str().ok_or("an import needs where to put the files")?;
            // (brought into the library as a whole, each file goes to the folder its kind usually lives in; into a folder, it goes there)
            let whole = asked.trim_matches('/') == "library";
            let (mut ids, mut guids) = library_ids(&lib);
            let mut count = 0;
            for file in op["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) {
                let src = Path::new(file);
                let Some(name) = src.file_name() else { continue };
                if !src.is_file() || name.to_string_lossy().ends_with(".meta") { continue; }
                let into = if whole { library_path(dir, kind_folder(src))? } else { library_path(dir, asked)? };
                std::fs::create_dir_all(&into).map_err(io)?;
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                // a GIF is not a picture the editor can show: its frames come in as pictures of their own, in a folder named
                // after it, each saying how many of the game's frames it is shown for
                if ext == "gif" {
                    let made = gif_frames(src, &into)?;
                    for png in &made.0 { write_meta(png, "")?; }
                    for (png, frames) in made.0.iter().zip(made.1.iter()) { tag_frames(&meta_of(png), *frames)?; }
                    count += made.0.len();
                    continue;
                }
                // an MP3 comes in as Ogg Vorbis, which the game plays
                let (name, ogg) = if ext == "mp3" { (std::ffi::OsString::from(format!("{}.ogg", src.file_stem().unwrap_or_default().to_string_lossy())), true) } else { (name.to_os_string(), false) };
                let name = name.as_os_str();
                let to = into.join(name);
                if to.exists() { return Err(format!("{} is already there", name.to_string_lossy())); }
                if ogg {
                    let pcm = ssf2_converter::sound_extractor::decode_file(src).map_err(|e| e.to_string())?;
                    ssf2_converter::sound_extractor::write_ogg(&pcm, &name.to_string_lossy(), &to).map_err(|e| e.to_string())?;
                } else { std::fs::copy(src, &to).map_err(io)?; }
                // it brings its own bookkeeping if it has any beside it and that names nothing already here; otherwise it gets some,
                // with an id no other file of the library has (a script asks for a sound or a picture by its id, folders or not)
                let theirs: Option<Value> = std::fs::read_to_string(meta_of(src)).ok().and_then(|t| serde_json::from_str(&t).ok());
                let clash = theirs.as_ref().is_some_and(|m| m["id"].as_str().is_some_and(|i| ids.contains(i)) || m["guid"].as_str().is_some_and(|g| guids.contains(g)));
                match theirs {
                    Some(m) if !clash => {
                        std::fs::copy(meta_of(src), meta_of(&to)).map_err(io)?;
                        if let Some(i) = m["id"].as_str() { ids.insert(i.to_string()); }
                        if let Some(g) = m["guid"].as_str() { guids.insert(g.to_string()); }
                    }
                    _ => { let id = unique_id(&plain_id(&to), &to, &ids); write_meta(&to, &id)?; ids.insert(id); }
                }
                count += 1;
            }
            if count == 0 { return Err("no file was brought in".into()); }
            Ok(format!("brought in {count} file{}", if count == 1 { "" } else { "s" }))
        }
        // a movie clip of the project's source package (one native to SSF2), brought in the way a GIF is: its frames as pictures
        // in a folder named after it, each saying how many of the game's frames it is shown for. `{ name }` brings in a clip the
        // package exports; `{ from, sub, label }` one nested in a clip already in, into a folder inside that one's, playing as it
        // was set to there; `{ folder, first?, last?, play? }` changes how one already in plays (`play: { key, mode, first }` for
        // a clip nested in it) and draws it again, each picture keeping its file and guid. anything about nested clips needs a
        // project whose format has them (`require`)
        "clip" => {
            use ssf2_converter::clip_frames::{ClipDef, Play};
            let defs = crate::native_project::clip_defs(dir);
            let pair = |v: &Value| -> Option<(u16, u16)> { Some((v[0].as_u64()? as u16, v[1].as_u64()? as u16)) };
            let nested = |dir: &Path| crate::native_project::require(dir, "nestedClips").map_err(|e| e.to_string());
            let (folder, mut def, fresh) = if let Some(f) = op["folder"].as_str() {
                (f.to_string(), defs.get(f).cloned().ok_or("that folder is not a clip brought in from the package")?, false)
            } else if let Some(from) = op["from"].as_str() {
                nested(dir)?;
                let parent = defs.get(from).ok_or("that folder is not a clip brought in from the package")?;
                let sub: Vec<(u16, u16)> = op["sub"].as_array().into_iter().flatten().filter_map(pair).collect();
                if sub.is_empty() { return Err("opening a nested clip needs which one".into()); }
                let prefix = format!("{}/", sub.iter().map(|(d, c)| format!("{d}:{c}")).collect::<Vec<_>>().join("/"));
                let mut def = ClipDef { root: parent.root.clone(), path: parent.path.iter().copied().chain(sub.iter().copied()).collect(), ..Default::default() };
                def.nested = parent.nested.iter().filter_map(|(k, v)| k.strip_prefix(&prefix).map(|k| (k.to_string(), *v))).collect();
                // (the clip itself starts where it was set to start inside its parent)
                if let Some(p) = parent.nested.get(prefix.trim_end_matches('/')) { if p.first > 0 { def.first = Some(p.first); } }
                let label = crate::native_project::clip_folder(op["label"].as_str().unwrap_or("clip"));
                (format!("{from}/{label}"), def, true)
            } else {
                let name = op["name"].as_str().ok_or("bringing in a clip needs its name")?;
                (format!("{}/{}", crate::native_project::CLIPS_DIR, crate::native_project::clip_folder(name)), ClipDef::of(name), true)
            };
            if let Some(key) = op["play"]["key"].as_str() {
                nested(dir)?;
                let play: Play = serde_json::from_value(op["play"].clone()).map_err(|e| format!("how the clip plays: {e}"))?;
                if play.blend.is_some() { crate::native_project::require(dir, "blendModes").map_err(|e| e.to_string())?; }
                if play.as_is() { def.nested.remove(key); } else { def.nested.insert(key.to_string(), play); }
            }
            let at = library_path(dir, &folder)?;
            if fresh && at.exists() { return Err(format!("{} is already there", folder.rsplit('/').next().unwrap_or(&folder))); }
            let frame = |k: &str| op.get(k).map(|v| v.as_u64().map(|n| n as usize));
            if let Some(f) = frame("first") { def.first = f; }
            if let Some(l) = frame("last") { def.last = l; }
            let shown = crate::native_project::package_clip(dir, &def).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&at).map_err(io)?;
            let stem = at.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let named = |i: usize| at.join(format!("{stem}_{i:02}.png"));
            for (i, (picture, frames)) in shown.iter().enumerate() {
                let png = named(i);
                picture.save(&png).map_err(|e| e.to_string())?;
                // (a picture drawn again keeps its bookkeeping: the animations placing it name it by its guid)
                if !meta_of(&png).exists() { write_meta(&png, "")?; }
                tag_frames(&meta_of(&png), *frames)?;
            }
            // pictures past the new end go where a deleted file goes
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let mut gone = 0;
            for i in shown.len().. {
                let png = named(i);
                if !png.exists() { break; }
                let to = dir.join(".peptide-trash").join(stamp.to_string()).join(png.strip_prefix(dir).map_err(|e| e.to_string())?);
                if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
                std::fs::rename(&png, &to).map_err(io)?;
                if meta_of(&png).exists() { std::fs::rename(meta_of(&png), meta_of(&to)).map_err(io)?; }
                gone += 1;
            }
            crate::native_project::set_clip_def(dir, &folder, &def).map_err(|e| e.to_string())?;
            let n = shown.len();
            Ok(format!("{} {stem}: {n} picture{}{}", if fresh { "brought in" } else { "drew" }, if n == 1 { "" } else { "s" },
                if gone > 0 { format!(", {gone} no longer drawn moved to .peptide-trash") } else { String::new() }))
        }
        // an entity's animations: `{ op: "animation", entity: <stem>, do: "new" | "duplicate" | "rename" | "delete", name, to }`
        "animation" => {
            let stem = op["entity"].as_str().ok_or("an animation change needs its entity")?;
            let mut files = Vec::new();
            walk(&lib.join("entities"), "entity", &mut files);
            let path = files.iter().find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(stem)).ok_or_else(|| format!("no entity named {stem} in this project"))?;
            let mut entity: Value = serde_json::from_str(&std::fs::read_to_string(path).map_err(io)?).map_err(|e| e.to_string())?;
            let said = animation_op(&mut entity, op)?;
            // what is kept by the animation's name goes with it: its entries in the entity's stats scripts, and the trails listed for it
            let (what, name, to) = (op["do"].as_str().unwrap_or(""), op["name"].as_str().unwrap_or("").trim(), op["to"].as_str().unwrap_or("").trim());
            let scripts = content_scripts(&lib, dir);
            let mut follow: Vec<PathBuf> = ["hitboxStats", "animationStats"].iter().filter_map(|k| entity["id"].as_str().and_then(|id| scripts[*k][id].as_str())).map(|rel| dir.join(rel)).collect();
            follow.dedup();
            for script in follow {
                let Ok(text) = std::fs::read_to_string(&script) else { continue };
                if let Some(changed) = keyed_field(&text, what, name, to) { std::fs::write(&script, changed).map_err(io)?; }
            }
            if what == "rename" {
                if let Some((lister, text)) = trail_scripts(&lib).2 {
                    let changed = trail_moves_renamed(&text, name, to);
                    if changed != text { std::fs::write(&lister, changed).map_err(io)?; }
                }
            }
            if op["do"] == "delete" {
                // (the entity as it was goes to the trash first: an animation taken out is not in any other file)
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let to = dir.join(".peptide-trash").join(stamp.to_string()).join(path.strip_prefix(dir).map_err(|e| e.to_string())?);
                if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
                std::fs::copy(path, &to).map_err(io)?;
            }
            std::fs::write(path, serde_json::to_string_pretty(&entity).map_err(|e| e.to_string())?).map_err(io)?;
            Ok(said)
        }
        // a new entity: `{ op: "entity", path, like }`, empty, of the kind the entity at `like` is (or the project's first)
        "entity" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a new entity needs its path")?)?;
            if path.extension().is_none_or(|e| e != "entity") { return Err("an entity's name ends in .entity".into()); }
            if path.exists() { return Err(format!("{} is already there", path.file_name().unwrap_or_default().to_string_lossy())); }
            let mut files = Vec::new();
            walk(&lib.join("entities"), "entity", &mut files);
            files.sort();
            let like = op["like"].as_str().and_then(|s| files.iter().find(|p| p.file_stem().and_then(|x| x.to_str()) == Some(s))).or(files.first());
            let mut entity = like.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .unwrap_or_else(|| json!({ "export": true, "paletteMap": { "paletteCollection": null, "paletteMap": null }, "pluginMetadata": {}, "plugins": [], "tags": [], "terrains": [], "tilesets": [], "version": 14 }));
            for list in ["animations", "keyframes", "layers", "symbols", "terrains", "tilesets"] { entity[list] = json!([]); }
            entity["guid"] = json!(fresh_guid(&path.display().to_string()));
            entity["id"] = json!(plain_id(&path));
            if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
            let like_id = like.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|e| e["id"].as_str().map(str::to_string));
            let plan = like_id.as_deref().map(|l| content_like(&lib, dir, l, &plain_id(&path), &path)).transpose()?.flatten();
            std::fs::write(&path, serde_json::to_string_pretty(&entity).map_err(|e| e.to_string())?).map_err(io)?;
            let mut said = format!("made {}", path.file_name().unwrap_or_default().to_string_lossy());
            if let Some((manifest, files)) = plan {
                for (file, text, meta) in &files {
                    if let Some(parent) = file.parent() { std::fs::create_dir_all(parent).map_err(io)?; }
                    std::fs::write(file, text).map_err(io)?;
                    std::fs::write(meta_of(file), serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?).map_err(io)?;
                }
                std::fs::write(lib.join("manifest.json"), serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?).map_err(io)?;
                said.push_str(&format!(", its content and {} script{}", files.len(), if files.len() == 1 { "" } else { "s" }));
            }
            Ok(said)
        }
        other => Err(format!("\"{other}\" is not something done to the library")),
    }
}

/// what a new entity needs to be something the game can make, modelled on the content the entity it is like belongs to: the
/// manifest with one more entry (that content's kind and costumes, under the new id), and a script for each one that
/// content names. its stats are that content's own with the new entity named as their sprite; its other stats start
/// empty, and so does its code. None when the entity it is like belongs to no content (art that something else places).
type NewScript = (PathBuf, String, Value);
fn content_like(lib: &Path, project: &Path, like_id: &str, new_id: &str, entity_path: &Path) -> Result<Option<(Value, Vec<NewScript>)>, String> {
    let Some(mut manifest) = std::fs::read_to_string(lib.join("manifest.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return Ok(None) };
    let scripts = content_scripts(lib, project);
    let by_id = |id: &str| scripts["ids"][id].as_str().map(|rel| project.join(rel));
    let sprite = |c: &Value| c["objectStatsId"].as_str().and_then(by_id).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| sprite_named(&t)).or_else(|| c["id"].as_str().map(str::to_string));
    let Some(model) = manifest["content"].as_array().and_then(|a| a.iter().find(|c| c["objectStatsId"].is_string() && sprite(c).as_deref() == Some(like_id)).cloned()) else { return Ok(None) };
    if manifest["content"].as_array().is_some_and(|a| a.iter().any(|c| c["id"] == new_id)) { return Err(format!("the manifest already has content with the id {new_id}")); }
    let model_id = model["id"].as_str().unwrap_or("");
    let folder = lib.join("scripts").join(entity_path.file_stem().unwrap_or_default());
    let mut entry = json!({ "id": new_id, "type": model["type"] });
    let mut files: Vec<NewScript> = Vec::new();
    for (key, value) in model.as_object().into_iter().flatten() {
        let (Some(role), Some(old)) = (key.strip_suffix("Id"), value.as_str()) else { continue };
        if role == "ai" { continue; }                                       // (an ai is content of its own: the new thing has none yet)
        let Some(source) = by_id(old) else { entry[key] = value.clone(); continue };   // (costumes: the palette file is shared)
        let id = if !model_id.is_empty() && old.to_lowercase().starts_with(&model_id.to_lowercase()) { format!("{new_id}{}", &old[model_id.len()..]) }
            else { format!("{new_id}{}{}", role[..1].to_uppercase(), &role[1..]) };
        let file = folder.join(source.file_name().unwrap_or_default());
        if file.exists() { return Err(format!("{} is already there", file.strip_prefix(project).unwrap_or(&file).display())); }
        let text = match role {
            "objectStats" => { let t = std::fs::read_to_string(&source).map_err(|e| e.to_string())?; t.replace(&format!("getContent(\"{like_id}\")"), &format!("getContent(\"{new_id}\")")).replace(&format!("getContent('{like_id}')"), &format!("getContent('{new_id}')")) }
            "script" => String::new(),
            _ => "{\n}\n".to_string(),
        };
        let mut meta = std::fs::read_to_string(format!("{}.meta", source.display())).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_else(|| json!({ "export": true, "language": "hscript", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 1 }));
        meta["guid"] = json!(fresh_guid(&file.display().to_string()));
        meta["id"] = json!(id);
        entry[key] = json!(id);
        files.push((file, text, meta));
    }
    manifest["content"].as_array_mut().ok_or("the manifest has no list of content")?.push(entry);
    Ok(Some((manifest, files)))
}

/// the entity a stats script names as its sprite (`spriteContent: ... getContent("id")`).
fn sprite_named(stats: &str) -> Option<String> {
    let line = stats.lines().find(|l| l.contains("spriteContent"))?;
    let rest = line[line.find("getContent(")? + 11..].trim_start();
    let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
    rest[1..].find(quote).map(|end| rest[1..1 + end].to_string())
}

/// where the field `key` of the outermost object in a script's text is: its name's start and end, where its value ends,
/// and where the comma after it ends (the value's end again if it has none). comments and strings are stepped over.
fn top_field(text: &str, key: &str) -> Option<(usize, usize, usize, usize)> {
    let b = text.as_bytes();
    let (mut i, mut depth, mut found): (usize, i32, Option<(usize, usize)>) = (0, 0, None);
    let mut fresh = false;       // (at the start of a field: just past the object's `{` or a `,`)
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
            b'/' if b.get(i + 1) == Some(&b'*') => { i += 2; while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; } i += 2; continue; }
            q @ (b'"' | b'\'') if !(depth == 1 && fresh && found.is_none()) => { i += 1; while i < b.len() && b[i] != q { if b[i] == b'\\' { i += 1; } i += 1; } }
            b'{' | b'[' | b'(' => { depth += 1; fresh = depth == 1; }
            b'}' | b']' | b')' => { depth -= 1; if depth == 0 { return found.map(|(s, e)| { let end = text[..i].trim_end().len(); (s, e, end, end) }); } }
            b',' if depth == 1 => { if let Some((s, e)) = found { return Some((s, e, text[..i].trim_end().len(), i + 1)); } fresh = true; }
            c if depth == 1 && fresh && found.is_none() && !c.is_ascii_whitespace() => {
                // a field's name, bare or in quotes, then its colon
                let start = i;
                let quoted = c == b'"' || c == b'\'';
                if quoted { i += 1; while i < b.len() && b[i] != c { i += 1; } i += 1; } else { while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') { i += 1; } }
                let name = if quoted { &text[start + 1..i.saturating_sub(1).max(start + 1)] } else { &text[start..i] };
                let mut j = i;
                while j < b.len() && b[j].is_ascii_whitespace() { j += 1; }
                fresh = false;
                if i > start && b.get(j) == Some(&b':') && name == key { found = Some((start, i)); }
                if i == start { i += 1; }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// a stats script with the entry kept under an animation's name renamed, copied under another name, or taken out
/// (`what`: rename, duplicate, delete). None when the script has no such entry.
fn keyed_field(text: &str, what: &str, name: &str, to: &str) -> Option<String> {
    let (ks, ke, ve, end) = top_field(text, name)?;
    let quoted = text[ks..ke].starts_with('"') || text[ks..ke].starts_with('\'');
    let named = |n: &str| if quoted { format!("{}{n}{}", &text[ks..ks + 1], &text[ks..ks + 1]) } else { n.to_string() };
    match what {
        "rename" => Some(format!("{}{}{}", &text[..ks], named(to), &text[ke..])),
        "duplicate" => {
            let indent: String = text[..ks].rsplit('\n').next().unwrap_or("").chars().take_while(|c| c.is_whitespace()).collect();
            let copy = format!("{}{}", named(to), &text[ke..ve]);
            Some(if end > ve { format!("{}\n{indent}{copy},{}", &text[..end], &text[end..]) } else { format!("{},\n{indent}{copy}{}", &text[..ve], &text[ve..]) })
        }
        "delete" => {
            // its own line's lead goes with it; the last field of the object takes the comma before it instead of one after
            let line = text[..ks].rfind('\n').filter(|at| text[*at..ks].trim().is_empty()).unwrap_or(ks);
            if end > ve { Some(format!("{}{}", &text[..line], &text[end..])) }
            else { let before = text[..line].trim_end(); let cut = if before.ends_with(',') { before.len() - 1 } else { line }; Some(format!("{}{}", &text[..cut], &text[ve..])) }
        }
        _ => None,
    }
}

/// the trail list with every entry for the move `name` made an entry for `to` (`move: "name"`, either kind of quote).
fn trail_moves_renamed(text: &str, name: &str, to: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find("move") {
        let after = &rest[at + 4..];
        let value = after.trim_start().strip_prefix(':').map(str::trim_start);
        let hit = value.and_then(|v| ['"', '\''].into_iter().find(|q| v.strip_prefix(*q).and_then(|x| x.strip_prefix(name)).is_some_and(|x| x.starts_with(*q))).map(|q| (v, q)));
        let word_start = at == 0 || !rest.as_bytes()[at - 1].is_ascii_alphanumeric() && rest.as_bytes()[at - 1] != b'_';
        match hit {
            Some((v, q)) if word_start => { let upto = rest.len() - v.len(); out.push_str(&rest[..upto]); out.push(q); out.push_str(to); out.push(q); rest = &v[name.len() + 2..]; }
            _ => { out.push_str(&rest[..at + 4]); rest = after; }
        }
    }
    out.push_str(rest);
    out
}

/// one change to which animations an entity has. a new one is empty; a copy has layers, keyframes and
/// symbols of its own, each with a fresh id; a deleted one takes with it what only it used.
fn animation_op(entity: &mut Value, op: &Value) -> Result<String, String> {
    let name = op["name"].as_str().map(str::trim).unwrap_or("");
    let to = op["to"].as_str().map(str::trim).unwrap_or("");
    let has = |e: &Value, n: &str| e["animations"].as_array().is_some_and(|a| a.iter().any(|x| x["name"] == n));
    let fresh = |seed: &str| fresh_guid(&format!("{seed}|{name}|{to}"));
    let what = op["do"].as_str().unwrap_or("");
    if what != "new" && !has(entity, name) { return Err(format!("no animation named {name}")); }
    if what != "delete" {
        let made = if what == "new" { name } else { to };
        if made.is_empty() { return Err("an animation needs a name".into()); }
        if has(entity, made) { return Err(format!("an animation named {made} is already there")); }
    }
    let at = |e: &Value| e["animations"].as_array().and_then(|a| a.iter().position(|x| x["name"] == name));
    match what {
        "new" => {
            let mut one = entity["animations"].as_array().and_then(|a| a.first().cloned()).unwrap_or_else(|| json!({ "pluginMetadata": {} }));
            one["$id"] = json!(fresh("animation")); one["name"] = json!(name); one["layers"] = json!([]);
            if !entity["animations"].is_array() { entity["animations"] = json!([]); }
            entity["animations"].as_array_mut().ok_or("the entity has no list of animations")?.push(one);
            Ok(format!("made {name}"))
        }
        "rename" => { let i = at(entity).ok_or("gone")?; entity["animations"][i]["name"] = json!(to); Ok(format!("renamed to {to}")) }
        "duplicate" => {
            let i = at(entity).ok_or("gone")?;
            let by_id = |list: &str| -> BTreeMap<String, Value> { entity[list].as_array().into_iter().flatten().filter_map(|v| v["$id"].as_str().map(|k| (k.to_string(), v.clone()))).collect() };
            let (layers, keys, syms) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
            let mut anim = entity["animations"][i].clone();
            let (mut new_layers, mut new_keys, mut new_syms, mut layer_ids) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for lid in anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str()) {
                let Some(mut layer) = layers.get(lid).cloned() else { continue };
                let mut key_ids = Vec::new();
                for kid in layer["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str()) {
                    let Some(mut key) = keys.get(kid).cloned() else { continue };
                    if let Some(mut sym) = key["symbol"].as_str().and_then(|s| syms.get(s)).cloned() {
                        let id = fresh(&format!("symbol|{kid}"));
                        sym["$id"] = json!(id); key["symbol"] = json!(id); new_syms.push(sym);
                    }
                    let id = fresh(&format!("keyframe|{kid}"));
                    key["$id"] = json!(id); key_ids.push(json!(id)); new_keys.push(key);
                }
                let id = fresh(&format!("layer|{lid}"));
                layer["$id"] = json!(id); layer["keyframes"] = json!(key_ids); layer_ids.push(json!(id)); new_layers.push(layer);
            }
            anim["$id"] = json!(fresh("animation")); anim["name"] = json!(to); anim["layers"] = json!(layer_ids);
            entity["animations"].as_array_mut().ok_or("gone")?.insert(i + 1, anim);
            for (list, more) in [("layers", new_layers), ("keyframes", new_keys), ("symbols", new_syms)] { entity[list].as_array_mut().ok_or_else(|| format!("the entity has no list of {list}"))?.extend(more); }
            Ok(format!("made {to}"))
        }
        "delete" => {
            let i = at(entity).ok_or("gone")?;
            let gone = entity["animations"].as_array_mut().ok_or("gone")?.remove(i);
            let ids = |v: &Value| -> std::collections::BTreeSet<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect() };
            // (what another animation still names stays)
            let kept_layers: std::collections::BTreeSet<String> = entity["animations"].as_array().into_iter().flatten().flat_map(|a| ids(&a["layers"])).collect();
            let drop_layers: std::collections::BTreeSet<String> = ids(&gone["layers"]).into_iter().filter(|l| !kept_layers.contains(l)).collect();
            let mut drop_keys = std::collections::BTreeSet::new();
            for l in entity["layers"].as_array().into_iter().flatten() { if l["$id"].as_str().is_some_and(|i| drop_layers.contains(i)) { drop_keys.extend(ids(&l["keyframes"])); } }
            let kept_keys: std::collections::BTreeSet<String> = entity["layers"].as_array().into_iter().flatten().filter(|l| !l["$id"].as_str().is_some_and(|i| drop_layers.contains(i))).flat_map(|l| ids(&l["keyframes"])).collect();
            drop_keys.retain(|k| !kept_keys.contains(k));
            let mut drop_syms = std::collections::BTreeSet::new();
            for k in entity["keyframes"].as_array().into_iter().flatten() { if k["$id"].as_str().is_some_and(|i| drop_keys.contains(i)) { if let Some(s) = k["symbol"].as_str() { drop_syms.insert(s.to_string()); } } }
            let kept_syms: std::collections::BTreeSet<String> = entity["keyframes"].as_array().into_iter().flatten().filter(|k| !k["$id"].as_str().is_some_and(|i| drop_keys.contains(i))).filter_map(|k| k["symbol"].as_str().map(str::to_string)).collect();
            drop_syms.retain(|s| !kept_syms.contains(s));
            for (list, drop) in [("layers", &drop_layers), ("keyframes", &drop_keys), ("symbols", &drop_syms)] {
                if let Some(a) = entity[list].as_array_mut() { a.retain(|v| !v["$id"].as_str().is_some_and(|i| drop.contains(i))); }
            }
            Ok(format!("deleted {name}"))
        }
        other => Err(format!("\"{other}\" is not something done to an animation")),
    }
}

/// where the array a top-level field of an entity holds starts (its `[`) and ends (after its `]`).
fn list_span(text: &str, key: &str) -> Option<(usize, usize)> {
    let open = text.find(&format!("\n  \"{key}\": ["))? + key.len() + 7;
    let b = text.as_bytes();
    let (mut depth, mut i) = (0i32, open);
    while i < b.len() {
        match b[i] {
            b'"' => { i += 1; while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; } }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => { depth -= 1; if depth == 0 { return Some((open, i + 1)); } }
            _ => {}
        }
        i += 1;
    }
    None
}

/// an object as an entity writes one: two spaces a level, its fields in order of name, set in
/// by `indent`.
fn written(value: &Value, indent: &str) -> String {
    let pretty = serde_json::to_string_pretty(value).unwrap_or_default();
    pretty.lines().map(|l| format!("{indent}{l}")).collect::<Vec<_>>().join("\n")
}

/// one more object on the end of a top-level list of the entity.
fn list_push(text: &mut String, key: &str, value: &Value) -> Result<(), String> {
    let (open, end) = list_span(text, key).ok_or_else(|| format!("the entity has no list of {key}"))?;
    let inner = text[open + 1..end - 1].trim_end().len();
    let piece = written(value, "    ");
    if text[open + 1..end - 1].trim().is_empty() { text.replace_range(open..end, &format!("[\n{piece}\n  ]")); }
    else { text.insert_str(open + 1 + inner, &format!(",\n{piece}")); }
    Ok(())
}

/// the object with this id out of the list it is in, with the comma that parted it from its neighbour.
fn list_drop(text: &mut String, id: &str) -> Result<(), String> {
    let (from, to) = object_span(text, id).ok_or_else(|| format!("nothing with the id {id} to take out"))?;
    let start = text[..from].rfind('\n').unwrap_or(from);       // (its own line's start: the line break before it goes too)
    if text[to..].starts_with(',') { text.replace_range(start..to + 1, ""); }
    else {
        // the last of its list: the comma after the one before it has nothing to part now
        let before = text[..start].trim_end();
        let cut = if before.ends_with(',') { before.len() - 1 } else { start };
        text.replace_range(cut..to, "");
    }
    Ok(())
}

/// a list of ids as an object of the entity writes it (`at`: how far in that object's fields are).
fn id_list(ids: &[&str], at: &str) -> String {
    if ids.is_empty() { return "[]".into(); }
    format!("[\n{}\n{at}]", ids.iter().map(|i| format!("{at}  \"{i}\"")).collect::<Vec<_>>().join(",\n"))
}

fn set_field(text: &mut String, id: &str, key: &str, value: &str) -> Result<(), String> {
    let (from, to) = object_span(text, id).ok_or_else(|| format!("nothing with the id {id} to change"))?;
    let changed = with_field(&text[from..to], key, value);
    text.replace_range(from..to, &changed);
    Ok(())
}

/// one animation's layers, keyframes and symbols made to be what `shape` says:
/// `{ animation, layers: [{ id, name, type, kind, hidden, locked, keyframes: [{ id, length, name,
/// code, tweened, symbol: { "$id", ... } | null }] }] }`. what the file has and the shape lacks is
/// taken out; what the shape has and the file lacks is put in, each new layer and keyframe written
/// as one of the same type already in the file is (so it carries every field its kind has), a new
/// symbol as the shape gives it; the lists that name them are rewritten, and a keyframe's length
/// or symbol where they differ. nothing else in the file's text changes.
fn sync_shape(text: &mut String, shape: &Value) -> Result<(), String> {
    let entity: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let name = shape["animation"].as_str().ok_or("a shape needs its animation's name")?;
    let anim = entity["animations"].as_array().into_iter().flatten().find(|a| a["name"] == name).ok_or_else(|| format!("no animation named {name}"))?;
    let by_id = |list: &str| -> BTreeMap<String, &Value> { entity[list].as_array().into_iter().flatten().filter_map(|v| v["$id"].as_str().map(|i| (i.to_string(), v))).collect() };
    let (layers, keys, syms) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
    let ids = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect() };
    let want: Vec<&Value> = shape["layers"].as_array().ok_or("a shape needs its layers")?.iter().collect();
    let meta = "com.fraymakers.FraymakersMetadata";
    let had_layers = ids(&anim["layers"]);
    let want_layers: Vec<&str> = want.iter().filter_map(|l| l["id"].as_str()).collect();
    if want_layers.len() != want.len() { return Err("every layer of a shape needs an id".into()); }

    // what goes: layers the shape no longer has, the keyframes of those and of kept layers that it
    // no longer has, and (below) the symbols nothing shows any more
    let mut gone_keys: Vec<String> = Vec::new();
    let mut gone_layers: Vec<String> = Vec::new();
    for id in &had_layers { if !want_layers.contains(&id.as_str()) { gone_layers.push(id.clone()); if let Some(l) = layers.get(id) { gone_keys.extend(ids(&l["keyframes"])); } } }
    let mut new_layers: Vec<Value> = Vec::new();
    let mut new_keys: Vec<Value> = Vec::new();
    let mut new_syms: Vec<Value> = Vec::new();
    let mut sets: Vec<(String, &str, String)> = Vec::new();        // (id, field, value as written)
    let mut shown: Vec<String> = Vec::new();                       // every symbol the shape shows
    for l in &want {
        let lid = l["id"].as_str().unwrap_or("");
        let ty = l["type"].as_str().unwrap_or("");
        let want_keys: Vec<&Value> = l["keyframes"].as_array().into_iter().flatten().collect();
        let key_ids: Vec<&str> = want_keys.iter().filter_map(|k| k["id"].as_str()).collect();
        if key_ids.len() != want_keys.len() { return Err("every keyframe of a shape needs an id".into()); }
        match layers.get(lid) {
            Some(have) => {
                let had = ids(&have["keyframes"]);
                for k in &had { if !key_ids.contains(&k.as_str()) { gone_keys.push(k.clone()); } }
                if had.iter().map(String::as_str).ne(key_ids.iter().copied()) { sets.push((lid.to_string(), "keyframes", id_list(&key_ids, "      "))); }
            }
            None => {
                // a layer of the same type (the same kind of box or point, if there is one) is what a new one is written as
                let kind = l["kind"].as_str();
                let of_kind = |v: &&Value| kind.is_some() && (v["pluginMetadata"][meta]["collisionBoxType"].as_str() == kind || v["pluginMetadata"][meta]["pointType"].as_str() == kind);
                let like = entity["layers"].as_array().into_iter().flatten().filter(|v| v["type"] == ty);
                let mut made = like.clone().find(of_kind).or_else(|| like.clone().next()).cloned()
                    .unwrap_or_else(|| json!({ "hidden": false, "locked": false, "pluginMetadata": {}, "type": ty }));
                made["$id"] = json!(lid); made["name"] = l["name"].clone(); made["hidden"] = json!(l["hidden"].as_bool().unwrap_or(false)); made["locked"] = json!(l["locked"].as_bool().unwrap_or(false));
                made["keyframes"] = json!(key_ids);
                // (a frame script layer is in the language the page says, else the one it was written as)
                if let Some(lang) = l["language"].as_str() { made["language"] = json!(lang); }
                if let (Some(kind), "COLLISION_BOX") = (kind, ty) {
                    // its number among the boxes of its kind on this animation: the first one free
                    let used: Vec<i64> = had_layers.iter().filter_map(|i| layers.get(i).copied()).chain(new_layers.iter())
                        .filter(|v| v["pluginMetadata"][meta]["collisionBoxType"] == kind).filter_map(|v| v["pluginMetadata"][meta]["index"].as_i64()).collect();
                    let index = (0..).find(|i| !used.contains(i)).unwrap_or(0);
                    made["pluginMetadata"] = json!({ meta: { "collisionBoxType": kind, "index": index } });
                }
                // a line segment layer the editor reads carries its segment type; a new one with none is a structure
                if ty == "LINE_SEGMENT" && made["pluginMetadata"][meta]["lineSegmentType"].is_null() {
                    made["pluginMetadata"] = json!({ meta: { "lineSegmentType": "LINE_SEGMENT_STRUCTURE" } });
                }
                new_layers.push(made);
            }
        }
        for k in want_keys {
            let kid = k["id"].as_str().unwrap_or("");
            let length = k["length"].as_u64().filter(|n| *n >= 1).ok_or("a keyframe is at least one frame long")?;
            let sym = k["symbol"]["$id"].as_str();
            if let Some(sid) = sym { shown.push(sid.to_string()); if !syms.contains_key(sid) && !new_syms.iter().any(|v| v["$id"] == sid) { new_syms.push(k["symbol"].clone()); } }
            let sym_text = sym.map(|i| format!("\"{i}\"")).unwrap_or_else(|| "null".into());
            match keys.get(kid) {
                Some(have) => {
                    if have["length"].as_u64() != Some(length) { sets.push((kid.to_string(), "length", length.to_string())); }
                    if have.get("symbol").is_some() && have["symbol"].as_str() != sym { sets.push((kid.to_string(), "symbol", sym_text)); }
                }
                None => {
                    let mut made = entity["keyframes"].as_array().into_iter().flatten().find(|v| v["type"] == ty).cloned().unwrap_or_else(|| json!({ "pluginMetadata": {}, "type": ty }));
                    made["$id"] = json!(kid); made["length"] = json!(length);
                    match ty {
                        "FRAME_SCRIPT" => { made["code"] = json!(k["code"].as_str().unwrap_or("")); }
                        "LABEL" => { made["name"] = json!(k["name"].as_str().unwrap_or("")); }
                        _ => { made["symbol"] = sym.map(|i| json!(i)).unwrap_or(Value::Null); if made.get("tweened").is_some() { made["tweened"] = json!(k["tweened"].as_bool().unwrap_or(false)); } }
                    }
                    new_keys.push(made);
                }
            }
        }
    }
    // a symbol goes when no keyframe left in the whole file shows it
    let still: Vec<&str> = entity["keyframes"].as_array().into_iter().flatten().filter(|k| !k["$id"].as_str().is_some_and(|i| gone_keys.iter().any(|g| g == i) || want.iter().any(|l| l["keyframes"].as_array().into_iter().flatten().any(|w| w["id"] == i))))
        .filter_map(|k| k["symbol"].as_str()).collect();
    let mut gone_syms: Vec<String> = Vec::new();
    let was_shown = want.iter().flat_map(|l| l["keyframes"].as_array().into_iter().flatten()).filter_map(|w| w["id"].as_str()).filter_map(|i| keys.get(i)).filter_map(|k| k["symbol"].as_str())
        .chain(gone_keys.iter().filter_map(|i| keys.get(i)).filter_map(|k| k["symbol"].as_str()));
    for sid in was_shown { if !shown.iter().any(|s| s == sid) && !still.contains(&sid) && !gone_syms.iter().any(|g| g == sid) { gone_syms.push(sid.to_string()); } }

    for v in &new_syms { if v["type"].as_str().is_none() { return Err("a new symbol needs its type".into()); } list_push(text, "symbols", v)?; }
    for v in &new_keys { list_push(text, "keyframes", v)?; }
    for v in &new_layers { list_push(text, "layers", v)?; }
    for (id, field, value) in &sets { set_field(text, id, field, value)?; }
    if had_layers.iter().map(String::as_str).ne(want_layers.iter().copied()) {
        let aid = anim["$id"].as_str().ok_or("the animation has no id")?;
        set_field(text, aid, "layers", &id_list(&want_layers, "      "))?;
    }
    for id in gone_layers.iter().chain(gone_keys.iter()).chain(gone_syms.iter()) { list_drop(text, id)?; }
    Ok(())
}

/// changes to one entity: each `{ list, id, set: { field: value } }` sets fields of the layer,
/// keyframe or symbol with that id. the values are changed where they stand in the file's
/// text, so not one other byte of it differs (an entity is megabytes of someone's work, and a
/// file written out afresh would reorder its keys and reround its numbers).
fn save_entity(fraytools: &Path, stem: &str, changes: &[&Value]) -> Result<String, String> {
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    let mut files = Vec::new();
    walk(&dir.join("library").join("entities"), "entity", &mut files);
    let path = files.iter().find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(stem)).ok_or_else(|| format!("no entity named {stem} in this project"))?;
    let mut text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    // what the entity itself says first: which palette file and which of its costumes it wears (`{ top: { paletteMap: { paletteCollection, paletteMap } } }`)
    for change in changes.iter().filter(|c| c["top"].is_object()) {
        for (key, value) in change["top"].as_object().into_iter().flatten() {
            let ok = key == "paletteMap" && value.as_object().is_some_and(|o| o.iter().all(|(k, v)| (k == "paletteCollection" || k == "paletteMap") && (v.is_string() || v.is_null())));
            if !ok { return Err(format!("{key} of an entity is not something the editor sets")); }
            let written = if value.as_object().is_some_and(|o| o.is_empty()) { "{}".to_string() } else { written(value, "  ").trim_start().to_string() };
            text = with_field(&text, key, &written);
        }
    }
    // an animation's shape next (layers, keyframes and boxes put in or taken out), then the fields
    for change in changes.iter().filter(|c| c["shape"].is_object()) { sync_shape(&mut text, &change["shape"])?; }
    let entity: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    for change in changes.iter().filter(|c| !c["shape"].is_object() && !c["top"].is_object()) {
        let (Some(list), Some(id), Some(set)) = (change["list"].as_str(), change["id"].as_str(), change["set"].as_object()) else { return Err("an entity change needs a list, an id and what to set".into()) };
        if !entity[list].as_array().is_some_and(|a| a.iter().any(|v| v["$id"].as_str() == Some(id))) { return Err(format!("{stem} has nothing in its {list} with the id {id}")); }
        for (key, value) in set {
            if !settable(list, key, value) { return Err(format!("{key} of {list} is not something the editor sets")); }
            if list == "symbols" && BODY_FIELDS.contains(&key.as_str()) { crate::native_project::require(dir, "collisionBody").map_err(|e| e.to_string())?; }
            let (from, to) = object_span(&text, id).ok_or_else(|| format!("the {list} entry {id} was not found in the file's text"))?;
            let changed = with_field(&text[from..to], key, &serde_json::to_string(value).map_err(|e| e.to_string())?);
            text.replace_range(from..to, &changed);
        }
    }
    // what is written must still be an entity, and whole: every layer, keyframe and symbol something names is there
    let after: Value = serde_json::from_str(&text).map_err(|e| format!("the change would have broken {}: {e}", path.display()))?;
    let have = |list: &str| -> std::collections::BTreeSet<&str> { after[list].as_array().into_iter().flatten().filter_map(|v| v["$id"].as_str()).collect() };
    let (layers, keys, syms) = (have("layers"), have("keyframes"), have("symbols"));
    let named = |list: &str, field: &str| -> Vec<&str> { after[list].as_array().into_iter().flatten().flat_map(|v| v[field].as_array().into_iter().flatten()).filter_map(|x| x.as_str()).collect() };
    if let Some(lost) = named("animations", "layers").into_iter().find(|i| !layers.contains(i)) { return Err(format!("the change would leave an animation naming a layer that is not there ({lost})")); }
    if let Some(lost) = named("layers", "keyframes").into_iter().find(|i| !keys.contains(i)) { return Err(format!("the change would leave a layer naming a keyframe that is not there ({lost})")); }
    if let Some(lost) = after["keyframes"].as_array().into_iter().flatten().filter_map(|k| k["symbol"].as_str()).find(|i| !syms.contains(i)) { return Err(format!("the change would leave a keyframe showing a symbol that is not there ({lost})")); }
    std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path.strip_prefix(dir).unwrap_or(path).display().to_string())
}

/// writes an edit from the viewer into the project. `{ file, text }` replaces one of the
/// project's scripts whole; `{ old, new }` replaces one trail entry where the listing script
/// writes it; `{ add }` puts one more entry at the end of its list; `{ batch: [...] }` does
/// several of those, in order; `{ entity, list, id, set }` sets fields of a layer, keyframe or
/// symbol in an entity. nothing outside the project's scripts and entities is ever written.
pub fn save(fraytools: &Path, edit: &Value) -> Result<String, String> {
    if let Some(batch) = edit["batch"].as_array() {
        let mut files: Vec<String> = Vec::new();
        // changes to an entity are made together, so its file is read and written once
        let mut by_entity: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
        for one in batch {
            match one["entity"].as_str() {
                Some(stem) => by_entity.entry(stem.to_string()).or_default().push(one),
                None => { let f = save(fraytools, one)?; if !files.contains(&f) { files.push(f); } }
            }
        }
        for (stem, changes) in by_entity { files.push(save_entity(fraytools, &stem, &changes)?); }
        return if files.is_empty() { Err("nothing to save".into()) } else { Ok(files.join(", ")) };
    }
    if let Some(stem) = edit["entity"].as_str() { return save_entity(fraytools, stem, &[edit]); }
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    let (scripts, _, lister) = trail_scripts(&dir.join("library"));
    let write = |path: &Path, text: &str| std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()));
    if let (Some(file), Some(text)) = (edit["file"].as_str(), edit["text"].as_str()) {
        // (the project's own file and its manifest are settings: each stays one object, and the manifest keeps its list of content)
        if fraytools.file_name().and_then(|n| n.to_str()) == Some(file) || file == "library/manifest.json" {
            let v: Value = serde_json::from_str(text).map_err(|e| format!("the change would have broken {file}: {e}"))?;
            if !v.is_object() || (file == "library/manifest.json" && !v["content"].is_array()) { return Err(format!("the change would have broken {file}")); }
            write(&dir.join(file), text)?;
            return Ok(file.to_string());
        }
        // (a palette file is the project's too: its costumes' colours are edited as its text, which must stay what it is)
        if file.ends_with(".palettes") {
            let path = library_path(dir, file)?;
            if !path.is_file() { return Err(format!("{file} is not one of this project's palette files")); }
            serde_json::from_str::<Value>(text).map_err(|e| format!("the change would have broken {file}: {e}"))?;
            write(&path, text)?;
            return Ok(file.to_string());
        }
        let path = scripts.iter().find(|p| p.strip_prefix(dir).is_ok_and(|rel| rel == Path::new(file)))
            .ok_or_else(|| format!("{file} is not one of this project's scripts"))?;
        write(path, text)?;
        return Ok(file.to_string());
    }
    let (path, _) = lister.ok_or_else(|| "no script in this project lists trails".to_string())?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let rel = path.strip_prefix(dir).unwrap_or(&path).display().to_string();
    if let Some(entry) = edit["add"].as_str() {
        let added = with_entry_added(&text, entry.trim()).ok_or_else(|| format!("the trail list was not found in {rel}, so the new entry was not written"))?;
        write(&path, &added)?;
        return Ok(rel);
    }
    if let Some(old) = edit["remove"].as_str() {
        let left = with_entry_removed(&text, old).ok_or_else(|| format!("the entry is not written in {rel} exactly as shown (a comment inside it, or the same entry twice): take it out of that file itself"))?;
        write(&path, &left)?;
        return Ok(rel);
    }
    let (Some(old), Some(new)) = (edit["old"].as_str(), edit["new"].as_str()) else { return Err("nothing to save".into()) };
    if text.matches(old).count() != 1 {
        return Err(format!("the entry is not written in {rel} exactly as shown (a comment inside it, or the same entry twice): edit that file itself"));
    }
    write(&path, &text.replacen(old, new, 1))?;
    Ok(rel)
}

fn box_key(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_uppercase().replace("BOX", "").replace('_', "")
}

/// a listed move as the entity holds it: per frame, the pictures shown and every collision
/// box, by box type. also the asset ids of the pictures it shows.
pub(crate) fn move_data(entities: &[(PathBuf, Value)], name: &str) -> Option<(Value, Vec<String>, Option<(String, String)>)> {
    // the entity whose animation of this name places custom boxes, else the first with the name
    let has = |e: &Value| e["animations"].as_array().is_some_and(|a| a.iter().any(|x| x["name"].as_str() == Some(name)));
    let (path, entity) = entities.iter().filter(|(_, e)| has(e))
        .max_by_key(|(_, e)| custom_boxes(e, name))?;
    let anim = entity["animations"].as_array()?.iter().find(|a| a["name"].as_str() == Some(name))?;
    let (mut data, images) = animation_data(entity, anim)?;
    data["entity"] = json!(path.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
    data["entityId"] = entity["id"].clone();
    data["name"] = json!(name);
    let costume = entity["paletteMap"]["paletteCollection"].as_str().zip(entity["paletteMap"]["paletteMap"].as_str())
        .map(|(c, m)| (c.to_string(), m.to_string()));
    Some((data, images, costume))
}

/// one animation of an entity. per frame: the pictures shown (`frames`, indexing `syms`), each
/// collision box's corners (`boxes`) and the box as the entity states it (`raw`), by box type,
/// and the top of its hurt boxes (`hurtTop`).
fn animation_data(entity: &Value, anim: &Value) -> Option<(Value, Vec<String>)> {
    let by_id = |key: &str| -> HashMap<&str, &Value> {
        entity[key].as_array().map(|a| a.iter().filter_map(|v| v["$id"].as_str().map(|id| (id, v))).collect()).unwrap_or_default()
    };
    let (layers, keyframes, symbols) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
    let mut syms: Vec<Value> = Vec::new();
    let mut frames: Vec<Vec<usize>> = Vec::new();
    let mut boxes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut raw: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut images: Vec<String> = Vec::new();
    // the top of each frame's hurt boxes: where the game puts the fighter's head on that frame
    let mut hurt_top: Vec<Option<f64>> = Vec::new();
    let mut total = 0usize;
    // every layer as the file has it, in the file's order: its keyframes (where each starts, how
    // long it holds, the symbol it shows, a label's name, a frame script's code) for the timeline
    let mut all_layers: Vec<Value> = Vec::new();
    for lid in anim["layers"].as_array()? {
        let Some(layer) = lid.as_str().and_then(|id| layers.get(id)) else { continue };
        let mut start = 0u64;
        let frames_of: Vec<Value> = layer["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str().and_then(|id| keyframes.get(id))).map(|kf| {
            let length = kf["length"].as_u64().unwrap_or(1);
            let symbol = kf["symbol"].as_str().and_then(|id| symbols.get(id)).map(|s| (*s).clone()).unwrap_or(Value::Null);
            let one = json!({ "id": kf["$id"], "start": start, "length": length, "symbol": symbol, "name": kf["name"], "code": kf["code"], "tweened": kf["tweened"], "tweenType": kf["tweenType"], "pluginMetadata": kf["pluginMetadata"] });
            start += length;
            one
        }).collect();
        let meta = layer["pluginMetadata"].as_object().and_then(|m| m.values().next());
        let kind = meta.and_then(|m| ["collisionBoxType", "pointType", "containerType", "lineSegmentType"].iter().find_map(|k| m[*k].as_str()));
        all_layers.push(json!({ "id": layer["$id"], "name": layer["name"], "type": layer["type"], "hidden": layer["hidden"].as_bool().unwrap_or(false),
            "locked": layer["locked"].as_bool().unwrap_or(false), "kind": kind, "index": meta.and_then(|m| m["index"].as_u64()), "keyframes": frames_of,
            "language": layer["language"].as_str().filter(|l| !l.is_empty()) }));
        let kind = layer["type"].as_str().unwrap_or("");
        let box_type = layer["pluginMetadata"].as_object().and_then(|m| m.values().find_map(|v| v["collisionBoxType"].as_str()));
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
                        if frames.len() <= f { frames.resize(f + 1, Vec::new()); }
                        frames[f].push(held.unwrap());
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
    hurt_top.resize(total, None);
    for list in boxes.values_mut().chain(raw.values_mut()) { list.resize(total, Value::Null); }
    Some((json!({ "total": total, "syms": syms, "frames": frames, "boxes": boxes, "raw": raw, "hurtTop": hurt_top, "layers": all_layers }), images))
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
fn content_scripts(lib: &Path, project: &Path) -> Value {
    let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut by_id: BTreeMap<String, String> = BTreeMap::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().is_some_and(|x| x == "hx") { out.push(p); } }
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
    // a project native to SSF2 keeps each fighter's declared hit stats as a file of its own, named for the fighter
    if crate::native_project::native_of(project) == crate::native_project::Native::Ssf2 {
        for id in manifest["content"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str()) {
            let rel = crate::native_project::stats_file(id);
            if project.join(&rel).is_file() { hits.entry(id.to_string()).or_insert(json!(rel)); }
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
    json!({ "scripts": out, "roles": roles, "names": names, "hitboxStats": hits, "animationStats": anim_stats, "ids": by_id })
}

fn run_data(lib: &Path, scripts: &[PathBuf], controller: Option<&Path>, lister: Option<&Path>, listed: &[String], moves: &BTreeMap<String, Value>,
            entities: &[(PathBuf, Value)]) -> (Value, Vec<String>, Vec<String>) {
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
        if let Ok(code) = std::fs::read_to_string(path) {
            objects.insert(id.to_string(), json!(code));
            paths.insert(id.to_string(), json!(path.strip_prefix(project).unwrap_or(path).display().to_string()));
        }
    }
    let content_of = |path: &Path| meta_id(path).and_then(|sid| content.iter().find(|c| c["scriptId"].as_str() == Some(sid.as_str())).copied());
    let start = controller.and_then(content_of).and_then(|c| c["id"].as_str().map(str::to_string));
    if start.is_none() && lister.is_some() { problems.push("the manifest declares no object for the settings script, so the trails are not run".into()); }

    let mut stats = serde_json::Map::new();
    match lister.and_then(content_of).and_then(|c| c["objectStatsId"].as_str()).and_then(script_of).and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(text) => for line in strip_comments(&text).lines() {
            let Some((key, value)) = line.split_once(':') else { continue };
            let key = key.trim();
            if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') { continue; }
            if let Ok(n) = value.trim().trim_end_matches(',').trim().parse::<f64>() { stats.insert(key.to_string(), json!(n)); }
        },
        None if lister.is_none() => {}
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

/// whether the game reads a box layer of this kind under this name: it takes the boxes of a layer
/// whose name starts with the kind as FrayTools names it (`customboxb0` for CUSTOM_BOX_B), no other.
pub fn game_reads(kind: &str, name: &str) -> bool {
    name.starts_with(&kind.to_lowercase().replace('_', ""))
}

/// the custom box kinds each animation of an entity has a layer of, by the animation's name:
/// what the editor needs to tell a box a trail may take from one something else already uses.
fn custom_kinds(entity: &Value) -> Value {
    let kind_of = |l: &Value| l["pluginMetadata"].as_object().and_then(|m| m.values().find_map(|v| v["collisionBoxType"].as_str()))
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
        .filter(|l| l["pluginMetadata"].as_object().is_some_and(|m| m.values().any(|v| v["collisionBoxType"].as_str().is_some_and(|t| t.contains("CUSTOM")))))
        .map(|l| l["keyframes"].as_array().map_or(0, |k| k.len())).sum()
}

/// a collision box's four corners in animation units: its rectangle turned about its pivot.
/// the kinds of tween a keyframe can name
pub const TWEENS: [&str; 13] = ["LINEAR", "EASE_IN_QUAD", "EASE_OUT_QUAD", "EASE_IN_OUT_QUAD", "EASE_IN_CUBIC", "EASE_OUT_CUBIC", "EASE_IN_OUT_CUBIC",
    "EASE_IN_QUART", "EASE_OUT_QUART", "EASE_IN_OUT_QUART", "EASE_IN_QUINT", "EASE_OUT_QUINT", "EASE_IN_OUT_QUINT"];

fn box_corners(s: &Value) -> Value {
    let n = |k: &str, d: f64| s[k].as_f64().unwrap_or(d);
    let (x, y, w, h, px, py) = (n("x", 0.0), n("y", 0.0), n("scaleX", 0.0), n("scaleY", 0.0), n("pivotX", 0.0), n("pivotY", 0.0));
    let (sin, cos) = n("rotation", 0.0).to_radians().sin_cos();
    let corner = |cx: f64, cy: f64| json!([
        ((x + px + (cx - px) * cos - (cy - py) * sin) * 100.0).round() / 100.0,
        ((y + py + (cx - px) * sin + (cy - py) * cos) * 100.0).round() / 100.0,
    ]);
    json!([corner(0.0, 0.0), corner(w, 0.0), corner(w, h), corner(0.0, h)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gif_comes_in_as_its_frames_each_with_how_long_it_shows() {
        use image::{Delay, Frame, RgbaImage};
        let dir = std::env::temp_dir().join(format!("peptide-gif-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("library")).unwrap();
        std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
        // three frames of 4 by 2: shown 100 ms, 50 ms and 200 ms
        let gif = dir.join("spark.gif");
        {
            let mut enc = image::codecs::gif::GifEncoder::new(std::fs::File::create(&gif).unwrap());
            for (i, ms) in [100u32, 50, 200].iter().enumerate() {
                let img = RgbaImage::from_pixel(4, 2, image::Rgba([i as u8 * 80, 0, 0, 255]));
                enc.encode_frame(Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(*ms, 1))).unwrap();
            }
        }
        let said = library_op(&dir.join("p.fraytools"), &json!({ "op": "import", "into": "library", "files": [gif.display().to_string()] })).unwrap();
        assert!(said.contains('3'), "{said}");
        let rel: Vec<String> = (0..3).map(|i| format!("library/sprites/spark/spark_{i:02}.png")).collect();
        for r in &rel { assert!(dir.join(r).is_file(), "{r}"); }
        let placed: Value = serde_json::from_str(&place_json(&dir.join("p.fraytools"), &rel).unwrap()).unwrap();
        let frames: Vec<u64> = placed.as_array().unwrap().iter().map(|p| p["frames"].as_u64().unwrap()).collect();
        // 100 ms is 6 of the game's frames, 50 is 3, 200 is 12; each has a guid of its own
        assert_eq!(frames, vec![6, 3, 12]);
        let guids: std::collections::HashSet<&str> = placed.as_array().unwrap().iter().map(|p| p["guid"].as_str().unwrap()).collect();
        assert_eq!(guids.len(), 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn files_brought_into_the_library_go_by_kind_with_ids_of_their_own() {
        let dir = std::env::temp_dir().join(format!("peptide-import-{}", std::process::id()));
        let out = dir.join("outside");
        std::fs::create_dir_all(dir.join("library").join("audio").join("zelda")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
        // a sound already there, with the id "jump"
        std::fs::write(dir.join("library/audio/zelda/jump.wav"), b"RIFF").unwrap();
        std::fs::write(dir.join("library/audio/zelda/jump.wav.meta"), r#"{"id":"jump","guid":"g1"}"#).unwrap();
        std::fs::write(out.join("jump.wav"), b"RIFF").unwrap();
        std::fs::write(out.join("spark.png"), b"PNG").unwrap();
        let files = json!([out.join("jump.wav").display().to_string(), out.join("spark.png").display().to_string()]);
        library_op(&dir.join("p.fraytools"), &json!({ "op": "import", "into": "library", "files": files })).unwrap();
        let id = |p: &str| -> String { serde_json::from_str::<Value>(&std::fs::read_to_string(dir.join(format!("{p}.meta"))).unwrap()).unwrap()["id"].as_str().unwrap().to_string() };
        // each went to the folder of its kind, and the second jump has an id of its own
        assert_eq!(id("library/audio/jump.wav"), "audio_jump");
        // (a picture is known by its guid, as the editor has it: its id stays blank)
        assert_eq!(id("library/sprites/spark.png"), "");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_sound_in_the_library_comes_with_its_shape_and_length() {
        // a project holding a half-second 1 kHz tone at 22050 Hz, mono
        let dir = std::env::temp_dir().join(format!("peptide-sound-{}", std::process::id()));
        let audio = dir.join("library").join("audio");
        std::fs::create_dir_all(&audio).unwrap();
        std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
        let rate = 22050u32;
        let samples: Vec<i16> = (0..rate / 2).map(|i| ((i as f32 * 2.0 * std::f32::consts::PI * 1000.0 / rate as f32).sin() * 16000.0) as i16).collect();
        let data = samples.len() * 2;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF"); w.extend_from_slice(&((36 + data) as u32).to_le_bytes()); w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes()); w.extend_from_slice(&(rate * 2).to_le_bytes()); w.extend_from_slice(&2u16.to_le_bytes()); w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data"); w.extend_from_slice(&(data as u32).to_le_bytes());
        for s in &samples { w.extend_from_slice(&s.to_le_bytes()); }
        std::fs::write(audio.join("tone.wav"), &w).unwrap();
        let out: Value = serde_json::from_str(&file_json(&dir.join("p.fraytools"), "library/audio/tone.wav").unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let sound = &out["sound"];
        assert!((sound["seconds"].as_f64().unwrap() - 0.5).abs() < 0.01, "{sound}");
        assert_eq!(sound["rate"], 22050);
        assert_eq!(sound["channels"], 1);
        let peaks = sound["peaks"].as_array().unwrap();
        assert_eq!(peaks.len(), SOUND_PEAKS * 2);
        // a steady tone at about half of full scale: that is its loudest and quietest, and no column is flat
        let v: Vec<f64> = peaks.iter().map(|p| p.as_f64().unwrap()).collect();
        let (lo, hi) = (v.iter().cloned().fold(1.0, f64::min), v.iter().cloned().fold(-1.0, f64::max));
        assert!((hi - 0.488).abs() < 0.02 && (lo + 0.488).abs() < 0.02, "{lo} {hi}");
        assert!(v.chunks(2).all(|p| p[1] - p[0] > 0.1));
        // a WAV plays as it is: no plain copy is made of it
        assert!(out["play"].is_null() && out["url"].as_str().unwrap().starts_with("data:audio/wav"));
    }

    #[test]
    fn a_tween_is_worked_out_as_the_packer_writes_it() {
        let entity = json!({
            "animations": [{ "name": "a", "layers": ["L"] }],
            "layers": [{ "$id": "L", "name": "hitbox0", "type": "COLLISION_BOX", "keyframes": ["k1", "k2"], "pluginMetadata": { "x": { "collisionBoxType": "HIT_BOX" } } }],
            "keyframes": [
                { "$id": "k1", "length": 4, "symbol": "s1", "tweened": true, "tweenType": "LINEAR", "pluginMetadata": { fra_pack::PEPTIDE_META: { "tweenStep": 2 } } },
                { "$id": "k2", "length": 1, "symbol": "s2", "tweened": false, "tweenType": "LINEAR" },
            ],
            "symbols": [{ "$id": "s1", "x": 0.0, "y": 0.0, "scaleX": 10.0, "scaleY": 10.0, "rotation": 0.0 }, { "$id": "s2", "x": 8.0, "y": 0.0, "scaleX": 10.0, "scaleY": 10.0, "rotation": 0.0 }],
        });
        let (data, _) = animation_data(&entity, &entity["animations"][0]).unwrap();
        let x: Vec<f64> = data["raw"]["HIT"].as_array().unwrap().iter().map(|r| r["x"].as_f64().unwrap()).collect();
        assert_eq!(x, vec![0.0, 0.0, 4.0, 4.0, 8.0], "moved on every second frame, then the keyframe it reaches");
        assert!(settable("keyframes", "tweened", &json!(true)) && settable("keyframes", "tweenType", &json!("EASE_OUT_QUINT")) && settable("keyframes", "pluginMetadata", &json!({})));
        assert!(!settable("keyframes", "tweenType", &json!("BOUNCE")));
        assert!(BODY_FIELDS.iter().all(|f| settable("symbols", f, &json!(12.5))) && !settable("symbols", "head", &json!("tall")));
        assert!(settable("symbols", "points", &json!([-50.0, 0.0, 50, 0])) && settable("symbols", "pluginMetadata", &json!({})));
        assert!(!settable("symbols", "points", &json!([1, 2, 3])) && !settable("symbols", "points", &json!([1, 2])));
    }

    #[test]
    fn a_new_entity_gets_the_content_and_scripts_of_the_one_it_is_like() {
        let dir = std::env::temp_dir().join(format!("peptide-newentity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts/Shot")).unwrap();
        std::fs::create_dir_all(dir.join("library/entities")).unwrap();
        for (file, id, text) in [("Stats", "heroShotStats", "{ spriteContent: self.getResource().getContent(\"shotSprite\"), gravity: 1 }"), ("HitboxStats", "heroShotHitboxStats", "{ fly: { hitbox0: { damage: 4 } } }"), ("Script", "heroShotScript", "var a = 1;")] {
            std::fs::write(dir.join(format!("library/scripts/Shot/{file}.hx")), text).unwrap();
            std::fs::write(dir.join(format!("library/scripts/Shot/{file}.hx.meta")), format!(r#"{{"guid":"g-{file}","id":"{id}","language":"hscript"}}"#)).unwrap();
        }
        std::fs::write(dir.join("library/manifest.json"), r#"{"resourceId":"hero","content":[{"id":"heroShot","type":"projectile","name":"Shot","scriptId":"heroShotScript","objectStatsId":"heroShotStats","hitboxStatsId":"heroShotHitboxStats","costumesId":"heroCostumes","aiId":"x"}]}"#).unwrap();
        std::fs::write(dir.join("library/entities/Shot.entity"), r#"{"id":"shotSprite","animations":[{"$id":"a","name":"fly","layers":[]}],"layers":[],"keyframes":[],"symbols":[],"pluginMetadata":{"p":{"objectType":"PROJECTILE"}}}"#).unwrap();
        std::fs::write(dir.join("library/entities/Art.entity"), r#"{"id":"art","animations":[],"layers":[],"keyframes":[],"symbols":[]}"#).unwrap();
        let project = dir.join("hero.fraytools");
        std::fs::write(&project, "{}").unwrap();
        let said = library_op(&project, &json!({ "op": "entity", "path": "library/entities/Bolt.entity", "like": "Shot" })).unwrap();
        assert!(said.contains("3 scripts"), "{said}");
        let made: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/entities/Bolt.entity")).unwrap()).unwrap();
        assert!(made["id"] == "Bolt" && made["animations"] == json!([]) && made["pluginMetadata"]["p"]["objectType"] == "PROJECTILE");
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["content"][1], json!({ "id": "Bolt", "type": "projectile", "scriptId": "BoltScript", "objectStatsId": "BoltStats", "hitboxStatsId": "BoltHitboxStats", "costumesId": "heroCostumes" }));
        assert_eq!(std::fs::read_to_string(dir.join("library/scripts/Bolt/Stats.hx")).unwrap(), "{ spriteContent: self.getResource().getContent(\"Bolt\"), gravity: 1 }");
        assert_eq!((std::fs::read_to_string(dir.join("library/scripts/Bolt/HitboxStats.hx")).unwrap().as_str(), std::fs::read_to_string(dir.join("library/scripts/Bolt/Script.hx")).unwrap().as_str()), ("{\n}\n", ""));
        let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/scripts/Bolt/Stats.hx.meta")).unwrap()).unwrap();
        assert!(meta["id"] == "BoltStats" && meta["guid"] != "g-Stats" && meta["language"] == "hscript");
        // the reader now knows whose hit boxes the new stats are
        let data: Value = serde_json::from_str(&view(&project, false, &[]).unwrap()).unwrap();
        assert_eq!(data["hitboxStats"]["Bolt"], "library/scripts/Bolt/HitboxStats.hx");
        // one like art that belongs to no content is only the entity
        let plain = library_op(&project, &json!({ "op": "entity", "path": "library/entities/Glow.entity", "like": "Art" })).unwrap();
        assert!(!plain.contains("script") && !dir.join("library/scripts/Glow").exists());
        // and an animation renamed takes its stats with it
        library_op(&project, &json!({ "op": "animation", "entity": "Shot", "do": "rename", "name": "fly", "to": "soar" })).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("library/scripts/Shot/HitboxStats.hx")).unwrap(), "{ soar: { hitbox0: { damage: 4 } } }");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_kept_by_an_animations_name_follows_it() {
        let stats = "// stats\n{\n\t// a jab {\n\tjab1: {\n\t\thitbox0: { damage: 2, limb: \"a,b}\" }\n\t},\n\tjab2: { hitbox0: { damage: 3 } },\n\t\"dash\": { }\n}\n";
        assert_eq!(keyed_field(stats, "rename", "jab1", "poke").unwrap(), stats.replace("jab1:", "poke:"));
        assert_eq!(keyed_field(stats, "rename", "dash", "run").unwrap(), stats.replace("\"dash\"", "\"run\""));
        assert!(keyed_field(stats, "rename", "hitbox0", "x").is_none() && keyed_field(stats, "rename", "damage", "x").is_none());
        let copied = keyed_field(stats, "duplicate", "jab2", "jab3").unwrap();
        assert!(copied.contains("\tjab2: { hitbox0: { damage: 3 } },\n\tjab3: { hitbox0: { damage: 3 } },\n\t\"dash\""));
        let last = keyed_field(stats, "duplicate", "dash", "roll").unwrap();
        assert!(last.contains("\t\"dash\": { },\n\t\"roll\": { }\n}"));
        assert_eq!(keyed_field(stats, "delete", "jab2", "").unwrap(), stats.replace("\n\tjab2: { hitbox0: { damage: 3 } },", ""));
        assert_eq!(keyed_field(stats, "delete", "dash", "").unwrap(), stats.replace(",\n\t\"dash\": { }", ""));
        let list = "exports.trails = [ { move: \"jab1\", mode: A }, { move:'jab1' }, { move: \"jab12\" }, { remove: \"jab1\" } ];";
        assert_eq!(trail_moves_renamed(list, "jab1", "poke"), "exports.trails = [ { move: \"poke\", mode: A }, { move:'poke' }, { move: \"jab12\" }, { remove: \"jab1\" } ];");
    }

    #[test]
    fn animations_are_made_copied_renamed_and_deleted() {
        let mut e = json!({ "animations": [{ "$id": "a", "name": "idle", "layers": ["l"], "pluginMetadata": {} }], "layers": [{ "$id": "l", "keyframes": ["k"], "name": "Image", "type": "IMAGE" }],
            "keyframes": [{ "$id": "k", "length": 4, "symbol": "s" }], "symbols": [{ "$id": "s", "x": 3 }] });
        animation_op(&mut e, &json!({ "do": "duplicate", "name": "idle", "to": "walk" })).unwrap();
        assert_eq!((e["animations"].as_array().unwrap().len(), e["layers"].as_array().unwrap().len(), e["keyframes"].as_array().unwrap().len(), e["symbols"].as_array().unwrap().len()), (2, 2, 2, 2));
        let copy = &e["animations"][1];
        assert!(copy["name"] == "walk" && copy["$id"] != "a" && copy["layers"][0] != "l");
        // the copy names layers, keyframes and symbols of its own
        let layer = e["layers"].as_array().unwrap().iter().find(|l| l["$id"] == copy["layers"][0]).unwrap();
        let key = e["keyframes"].as_array().unwrap().iter().find(|k| k["$id"] == layer["keyframes"][0]).unwrap();
        assert!(key["$id"] != "k" && key["symbol"] != "s" && key["length"] == 4);
        assert_eq!(e["symbols"].as_array().unwrap().iter().find(|s| s["$id"] == key["symbol"]).unwrap()["x"], 3);
        assert!(animation_op(&mut e, &json!({ "do": "rename", "name": "walk", "to": "idle" })).is_err());
        animation_op(&mut e, &json!({ "do": "rename", "name": "walk", "to": "run" })).unwrap();
        animation_op(&mut e, &json!({ "do": "new", "name": "jump" })).unwrap();
        assert!(e["animations"][2]["name"] == "jump" && e["animations"][2]["layers"] == json!([]));
        animation_op(&mut e, &json!({ "do": "delete", "name": "run" })).unwrap();
        // the first one's own layer, keyframe and symbol are all that is left
        assert_eq!((e["layers"].clone(), e["keyframes"][0]["$id"].clone(), e["symbols"][0]["$id"].clone(), e["symbols"].as_array().unwrap().len()), (json!([{ "$id": "l", "keyframes": ["k"], "name": "Image", "type": "IMAGE" }]), json!("k"), json!("s"), 1));
        assert!(animation_op(&mut e, &json!({ "do": "delete", "name": "run" })).is_err());
    }

    #[test]
    fn a_project_that_lists_no_trails_still_opens() {
        let dir = std::env::temp_dir().join(format!("peptide-notrails-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
        std::fs::create_dir_all(dir.join("library/entities")).unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Script.hx"), "var a = 1;").unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Script.hx.meta"), r#"{"guid":"g-script","id":"heroScript"}"#).unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Stats.hx"), "{ spriteContent: self.getResource().getContent(\"heroSprite\") }").unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Stats.hx.meta"), r#"{"guid":"g-stats","id":"heroStats"}"#).unwrap();
        std::fs::write(dir.join("library/scripts/Hero/HitboxStats.hx"), "{}").unwrap();
        std::fs::write(dir.join("library/scripts/Hero/HitboxStats.hx.meta"), r#"{"guid":"g-hit","id":"heroHitboxStats"}"#).unwrap();
        std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","type":"character","scriptId":"heroScript","objectStatsId":"heroStats","hitboxStatsId":"heroHitboxStats"}]}"#).unwrap();
        std::fs::write(dir.join("library/entities/Hero.entity"), r#"{"id":"heroSprite","animations":[{"$id":"a","name":"idle","layers":[]}],"layers":[],"keyframes":[],"symbols":[],"paletteMap":{}}"#).unwrap();
        let project = dir.join("hero.fraytools");
        std::fs::write(&project, "{}").unwrap();
        let data: Value = serde_json::from_str(&view(&project, false, &["idle".to_string()]).unwrap()).unwrap();
        assert!(data["script"].is_null() && data["entries"].as_array().unwrap().is_empty() && data["problems"].as_array().unwrap().is_empty());
        assert_eq!(data["entities"][0]["animations"], json!(["idle"]));
        assert!(data["moves"]["idle"].is_object());
        // the hit boxes' stats are found by the entity the content's stats name as their sprite
        assert_eq!(data["hitboxStats"]["heroSprite"], "library/scripts/Hero/HitboxStats.hx");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fraymakers_project_is_refused_what_its_files_cannot_carry() {
        let dir = std::env::temp_dir().join(format!("peptide-nest-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("library")).unwrap();
        let project = dir.join("p.fraytools");
        std::fs::write(&project, "{}").unwrap();
        for op in [json!({ "op": "clip", "from": "library/sprites/clips/a", "sub": [[1, 2]], "label": "b" }),
                   json!({ "op": "clip", "folder": "library/sprites/clips/a", "play": { "key": "1:2", "mode": "loop" } })] {
            let said = library_op(&project, &op).unwrap_err();
            assert!(said.contains("nestedClips") || said.contains("not a clip"), "{said}");
        }
        let said = library_op(&project, &json!({ "op": "clip", "from": "library/sprites/clips/a", "sub": [[1, 2]] })).unwrap_err();
        assert!(said.contains("cannot have nestedClips"), "{said}");
        assert!(clip_nested(&project, "library/sprites/clips/a", &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_native_to_ssf2_shows_its_declared_hit_stats_and_its_own_language() {
        let dir = std::env::temp_dir().join(format!("peptide-ssf2native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts/Source")).unwrap();
        std::fs::create_dir_all(dir.join("library/entities")).unwrap();
        std::fs::create_dir_all(dir.join("library/stats")).unwrap();
        std::fs::write(dir.join("peptide.json"), r#"{"native":"ssf2"}"#).unwrap();
        std::fs::write(dir.join("library/scripts/Source/Hero.hx"), "package { public class Hero {} }").unwrap();
        std::fs::write(dir.join("library/scripts/Source/Hero.hx.meta"), r#"{"guid":"g-src","id":"Hero","language":"as3"}"#).unwrap();
        std::fs::write(dir.join("library/stats/hero.json"), r#"{"attacks":{"idle":{"hitboxes":[{"__box":0,"damage":3}],"stats":{}}}}"#).unwrap();
        std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","type":"character","hitboxStatsId":"heroHitboxStats"}]}"#).unwrap();
        std::fs::write(dir.join("library/entities/Hero.entity"), r#"{"id":"hero","animations":[{"$id":"a","name":"idle","layers":[]}],"layers":[],"keyframes":[],"symbols":[],"paletteMap":{}}"#).unwrap();
        let project = dir.join("hero.fraytools");
        std::fs::write(&project, "{}").unwrap();
        let data: Value = serde_json::from_str(&view(&project, false, &["idle".to_string()]).unwrap()).unwrap();
        assert_eq!(data["native"], "ssf2");
        assert_eq!(data["hitboxStats"]["hero"], "library/stats/hero.json");
        let source = data["files"].as_array().unwrap().iter().find(|f| f["path"] == "library/scripts/Source/Hero.hx").unwrap();
        assert_eq!(source["language"], "as3");
        // (the same files in a project not native to SSF2 are only files)
        std::fs::remove_file(dir.join("peptide.json")).unwrap();
        let data: Value = serde_json::from_str(&view(&project, false, &["idle".to_string()]).unwrap()).unwrap();
        assert!(data["hitboxStats"]["hero"].is_null());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_librarys_files_are_made_renamed_brought_in_and_trashed() {
        let dir = std::env::temp_dir().join(format!("peptide-libop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
        std::fs::create_dir_all(dir.join("library/sprites")).unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Script.hx"), "var a = 1;").unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Script.hx.meta"), r#"{"export":true,"guid":"g-script","id":"heroScript","language":"hscript","pluginMetadata":{"p":{"objectType":"CHARACTER","version":"0.3.0"}},"plugins":["p"],"tags":[],"version":1}"#).unwrap();
        std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","scriptId":"heroScript"}]}"#).unwrap();
        let project = dir.join("hero.fraytools");
        std::fs::write(&project, "{}").unwrap();
        // a new script is written as the one beside it is, with a guid and an id of its own and no kind yet
        library_op(&project, &json!({ "op": "new", "path": "library/scripts/Hero/Helper.hx" })).unwrap();
        let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/scripts/Hero/Helper.hx.meta")).unwrap()).unwrap();
        assert_eq!((meta["id"].as_str(), meta["language"].as_str()), (Some("Helper"), Some("hscript")));
        assert!(meta["guid"].as_str().unwrap() != "g-script" && meta["guid"].as_str().unwrap().len() == 36);
        assert!(meta["pluginMetadata"]["p"].get("objectType").is_none() && meta["pluginMetadata"]["p"]["version"] == "0.3.0");
        assert!(library_op(&project, &json!({ "op": "new", "path": "library/scripts/Hero/Helper.hx" })).is_err());
        assert!(library_op(&project, &json!({ "op": "new", "path": "library/../outside.hx" })).is_err());
        // a rename takes the bookkeeping along; the manifest names the script by id, so nothing else changes
        library_op(&project, &json!({ "op": "rename", "from": "library/scripts/Hero/Script.hx", "to": "library/scripts/Hero/Main.hx" })).unwrap();
        assert!(dir.join("library/scripts/Hero/Main.hx.meta").exists() && !dir.join("library/scripts/Hero/Script.hx").exists());
        assert_eq!(file_references(&project, "library/scripts/Hero/Main.hx").unwrap(), 1);
        // a file from outside comes in with bookkeeping made for it
        let outside = dir.join("pic.png");
        std::fs::write(&outside, [0u8; 4]).unwrap();
        library_op(&project, &json!({ "op": "import", "into": "library/sprites", "files": [outside.display().to_string()] })).unwrap();
        assert!(dir.join("library/sprites/pic.png").exists() && dir.join("library/sprites/pic.png.meta").exists());
        // a delete moves it out of the library, where it can be had back
        library_op(&project, &json!({ "op": "delete", "path": "library/scripts/Hero/Helper.hx" })).unwrap();
        assert!(!dir.join("library/scripts/Hero/Helper.hx").exists() && !dir.join("library/scripts/Hero/Helper.hx.meta").exists());
        let mut trashed = Vec::new();
        every_file(&dir.join(".peptide-trash"), &mut trashed);
        assert_eq!(trashed.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_animations_shape_is_written_into_the_entity() {
        let entity = json!({
            "animations": [{ "$id": "a1", "layers": ["l1", "l2"], "name": "jab", "pluginMetadata": {} }],
            "keyframes": [
                { "$id": "k1", "length": 4, "pluginMetadata": {}, "symbol": "s1", "tweenType": "LINEAR", "tweened": false, "type": "COLLISION_BOX" },
                { "$id": "k2", "length": 4, "pluginMetadata": {}, "symbol": null, "tweenType": "LINEAR", "tweened": false, "type": "IMAGE" }
            ],
            "layers": [
                { "$id": "l1", "defaultColor": "0xff0000", "hidden": false, "keyframes": ["k1"], "locked": false, "name": "hitbox0",
                  "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "collisionBoxType": "HIT_BOX", "index": 0 } }, "type": "COLLISION_BOX" },
                { "$id": "l2", "hidden": false, "keyframes": ["k2"], "locked": false, "name": "Image 0", "pluginMetadata": {}, "type": "IMAGE" }
            ],
            "symbols": [{ "$id": "s1", "alpha": 0.5, "color": "0xff0000", "pluginMetadata": {}, "scaleX": 10.5, "scaleY": 20.0, "type": "COLLISION_BOX", "x": 1.25, "y": -3.0 }],
            "version": 14
        });
        let mut text = serde_json::to_string_pretty(&entity).unwrap();
        let before = text.clone();
        // the hitbox's keyframe is split in two (the second half a box of its own), a second hitbox layer is added, the picture layer goes
        let shape = json!({ "animation": "jab", "layers": [
            { "id": "l1", "name": "hitbox0", "type": "COLLISION_BOX", "kind": "HIT_BOX", "hidden": false, "locked": false, "keyframes": [
                { "id": "k1", "length": 1, "symbol": { "$id": "s1" } },
                { "id": "k3", "length": 3, "tweened": false, "symbol": { "$id": "s2", "alpha": 0.5, "color": "0xff0000", "pluginMetadata": {}, "scaleX": 4.0, "scaleY": 4.0, "type": "COLLISION_BOX", "x": 9.0, "y": 9.0 } }] },
            { "id": "l3", "name": "hitbox1", "type": "COLLISION_BOX", "kind": "HIT_BOX", "hidden": false, "locked": false, "keyframes": [{ "id": "k4", "length": 4, "symbol": null }] }
        ] });
        sync_shape(&mut text, &shape).unwrap();
        let after: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(after["animations"][0]["layers"], json!(["l1", "l3"]));
        let by = |list: &str, id: &str| after[list].as_array().unwrap().iter().find(|v| v["$id"] == id).cloned();
        assert!(by("layers", "l2").is_none() && by("keyframes", "k2").is_none());
        assert_eq!(by("layers", "l1").unwrap()["keyframes"], json!(["k1", "k3"]));
        assert_eq!(by("keyframes", "k1").unwrap()["length"], 1);
        assert_eq!(by("keyframes", "k3").unwrap(), json!({ "$id": "k3", "length": 3, "pluginMetadata": {}, "symbol": "s2", "tweenType": "LINEAR", "tweened": false, "type": "COLLISION_BOX" }));
        assert_eq!(by("symbols", "s2").unwrap()["x"], 9.0);
        let made = by("layers", "l3").unwrap();
        assert_eq!(made["pluginMetadata"]["com.fraymakers.FraymakersMetadata"], json!({ "collisionBoxType": "HIT_BOX", "index": 1 }));
        assert_eq!((made["defaultColor"].as_str(), made["name"].as_str()), (Some("0xff0000"), Some("hitbox1")));      // (written as the hitbox layer already there is)
        assert_eq!(by("keyframes", "k4").unwrap()["symbol"], Value::Null);
        // and the shape as it was puts the file's own text back, but for what it never had
        let back = json!({ "animation": "jab", "layers": [
            { "id": "l1", "name": "hitbox0", "type": "COLLISION_BOX", "kind": "HIT_BOX", "keyframes": [{ "id": "k1", "length": 4, "symbol": { "$id": "s1" } }] }] });
        sync_shape(&mut text, &back).unwrap();
        let again: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(again["symbols"], entity["symbols"]);
        assert_eq!(again["keyframes"].as_array().unwrap().len(), 1);
        assert!(before.contains("\"x\": 1.25") && text.contains("\"x\": 1.25"));
    }

    #[test]
    fn a_new_line_segment_is_written_as_a_structure_with_its_points() {
        let entity = json!({
            "animations": [{ "$id": "a1", "layers": [], "name": "main", "pluginMetadata": {} }],
            "keyframes": [], "layers": [], "symbols": [], "version": 14
        });
        let mut text = serde_json::to_string_pretty(&entity).unwrap();
        let line = json!({ "$id": "s1", "alpha": 0.5, "color": "0xeeeeee", "points": [-60.0, -40.0, 60.0, -41.0], "type": "LINE_SEGMENT",
            "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "dropThrough": true, "leftLedge": false, "rightLedge": false, "structureType": "FLOOR" } } });
        let shape = json!({ "animation": "main", "layers": [
            { "id": "l1", "name": "Line 0", "type": "LINE_SEGMENT", "hidden": false, "locked": false, "keyframes": [{ "id": "k1", "length": 1, "symbol": line }] }] });
        sync_shape(&mut text, &shape).unwrap();
        let after: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(after["layers"][0]["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["lineSegmentType"], "LINE_SEGMENT_STRUCTURE");
        assert_eq!(after["symbols"][0]["points"], json!([-60.0, -40.0, 60.0, -41.0]));
        assert_eq!(after["symbols"][0]["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["structureType"], "FLOOR");
    }

    const CONTROLLER: &str = r#"
// self.exports.trails = [ { move: "in_a_comment" } ];
function settingsFor(asked, mode) {
    return {
        frontBox: asked.frontBox,    // in front
        backBox: asked.backBox,
        length: pick(asked.length, mode.length, 12),
        ahead: pick(asked.ahead, mode.ahead, pick(asked.length, mode.length, 0)),
    };
}
function modeChanges(mode) {
    switch (mode) {
        case "PLAIN": return {};
        case "SWING": return { shape: "sword", length: 3,
            fade: [[0, 1], [1, 0]] };
    }
    return null;
}
"#;
    const SCRIPT: &str = r#"
function initialize() {
    self.exports.trailDefaults = { backBox: CollisionBoxType.CUSTOMA, length: 7 };
    self.exports.trails = [
        { move: "swing", mode: "SWING", frontBox: CollisionBoxType.CUSTOMB, backBox: CollisionBoxType.CUSTOMC, length: 5, colors: [0xFF, 0x00] },   // a note, with a comma
        { move: "missing", mode: "NOPE" }
    ];
}
"#;

    #[test]
    fn reads_modes_and_fallbacks_from_the_settings_script() {
        let code = strip_comments(CONTROLLER);
        let modes = parse_modes(&code);
        assert_eq!(modes.keys().collect::<Vec<_>>(), ["PLAIN", "SWING"]);
        assert_eq!(fields(&modes["SWING"]), [("shape".into(), "\"sword\"".into()), ("length".into(), "3".into()), ("fade".into(), "[[0, 1], [1, 0]]".into())]);
        let fallbacks = parse_fallbacks(&code);
        assert!(!fallbacks.contains_key("frontBox"), "a trail's boxes have no fallback: every move names its own");
        assert_eq!(fallbacks["length"], "12");
        assert_eq!(fallbacks["ahead"], "pick(asked.length, mode.length, 0)");
    }

    #[test]
    fn reads_the_list_and_ignores_comments() {
        assert!(list_after(&strip_comments(CONTROLLER), "exports.trails").is_none());
        let list = list_after(&strip_comments(SCRIPT), "exports.trails").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(fields(&list[0])[5], ("colors".to_string(), "[0xFF, 0x00]".to_string()));
    }

    #[test]
    fn box_types_match_across_the_two_spellings() {
        assert_eq!(box_key("CollisionBoxType.CUSTOMB"), box_key("CUSTOM_BOX_B"));
        assert_ne!(box_key("CollisionBoxType.CUSTOMA"), box_key("CUSTOM_BOX_B"));
    }

    #[test]
    fn a_project_reads_end_to_end() {
        let root = std::env::temp_dir().join(format!("peptide_trail_view_{}", std::process::id()));
        let lib = root.join("library");
        for d in ["scripts/Trail", "scripts/Hero", "entities", "sprites"] { std::fs::create_dir_all(lib.join(d)).unwrap(); }
        std::fs::write(lib.join("scripts/Trail/TrailController.hx"), CONTROLLER).unwrap();
        std::fs::write(lib.join("scripts/Hero/Script.hx"), SCRIPT).unwrap();
        // the manifest ties a scripted object to the settings script, and the fighter to its stats
        std::fs::write(lib.join("scripts/Trail/TrailController.hx.meta"), json!({ "id": "settingsScript" }).to_string()).unwrap();
        std::fs::write(lib.join("scripts/Hero/Script.hx.meta"), json!({ "id": "heroScript" }).to_string()).unwrap();
        std::fs::write(lib.join("scripts/Hero/Stats.hx"), "{\n\tbaseScaleX: 1.5,   // drawn bigger\n\tname: \"hero\",\n}").unwrap();
        std::fs::write(lib.join("scripts/Hero/Stats.hx.meta"), json!({ "id": "heroStats" }).to_string()).unwrap();
        std::fs::write(lib.join("manifest.json"), json!({ "content": [
            { "id": "hero", "type": "character", "scriptId": "heroScript", "objectStatsId": "heroStats" },
            { "id": "trail", "type": "customApiObject", "scriptId": "settingsScript" },
        ] }).to_string()).unwrap();
        let meta = |t: &str| json!({ "com.fraymakers.FraymakersMetadata": { "collisionBoxType": t, "index": 0 } });
        let entity = json!({
            "animations": [{ "name": "swing", "layers": ["art", "front", "back", "misnamed"] }],
            "layers": [
                { "$id": "art", "type": "IMAGE", "keyframes": ["a1"] },
                { "$id": "front", "name": "customboxb0", "type": "COLLISION_BOX", "pluginMetadata": meta("CUSTOM_BOX_B"), "keyframes": ["gap", "b1"] },
                { "$id": "back", "name": "customboxc0", "type": "COLLISION_BOX", "pluginMetadata": meta("CUSTOM_BOX_C"), "keyframes": ["c1"] },
                // (named as the game will not read it: its boxes reach no trail)
                { "$id": "misnamed", "name": "trail box", "type": "COLLISION_BOX", "pluginMetadata": meta("CUSTOM_BOX_D"), "keyframes": ["c1"] },
            ],
            "keyframes": [
                { "$id": "a1", "length": 3, "symbol": "pic" }, { "$id": "gap", "length": 1, "symbol": null },
                { "$id": "b1", "length": 2, "symbol": "box" }, { "$id": "c1", "length": 3, "symbol": "box" },
            ],
            "symbols": [
                { "$id": "pic", "imageAsset": "guid-1", "x": -4, "y": -8, "scaleX": 1, "scaleY": 1, "rotation": 0 },
                { "$id": "box", "x": 10, "y": 0, "scaleX": 20, "scaleY": 4, "pivotX": 10, "pivotY": 2, "rotation": 90 },
            ],
        });
        std::fs::write(lib.join("entities/Hero.entity"), entity.to_string()).unwrap();
        std::fs::write(lib.join("sprites/hero.png"), b"png").unwrap();
        std::fs::write(lib.join("sprites/hero.png.meta"), json!({ "guid": "guid-1" }).to_string()).unwrap();

        let view: Value = serde_json::from_str(&view_json(&root.join("hero.fraytools")).unwrap()).unwrap();
        // an edited entry is written where the listing script has it; a script is replaced whole;
        // a file that is not one of the project's scripts is refused
        let project = root.join("hero.fraytools");
        let entry = view["entries"][0]["text"].as_str().unwrap();
        assert_eq!(save(&project, &json!({ "old": entry, "new": entry.replace("length: 5", "length: 9") })).unwrap(), "library/scripts/Hero/Script.hx");
        save(&project, &json!({ "file": "library/scripts/Trail/TrailController.hx", "text": CONTROLLER.replace("length: 3", "length: 4") })).unwrap();
        assert!(save(&project, &json!({ "file": "library/entities/Hero.entity", "text": "x" })).is_err());
        assert!(save(&project, &json!({ "old": "not there", "new": "x" })).is_err());
        // an entity's own fields: a layer hidden, a box moved; anything else is refused and the file keeps its shape
        save(&project, &json!({ "batch": [{ "entity": "Hero", "list": "layers", "id": "front", "set": { "hidden": true } },
            { "entity": "Hero", "list": "symbols", "id": "box", "set": { "x": 12.5 } }] })).unwrap();
        assert!(save(&project, &json!({ "entity": "Hero", "list": "symbols", "id": "box", "set": { "type": "x" } })).is_err());
        let hero: Value = serde_json::from_str(&std::fs::read_to_string(lib.join("entities/Hero.entity")).unwrap()).unwrap();
        assert_eq!(hero["layers"][1]["hidden"], true);
        assert_eq!(hero["symbols"][1]["x"], 12.5);
        assert_eq!(hero["symbols"][1]["scaleX"], 20);
        // set in place: a field swapped where it stands, a missing one added at the end, the rest untouched
        assert_eq!(with_field("{\n  \"$id\": \"a\",\n  \"x\": 1.50,\n  \"y\": [1, {\"x\": 9}]\n}", "x", "2"), "{\n  \"$id\": \"a\",\n  \"x\": 2,\n  \"y\": [1, {\"x\": 9}]\n}");
        assert_eq!(with_field("{\n  \"$id\": \"a\"\n}", "hidden", "true"), "{\n  \"$id\": \"a\",\n  \"hidden\": true\n}");
        assert_eq!(with_field("{\"$id\":\"a\",\"x\":1}", "x", "-3.25"), "{\"$id\":\"a\",\"x\":-3.25}");
        // a new entry goes at the end of the list, after the last one, past the comment on its line
        save(&project, &json!({ "batch": [{ "add": "{ move: \"swing\", mode: \"PLAIN\" }" }] })).unwrap();
        let written = std::fs::read_to_string(lib.join("scripts/Hero/Script.hx")).unwrap();
        assert!(written.contains("{ move: \"missing\", mode: \"NOPE\" },\n        { move: \"swing\", mode: \"PLAIN\" }\n    ];"), "{written}");
        assert!(written.contains("// a note, with a comma"), "the script's own comments stay");
        // a listed entry taken out goes with its comma and its line; the last one takes the comma before it
        assert_eq!(with_entry_removed("[\n  { a },\n  { b },\n  { c }\n]", "{ b }").unwrap(), "[\n  { a },\n  { c }\n]");
        assert_eq!(with_entry_removed("[\n  { a },\n  { c }\n]", "{ c }").unwrap(), "[\n  { a }\n]");
        assert_eq!(with_entry_removed("[{ a }, { b }]", "{ a }").unwrap(), "[ { b }]");
        assert!(with_entry_removed("[{ a }, { a }]", "{ a }").is_none());
        let again: Value = serde_json::from_str(&super::view(&project, true, &["missing".to_string()]).unwrap()).unwrap();
        // one file for the editor to show: a script as text, and nothing from outside the library
        let script: Value = serde_json::from_str(&file_json(&project, "library/scripts/Hero/Script.hx").unwrap()).unwrap();
        assert!(script["text"].as_str().unwrap().contains("exports.trails"));
        assert!(file_json(&project, "hero.fraytools").is_err() && file_json(&project, "library/../../x").is_err());
        std::fs::remove_dir_all(&root).ok();
        let length = again["entries"][0]["settings"].as_array().unwrap().iter().find(|s| s["key"] == "length").unwrap();
        assert_eq!(length["value"], "9");
        assert_eq!(again["entries"].as_array().unwrap().len(), 3);
        assert_eq!(again["entries"][2]["mode"], "PLAIN");
        assert!(again["entries"][0]["modeText"].as_str().unwrap().contains("length: 4"));
        assert_eq!(again["run"]["paths"]["trail"], "library/scripts/Trail/TrailController.hx");
        // what the page lists: every animation of the move's entity, each setting's fallback and note, each mode as written
        assert_eq!(again["animations"], json!(["swing"]));
        assert_eq!(again["entities"][0]["file"], "Hero");
        let kinds: Vec<(String, String)> = again["files"].as_array().unwrap().iter().map(|f| (f["path"].as_str().unwrap().to_string(), f["kind"].as_str().unwrap().to_string())).collect();
        assert!(kinds.contains(&("library/entities/Hero.entity".into(), "entity".into())) && kinds.contains(&("library/sprites/hero.png".into(), "picture".into())), "{kinds:?}");
        assert!(kinds.iter().all(|(p, _)| !p.ends_with(".meta")));
        assert_eq!(again["moves"]["swing"]["name"], "swing");
        let layers = again["moves"]["swing"]["layers"].as_array().unwrap();
        assert_eq!(layers.iter().map(|l| l["name"].clone()).collect::<Vec<_>>().len(), 4);
        assert_eq!((layers[1]["kind"].as_str(), layers[1]["hidden"].as_bool()), (Some("CUSTOM_BOX_B"), Some(true)));
        assert_eq!((layers[1]["keyframes"][1]["start"].as_u64(), layers[1]["keyframes"][1]["symbol"]["x"].as_f64()), (Some(1), Some(12.5)));
        assert_eq!(again["fallbacks"]["length"], "12");
        assert_eq!(again["notes"]["frontBox"], "in front");
        assert!(again["modeTexts"]["SWING"].as_str().unwrap().contains("shape: \"sword\""));
        assert!(again["problems"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().contains("named missing")), "an animation asked for that is not there is said");
        assert_eq!(view["entries"].as_array().unwrap().len(), 2);
        let swing = &view["entries"][0];
        assert_eq!(swing["front"], "CUSTOMB");
        assert_eq!(swing["back"], "CUSTOMC", "a trail's boxes are its entry's own");
        let missing = &view["entries"][1];
        assert!(missing["front"].is_null() && missing["back"].is_null(), "boxes in trailDefaults are not read: {missing}");
        assert!(missing["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("names no frontBox")));
        let length = swing["settings"].as_array().unwrap().iter().find(|s| s["key"] == "length").unwrap();
        assert_eq!((length["value"].as_str(), length["from"].as_str()), (Some("5"), Some("entry")));
        let data = &view["moves"]["swing"];
        assert_eq!(data["total"], 3);
        assert!(data["boxes"]["CUSTOMB"][0].is_null());
        // a 20 by 4 box turned a quarter turn about its middle stands upright
        assert_eq!(data["boxes"]["CUSTOMB"][1], json!([[22.0, -8.0], [22.0, 12.0], [18.0, 12.0], [18.0, -8.0]]));
        assert!(view["images"]["guid-1"].as_str().unwrap().starts_with("data:image/png;base64,"));
        // what the page runs: the settings script as written, under the id the manifest gives it,
        // the box as the entity states it, and the fighter's own numbers
        assert_eq!(view["run"]["start"], "trail");
        assert!(view["run"]["objects"]["trail"].as_str().unwrap().contains("in_a_comment"), "the script is handed over whole");
        assert_eq!(view["run"]["stats"], json!({ "baseScaleX": 1.5 }));
        assert!(data["raw"]["CUSTOMD"].is_null() && !data["boxes"]["CUSTOMD"].is_null(), "a layer the game will not read is drawn but feeds no trail");
        assert_eq!(data["raw"]["CUSTOMB"][1], json!({ "x": 10.0, "y": 0.0, "width": 20.0, "height": 4.0, "pivotX": 10.0, "pivotY": 2.0, "rotation": 90.0 }));
        assert!(view["problems"].as_array().unwrap().is_empty());
        let missing = &view["entries"][1];
        assert_eq!(missing["notes"].as_array().unwrap().len(), 3, "an unknown mode, a move no entity has and no frontBox are all said");
    }
}

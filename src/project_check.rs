//! what is wrong with a project before the game finds out. the game says little when a project
//! will not load (a missing id is a fighter that never shows up), so each problem here names the
//! file, the line where it can, and what to change. it reads only what the FrayTools format
//! defines (the manifest, `.meta`, `.entity`, `.palettes`), so it holds for any project.

use rayon::prelude::*;
use serde::Serialize;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Problem {
    /// "error": the game will not load it as it is, and publishing stops. "warning": it loads, but not as meant.
    pub level: &'static str,
    /// from the project's folder
    pub file: String,
    pub line: Option<usize>,
    pub message: String,
    /// the library change that fixes it, where one does (as the editor's library takes it)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Value>,
}

/// a file of the library the manifest can name: by its `.meta` id, or an entity by its own id
struct Named { id: String, file: String, ext: String }

/// everything wrong with the project `fraytools` is the project file of that an export says
pub fn check(fraytools: &Path) -> Vec<Problem> { check_of(fraytools, &Default::default(), false) }

/// the same and what only Validate says (the ids scripts ask for, files kept out of the package), with the entities
/// already read from this library (by their file) not read again
pub fn check_read(fraytools: &Path, have: &HashMap<&Path, &Value>) -> Vec<Problem> { check_of(fraytools, have, true) }

fn check_of(fraytools: &Path, have: &HashMap<&Path, &Value>, all: bool) -> Vec<Problem> {
    let dir = fraytools.parent().unwrap_or(Path::new("."));
    let rel = |p: &Path| p.strip_prefix(dir).unwrap_or(p).display().to_string().replace('\\', "/");
    let out = std::cell::RefCell::new(Vec::new());
    let mut say = |level, file: String, line, message: String| out.borrow_mut().push(Problem { level, file, line, message, fix: None });

    if let Err((line, e)) = read_json(fraytools) {
        say("error", rel(fraytools), line, format!("{e}, so FrayTools can't open it."));
    }
    let lib = dir.join("library");
    if !lib.is_dir() {
        say("error", rel(fraytools), None, "There's no library folder next to this, so the project is empty.".into());
        return out.into_inner();
    }

    // every file, and the id and guid it goes by: an entity or a palette file states them inside itself, anything else in its .meta
    let mut files = Vec::new();
    walk(&lib, &mut files);
    let own = |p: &Path| matches!(ext_of(p).as_str(), "entity" | "palettes");
    let (mut named, mut guids): (Vec<Named>, BTreeMap<String, Vec<String>>) = (Vec::new(), BTreeMap::new());
    let mut entities: Vec<(PathBuf, Cow<Value>)> = Vec::new();
    let mut palettes: Vec<String> = Vec::new();
    // (read side by side: a big library is thousands of small files)
    let read: Vec<Option<Result<Cow<Value>, _>>> = files.par_iter().map(|file| {
        let is_meta = file.extension().is_some_and(|x| x == "meta");
        if file_name(file).starts_with('.') || is_meta == own(&if is_meta { file.with_extension("") } else { file.clone() }) { return None; }
        Some(match have.get(file.as_path()) { Some(v) => Ok(Cow::Borrowed(*v)), None => read_json(file).map(Cow::Owned) })
    }).collect();
    for (file, read) in files.iter().zip(read).filter(|(p, _)| !file_name(p).starts_with('.')) {
        let is_meta = file.extension().is_some_and(|x| x == "meta");
        let asset = if is_meta { file.with_extension("") } else { file.clone() };
        if is_meta == own(&asset) {
            if is_meta { continue; }
            if !PathBuf::from(format!("{}.meta", file.display())).exists() {
                say("warning", rel(file), None, "No .meta next to this, so the game won't see it.".into());
                if let Some(p) = out.borrow_mut().last_mut() { p.fix = Some(serde_json::json!({ "op": "meta", "path": rel(file) })); }
            }
            continue;
        }
        if is_meta && !asset.exists() {
            say("warning", rel(file), None, format!("{} is gone, so this .meta can go too.", file_name(&asset)));
            continue;
        }
        let Some(read) = read else { continue };
        let v = match read {
            Ok(v) => v,
            Err((line, e)) => {
                let what = if is_meta { format!("{} won't show up", file_name(&asset)) } else { "this won't load".into() };
                say("error", rel(file), line, format!("{e}, so {what}."));
                continue
            }
        };
        if let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) {
            named.push(Named { id: id.to_string(), file: rel(&asset), ext: if asset.is_dir() { String::new() } else { ext_of(&asset) } });
        }
        // a sound or a script goes by its id alone, and is in the package only when it is exported
        if is_meta && (SOUNDS.contains(&ext_of(&asset).as_str()) || ext_of(&asset) == "hx") {
            let why = if v["id"].as_str().unwrap_or("").is_empty() { Some("gives it no id, so no script can ask for it") }
                else if all && v["export"] == false { Some("says \"export\": false, so Fraymakers won't get it") } else { None };
            if let Some(why) = why {
                say("warning", rel(&asset), None, format!("Its .meta {why}."));
                if let Some(p) = out.borrow_mut().last_mut() { p.fix = Some(serde_json::json!({ "op": "meta", "path": rel(&asset), "mend": true })); }
            }
        }
        match v["guid"].as_str().filter(|s| !s.is_empty()) {
            Some(g) => {
                guids.entry(g.to_string()).or_default().push(rel(&asset));
                if ext_of(&asset) == "palettes" { palettes.push(g.to_string()); }
            }
            None if !asset.is_dir() => say("warning", rel(file), None, format!("No guid, so nothing can use {}.", file_name(&asset))),
            None => {}
        }
        if ext_of(&asset) == "entity" { entities.push((asset, v)); }
    }
    for holders in guids.values() {
        if holders.len() > 1 {
            say("warning", holders[1].clone(), None, format!("Same guid as {}. Give one of them a new one.", short(&holders[0])));
        }
    }

    // entities: their animations, and the pictures and palettes they use
    let pictures: HashSet<&str> = guids.iter().filter(|(_, h)| h.iter().any(|f| is_picture(f))).map(|(g, _)| g.as_str()).collect();
    let mut animations: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (entity, e) in &entities {
        let names: Vec<String> = e["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(str::to_string)).collect();
        if let Some(id) = e["id"].as_str() { animations.insert(id.to_string(), names); }
        if let Some(c) = e["paletteMap"]["paletteCollection"].as_str() {
            if !palettes.iter().any(|g| g == c) {
                say("warning", rel(entity), line_of(&std::fs::read_to_string(entity).unwrap_or_default(), c), format!("Uses palette collection {c}, but no .palettes file has that guid."));
            }
        }
        // which animation a symbol shows in: animation -> layers -> keyframes -> symbol
        let by_id = |list: &str| -> HashMap<&str, &Value> { e[list].as_array().into_iter().flatten().filter_map(|x| x["$id"].as_str().map(|i| (i, x))).collect() };
        let (layers, keys, symbols) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
        let mut told = Vec::new();
        for anim in e["animations"].as_array().into_iter().flatten() {
            let aname = anim["name"].as_str().unwrap_or("?");
            for layer in anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str().and_then(|l| layers.get(l))) {
                let mut frame = 1;
                for key in layer["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str().and_then(|k| keys.get(k))) {
                    let asset = key["symbol"].as_str().and_then(|s| symbols.get(s)).and_then(|s| s["imageAsset"].as_str());
                    if let Some(a) = asset.filter(|a| !pictures.contains(a)) {
                        if !told.contains(&(aname.to_string(), a.to_string())) {
                            told.push((aname.to_string(), a.to_string()));
                            say("warning", rel(entity), None, format!("{aname}, frame {frame} ({}): uses picture {a}, which isn't in the library.", layer["name"].as_str().unwrap_or("?")));
                        }
                    }
                    frame += key["length"].as_u64().unwrap_or(1) as usize;
                }
            }
        }
    }

    // the manifest: every content entry, and every id it names
    let manifest = lib.join("manifest.json");
    let text = std::fs::read_to_string(&manifest).unwrap_or_default();
    let m = match read_json(&manifest) {
        Ok(v) => v,
        Err((line, e)) => {
            let why = if manifest.exists() { format!("{e}, so nothing in the project loads.") } else { "No manifest.json, so there's nothing for the game to load.".into() };
            say("error", rel(&manifest), line, why);
            return out.into_inner();
        }
    };
    let Some(content) = m["content"].as_array() else {
        say("error", rel(&manifest), None, "No \"content\" list, so nothing gets loaded.".into());
        return out.into_inner();
    };
    let mf = rel(&manifest);
    let content_ids: Vec<String> = content.iter().filter_map(|c| c["id"].as_str().map(str::to_string)).collect();
    for (i, c) in content.iter().enumerate() {
        let Some(id) = c["id"].as_str() else {
            say("error", mf.clone(), None, format!("Entry {} has no id, so the game skips it.", i + 1));
            continue;
        };
        if content_ids.iter().filter(|x| *x == id).count() > 1 && content_ids.iter().position(|x| x == id) != Some(i) {
            say("error", mf.clone(), line_of(&text, &format!("\"{id}\"")), format!("Two entries are both called {id}. Only one of them will load."));
        }
        let kind = c["type"].as_str().unwrap_or("");
        let lacks: Vec<&str> = needed(kind).iter().copied().filter(|k| !c[*k].is_string()).collect();
        if !lacks.is_empty() { say("warning", mf.clone(), line_of(&text, &format!("\"{id}\"")), format!("{id} has no {}, which a {kind} needs.", lacks.join(" or "))); }
        for (key, value) in c.as_object().into_iter().flatten() {
            let Some(wanted) = value.as_str() else { continue };
            // (one in another package, `pkg::id`, is that package's to have)
            if key == "id" || key == "resourceId" || !key.ends_with("Id") || wanted.contains("::") { continue; }
            let line = line_of_pair(&text, key, wanted);
            let kind = expected_kind(key);
            // (a track that isn't there is a silent one: the rest still loads)
            let level = if kind.is_some() && key != "audioId" { "error" } else { "warning" };
            let fits = |n: &Named| n.id == wanted && kind.is_none_or(|(exts, _)| exts.contains(&n.ext.as_str()));
            if named.iter().any(fits) { continue; }
            if let (Some(n), Some((_, what))) = (named.iter().find(|n| n.id == wanted), kind) {
                say(level, mf.clone(), line, format!("{id}'s {key} points at {}, but it needs {what}.", short(&n.file)));
                continue;
            }
            // (a track is a sound: an entry of its own id is not one)
            if key != "audioId" && content_ids.iter().any(|x| x == wanted) { continue; }
            let pool: Vec<&str> = named.iter().filter(|n| kind.is_none_or(|(exts, _)| exts.contains(&n.ext.as_str()))).map(|n| n.id.as_str())
                .chain(content_ids.iter().map(String::as_str).filter(|_| kind.is_none())).collect();
            let what = kind.map_or("anything in the project", |(_, what)| what);
            let hint = closest(wanted, &pool).map(|near| {
                let at = named.iter().find(|n| n.id == near).map(|n| format!(" ({})", short(&n.file))).unwrap_or_default();
                format!(" Did you mean \"{near}\"{at}?")
            }).unwrap_or_default();
            say(level, mf.clone(), line, format!("{id}'s {key} \"{wanted}\" doesn't match {what}.{hint}"));
        }
        // the menus and the hud show animations of the entity the content's ui names
        if let Some(ui) = c["metadata"]["ui"].as_object() {
            ui_animations(&Value::Object(ui.clone()), None, "metadata.ui", &animations, &text, &mf, &mut say);
        }
        for track in c["music"].as_array().into_iter().flatten() {
            let Some(cid) = track["contentId"].as_str() else { continue };
            let own = track["namespace"].as_str().is_none_or(|n| n == "local");
            if own && !named.iter().any(|n| n.id == cid) {
                say("warning", mf.clone(), line_of_pair(&text, "contentId", cid), format!("Can't find the music \"{cid}\" in the library."));
            }
        }
    }

    // what scripts and frames ask the project's own library for by an id written out
    if all {
        let known: Vec<&str> = named.iter().map(|n| n.id.as_str()).chain(content_ids.iter().map(String::as_str)).collect();
        let asks = regex::Regex::new(r#"\bself\.getResource\(\)\.getContent\(\s*["']([^"'\\:]+)["']\s*\)"#).expect("a pattern that reads");
        let gone = |code: &str| -> Vec<(usize, String)> {
            if !code.contains("getContent") { return Vec::new(); }
            let bare = crate::trail_view::strip_comments(code);
            let mut ids: Vec<String> = asks.captures_iter(&bare).map(|c| c[1].to_string()).filter(|id| !known.contains(&id.as_str())).collect();
            ids.sort(); ids.dedup();
            ids.into_iter().map(|id| (asks.captures_iter(&bare).find(|c| c[1] == id).map_or(1, |c| bare[..c.get(0).map_or(0, |m| m.start())].matches('\n').count() + 1), id)).collect()
        };
        let wrong = |id: &str| format!("\"{id}\", but nothing in the library has that id.{}", closest(id, &known).map(|n| format!(" Did you mean \"{n}\"?")).unwrap_or_default());
        let scripts: Vec<(&PathBuf, Vec<(usize, String)>)> = files.par_iter().filter(|f| ext_of(f) == "hx" && !file_name(f).starts_with('.'))
            .map(|f| (f, std::fs::read_to_string(f).map(|t| gone(&t)).unwrap_or_default())).collect();
        for (file, ids) in scripts { for (line, id) in ids { say("warning", rel(file), Some(line), format!("Asks for {}", wrong(&id))); } }
        for (entity, e) in &entities {
            let mut told: Vec<String> = Vec::new();
            for (at, code) in crate::trail_view::frame_codes(e) {
                for (_, id) in gone(code) { if !told.contains(&id) { say("warning", rel(entity), None, format!("{at}: asks for {}", wrong(&id))); told.push(id); } }
            }
        }
    }

    // two library files the manifest could name by one id: the game finds one of them
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for n in &named {
        match seen.get(n.id.as_str()) {
            Some(first) if *first != n.file => say("warning", n.file.clone(), None, format!("Same id as {} ({}). The game will only find one of them.", short(first), n.id)),
            _ => { seen.insert(&n.id, &n.file); }
        }
    }
    out.into_inner()
}

/// the animation names a content's `metadata.ui` gives (keys starting `animation`), checked
/// against the entity its `entityId` names, at whatever depth that is given
#[allow(clippy::too_many_arguments)]
fn ui_animations(v: &Value, entity: Option<&str>, at: &str, animations: &BTreeMap<String, Vec<String>>, text: &str, mf: &str,
                 say: &mut impl FnMut(&'static str, String, Option<usize>, String)) {
    let Some(map) = v.as_object() else { return };
    let entity = map.get("entityId").and_then(Value::as_str).or(entity);
    if let Some(e) = map.get("entityId").and_then(Value::as_str) {
        if !animations.contains_key(e) {
            let pool: Vec<&str> = animations.keys().map(String::as_str).collect();
            let hint = closest(e, &pool).map(|n| format!(" Did you mean \"{n}\"?")).unwrap_or_default();
            say("warning", mf.to_string(), line_of_pair(text, "entityId", e), format!("{at}.entityId \"{e}\" doesn't match any entity.{hint}"));
        }
    }
    for (key, value) in map {
        let here = format!("{at}.{key}");
        if let (true, Some(name), Some(e)) = (key.starts_with("animation"), value.as_str(), entity) {
            if let Some(names) = animations.get(e) {
                if !names.iter().any(|n| n == name) {
                    let pool: Vec<&str> = names.iter().map(String::as_str).collect();
                    let hint = closest(name, &pool).map(|n| format!(" Did you mean \"{n}\"?")).unwrap_or_default();
                    say("warning", mf.to_string(), line_of_pair(text, key, name), format!("{here} \"{name}\" isn't an animation on {e}.{hint}"));
                }
            }
        }
        if value.is_object() { ui_animations(value, entity, &here, animations, text, mf, say); }
    }
}

/// what a manifest field must name, where the format says: the extensions such a file has (a
/// script is hscript or ActionScript) and how to say it
fn expected_kind(key: &str) -> Option<(&'static [&'static str], &'static str)> {
    if key == "scriptId" || key.ends_with("StatsId") { Some((&["hx", "as"], "a script")) }
    else if key == "costumesId" { Some((&["palettes"], "a palette file")) }
    else if key == "entityId" { Some((&["entity"], "an entity")) }
    else if key == "audioId" { Some((&SOUNDS, "a sound")) }
    else { None }
}

const SOUNDS: [&str; 3] = ["wav", "ogg", "mp3"];

/// the scripts the official templates give every content of a type (the types they have: another is not judged)
fn needed(kind: &str) -> &'static [&'static str] {
    match kind {
        "character" | "projectile" => &["scriptId", "objectStatsId", "animationStatsId", "hitboxStatsId"],
        "characterAi" => &["scriptId"],
        _ => &[],
    }
}

/// the file as JSON, or the line it stops being JSON on and why
fn read_json(p: &Path) -> Result<Value, (Option<usize>, String)> {
    let text = std::fs::read_to_string(p).map_err(|e| (None, e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| {
        let said = e.to_string();
        let said = said.split(" at line").next().unwrap_or("");
        let plain = match said {
            s if s.starts_with("EOF") => "The file ends too soon (a missing } or ]?)".to_string(),
            "trailing comma" => "There's an extra comma here".to_string(),
            "key must be a string" => "A key here isn't in quotes (or there's a stray comma)".to_string(),
            "expected value" => "Something's missing or misplaced here".to_string(),
            s => format!("This isn't valid JSON ({s})"),
        };
        (Some(e.line()), plain)
    })
}

/// the nearest of `pool` to `wanted` by edits, if it is near enough to be a slip
fn closest<'a>(wanted: &str, pool: &[&'a str]) -> Option<&'a str> {
    let edits = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut prev = row[0];
            row[0] = i;
            for j in 1..=b.len() {
                let was = row[j];
                row[j] = (row[j] + 1).min(row[j - 1] + 1).min(prev + usize::from(a[i - 1] != b[j - 1]));
                prev = was;
            }
        }
        row[b.len()]
    };
    pool.iter().map(|p| (edits(wanted, p), *p)).filter(|(d, _)| *d <= (wanted.len() / 3).max(2)).min_by_key(|(d, _)| *d).map(|(_, p)| p)
}

/// the line `"key": "value"` is on (or `value` alone where the pair is split over lines)
fn line_of_pair(text: &str, key: &str, value: &str) -> Option<usize> {
    let pair = regex::Regex::new(&format!(r#""{}"\s*:\s*"{}""#, regex::escape(key), regex::escape(value))).ok()?;
    pair.find(text).map(|m| text[..m.start()].matches('\n').count() + 1).or_else(|| line_of(text, &format!("\"{value}\"")))
}

fn line_of(text: &str, needle: &str) -> Option<usize> { text.find(needle).map(|at| text[..at].matches('\n').count() + 1) }

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')) {
        let p = e.path();
        if e.file_type().is_ok_and(|t| if t.is_symlink() { p.is_dir() } else { t.is_dir() }) { walk(&p, out); } else { out.push(p); }
    }
}

/// a library file as people know it: its path inside the library
fn short(f: &str) -> &str { f.strip_prefix("library/").unwrap_or(f) }
fn file_name(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }
fn ext_of(p: &Path) -> String { p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() }
fn is_picture(f: &str) -> bool { let f = f.to_lowercase(); f.ends_with(".png") || f.ends_with(".jpg") || f.ends_with(".jpeg") }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// a project of these files in a folder of its own, removed when the test ends
    struct Tmp(PathBuf);
    impl Tmp { fn path(&self) -> &Path { &self.0 } }
    impl Drop for Tmp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn project(files: &[(&str, Value)]) -> (Tmp, PathBuf) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let tmp = Tmp(std::env::temp_dir().join(format!("peptide-check-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
        let dir = tmp.path();
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
        for (path, v) in files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, serde_json::to_string_pretty(v).unwrap()).unwrap();
        }
        let f = dir.join("p.fraytools");
        (tmp, f)
    }

    fn meta(id: &str, guid: &str) -> Value { json!({ "id": id, "guid": guid }) }

    fn hero() -> Vec<(&'static str, Value)> {
        vec![
            ("library/manifest.json", json!({ "content": [{ "id": "hero", "type": "character", "scriptId": "heroScript", "objectStatsId": "heroStats", "animationStatsId": "heroAnims", "hitboxStatsId": "heroHits",
                "metadata": { "ui": { "entityId": "hero", "render": { "animation": "idle" } } } }] })),
            ("library/manifest.json.meta", meta("", "g0")),
            ("library/scripts/Script.hx", json!("")), ("library/scripts/Script.hx.meta", meta("heroScript", "g1")),
            ("library/scripts/Stats.hx", json!("")), ("library/scripts/Stats.hx.meta", meta("heroStats", "g2")),
            ("library/entities/hero.entity", json!({ "id": "hero", "guid": "g3", "animations": [{ "$id": "a", "name": "idle", "layers": [] }] })),
            ("library/scripts/Anims.hx", json!("")), ("library/scripts/Anims.hx.meta", meta("heroAnims", "g4")),
            ("library/scripts/Hits.hx", json!("")), ("library/scripts/Hits.hx.meta", meta("heroHits", "g5")),
        ]
    }

    #[test]
    fn a_project_whose_ids_all_resolve_has_no_problems() {
        let (_t, f) = project(&hero());
        assert_eq!((check(&f), check_read(&f, &Default::default())), (vec![], vec![]));
    }

    #[test]
    fn content_without_the_scripts_its_type_needs_is_named() {
        let mut files = hero();
        for k in ["scriptId", "hitboxStatsId"] { files[0].1["content"][0].as_object_mut().unwrap().remove(k); }
        files[0].1["content"].as_array_mut().unwrap().push(json!({ "id": "own", "type": "someNewType" }));
        let (_t, f) = project(&files);
        let p = check(&f);
        assert_eq!(p.len(), 1, "{p:#?}");
        assert_eq!((p[0].level, p[0].message.as_str()), ("warning", "hero has no scriptId or hitboxStatsId, which a character needs."));
    }

    #[test]
    fn a_track_is_a_sound_and_not_the_entry_it_is_named_as() {
        let mut files = hero();
        files[0].1["content"].as_array_mut().unwrap().extend([json!({ "id": "tune", "type": "music", "audioId": "tune" }), json!({ "id": "far", "type": "music", "audioId": "other::tune" })]);
        let (_t, f) = project(&files);
        let p = check(&f);
        assert_eq!(p.len(), 1, "{p:#?}");
        assert!(p[0].level == "warning" && p[0].message.contains("tune's audioId \"tune\" doesn't match a sound"), "{}", p[0].message);
        files.extend([("library/music/Tune.OGG", json!("")), ("library/music/Tune.OGG.meta", meta("tune", "g9"))]);
        let (_t, f) = project(&files);
        assert_eq!(check(&f), vec![]);
    }

    #[test]
    fn what_a_script_asks_for_and_a_file_kept_out_are_checked() {
        let mut files = hero();
        files.extend([("library/audio/hit.wav", json!("")), ("library/audio/hit.wav.meta", json!({ "id": "", "guid": "g6", "export": false })),
            ("library/audio/.kept/old.wav", json!("")), ("library/audio/hop.wav", json!("")), ("library/audio/hop.wav.meta", json!({ "id": "hop", "guid": "g7", "export": false }))]);
        files[6].1 = json!({ "id": "hero", "guid": "g3", "animations": [{ "$id": "a", "name": "idle", "layers": ["l"] }],
            "layers": [{ "$id": "l", "name": "Scripts", "type": "FRAME_SCRIPT", "keyframes": ["k0", "k1"] }],
            "keyframes": [{ "$id": "k0", "length": 3, "code": "" }, { "$id": "k1", "length": 1, "code": "AudioClip.play(self.getResource().getContent('hopp'));" }] });
        let (t, f) = project(&files);
        std::fs::write(t.path().join("library/scripts/Script.hx"),
            "/* self.getResource().getContent(\"gone\") */ // self.getResource().getContent(\"old\")\nvar a = self.getResource().getContent(\"hero\");\nvar b = self.getResource().getContent(\"gone\");\nvar c = self.getResource().getContent(\"other::x\");\n").unwrap();
        let said = |p: Vec<Problem>| -> Vec<(String, Option<usize>, String)> { p.into_iter().map(|p| { assert_eq!(p.level, "warning"); (p.file, p.line, p.message) }).collect() };
        let no_id = ("library/audio/hit.wav".to_string(), None, "Its .meta gives it no id, so no script can ask for it.".to_string());
        assert_eq!(said(check(&f)), vec![no_id.clone()], "an export says only what is broken whatever the scripts do");
        let mut all = said(check_read(&f, &Default::default()));
        all.sort();
        assert_eq!(all, vec![no_id,
            ("library/audio/hop.wav".into(), None, "Its .meta says \"export\": false, so Fraymakers won't get it.".into()),
            ("library/entities/hero.entity".into(), None, "idle, frame 4: asks for \"hopp\", but nothing in the library has that id. Did you mean \"hop\"?".into()),
            ("library/scripts/Script.hx".into(), Some(3), "Asks for \"gone\", but nothing in the library has that id.".into())]);
    }

    #[test]
    fn a_misspelt_script_id_names_the_line_and_the_id_it_meant() {
        let mut files = hero();
        files[0].1["content"][0]["scriptId"] = json!("heroScrpt");
        let (_t, f) = project(&files);
        let p = check(&f);
        assert_eq!(p.len(), 1, "{p:#?}");
        assert_eq!((p[0].level, p[0].file.as_str()), ("error", "library/manifest.json"));
        assert!(p[0].line.is_some());
        assert!(p[0].message.contains("scriptId \"heroScrpt\"") && p[0].message.contains("Did you mean \"heroScript\" (scripts/Script.hx)?"), "{}", p[0].message);
    }

    #[test]
    fn a_script_written_as_actionscript_is_a_script_and_a_misspelt_id_of_one_is_still_found() {
        let mut files = hero();
        files[2] = ("library/scripts/Script.as", json!(""));
        files[3] = ("library/scripts/Script.as.meta", meta("heroScript", "g1"));
        files[4] = ("library/scripts/Stats.as", json!(""));
        files[5] = ("library/scripts/Stats.as.meta", meta("heroStats", "g2"));
        let (_t, f) = project(&files);
        assert_eq!(check(&f), vec![]);
        files[0].1["content"][0]["objectStatsId"] = json!("heroStat");
        let (_t, f) = project(&files);
        let p = check(&f);
        assert_eq!(p.len(), 1, "{p:#?}");
        assert!(p[0].level == "error" && p[0].message.contains("objectStatsId \"heroStat\" doesn't match a script. Did you mean \"heroStats\" (scripts/Stats.as)?"), "{}", p[0].message);
        // (and a script id still can't name a file of another kind)
        files[0].1["content"][0]["objectStatsId"] = json!("hero");
        let (_t, f) = project(&files);
        assert!(check(&f).iter().any(|p| p.message.contains("objectStatsId points at entities/hero.entity, but it needs a script")));
    }

    #[test]
    fn an_id_that_names_the_wrong_kind_of_file_says_which_file_it_names() {
        let mut files = hero();
        files[0].1["content"][0]["objectStatsId"] = json!("hero");
        let (_t, f) = project(&files);
        let p = check(&f);
        assert!(p.iter().any(|p| p.message.contains("objectStatsId points at entities/hero.entity, but it needs a script")), "{p:#?}");
    }

    #[test]
    fn a_menu_animation_the_entity_lacks_is_named() {
        let mut files = hero();
        files[0].1["content"][0]["metadata"]["ui"]["render"]["animation"] = json!("idel");
        let (_t, f) = project(&files);
        let p = check(&f);
        assert!(p.iter().any(|p| p.message.contains("metadata.ui.render.animation \"idel\" isn't an animation on hero. Did you mean \"idle\"?")), "{p:#?}");
    }

    #[test]
    fn broken_json_is_reported_on_its_line() {
        let (t, f) = project(&hero());
        std::fs::write(t.path().join("library/manifest.json"), "{\n  \"content\": [\n    { \"id\": \"hero\", }\n  ]\n}").unwrap();
        let p = check(&f);
        assert_eq!((p[0].file.as_str(), p[0].line), ("library/manifest.json", Some(3)), "{p:#?}");
    }

    #[test]
    fn files_without_a_meta_and_ids_given_twice_are_found() {
        let mut files = hero();
        files.push(("library/scripts/Extra.hx", json!("")));
        files.push(("library/scripts/Copy.hx", json!("")));
        files.push(("library/scripts/Copy.hx.meta", meta("heroScript", "g9")));
        let (_t, f) = project(&files);
        let p = check(&f);
        assert!(p.iter().any(|p| p.file == "library/scripts/Extra.hx" && p.message.contains("No .meta")), "{p:#?}");
        assert!(p.iter().any(|p| p.level == "warning" && p.message.contains("Same id as") && p.message.contains("heroScript")), "{p:#?}");
    }

    #[test]
    fn a_picture_the_library_does_not_have_is_named_by_animation_and_frame() {
        let mut files = hero();
        files[6].1 = json!({ "id": "hero", "guid": "g3", "animations": [{ "$id": "a", "name": "idle", "layers": ["l"] }],
            "layers": [{ "$id": "l", "name": "Image 0", "type": "IMAGE", "keyframes": ["k0", "k1"] }],
            "keyframes": [{ "$id": "k0", "length": 3, "symbol": null }, { "$id": "k1", "length": 1, "symbol": "s" }],
            "symbols": [{ "$id": "s", "type": "IMAGE", "imageAsset": "nope" }] });
        let (_t, f) = project(&files);
        let p = check(&f);
        assert!(p.iter().any(|p| p.message.contains("idle, frame 4 (Image 0): uses picture nope")), "{p:#?}");
    }
}

use super::*;
use super::staged::Plan;
use crate::library_manifest::Manifest;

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
    if meta["id"].as_str().is_some_and(|i| !i.is_empty()) || ext == "hx" || ext == "as" { meta["id"] = json!(id); }
    // (a script's name says what it is written in)
    if ext == "as" { meta["language"] = json!(crate::native_frames::LANGUAGE); }
    // (what kind of object runs a script is that script's own to say: a new one says nothing yet)
    if let Some(plugins) = meta["pluginMetadata"].as_object_mut() { for (_, v) in plugins.iter_mut() { if let Some(o) = v.as_object_mut() { o.remove("objectType"); } } }
    // (and which part of a package's code a script holds is that script's alone)
    if let Some(plugins) = meta["pluginMetadata"].as_object_mut() { plugins.remove(crate::native_project::NOTES); }
    meta
}

/// how many places in the project name the file at `rel` (by its guid, or its id in the manifest).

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
        let script = name.ends_with(".hx") || name.ends_with(".as");
        if !(name.ends_with(".entity") || name.ends_with(".json") || script || name.ends_with(".palettes")) { continue; }
        let Ok(text) = std::fs::read_to_string(p) else { continue };
        if !guid.is_empty() { count += text.matches(guid).count(); }
        if !id.is_empty() && name.ends_with("manifest.json") { count += text.matches(&format!("\"{id}\"")).count(); }
        if !id.is_empty() && script { count += text.matches(&format!("getContent(\"{id}\")")).count(); }
    }
    Ok(count)
}

/// the folder a file usually lives in, by its kind: where a file brought into the library as a whole goes
fn kind_folder(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "wav" | "ogg" | "mp3" => "library/audio",
        "png" | "jpg" | "jpeg" | "gif" | "ase" | "aseprite" => "library/sprites",
        "hx" | "as" => "library/scripts",
        "entity" => "library/entities",
        _ => "library",
    }
}

/// a picture as the bytes of a PNG file
fn png_bytes(img: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// the name a folder of frames made from `src` gets: its own, less what a file name should not hold
fn frames_stem(src: &Path, fallback: &str) -> String {
    src.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-').collect()).filter(|s: &String| !s.is_empty()).unwrap_or_else(|| fallback.into())
}

/// a picture made from part of another, as it will be written: where, the PNG's bytes, and how many of the game's frames it
/// is shown for when that is known
type Frame = (PathBuf, Vec<u8>, Option<u32>);

/// a GIF's frames, each the whole picture as it shows at that frame, and how long for in milliseconds
fn gif_shown(src: &Path) -> Result<Vec<aseprite::Shown>, String> {
    use image::AnimationDecoder;
    let file = std::io::BufReader::new(std::fs::File::open(src).map_err(|e| e.to_string())?);
    let frames = image::codecs::gif::GifDecoder::new(file).and_then(|d| d.into_frames().collect_frames()).map_err(|e| e.to_string())?;
    Ok(frames.into_iter().map(|f| {
        let (num, den) = f.delay().numer_denom_ms();
        let ms = if den == 0 { 100.0 } else { num as f64 / den as f64 };
        // (a GIF frame with no delay is shown for a tenth of a second, as browsers show it)
        (f.into_buffer(), if ms <= 10.0 { 100.0 } else { ms })
    }).collect())
}

/// a GIF's or an Aseprite file's frames as PNGs in a folder named after it inside `into` (`spark/spark_00.png`, ...), and for
/// each how many of the project's frames (`fps` a second) it is shown for
fn file_frames(src: &Path, into: &Path, fps: u32, ext: &str) -> Result<Vec<Frame>, String> {
    let stem = frames_stem(src, ext);
    let folder = into.join(&stem);
    if folder.exists() { return Err(format!("{stem} is already there")); }
    let named = |e: String| format!("{stem}: {e}");
    let frames: Box<dyn ExactSizeIterator<Item = Result<aseprite::Shown, String>>> = if ext == "gif" { Box::new(gif_shown(src).map_err(named)?.into_iter().map(Ok)) }
        else { Box::new(aseprite::frames(&std::fs::read(src).map_err(|e| named(e.to_string()))?).map_err(named)?) };
    if frames.len() == 0 { return Err(format!("{stem} has no frames")); }
    let width = frames.len().to_string().len().max(2);
    frames.enumerate().map(|(i, f)| {
        let (img, ms) = f.map_err(named)?;
        let shown = ((ms * fps as f64 / 1000.0).round() as u32).max(1);
        Ok((folder.join(format!("{stem}_{i:0width$}.png")), png_bytes(&img)?, Some(shown)))
    }).collect()
}

/// a sprite sheet cut along a grid of `cols` by `rows` cells, each cell a picture of its own in a folder named after the
/// sheet, in reading order (`sheet/sheet_00.png`, ...). a cell with nothing drawn in it is left out. each is shown for
/// `frames` of the game's frames when that is given
fn grid_frames(src: &Path, into: &Path, cols: u32, rows: u32, frames: Option<u32>) -> Result<Vec<Frame>, String> {
    let stem = frames_stem(src, "sheet");
    if cols == 0 || rows == 0 { return Err("a grid needs at least one column and one row".into()); }
    let folder = into.join(&stem);
    if folder.exists() { return Err(format!("{stem} is already there")); }
    let sheet = image::open(src).map_err(|e| format!("{stem}: {e}"))?.to_rgba8();
    let (w, h) = (sheet.width() / cols, sheet.height() / rows);
    if w == 0 || h == 0 { return Err(format!("{stem} is smaller than a {cols} by {rows} grid")); }
    let width = (cols * rows).to_string().len().max(2);
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let cell = image::imageops::crop_imm(&sheet, c * w, r * h, w, h).to_image();
            if cell.pixels().all(|p| p[3] == 0) { continue; }
            out.push((folder.join(format!("{stem}_{:0width$}.png", out.len())), png_bytes(&cell)?, frames));
        }
    }
    if out.is_empty() { return Err(format!("{stem} has nothing drawn in it")); }
    Ok(out)
}

/// a picture's own bookkeeping notes how many of the game's frames it is shown for (`frames:4` among its tags), which
/// is what placing it on the timeline goes by
fn tag_frames(meta: &mut Value, frames: u32) {
    let mut tags: Vec<Value> = meta["tags"].as_array().cloned().unwrap_or_default();
    tags.retain(|t| !t.as_str().is_some_and(|s| s.starts_with("frames:")));
    tags.push(json!(format!("frames:{frames}")));
    meta["tags"] = json!(tags);
}

/// pictures of the library as the page places them on the timeline: each one's guid, the picture itself, and how many
/// of the game's frames it is shown for when its bookkeeping says (a GIF's or an Aseprite file's frames do)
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
/// a new file's `.meta`, with an id nothing else in the library has
pub(crate) fn new_meta(lib: &Path, path: &Path) -> Value {
    let base: String = path.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()).unwrap_or_default();
    meta_for(lib, path, &unique_id(&base, path, &library_ids(lib).0))
}

fn unique_id(base: &str, path: &Path, ids: &std::collections::HashSet<String>) -> String {
    if !ids.contains(base) { return base.to_string(); }
    let folder: String = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()).unwrap_or_default();
    let with = format!("{folder}_{base}");
    if !folder.is_empty() && !ids.contains(&with) { return with; }
    (2..).map(|n| format!("{base}_{n}")).find(|i| !ids.contains(i)).unwrap_or_else(|| base.to_string())
}

/// one change to the library's files: `{ op: "new", path }` (a script, or with `folder: true` a
/// folder), `{ op: "rename", from, to }`, `{ op: "delete", path }`, `{ op: "meta", path }` (a file already in the library
/// given the `.meta` an import would give it), `{ op: "import", into, files, grid? }`
/// (files from anywhere, copied in; a picture with `grid: { cols, rows, frames? }` comes in cut into its cells),
/// `{ op: "undo", stamp }` (a change kept in the trash taken back). every file a change writes is prepared before any is
/// written, and what it replaces is kept in the trash so the change can be undone. says what it did.
pub fn library_op(fraytools: &Path, op: &Value) -> Result<String, String> {
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    crate::places::sealed(dir).map_err(|e| e.to_string())?;
    crate::native_project::opened(fraytools);
    if op["op"] == "undo" { return super::staged::undo(dir, op["stamp"].as_str().unwrap_or("")); }
    let mut plan = Plan::default();
    let (said, label) = plan_op(dir, op, &mut plan)?;
    plan.commit(dir, &label)?;
    Ok(said)
}

fn name_of(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().to_string() }

/// what a library change writes, put in `plan`; what to say it did and what to call it in the trash
fn plan_op(dir: &Path, op: &Value, plan: &mut Plan) -> Result<(String, String), String> {
    let lib = dir.join("library");
    let meta_of = |p: &Path| PathBuf::from(format!("{}.meta", p.display()));
    let plain_id = |p: &Path| -> String { p.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()).unwrap_or_default() };
    let read_json = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    match op["op"].as_str().unwrap_or("") {
        "new" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a new file needs its path")?)?;
            let name = name_of(&path);
            if path.exists() { return Err(format!("{name} is already there")); }
            if op["folder"].as_bool() == Some(true) { plan.folder(&path); return Ok(("made the folder".into(), format!("New Folder {name}"))); }
            if path.extension().is_none_or(|e| e != "hx" && e != "as") { return Err("a new file here is a script: its name ends in .hx or .as".into()); }
            plan.write(&path, Vec::new());
            plan.write_json(meta_of(&path), &meta_for(&lib, &path, &plain_id(&path)))?;
            Ok((format!("made {name}"), format!("New {name}")))
        }
        "meta" => {
            let path = library_path(dir, op["path"].as_str().ok_or("which file needs a .meta?")?)?;
            if !path.is_file() { return Err("that file is not there any more".into()); }
            if meta_of(&path).exists() { return Err(format!("{} already has a .meta", name_of(&path))); }
            let id = unique_id(&plain_id(&path), &path, &library_ids(&lib).0);
            plan.write_json(meta_of(&path), &meta_for(&lib, &path, &id))?;
            Ok((format!("gave {} a .meta", name_of(&path)), format!("Add .meta to {}", name_of(&path))))
        }
        // the trail's newer version in place of a copy whose changes it cannot be put together with
        "trail" => {
            let n = crate::trail_update::replace(dir, &library_path(dir, op["path"].as_str().ok_or("which script should be replaced?")?)?, plan);
            if n == 0 { return Err("the trail here is up to date".into()); }
            Ok((format!("updated {n} trail script(s), the old kept in {}", super::staged::TRASH), "Update Trail".into()))
        }
        // a picture from anywhere made a texture trails can be wrapped in: `{ op: "texture", file }`
        "texture" => {
            let from = Path::new(op["file"].as_str().ok_or("a texture needs its picture")?);
            let name = crate::trail_textures::add(dir, from, &library_ids(&lib).0, plan)?;
            Ok((format!("added the texture {name}"), format!("Add Texture {name}")))
        }
        "rename" => {
            let from = library_path(dir, op["from"].as_str().ok_or("a rename needs what to rename")?)?;
            let to = library_path(dir, op["to"].as_str().ok_or("a rename needs the new name")?)?;
            if !from.exists() { return Err("that file is not there any more".into()); }
            if to.exists() { return Err(format!("{} is already there", name_of(&to))); }
            if from == lib { return Err("the library itself keeps its name".into()); }
            if from.parent() == Some(dir.join(crate::trail_textures::FOLDER).as_path()) && from.extension().is_some_and(|e| e == "png") { return Err("a trail texture keeps its name: trails ask for it by that".into()); }
            plan.rename(&from, &to);
            if meta_of(&from).exists() { plan.rename(meta_of(&from), meta_of(&to)); }
            Ok((format!("renamed to {}", name_of(&to)), format!("Rename {}", name_of(&from))))
        }
        "delete" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a delete needs what to delete")?)?;
            if !path.exists() || path == lib { return Err("that file is not there".into()); }
            let rel = path.strip_prefix(dir).map_err(|e| e.to_string())?.display().to_string().replace('\\', "/");
            plan.trash(&path);
            if meta_of(&path).exists() { plan.trash(meta_of(&path)); }
            Ok((format!("moved {rel} to {}", super::staged::TRASH), format!("Delete {}", name_of(&path))))
        }
        "import" => {
            let asked = op["into"].as_str().ok_or("an import needs where to put the files")?;
            // (brought into the library as a whole, each file goes to the folder its kind usually lives in; into a folder, it goes there)
            let whole = asked.trim_matches('/') == "library";
            let (mut ids, mut guids) = library_ids(&lib);
            let grid = op["grid"].is_object().then(|| (op["grid"]["cols"].as_u64().unwrap_or(1) as u32, op["grid"]["rows"].as_u64().unwrap_or(1) as u32, op["grid"]["frames"].as_u64().map(|n| n as u32)));
            let mut count = 0;
            for file in op["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) {
                let src = Path::new(file);
                let Some(name) = src.file_name() else { continue };
                if !src.is_file() || name.to_string_lossy().ends_with(".meta") { continue; }
                let into = if whole { library_path(dir, kind_folder(src))? } else { library_path(dir, asked)? };
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                // a GIF or an Aseprite file is not a picture the editor can show: its frames come in as pictures of their own, in a folder named
                // after it, each saying how many of the game's frames it is shown for. a sheet cut along a grid comes in the same way
                let cut = match (ext.as_str(), grid) {
                    ("gif" | "ase" | "aseprite", _) => Some(file_frames(src, &into, crate::native_project::fps_of(dir), &ext)?),
                    ("png" | "jpg" | "jpeg", Some((cols, rows, frames))) => Some(grid_frames(src, &into, cols, rows, frames)?),
                    _ => None,
                };
                if let Some(made) = cut {
                    for (png, bytes, frames) in made {
                        if plan.will_exist(&png) { return Err(format!("{} is already there", name_of(&png))); }
                        let mut meta = meta_for(&lib, &png, "");
                        if let Some(n) = frames { tag_frames(&mut meta, n); }
                        plan.write(&png, bytes);
                        plan.write_json(meta_of(&png), &meta)?;
                        count += 1;
                    }
                    continue;
                }
                // an MP3 comes in as Ogg Vorbis, which the game plays
                let ogg = ext == "mp3";
                let name = if ogg { std::ffi::OsString::from(format!("{}.ogg", src.file_stem().unwrap_or_default().to_string_lossy())) } else { name.to_os_string() };
                let to = into.join(&name);
                if plan.will_exist(&to) { return Err(format!("{} is already there", name.to_string_lossy())); }
                let bytes = if ogg { ogg_bytes(src, &name.to_string_lossy())? } else { std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))? };
                plan.write(&to, bytes);
                // it brings its own bookkeeping if it has any beside it and that names nothing already here; otherwise it gets some,
                // with an id no other file of the library has (a script asks for a sound or a picture by its id, folders or not)
                let theirs: Option<Value> = read_json(&meta_of(src));
                let clash = theirs.as_ref().is_some_and(|m| m["id"].as_str().is_some_and(|i| ids.contains(i)) || m["guid"].as_str().is_some_and(|g| guids.contains(g)));
                match theirs {
                    Some(m) if !clash => {
                        plan.write(meta_of(&to), std::fs::read(meta_of(src)).map_err(|e| e.to_string())?);
                        if let Some(i) = m["id"].as_str() { ids.insert(i.to_string()); }
                        if let Some(g) = m["guid"].as_str() { guids.insert(g.to_string()); }
                    }
                    _ => { let id = unique_id(&plain_id(&to), &to, &ids); plan.write_json(meta_of(&to), &meta_for(&lib, &to, &id))?; ids.insert(id); }
                }
                count += 1;
            }
            if count == 0 { return Err("no file was brought in".into()); }
            let s = if count == 1 { "" } else { "s" };
            Ok((format!("brought in {count} file{s}"), format!("Import {count} File{s}")))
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
            plan.folder(&at);
            let stem = name_of(&at);
            let named = |i: usize| at.join(format!("{stem}_{i:02}.png"));
            for (i, (picture, frames)) in shown.iter().enumerate() {
                let png = named(i);
                // (a picture drawn again keeps its bookkeeping: the animations placing it name it by its guid)
                let mut meta = read_json(&meta_of(&png)).unwrap_or_else(|| meta_for(&lib, &png, ""));
                tag_frames(&mut meta, *frames);
                plan.write(&png, png_bytes(picture)?);
                plan.write_json(meta_of(&png), &meta)?;
            }
            // pictures past the new end go where a deleted file goes
            let mut gone = 0;
            for i in shown.len().. {
                let png = named(i);
                if !png.exists() { break; }
                plan.trash(&png);
                if meta_of(&png).exists() { plan.trash(meta_of(&png)); }
                gone += 1;
            }
            let (tag, text) = crate::native_project::clip_def_text(dir, &folder, &def).map_err(|e| e.to_string())?;
            plan.write(tag, text);
            let n = shown.len();
            Ok((format!("{} {stem}: {n} picture{}{}", if fresh { "brought in" } else { "drew" }, if n == 1 { "" } else { "s" },
                if gone > 0 { format!(", {gone} no longer drawn moved to {}", super::staged::TRASH) } else { String::new() }),
                format!("{} {stem}", if fresh { "Import" } else { "Draw" })))
        }
        // an entity's animations: `{ op: "animation", entity: <key>, do: "new" | "duplicate" | "rename" | "delete", name, to }`
        "animation" => {
            let key = op["entity"].as_str().ok_or("an animation change needs its entity")?;
            let path = find_entity(&lib, key).ok_or_else(|| format!("no entity named {key} in this project"))?;
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let before: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let mut entity = before.clone();
            let said = animation_op(&mut entity, op)?;
            // what is kept by the animation's name goes with it: its entries in the entity's stats scripts, and the trails listed for it
            let (what, name, to) = (op["do"].as_str().unwrap_or(""), op["name"].as_str().unwrap_or("").trim(), op["to"].as_str().unwrap_or("").trim());
            let scripts = content_scripts(&lib, dir);
            let mut follow: Vec<PathBuf> = ["hitboxStats", "animationStats"].iter().filter_map(|k| entity["id"].as_str().and_then(|id| scripts[*k][id].as_str())).map(|rel| dir.join(rel)).collect();
            follow.dedup();
            for script in follow {
                let Ok(text) = std::fs::read_to_string(&script) else { continue };
                if let Some(changed) = keyed_field(&text, what, name, to) { plan.write(&script, changed); }
            }
            if what == "rename" {
                if let Some((lister, text)) = trail_scripts(&lib).2 {
                    // (the comments are not in what was read: the file is changed as it stands)
                    let text = std::fs::read_to_string(&lister).unwrap_or(text);
                    let changed = trail_moves_renamed(&text, name, to);
                    if changed != text { plan.write(&lister, changed); }
                }
            }
            // the entity changed where it stands in its text, so nothing else in the file moves (else written afresh)
            let after = super::save::entity_text_changed(&text, &before, &entity).map_or_else(|| serde_json::to_string_pretty(&entity).map_err(|e| e.to_string()), Ok)?;
            plan.write(&path, after);
            let verb = match what { "new" => "New", "duplicate" => "Duplicate", "rename" => "Rename", _ => "Delete" };
            Ok((said, format!("{verb} Animation {name}")))
        }
        // a new entity: `{ op: "entity", path, like }`, empty, of the kind the entity `like` (its key) is (or the project's first)
        "entity" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a new entity needs its path")?)?;
            if path.extension().is_none_or(|e| e != "entity") { return Err("an entity's name ends in .entity".into()); }
            if path.exists() { return Err(format!("{} is already there", name_of(&path))); }
            let all = library_entities(&lib);
            let like = op["like"].as_str().and_then(|s| all.iter().find(|(k, _)| k == s)).or(all.first()).map(|(_, p)| p.clone());
            let like_entity = like.as_deref().and_then(read_json);
            let mut entity = like_entity.clone()
                .unwrap_or_else(|| json!({ "export": true, "paletteMap": { "paletteCollection": null, "paletteMap": null }, "pluginMetadata": {}, "plugins": [], "tags": [], "terrains": [], "tilesets": [], "version": 14 }));
            for list in ["animations", "keyframes", "layers", "symbols", "terrains", "tilesets"] { entity[list] = json!([]); }
            entity["guid"] = json!(fresh_guid(&path.display().to_string()));
            entity["id"] = json!(plain_id(&path));
            let like_id = like_entity.and_then(|e| e["id"].as_str().map(str::to_string));
            // (an SSF2 package takes no new content: its code would be compiled as a script nothing runs)
            let like_id = like_id.filter(|_| crate::native_project::native_of(dir) == crate::native_project::Native::Fraymakers);
            let made = like_id.as_deref().map(|l| content_like(&lib, dir, l, &plain_id(&path), &path)).transpose()?.flatten();
            plan.write_json(&path, &entity)?;
            let mut said = format!("made {}", name_of(&path));
            if let Some((manifest, files)) = made {
                for (file, text, meta) in &files {
                    plan.write(file, text.clone());
                    plan.write_json(meta_of(file), meta)?;
                }
                plan.write_json(lib.join("manifest.json"), manifest.as_value())?;
                said.push_str(&format!(", its content and {} script{}", files.len(), if files.len() == 1 { "" } else { "s" }));
            }
            Ok((said, format!("New Entity {}", name_of(&path))))
        }
        other => Err(format!("\"{other}\" is not something done to the library")),
    }
}

/// a sound as Ogg Vorbis, by way of a file of its own outside the project (the encoder writes to a file)
fn ogg_bytes(src: &Path, name: &str) -> Result<Vec<u8>, String> {
    let pcm = ssf2_converter::sound_extractor::decode_file(src).map_err(|e| e.to_string())?;
    let tmp = std::env::temp_dir().join(format!("peptide-{}-{}", std::process::id(), fresh_guid(name)));
    let made = ssf2_converter::sound_extractor::write_ogg(&pcm, name, &tmp).map_err(|e| e.to_string()).and_then(|_| std::fs::read(&tmp).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    made
}

/// what a new entity needs to be something the game can make, modelled on the content the entity it is like belongs to: the
/// manifest with one more entry (that content's kind and costumes, under the new id), and a script for each one that
/// content names. its stats are that content's own with the new entity named as their sprite; its other stats start
/// empty, and so does its code. None when the entity it is like belongs to no content (art that something else places).
type NewScript = (PathBuf, String, Value);
fn content_like(lib: &Path, project: &Path, like_id: &str, new_id: &str, entity_path: &Path) -> Result<Option<(Manifest, Vec<NewScript>)>, String> {
    let Some(mut manifest) = Manifest::load(lib) else { return Ok(None) };
    let scripts = content_scripts(lib, project);
    let by_id = |id: &str| scripts["ids"][id].as_str().map(|rel| project.join(rel));
    let sprite = |c: &Value| c["objectStatsId"].as_str().and_then(by_id).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| sprite_named(&t)).or_else(|| c["id"].as_str().map(str::to_string));
    let Some(model) = manifest.content().iter().find(|c| c["objectStatsId"].is_string() && sprite(c).as_deref() == Some(like_id)).cloned() else { return Ok(None) };
    if manifest.content().iter().any(|c| c["id"] == new_id) { return Err(format!("the manifest already has content with the id {new_id}")); }
    let model_id = model["id"].as_str().unwrap_or("");
    // (the new scripts go in a folder of their own beside the folder the model's scripts are in)
    let model_dir = manifest.content().iter().find(|c| c["id"] == model_id)
        .and_then(|c| c["objectStatsId"].as_str()).and_then(by_id).and_then(|p| p.parent().map(Path::to_path_buf));
    let folder = model_dir.and_then(|d| d.parent().filter(|g| g.starts_with(lib)).map(Path::to_path_buf)).unwrap_or_else(|| lib.join("scripts"))
        .join(entity_path.file_stem().unwrap_or_default());
    let mut entry = json!({ "id": new_id, "type": model["type"] });
    let mut files: Vec<NewScript> = Vec::new();
    for (key, value) in model.as_object().into_iter().flatten() {
        let (Some(role), Some(old)) = (key.strip_suffix("Id"), value.as_str()) else { continue };
        if role == "ai" { continue; }                                       // (an ai is content of its own: the new thing has none yet)
        let Some(source) = by_id(old) else { entry[key] = value.clone(); continue };   // (costumes: the palette file is shared)
        let id = if let Some(rest) = old.get(..model_id.len()).filter(|h| !model_id.is_empty() && h.eq_ignore_ascii_case(model_id)).and_then(|_| old.get(model_id.len()..)) { format!("{new_id}{rest}") }
            else { format!("{new_id}{}{}", role[..1].to_uppercase(), &role[1..]) };
        let file = folder.join(source.file_name().unwrap_or_default());
        if file.exists() { return Err(format!("{} is already there", file.strip_prefix(project).unwrap_or(&file).display())); }
        let text = match role {
            "objectStats" => { let t = std::fs::read_to_string(&source).map_err(|e| e.to_string())?; t.replace(&format!("getContent(\"{like_id}\")"), &format!("getContent(\"{new_id}\")")).replace(&format!("getContent('{like_id}')"), &format!("getContent('{new_id}')")) }
            "script" => String::new(),
            _ => "{\n}\n".to_string(),
        };
        let mut meta = std::fs::read_to_string(format!("{}.meta", source.display())).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_else(|| json!({ "export": true, "language": if file.extension().is_some_and(|e| e == "as") { "as3" } else { "hscript" }, "pluginMetadata": {}, "plugins": [], "tags": [], "version": 1 }));
        meta["guid"] = json!(fresh_guid(&file.display().to_string()));
        meta["id"] = json!(id);
        if let Some(plugins) = meta["pluginMetadata"].as_object_mut() { plugins.remove(crate::native_project::NOTES); }
        entry[key] = json!(id);
        files.push((file, text, meta));
    }
    manifest.content_mut().ok_or("the manifest has no list of content")?.push(entry);
    Ok(Some((manifest, files)))
}

/// the entity a stats script names as its sprite (`spriteContent: ... getContent("id")`).
pub(super) fn sprite_named(stats: &str) -> Option<String> {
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
pub(super) fn keyed_field(text: &str, what: &str, name: &str, to: &str) -> Option<String> {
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
pub(super) fn trail_moves_renamed(text: &str, name: &str, to: &str) -> String {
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
pub(super) fn animation_op(entity: &mut Value, op: &Value) -> Result<String, String> {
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


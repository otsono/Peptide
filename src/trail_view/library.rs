use super::*;
use super::staged::Plan;
use crate::library_manifest::Manifest;

/// any in the library), with a guid of its own and the id given.
fn meta_for(lib: &Path, path: &Path, id: &str) -> Value {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut all = Vec::new();
    every_file(lib, &mut all);
    // (sounds are one kind whatever they are written as)
    let kinds = if SOUNDS.contains(&ext.as_str()) { SOUNDS.to_vec() } else { vec![ext.as_str()] };
    let like = |p: &&PathBuf| { let name = p.to_string_lossy().to_lowercase(); kinds.iter().any(|k| name.ends_with(&format!(".{k}.meta"))) };
    let near = all.iter().filter(like).find(|p| p.parent() == path.parent()).or_else(|| all.iter().find(like));
    let mut meta = near.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_else(|| json!({ "export": false, "id": "", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2 }));
    meta["guid"] = json!(fresh_guid(&path.display().to_string()));
    // (a sound or a script is found by its id alone, and only one that is exported is in the package)
    if by_id(path) { meta["export"] = json!(true); }
    if meta["id"].as_str().is_some_and(|i| !i.is_empty()) || by_id(path) { meta["id"] = json!(id); }
    // (a script's name says what it is written in)
    if ext == "as" { meta["language"] = json!(crate::native_frames::LANGUAGE); }
    // (what kind of object runs a script is that script's own to say: a new one says nothing yet)
    if let Some(plugins) = meta["pluginMetadata"].as_object_mut() { for (_, v) in plugins.iter_mut() { if let Some(o) = v.as_object_mut() { o.remove("objectType"); } } }
    // (and which part of a package's code a script holds is that script's alone)
    if let Some(plugins) = meta["pluginMetadata"].as_object_mut() { plugins.remove(crate::native_project::NOTES); }
    meta
}

const SOUNDS: [&str; 3] = ["wav", "ogg", "mp3"];

/// whether a file is one scripts and the manifest name by its id: a sound or a script (a picture goes by its guid)
fn by_id(path: &Path) -> bool { let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase(); SOUNDS.contains(&ext.as_str()) || ext == "hx" || ext == "as" }

/// how many places in the project name the file at `rel`, or a file in it when it is a folder: by its guid, by its id in
/// the manifest, or by its id where a script or a frame's code asks for it. what its own folder says of it is not counted
pub fn file_references(fraytools: &Path, rel: &str) -> Result<usize, String> {
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    let path = library_path(dir, rel)?;
    let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut all = Vec::new();
    every_file(&dir.join("library"), &mut all);
    all.retain(|p| !p.to_string_lossy().ends_with(".meta"));
    let (mut guids, mut ids) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    for p in all.iter().filter(|p| p.starts_with(&path)) {
        let meta = read(&PathBuf::from(format!("{}.meta", p.display()))).or_else(|| read(p)).unwrap_or(Value::Null);
        for (key, set) in [("guid", &mut guids), ("id", &mut ids)] { if let Some(v) = meta[key].as_str().filter(|v| !v.is_empty()) { set.insert(v.to_string()); } }
    }
    let quoted = |text: &str, of: &std::collections::HashSet<String>| text.split(['"', '\'']).filter(|t| of.contains(*t)).count();
    // (code inside an entity has its quotes escaped)
    let asked = regex::Regex::new(r#"\b(?:getContent|playSound)\(\s*\\?["']([^"'\\]+)\\?["']"#).map_err(|e| e.to_string())?;
    let mut count = 0;
    for p in all.iter().filter(|p| !p.starts_with(&path)) {
        let name = p.to_string_lossy().to_lowercase();
        let script = name.ends_with(".hx") || name.ends_with(".as");
        if !(name.ends_with(".entity") || name.ends_with(".json") || script || name.ends_with(".palettes")) { continue; }
        let Ok(text) = std::fs::read_to_string(p) else { continue };
        count += quoted(&text, &guids);
        if name.ends_with("manifest.json") { count += quoted(&text, &ids); }
        if script || name.ends_with(".entity") { count += asked.captures_iter(&text).filter(|c| ids.contains(&c[1])).count(); }
    }
    Ok(count)
}

/// every frame script of an entity in the game's own script language: where it is (`idle, frame 4`) and its code
pub(crate) fn frame_codes(e: &Value) -> Vec<(String, &str)> {
    let by = |list: &str| -> HashMap<&str, &Value> { e[list].as_array().into_iter().flatten().filter_map(|x| x["$id"].as_str().map(|i| (i, x))).collect() };
    let (layers, keys) = (by("layers"), by("keyframes"));
    let mut out = Vec::new();
    for anim in e["animations"].as_array().into_iter().flatten() {
        for layer in anim["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_str().and_then(|l| layers.get(l))) {
            if layer["type"] != "FRAME_SCRIPT" || layer["language"] == crate::native_frames::LANGUAGE { continue; }
            let mut frame = 1;
            for key in layer["keyframes"].as_array().into_iter().flatten().filter_map(|k| k.as_str().and_then(|k| keys.get(k))) {
                if let Some(code) = key["code"].as_str().filter(|c| !c.trim().is_empty()) { out.push((format!("{}, frame {frame}", anim["name"].as_str().unwrap_or("?")), code)); }
                frame += key["length"].as_u64().unwrap_or(1);
            }
        }
    }
    out
}

/// every script of the project in the game's own script language as it is on disk, the ones on frames too, for the page to
/// read for mistakes: `{ project, scripts: [{ file, at?, code }] }`
pub fn scripts_json(fraytools: &Path) -> Result<String, String> {
    let dir = fraytools.parent().ok_or("project path has no parent")?;
    let lib = dir.join("library");
    let mut files = Vec::new();
    walk(&lib, "hx", &mut files);
    let mut out: Vec<Value> = files.iter().filter_map(|p| Some(json!({ "file": rel_of(dir, p), "code": std::fs::read_to_string(p).ok()? }))).collect();
    for (_, path, read) in entities_read(&lib) {
        let Ok((e, _)) = read else { continue };
        out.extend(frame_codes(&e).into_iter().map(|(at, code)| json!({ "file": rel_of(dir, &path), "at": at, "code": code })));
    }
    Ok(json!({ "project": fraytools.display().to_string(), "scripts": out }).to_string())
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

/// why a file or folder can't be brought into the library, where it can't
fn not_taken(src: &Path) -> Option<&'static str> {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if src.is_dir() { Some("a folder") } else if !src.is_file() { Some("not found") }
    else if kind_folder(src) == "library" && !["palettes", "json"].contains(&ext.as_str()) { Some("not a kind of file a project uses") } else { None }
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
    if out.is_empty() { return Err(format!("{stem} is empty")); }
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
/// given the `.meta` an import would give it, or the id and export its own lacks), `{ op: "import", into, files, grid? }`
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
            if path.extension().is_none_or(|e| e != "hx" && e != "as") { return Err("the name has to end in .hx or .as".into()); }
            plan.write(&path, Vec::new());
            plan.write_json(meta_of(&path), &meta_for(&lib, &path, &plain_id(&path)))?;
            Ok((format!("made {name}"), format!("New {name}")))
        }
        "meta" => {
            let path = library_path(dir, op["path"].as_str().ok_or("which file needs a .meta?")?)?;
            if !path.is_file() { return Err("that file isn't there any more".into()); }
            let id = unique_id(&plain_id(&path), &path, &library_ids(&lib).0);
            // (one that gives a sound or a script no id, or keeps it out of the package, is set right and keeps the rest)
            if meta_of(&path).exists() {
                let blank = |m: &Value| m["id"].as_str().unwrap_or("").is_empty();
                let Some(mut meta) = read_json(&meta_of(&path)).filter(|m| m.is_object() && by_id(&path) && (blank(m) || m["export"] == false)) else { return Err(format!("{} already has a .meta", name_of(&path))) };
                if blank(&meta) { meta["id"] = json!(id); }
                meta["export"] = json!(true);
                plan.write_json(meta_of(&path), &meta)?;
                return Ok((format!("fixed the .meta of {}", name_of(&path)), format!("Fix .meta of {}", name_of(&path))));
            }
            plan.write_json(meta_of(&path), &meta_for(&lib, &path, &id))?;
            Ok((format!("gave {} a .meta", name_of(&path)), format!("Add .meta to {}", name_of(&path))))
        }
        // the trail's newer version in place of a copy whose changes it cannot be put together with
        "trail" => {
            let n = crate::trail_update::replace(dir, &library_path(dir, op["path"].as_str().ok_or("which script should be replaced?")?)?, plan);
            if n == 0 { return Err("this trail is already up to date".into()); }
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
            if !from.exists() { return Err("that file isn't there any more".into()); }
            if to.exists() { return Err(format!("{} is already there", name_of(&to))); }
            if from == lib { return Err("the library folder can't be renamed".into()); }
            if from.parent() == Some(dir.join(crate::trail_textures::FOLDER).as_path()) && from.extension().is_some_and(|e| e == "png") { return Err("trail textures can't be renamed, because trails look them up by name".into()); }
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
            let mut left: Vec<String> = Vec::new();
            for file in op["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) {
                let src = Path::new(file);
                let Some(name) = src.file_name() else { continue };
                // (a .meta comes in with the file it is beside)
                if name.to_string_lossy().ends_with(".meta") { continue; }
                if let Some(why) = not_taken(src) { left.push(format!("{} ({why})", name.to_string_lossy())); continue; }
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
            let left = if left.is_empty() { String::new() } else { format!("; not brought in: {}", left.join(", ")) };
            if count == 0 { return Err(format!("no file was brought in{left}")); }
            let s = if count == 1 { "" } else { "s" };
            Ok((format!("brought in {count} file{s}{left}"), format!("Import {count} File{s}")))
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
                (crate::native_project::clip_home(&defs, name), ClipDef::of(name), true)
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
            let path = find_entity(&lib, key).ok_or_else(|| format!("there's no entity called {key} in this project"))?;
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let before: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let mut entity = before.clone();
            let mut said = animation_op(&mut entity, op, crate::native_project::own_boxes(dir).as_ref())?;
            // what is kept by the animation's name goes with it: its entries in the entity's stats scripts, and the trails listed for it
            let (what, name, to) = (op["do"].as_str().unwrap_or(""), op["name"].as_str().unwrap_or("").trim(), op["to"].as_str().unwrap_or("").trim());
            let scripts = content_scripts(&lib, dir);
            let mut follow: Vec<(&str, &str)> = ["hitboxStats", "animationStats"].iter().filter_map(|k| Some((*k, scripts[*k][entity["id"].as_str()?].as_str()?))).collect();
            follow.dedup_by_key(|f| f.1);
            // (in an SSF2 package only its fighter's labels are named and added to)
            let ssf2 = crate::native_project::native_of(dir) == crate::native_project::Native::Ssf2;
            let fighter = crate::native_project::fighter_stats(dir).filter(|f| dir.join(&f.entity) == path);
            if ssf2 && fighter.is_none() { follow.clear(); }
            let mine = |e: &Value, n: &str| e["animations"].as_array().into_iter().flatten().find(|a| a["name"] == n).and_then(|a| a["$id"].as_str().map(str::to_string));
            for (role, rel) in follow {
                let script = dir.join(rel);
                let Ok(text) = std::fs::read_to_string(&script) else { continue };
                if what == "new" {
                    // (an attack in SSF2 is a label with an entry, so an empty one would make it that)
                    if !ssf2 && role == "animationStats" && top_field(&text, name).is_none() { if let Some(t) = field_added(&text, name, ": {}") { plan.write(&script, t); } }
                    continue
                }
                let Some(key) = entry_key(&text, name, fighter.as_ref()) else { continue };
                if what != "delete" && entry_key(&text, to, fighter.as_ref()).is_some() { said.push_str(&format!(". {} already has {to}, which was kept", name_of(&script))); continue }
                let shared = others_read(&scripts, &lib, role, entity["id"].as_str().unwrap_or_default(), rel);
                // (an imported animation taken out stays in the package, and so does what is stated for it)
                let label = fighter.as_ref().filter(|_| what == "delete").and_then(|f| f.labels.get(&mine(&before, name)?));
                let changed = match (what, label) {
                    ("delete", Some(label)) => (label != name && top_field(&text, label).is_none()).then(|| keyed_field(&text, "rename", &key, label)).flatten(),
                    ("delete", None) if shared => None,
                    ("rename", _) if shared => keyed_field(&text, "duplicate", &key, to),
                    _ => keyed_field(&text, what, &key, to),
                };
                if let Some(changed) = changed { plan.write(&script, changed); }
            }
            if what == "duplicate" { if let Some(f) = &fighter { copied_from(f, &before, &mut entity, &[(name.to_string(), to.to_string())]); } }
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
        // animations put in another entity: `{ op: "animations", entity: <key>, names, into: <key> | make: <path>, move }`
        "animations" => animations_across(dir, op, plan),
        // a new entity: `{ op: "entity", path, like }`, empty, of the kind the entity `like` (its key) is (or the project's first)
        "entity" => {
            let path = library_path(dir, op["path"].as_str().ok_or("a new entity needs its path")?)?;
            if path.extension().is_none_or(|e| e != "entity") { return Err("the name has to end in .entity".into()); }
            if path.exists() { return Err(format!("{} is already there", name_of(&path))); }
            let all = library_entities(&lib);
            let like = op["like"].as_str().and_then(|s| all.iter().find(|(k, _)| k == s)).or(all.first()).map(|(_, p)| p.clone());
            let like_entity = like.as_deref().and_then(read_json);
            let entity = emptied(like_entity.as_ref(), &path, &plain_id(&path));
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

/// a new entity like another (or like none), with nothing in it
fn emptied(like: Option<&Value>, path: &Path, id: &str) -> Value {
    let mut entity = like.cloned()
        .unwrap_or_else(|| json!({ "export": true, "paletteMap": { "paletteCollection": null, "paletteMap": null }, "pluginMetadata": {}, "plugins": [], "tags": [], "terrains": [], "tilesets": [], "version": 14 }));
    for list in ["animations", "keyframes", "layers", "symbols", "terrains", "tilesets"] { entity[list] = json!([]); }
    entity["guid"] = json!(fresh_guid(&path.display().to_string()));
    entity["id"] = json!(id);
    entity
}

/// animations of one entity put in another, or in a new one that is art alone: each with layers, keyframes and symbols of
/// its own there, and its entries in the stats scripts put in the other's. moved, it is taken out of the first
fn animations_across(dir: &Path, op: &Value, plan: &mut Plan) -> Result<(String, String), String> {
    let lib = dir.join("library");
    let read = |p: &Path| -> Result<(String, Value), String> {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", name_of(p)))?;
        let json = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", name_of(p)))?;
        Ok((text, json))
    };
    let key = op["entity"].as_str().ok_or("copying animations needs their entity")?;
    let path = find_entity(&lib, key).ok_or_else(|| format!("there's no entity called {key} in this project"))?;
    let (text, before) = read(&path)?;
    let moved = op["move"].as_bool() == Some(true);
    let mut names: Vec<&str> = Vec::new();
    for n in op["names"].as_array().into_iter().flatten().filter_map(Value::as_str) { if !names.contains(&n) { names.push(n); } }
    if names.is_empty() { return Err("no animation was picked".into()); }

    // where they go
    let anywhere = crate::native_project::require(dir, "animationsAnywhere").map_err(|e| e.to_string());
    if moved { anywhere.clone()?; }
    let (into, was) = if let Some(rel) = op["make"].as_str() {
        anywhere?;
        let at = library_path(dir, rel)?;
        if at.extension().is_none_or(|e| e != "entity") { return Err("the name has to end in .entity".into()); }
        if at.exists() { return Err(format!("{} is already there", name_of(&at))); }
        let base: String = at.file_stem().unwrap_or_default().to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
        let mut made = emptied(Some(&before), &at, &unique_id(&base, &at, &library_ids(&lib).0));
        // (nothing runs it: it is art for a script to show)
        for v in made["pluginMetadata"].as_object_mut().into_iter().flat_map(|m| m.values_mut()) { if v["objectType"].is_string() { v["objectType"] = json!("VFX"); } }
        (at, (None, made))
    } else {
        let to = op["into"].as_str().ok_or("copying animations needs the entity they go to")?;
        let at = find_entity(&lib, to).ok_or_else(|| format!("there's no entity called {to} in this project"))?;
        if at == path && moved { return Err("that's the entity they are in already".into()); }
        // (an entity whose clip an SSF2 package has takes one. an older project says which at its next export)
        if anywhere.is_err() && crate::native_project::takes_animations(dir).is_some_and(|t| !t.iter().any(|p| dir.join(p) == at)) { return Err(format!("the package has no clip of {to} for an animation to go on")); }
        let (text, json) = read(&at)?;
        (at, (Some(text), json))
    };
    let mut there = was.1.clone();

    // (a name taken there gets a new one)
    let mut taken: Vec<String> = there["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(str::to_string)).collect();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for n in &names {
        let to = std::iter::once(n.to_string()).chain(std::iter::once(format!("{n}_copy"))).chain((2..).map(|i| format!("{n}_copy{i}"))).find(|t| !taken.contains(t)).unwrap_or_default();
        taken.push(to.clone());
        pairs.push((n.to_string(), to));
    }
    let end = there["animations"].as_array().map_or(0, Vec::len);
    animations_copied(&before, &mut there, &pairs, end, crate::native_project::own_boxes(dir).as_ref())?;
    let fighter = crate::native_project::fighter_stats(dir);
    let (from_fighter, to_fighter) = (fighter.as_ref().filter(|f| dir.join(&f.entity) == path), fighter.as_ref().filter(|f| dir.join(&f.entity) == into));
    if let (Some(f), true) = (from_fighter, to_fighter.is_some()) { copied_from(f, &before, &mut there, &pairs); }

    // the entries kept under their names in the stats scripts
    let scripts = content_scripts(&lib, dir);
    let of = |role: &str, e: &Value| e["id"].as_str().and_then(|id| scripts[role][id].as_str()).map(|rel| dir.join(rel));
    let mut texts: BTreeMap<PathBuf, (String, String)> = BTreeMap::new();
    let (mut done, mut left, mut kept): (Vec<PathBuf>, Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new(), Vec::new());
    for (role, called) in [("hitboxStats", "hitbox stats"), ("animationStats", "animation stats")] {
        let Some(from) = of(role, &before).filter(|p| !done.contains(p)) else { continue };
        done.push(from.clone());
        let to = of(role, &there);
        for p in std::iter::once(&from).chain(&to) { if !texts.contains_key(p) { let t = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", name_of(p)))?; texts.insert(p.clone(), (t.clone(), t)); } }
        // (a script other entities read too keeps its entries)
        let shared = before["id"].as_str().is_some_and(|id| scripts[role][id].as_str().is_some_and(|rel| others_read(&scripts, &lib, role, id, rel)));
        for (name, new) in &pairs {
            let source = &texts[&from].1;
            let Some(key) = entry_key(source, name, from_fighter) else { continue };
            let Some((_, ke, ve, _)) = top_field(source, &key) else { continue };
            let entry = source[ke..ve].to_string();
            let put = match &to {
                Some(p) if *p == from && name == new => continue,
                Some(p) if entry_key(&texts[p].1, new, to_fighter).is_some() => { if !kept.contains(&new.as_str()) { kept.push(new); } continue }
                Some(p) => field_added(&texts[p].1, new, &entry).map(|t| (p.clone(), t)),
                None => None,
            };
            let Some((p, t)) = put else { if !left.contains(&called) { left.push(called); } continue };
            if let Some(held) = texts.get_mut(&p) { held.1 = t; }
            if moved && !shared { if let Some(held) = texts.get_mut(&from) { if let Some(t) = keyed_field(&held.1, "delete", &key, "") { held.1 = t; } } }
        }
    }
    for (p, (was, now)) in texts { if was != now { plan.write(p, now); } }

    let write = |text: &str, before: &Value, after: &Value| super::save::entity_text_changed(text, before, after).map_or_else(|| serde_json::to_string_pretty(after).map_err(|e| e.to_string()), Ok);
    match &was.0 { Some(text) => plan.write(&into, write(text, &was.1, &there)?), None => plan.write_json(&into, &there)? }
    if moved {
        let mut after = before.clone();
        for n in &names { animation_op(&mut after, &json!({ "do": "delete", "name": n }), None)?; }
        plan.write(&path, write(&text, &before, &after)?);
    }
    let count = if names.len() == 1 { names[0].to_string() } else { format!("{} animations", names.len()) };
    let place = into.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let mut said = format!("{} {count} to {place}", if moved { "moved" } else { "copied" });
    let renamed: Vec<String> = pairs.iter().filter(|(a, b)| a != b).map(|(a, b)| format!("{a} as {b}")).collect();
    if !renamed.is_empty() { said.push_str(&format!(", {}", renamed.join(", "))); }
    if there["paletteMap"] != before["paletteMap"] { said.push_str(&format!(". {place} uses another palette, so colors may change")); }
    if !kept.is_empty() { said.push_str(&format!(". {place} kept its own stats for {}", kept.join(", "))); }
    if !left.is_empty() { said.push_str(&format!(". some {} stayed with {}", left.join(" and "), path.file_stem().unwrap_or_default().to_string_lossy())); }
    Ok((said, format!("{} {count} to {place}", if moved { "Move" } else { "Copy" })))
}

/// a name as the key of an object: quoted where it has to be
fn key_text(name: &str) -> String {
    if name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { name.to_string() } else { json!(name).to_string() }
}

/// the name a stats script has an animation's entry under: its own. the scripts of a fighter that keep only its numbers can
/// have it under the name they are read by
fn entry_key(text: &str, name: &str, fighter: Option<&crate::native_project::FighterStats>) -> Option<String> {
    let folded = fighter.filter(|f| !f.whole).map(|_| ssf2_converter::abc_parser::normalize_attack_name(name));
    std::iter::once(name.to_string()).chain(folded).find(|n| top_field(text, n).is_some())
}

/// whether another entity of the library reads the stats script `rel` too
fn others_read(scripts: &Value, lib: &Path, role: &str, id: &str, rel: &str) -> bool {
    let ids: Vec<&String> = scripts[role].as_object().into_iter().flatten().filter(|(k, v)| *k != id && *v == rel).map(|(k, _)| k).collect();
    !ids.is_empty() && library_entities(lib).iter().filter_map(|(_, p)| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())).any(|e| ids.iter().any(|i| e["id"] == i.as_str()))
}

/// each copy of a fighter's animation noted with the label of its package the animation is, where the project's scripts
/// have only the numbers of its attack: the rest is in the package under that label
fn copied_from(f: &crate::native_project::FighterStats, from: &Value, to: &mut Value, names: &[(String, String)]) {
    if f.whole { return }
    for (name, new) in names {
        let Some(label) = from["animations"].as_array().into_iter().flatten().find(|a| a["name"] == *name).and_then(|a| f.labels.get(a["$id"].as_str()?)) else { continue };
        for a in to["animations"].as_array_mut().into_iter().flatten().filter(|a| a["name"] == *new) { a["pluginMetadata"][crate::native_project::NOTES] = json!({ "label": label }); }
    }
}

/// a stats script with one more entry at the end of its object: `entry` is what follows the name, colon and all
pub(super) fn field_added(text: &str, name: &str, entry: &str) -> Option<String> {
    let code = super::save::blank_comments(text);
    let open = code.find('{').filter(|at| code[..*at].trim().is_empty())?;       // (the script is that object, nothing before it)
    let key = key_text(name);
    if bracketed(&code, open)?.trim_matches(['{', '}']).trim().is_empty() {
        // (what an empty one holds is only comments, which stay)
        return Some(format!("{}\n\t{key}{entry}{}{}", &text[..=open], if text[open + 1..].starts_with(['\n', '\r']) { "" } else { "\n" }, &text[open + 1..]));
    }
    super::save::with_item_added(text, &code, open, &format!("{key}{entry}"))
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
    if manifest.content().iter().any(|c| c["id"] == new_id) { return Err(format!("{new_id} is already taken in the manifest")); }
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
    // (a value ends at its last code: a comment after it is not part of it)
    let code = super::save::blank_comments(text);
    let (mut i, mut depth, mut found): (usize, i32, Option<(usize, usize)>) = (0, 0, None);
    let mut fresh = false;       // (at the start of a field: just past the object's `{` or a `,`)
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
            b'/' if b.get(i + 1) == Some(&b'*') => { i += 2; while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; } i += 2; continue; }
            q @ (b'"' | b'\'') if !(depth == 1 && fresh && found.is_none()) => { i += 1; while i < b.len() && b[i] != q { if b[i] == b'\\' { i += 1; } i += 1; } }
            b'{' | b'[' | b'(' => { depth += 1; fresh = depth == 1; }
            b'}' | b']' | b')' => { depth -= 1; if depth == 0 { return found.map(|(s, e)| { let end = code[..i].trim_end().len(); (s, e, end, end) }); } }
            b',' if depth == 1 => { if let Some((s, e)) = found { return Some((s, e, code[..i].trim_end().len(), i + 1)); } fresh = true; }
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
    let named = |n: &str| if quoted && !n.contains(['"', '\'', '\\']) { format!("{}{n}{}", &text[ks..ks + 1], &text[ks..ks + 1]) } else { key_text(n) };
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

/// animations of `from`, each `(name, the name it gets)`, put in `to` from the place `at` on. everything in them gets an
/// id of its own, once: what two of their frames share, the copies share
fn animations_copied(from: &Value, to: &mut Value, names: &[(String, String)], at: usize, own: Option<&HashMap<String, &'static str>>) -> Result<(), String> {
    // (a copied box has an id the import doesn't know, so it says itself what it is)
    let mut said = from["layers"].clone();
    super::say_own(&mut said, own);
    let by_id = |list: &str| -> BTreeMap<&str, &Value> { from[list].as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?, v))).collect() };
    let lists = [("layers", said.as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?, v))).collect()), ("keyframes", by_id("keyframes")), ("symbols", by_id("symbols"))];
    for list in ["animations", "layers", "keyframes", "symbols"] { if !to[list].is_array() { to[list] = json!([]); } }
    let mut ids: BTreeMap<(usize, String), String> = BTreeMap::new();
    let mut add: [Vec<Value>; 3] = Default::default();
    // (layers name keyframes, and keyframes the symbol they show)
    fn copy(id: &str, depth: usize, lists: &[(&str, BTreeMap<&str, &Value>); 3], ids: &mut BTreeMap<(usize, String), String>, add: &mut [Vec<Value>; 3]) -> Option<String> {
        if let Some(new) = ids.get(&(depth, id.to_string())) { return Some(new.clone()); }
        let mut one = (*lists[depth].1.get(id)?).clone();
        let new = fresh_guid(&format!("{}|{id}", lists[depth].0));
        one["$id"] = json!(new);
        if depth == 0 { one["keyframes"] = one["keyframes"].as_array().into_iter().flatten().filter_map(|k| copy(k.as_str()?, 1, lists, ids, add)).collect(); }
        if depth == 1 { if let Some(symbol) = one["symbol"].as_str().and_then(|s| copy(s, 2, lists, ids, add)) { one["symbol"] = json!(symbol); } }
        ids.insert((depth, id.to_string()), new.clone());
        add[depth].push(one);
        Some(new)
    }
    let mut anims = Vec::new();
    // (a layer's own notes can name others: what masks it, the ones a light's shadows fall on)
    fn renamed(v: &mut Value, ids: &BTreeMap<(usize, String), String>) {
        match v {
            Value::String(s) => if let Some(new) = ids.get(&(0, s.clone())) { *s = new.clone(); },
            Value::Array(a) => a.iter_mut().for_each(|v| renamed(v, ids)),
            Value::Object(o) => o.values_mut().for_each(|v| renamed(v, ids)),
            _ => {}
        }
    }
    for (name, new) in names {
        let mut anim = from["animations"].as_array().and_then(|a| a.iter().find(|x| x["name"] == *name)).cloned().ok_or_else(|| format!("there's no animation called {name}"))?;
        anim["layers"] = anim["layers"].as_array().into_iter().flatten().filter_map(|l| copy(l.as_str()?, 0, &lists, &mut ids, &mut add)).collect();
        anim["$id"] = json!(fresh_guid(&format!("animation|{name}|{new}")));
        anim["name"] = json!(new);
        anims.push(anim);
    }
    for layer in &mut add[0] { renamed(&mut layer["pluginMetadata"], &ids); }
    if let Some(a) = to["animations"].as_array_mut() { a.splice(at..at, anims); }
    for ((list, _), more) in lists.iter().zip(add) { if let Some(a) = to[*list].as_array_mut() { a.extend(more); } }
    Ok(())
}

/// one change to which animations an entity has. a new one is empty; a copy has layers, keyframes and
/// symbols of its own, each with a fresh id; a deleted one takes with it what only it used.
pub(super) fn animation_op(entity: &mut Value, op: &Value, own: Option<&HashMap<String, &'static str>>) -> Result<String, String> {
    let name = op["name"].as_str().map(str::trim).unwrap_or("");
    let to = op["to"].as_str().map(str::trim).unwrap_or("");
    let has = |e: &Value, n: &str| e["animations"].as_array().is_some_and(|a| a.iter().any(|x| x["name"] == n));
    let fresh = |seed: &str| fresh_guid(&format!("{seed}|{name}|{to}"));
    let what = op["do"].as_str().unwrap_or("");
    if what != "new" && !has(entity, name) { return Err(format!("there's no animation called {name}")); }
    if what != "delete" {
        let made = if what == "new" { name } else { to };
        if made.is_empty() { return Err("an animation needs a name".into()); }
        if has(entity, made) { return Err(format!("there's already an animation called {made}")); }
    }
    let at = |e: &Value| e["animations"].as_array().and_then(|a| a.iter().position(|x| x["name"] == name));
    match what {
        "new" => {
            let mut one = entity["animations"].as_array().and_then(|a| a.first().cloned()).unwrap_or_else(|| json!({ "pluginMetadata": {} }));
            one["$id"] = json!(fresh("animation")); one["name"] = json!(name); one["layers"] = json!([]);
            if let Some(m) = one["pluginMetadata"].as_object_mut() { m.remove(crate::native_project::NOTES); }
            if !entity["animations"].is_array() { entity["animations"] = json!([]); }
            entity["animations"].as_array_mut().ok_or("the entity has no list of animations")?.push(one);
            Ok(format!("made {name}"))
        }
        "rename" => { let i = at(entity).ok_or("gone")?; entity["animations"][i]["name"] = json!(to); Ok(format!("renamed to {to}")) }
        "duplicate" => {
            let i = at(entity).ok_or("gone")?;
            let from = entity.clone();
            animations_copied(&from, entity, &[(name.to_string(), to.to_string())], i + 1, own)?;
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


//! which game a project is native to, and what that means for import and publish.
//!
//! a project is always in the one format the editor works on (entities, pictures, sounds, the
//! manifest). what differs is its code: a project native to Fraymakers holds Fraymakers scripts;
//! one native to SSF2 holds the code of the package it was imported from and the stats that
//! package declares, both as the package states them, with the package itself kept beside it. `peptide.json` in the project's folder says which.
//! its files are the ones its conversion to Fraymakers has, under the same names and ids, with
//! `.as` for `.hx`: the fighter's own class is its `Script.as`, what the package declares is its
//! stats scripts (`declared_of`, `declared_put`), and a script SSF2 has nothing for is a note.
//! the code and stats of an SSF2-native project are translated only when it is published for Fraymakers
//! (`for_fraymakers`), into the project's `build` folder, never into the project.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use ssf2_converter::{run_conversion, ConversionSummary, ConvertOptions};
use std::path::{Path, PathBuf};
use crate::library_manifest::Manifest;

/// where a project made before its files carried Peptide's notes keeps them: read, and taken into
/// the project's files the next time they are saved
pub(crate) const TAG: &str = "peptide.json";
/// the name Peptide's notes go by among a file's `pluginMetadata`, the format's place for a tool's own
pub const NOTES: &str = "com.peptide.Peptide";

/// held while a fighter's conversion runs. what an import has a conversion record (what the
/// package declares, its frames, boxes and pictures) is kept for the whole program, so a second
/// conversion running beside it would record into it too
static CONVERTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// held for the whole of a conversion that makes a project, so two never have the same one in hand
static RUNNING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// what the last conversion to Fraymakers found no package carrying, and warned of, beside its output
const MISSING: &str = "missing.json";

/// how Peptide keeps a project, read once: its notes in the project's own files, under [`NOTES`] in
/// each file's `pluginMetadata`. what goes for the whole project is in the project file; which class
/// a script is (`code`) and which stats it holds (`declared`) are in that script's `.meta`, and read
/// back into the tables the rest of Peptide asks by guid. what Peptide reads by name has a method
/// here; what an import or a publish records for itself is reached by key (`tag["stage"]`). a project
/// with no notes reads as empty: one native to Fraymakers, tested with the game's defaults
pub struct ProjectTag(Value);

/// the project file each folder was last opened by: a folder can hold more than one, and its notes
/// are the open one's
static OPENED: std::sync::Mutex<std::collections::BTreeMap<PathBuf, PathBuf>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// `project` is the project file its folder is worked on by from here on
pub fn opened(project: &Path) {
    let Some(dir) = project.parent().and_then(|d| std::fs::canonicalize(d).ok()) else { return };
    if let Ok(mut o) = OPENED.lock() { o.insert(dir, project.to_path_buf()); }
}

/// the project file in a project's folder: the one it was opened by, else the one named as the
/// folder is, else the first (a hidden one, as a Mac leaves beside a file on another drive, is none)
pub fn project_file(project_dir: &Path) -> Option<PathBuf> {
    let open = std::fs::canonicalize(project_dir).ok().and_then(|d| OPENED.lock().ok()?.get(&d).cloned());
    open.filter(|p| p.is_file()).or_else(|| project_files(project_dir).into_iter().min_by_key(|p| (p.file_stem() != project_dir.file_name(), p.clone())))
}

fn project_files(project_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(project_dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "fraytools") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect()
}

/// every project in a folder of projects, however they are sorted into folders of their own there. a project's own
/// folders are not looked in, nor hidden ones, nor a link further down (it can lead back up).
pub fn projects_in(dir: &Path) -> Vec<PathBuf> {
    // (a projects folder set to a whole disk is not read to its end)
    const DEEP: usize = 6;
    const FOLDERS: usize = 5000;
    let mut found = project_files(dir);
    let mut next = std::collections::VecDeque::from([(dir.to_path_buf(), 0)]);
    let mut read = 0;
    while let Some((at, deep)) = next.pop_front() {
        read += 1;
        if read > FOLDERS { break; }
        for e in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let p = e.path();
            // (what the listing says of each is enough: asking of every file again is slow over a network)
            let Ok(kind) = e.file_type() else { continue };
            let link = kind.is_symlink();
            if e.file_name().to_string_lossy().starts_with('.') || !(kind.is_dir() || (link && deep == 0 && p.is_dir())) { continue; }
            match project_file(&p) {
                Some(f) => found.push(f),
                None if !link && deep + 1 < DEEP => next.push_back((p, deep + 1)),
                None => {}
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

fn read_json(p: &Path) -> Option<Value> { serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok() }

/// the `.meta` of each script in the library, read
fn script_metas(project_dir: &Path) -> Vec<(PathBuf, Value)> {
    let mut files = Vec::new();
    files_under(&project_dir.join("library/scripts"), &mut files);
    files.sort();
    files.into_iter().filter(|p| p.extension().is_some_and(|x| x == "meta"))
        .filter_map(|p| { let v = serde_json::from_str::<Value>(&std::fs::read_to_string(&p).ok()?).ok()?; Some((p, v)) }).collect()
}

impl ProjectTag {
    pub fn load(project_dir: &Path) -> Self {
        let noted = project_file(project_dir).and_then(|p| read_json(&p)).map(|v| v["pluginMetadata"][NOTES].clone()).filter(Value::is_object);
        let Some(mut notes) = noted else { return ProjectTag(read_json(&project_dir.join(TAG)).unwrap_or(Value::Null)) };
        for (_, meta) in script_metas(project_dir) {
            let (Some(guid), own) = (meta["guid"].as_str(), &meta["pluginMetadata"][NOTES]) else { continue };
            if let Some(class) = own["class"].as_str() { notes["code"][guid] = json!(class); }
            // (where among what its fighter declares: `["hero", "projectiles", "shot", "stats"]`)
            let place: Vec<&str> = own["declared"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if let Some((last, above)) = place.split_last() {
                let mut at = &mut notes["declared"];
                for k in above { at = &mut at[*k]; }
                // (two that say they are the same part: the one kept from the import is it)
                let kept = |guid: &str| crate::places::at(project_dir, format!("source/stats/{guid}.as")).is_file();
                if at[*last].as_str().is_none_or(|there| !kept(there) && kept(guid)) { at[*last] = json!(guid); }
            }
        }
        ProjectTag(notes)
    }

    /// the files the notes are kept in, as they should read (`project`: the project file's text, where
    /// it is not the one on disk): the project file, then each script's `.meta` that changes
    pub fn files(&self, project_dir: &Path, project: Option<&str>) -> Result<Vec<(PathBuf, String)>> {
        let file = project_file(project_dir).ok_or_else(|| anyhow!("the project has no project file"))?;
        let text = match project { Some(t) => t.to_string(), None => std::fs::read_to_string(&file)? };
        let mut project: Value = serde_json::from_str(&text).with_context(|| format!("{} did not read", file.display()))?;
        if !project.is_object() { bail!("{} does not read as a project file, so nothing was saved", file.display()); }
        let (noted, beside) = (project["pluginMetadata"][NOTES].is_object(), project_dir.join(TAG));
        if !noted && beside.is_file() && !read_json(&beside).is_some_and(|v| v.is_object()) { bail!("{} did not read, so nothing was saved", beside.display()); }
        let mut notes = self.0.clone();
        crate::places::tidy(project_dir, &mut notes);
        let mut out = Vec::new();
        for (path, mut meta) in script_metas(project_dir) {
            let Some(guid) = meta["guid"].as_str().map(str::to_string) else { continue };
            let mut own = serde_json::Map::new();
            if let Some(class) = notes["code"].as_object_mut().and_then(|c| c.remove(&guid)) { own.insert("class".into(), class); }
            // (the one place among what a fighter declares that names this script)
            fn found(at: &mut Value, guid: &str, place: &mut Vec<String>) -> bool {
                let Some(o) = at.as_object_mut() else { return false };
                if let Some(k) = o.iter().find(|(_, v)| v.as_str() == Some(guid)).map(|(k, _)| k.clone()) { o.remove(&k); place.push(k); return true }
                for (k, v) in o.iter_mut() { place.push(k.clone()); if found(v, guid, place) { return true } place.pop(); }
                false
            }
            let mut place = Vec::new();
            if found(&mut notes["declared"], &guid, &mut place) { own.insert("declared".into(), json!(place)); }
            let was = meta["pluginMetadata"][NOTES].clone();
            let now = if own.is_empty() { Value::Null } else { Value::Object(own) };
            // (a project with no notes yet was never told what another one here keeps in the scripts they share)
            if was == now || (now.is_null() && !noted && !beside.is_file()) { continue }
            if !meta["pluginMetadata"].is_object() { meta["pluginMetadata"] = json!({}); }
            match now { Value::Null => { meta["pluginMetadata"].as_object_mut().map(|m| m.remove(NOTES)); } v => meta["pluginMetadata"][NOTES] = v }
            out.push((path, serde_json::to_string_pretty(&meta)?));
        }
        if !project["pluginMetadata"].is_object() { project["pluginMetadata"] = json!({}); }
        project["pluginMetadata"][NOTES] = notes;
        out.insert(0, (file, serde_json::to_string_pretty(&project)?));
        Ok(out)
    }

    pub fn save(&self, project_dir: &Path) -> Result<()> { self.save_by(project_dir, crate::platform::write_atomic) }

    /// `save`, each file written by `write` (a project still being put together needs none of what keeps a saved one whole)
    fn save_by(&self, project_dir: &Path, write: fn(&Path, String) -> std::io::Result<()>) -> Result<()> {
        // (a folder with no project file yet keeps them beside it)
        if project_file(project_dir).is_none() { return Ok(write(&project_dir.join(TAG), serde_json::to_string_pretty(&self.0)?)?) }
        // (the project file last: one of its scripts' files failing leaves it as it was)
        for (path, text) in self.files(project_dir, None)?.into_iter().rev() {
            if std::fs::read_to_string(&path).is_ok_and(|now| now == text) { continue }
            write(&path, text).with_context(|| format!("writing {}", path.display()))?;
        }
        // the file beside them goes once every project file in the folder has what it says (one that does not read still needs it)
        let Some(old) = read_json(&project_dir.join(TAG)).filter(Value::is_object) else { return Ok(()) };
        let told = |p: PathBuf| -> Result<()> {
            let text = std::fs::read_to_string(&p)?;
            if serde_json::from_str::<Value>(&text)?["pluginMetadata"][NOTES].is_object() { return Ok(()) }
            Ok(write(&p, ProjectTag(old.clone()).files(project_dir, Some(&text))?.remove(0).1)?)
        };
        if project_files(project_dir).into_iter().map(told).filter(Result::is_err).count() == 0 { let _ = std::fs::remove_file(project_dir.join(TAG)); }
        Ok(())
    }

    /// the game the project's code is written for (Fraymakers, where nothing says otherwise)
    pub fn native(&self) -> Native {
        if matches!(self.0["native"].as_str(), Some("ssf2")) { Native::Ssf2 } else { Native::Fraymakers }
    }

    /// the package a project native to SSF2 publishes from, in its folder
    pub fn source(&self, project_dir: &Path) -> Result<PathBuf> {
        let named = self.0["source"].as_str().ok_or_else(|| anyhow!("the project names no source package"))?;
        if !Path::new(named).starts_with("source") { bail!("the project's package is not in its source folder: {named}"); }
        Ok(crate::places::at(project_dir, named))
    }

    /// the fighter and stage the project is tested with (`test`), where it sets them
    pub fn test(&self) -> (Option<String>, Option<String>) {
        let t = &self.0["test"];
        let said = |k: &str| t[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        (said("fighter"), said("stage"))
    }
}

impl std::ops::Index<&str> for ProjectTag {
    type Output = Value;
    fn index(&self, key: &str) -> &Value { &self.0[key] }
}

impl std::ops::IndexMut<&str> for ProjectTag {
    fn index_mut(&mut self, key: &str) -> &mut Value { &mut self.0[key] }
}

/// Peptide's notes on a project as one text, for the page (none where the project has none)
pub fn notes_text(project_dir: &Path) -> Option<String> {
    let t = ProjectTag::load(project_dir);
    t.0.is_object().then(|| t.0.to_string())
}

/// the page's notes on a project (`notes`, one object) as the files they are kept in
pub fn notes_files(project_dir: &Path, notes: Value, project: Option<&str>) -> Result<Vec<(PathBuf, String)>> {
    ProjectTag(notes).files(project_dir, project)
}

/// a project that keeps its notes beside its files has them taken into its files. once.
pub fn notes_move(project_dir: &Path) -> Result<()> {
    if !project_dir.join(TAG).is_file() || project_file(project_dir).is_none() { return Ok(()) }
    let _saving = crate::gui::SAVE_LOCK.lock();
    let t = ProjectTag::load(project_dir);
    if t.0.is_object() { t.save(project_dir) } else { bail!("{TAG} did not read") }
}

/// the game a project's code is written for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Native { Fraymakers, Ssf2 }

impl Native {
    /// as `peptide.json` and the page spell it
    pub fn name(self) -> &'static str { match self { Native::Ssf2 => "ssf2", Native::Fraymakers => "fraymakers" } }
}

/// the game the project in this folder is native to (Fraymakers, where nothing says otherwise).
pub fn native_of(project_dir: &Path) -> Native {
    ProjectTag::load(project_dir).native()
}

/// how many frames a second the project in this folder plays at in the editor (`peptide.json`'s
/// `fps`, else Fraymakers' 60)
pub fn fps_of(project_dir: &Path) -> u32 {
    ProjectTag::load(project_dir).0["fps"].as_u64().map_or(60, |n| n as u32)
}

/// the fighter and stage the project in this folder is tested with (`peptide.json`'s `test`), where it sets them
pub fn test_setup(project_dir: &Path) -> (Option<String>, Option<String>) {
    ProjectTag::load(project_dir).test()
}

/// the format a project in this folder is kept and published in: a Fraymakers project's files, or
/// an SSF2 package (`.swf` inside `.ssf`). a project native to SSF2 can also be translated for
/// Fraymakers, but what that makes is a translation of it: the project itself is the package.
pub fn format_of(project_dir: &Path) -> &'static str { native_of(project_dir).name() }

/// what each engine is able to carry (`publish_features.jsonc`), by engine then feature.
pub fn publish_features() -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, bool>> {
    serde_json::from_str(&ssf2_converter::mappings::strip_jsonc(include_str!("publish_features.jsonc"))).unwrap_or_default()
}

/// what the editor may build in the project in this folder: each feature, and whether the format the
/// project is kept in carries it. a feature its format does not list is one it does not have.
pub fn can(project_dir: &Path) -> std::collections::BTreeMap<String, bool> {
    let table = publish_features();
    let mine = table.get(format_of(project_dir)).cloned().unwrap_or_default();
    let features: std::collections::BTreeSet<&String> = table.values().flat_map(|f| f.keys()).collect();
    features.into_iter().map(|f| (f.clone(), mine.get(f).copied().unwrap_or(false))).collect()
}

/// the project's content a project native to SSF2's code names by the package's names: each projectile
/// its fighters declare, by that name folded the way the game matches it (case and `_` set aside), and the
/// project's content for it as the import recorded it. none for a project native to Fraymakers.
pub fn content_names(project_dir: &Path) -> std::collections::BTreeMap<String, String> {
    let t = ProjectTag::load(project_dir);
    if t.native() != Native::Ssf2 { return Default::default() }
    t["declared"].as_object().into_iter().flat_map(|f| f.values()).flat_map(|f| f["projectiles"].as_object().into_iter().flatten())
        .filter_map(|(name, at)| Some((name.replace('_', "").to_lowercase(), at["content"].as_str()?.to_string()))).collect()
}

/// the package a project native to SSF2 was imported from, as it keeps it
pub fn source_of(project_dir: &Path) -> Result<PathBuf> {
    ProjectTag::load(project_dir).source(project_dir)
}

/// what the frame scripts of a project native to SSF2 show: the clip and frames of each animation
/// (`ssf2_converter::frame_map`). none for a project native to Fraymakers.
pub fn frame_scripts(project_dir: &Path) -> Vec<ssf2_converter::frame_map::Shown> {
    let mut shown: Vec<ssf2_converter::frame_map::Shown> = serde_json::from_value(ProjectTag::load(project_dir)["frameScripts"].clone()).unwrap_or_default();
    let moved = moved_entities(project_dir);
    // (each animation under the name its entity has for it now)
    let mut names: std::collections::HashMap<PathBuf, std::collections::HashMap<String, String>> = std::collections::HashMap::new();
    for s in &mut shown {
        if let Some(now) = moved.get(s.entity.to_string_lossy().as_ref()) { s.entity = PathBuf::from(now); }
        if s.id.is_empty() { continue }
        let named = names.entry(s.entity.clone()).or_insert_with(|| std::fs::read_to_string(crate::places::at(project_dir, &s.entity)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|e| animation_names(&e)).unwrap_or_default());
        if let Some(now) = named.get(&s.id) { s.anim = now.clone(); }
    }
    shown
}

/// an entity's animations: each one's `$id`, and its name
fn animation_names(entity: &Value) -> std::collections::HashMap<String, String> {
    entity["animations"].as_array().into_iter().flatten().filter_map(|a| Some((a["$id"].as_str()?.to_string(), a["name"].as_str()?.to_string()))).collect()
}

/// where a project native to SSF2 keeps which entities it was imported with, within `source/`: each
/// one's path, with its guid and its animations' names by id
const ENTITIES: &str = "entities.json";

fn entities_imported(dir: &Path) -> std::collections::BTreeMap<String, Value> {
    std::fs::read_to_string(dir.join("source").join(ENTITIES)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// the entities imported under a path that is no file now, and where each is: a renamed file, or
/// one in a renamed folder, keeps its guid
fn moved_entities(dir: &Path) -> std::collections::HashMap<String, String> {
    let gone: Vec<(String, Value)> = entities_imported(dir).into_iter().filter(|(p, _)| !crate::places::at(dir, p).is_file()).collect();
    if gone.is_empty() { return Default::default() }
    let now = entities_of(dir).unwrap_or_default();
    gone.into_iter().filter_map(|(p, was)| Some((p, now.iter().find(|(_, e)| e["guid"].is_string() && e["guid"] == was["guid"])?.0.clone()))).collect()
}

/// the entity (its path in the project) that is the fighter of a project native to SSF2's code
pub fn fighter_entity(dir: &Path) -> Option<String> {
    let t = ProjectTag::load(dir);
    let was = t["labels"]["entity"].as_str()?;
    Some(moved_entities(dir).remove(was).unwrap_or_else(|| was.to_string()))
}

/// the scripts that state the attacks and hit boxes of an SSF2 project's fighter (paths within the project), the ids of
/// the animations it was imported with and the label each was, and whether the scripts keep all the package states
pub struct FighterStats { pub fighter: String, pub entity: String, pub id: String, pub attacks: Option<String>, pub hitboxes: Option<String>, pub labels: std::collections::HashMap<String, String>, pub whole: bool }

pub fn fighter_stats(dir: &Path) -> Option<FighterStats> {
    let entity = fighter_entity(dir)?;
    let t = ProjectTag::load(dir);
    if t.native() != Native::Ssf2 { return None }
    let id = serde_json::from_str::<Value>(&std::fs::read_to_string(crate::places::at(dir, &entity)).ok()?).ok()?["id"].as_str()?.to_string();
    let declared = t["declared"].as_object()?;
    let fighter = declared.keys().find(|k| declared.len() == 1 || k.eq_ignore_ascii_case(&id))?.clone();
    let files = scripts_by_guid(dir);
    let at = |part: &str| declared[&fighter][part].as_str().and_then(|g| files.get(g)).map(|f| f.strip_prefix(dir).unwrap_or(f).to_string_lossy().replace('\\', "/"));
    let labels = t["labels"]["ids"].as_object().into_iter().flatten().filter_map(|(i, l)| Some((i.clone(), l.as_str()?.to_string()))).collect();
    Some(FighterStats { entity, id, attacks: at("attacks"), hitboxes: at("hitboxes"), labels, whole: declared[&fighter]["whole"] == true, fighter })
}

/// the fighter's own timeline, and each of its labels whose animation the project has renamed (the
/// label as imported, to the animation's name now)
fn label_renames(project_dir: &Path) -> (Option<u16>, std::collections::BTreeMap<String, String>) {
    let t = ProjectTag::load(project_dir);
    let l = &t["labels"];
    let mut out = std::collections::BTreeMap::new();
    let Some(entity) = l["entity"].as_str() else { return (None, out) };
    let read = |f: PathBuf| std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let holds = |j: &Value| j["animations"].as_array().into_iter().flatten().any(|a| a["$id"].as_str().is_some_and(|id| !l["ids"][id].is_null()));
    // (its file renamed or moved: by its guid, else the one that holds its animations)
    let moved = moved_entities(project_dir);
    let Some(json) = read(crate::places::at(project_dir, moved.get(entity).map_or(entity, String::as_str))).filter(holds).or_else(|| entities_of(project_dir).ok()?.into_iter().map(|e| e.1).find(holds)) else { return (None, out) };
    for a in json["animations"].as_array().into_iter().flatten() {
        let (Some(id), Some(now)) = (a["$id"].as_str(), a["name"].as_str()) else { continue };
        if let Some(was) = l["ids"][id].as_str() { if was != now && !now.is_empty() { out.insert(was.to_string(), now.to_string()); } }
    }
    (l["clip"].as_u64().map(|c| c as u16), out)
}

/// a folder of Peptide's own beside what it is for, hidden and under a name no other has
fn aside(dir: &Path, name: &str) -> PathBuf {
    static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    dir.join(format!(".{name}-{}-{}", std::process::id(), MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
}

/// a project native to SSF2 imported before its animations carried their clips' frame code: the
/// package read again for which clip each animation shows, and that code put on its frames. once.
pub fn frame_scripts_ensure(project_dir: &Path) -> Result<()> {
    let done = |t: &ProjectTag| t.native() != Native::Ssf2 || !t["frameScripts"].is_null();
    if done(&ProjectTag::load(project_dir)) { return Ok(()) }
    let _saving = crate::gui::SAVE_LOCK.lock();
    let mut t = ProjectTag::load(project_dir);
    if done(&t) { return Ok(()) }
    let source = t.source(project_dir)?;
    let staging = aside(&std::env::temp_dir(), "peptide-frames");
    let mut opts = ConvertOptions::new(&source);
    opts.output = staging.clone();
    let shown = { let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner()); let _frames = ssf2_converter::frame_map::record(); let r = run_conversion(opts); let s = ssf2_converter::frame_map::take(); r.map(|_| s) };
    let _ = std::fs::remove_dir_all(&staging);
    let raw = std::fs::read(&source)?;
    let shown = crate::native_frames::put(project_dir, &shown?, &ssf2_converter::ssf::decompress(&raw).unwrap_or(raw.clone()))?;
    crate::native_frames::keep_frame_code(project_dir, &shown)?;
    t["frameScripts"] = serde_json::to_value(shown)?;
    t.save(project_dir)
}

/// how many frames a second a project native to SSF2 plays in the editor: the package's own rate,
/// one editor frame to each of its frames. a project imported before it was laid out so has no
/// `fps` in its tag, and plays at Fraymakers' 60, two editor frames to a package frame
pub const PACKAGE_FPS: u32 = 30;

/// where a project native to SSF2 keeps its import's boxes (`box_map::Kept`), within `source/`
const BOXES: &str = "boxes.json";
const TIMELINES: &str = "timelines.json";

/// the project's entity files, by their path within it
fn entities_of(dir: &Path) -> Result<Vec<(String, Value)>> {
    let mut files = Vec::new();
    crate::trail_view::walk(&dir.join("library/entities"), "entity", &mut files);
    files.sort();
    files.iter().map(|f| {
        let rel = f.strip_prefix(dir).unwrap_or(f).to_string_lossy().replace('\\', "/");
        Ok((rel, serde_json::from_str(&std::fs::read_to_string(f)?).with_context(|| format!("reading {}", f.display()))?))
    }).collect()
}

/// which layers of a project kept in SSF2 are boxes only SSF2 has, as it was imported: each one's kind, by the layer's id.
/// none of any other project's
pub fn own_boxes(dir: &Path) -> Option<std::collections::HashMap<String, &'static str>> {
    require(dir, "ownBoxes").ok()?;
    // (the names alone, as the frames beside them are most of the file)
    #[derive(serde::Deserialize)] struct Of { layer: String, name: String }
    #[derive(serde::Deserialize)] struct Was { read: Of }
    let kept: Vec<Was> = std::fs::read(dir.join("source").join(BOXES)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    Some(kept.into_iter().filter_map(|k| Some((k.read.layer, ssf2_converter::sprite_parser::own_box(&k.read.name)?))).collect())
}

/// when what `own_boxes` says last changed, and its size. none where a project has none
pub fn own_boxes_stamp(dir: &Path) -> Option<(std::time::SystemTime, u64)> {
    require(dir, "ownBoxes").ok()?;
    Some(std::fs::metadata(dir.join("source").join(BOXES)).ok().and_then(|m| Some((m.modified().ok()?, m.len()))).unwrap_or((std::time::UNIX_EPOCH, 0)))
}

/// where a project native to SSF2 keeps its import's image layers (`image_map::Images`), within `source/`
const IMAGES: &str = "images.json";

/// the boxes and image layers a project native to SSF2 was imported with. one imported before they
/// were kept has the package converted again for them, once (and one kept in a form this Peptide
/// doesn't read): what that makes is what it was imported with.
fn kept_from_import(dir: &Path) -> Result<(Vec<ssf2_converter::box_map::Kept>, ssf2_converter::image_map::Images)> {
    let (file, images_file) = (dir.join("source").join(BOXES), dir.join("source").join(IMAGES));
    let read = |f: &Path| std::fs::read_to_string(f).ok();
    if let (Some(kept), Some(images)) = (read(&file).and_then(|t| serde_json::from_str(&t).ok()), read(&images_file).and_then(|t| serde_json::from_str(&t).ok())) { return Ok((kept, images)) }
    let source = ProjectTag::load(dir).source(dir)?;
    let staging = aside(&std::env::temp_dir(), "peptide-boxes");
    let mut opts = ConvertOptions::new(&source);
    opts.output = staging.clone();
    let made = {
        let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner());
        let (_boxes, _images) = (ssf2_converter::box_map::record(), ssf2_converter::image_map::record());
        let r = run_conversion(opts);
        let reads = (ssf2_converter::box_map::take(), ssf2_converter::image_map::take());
        r.map(|s| (project_folder(&s), reads))
    };
    let kept = made.and_then(|(at, ((reads, flipped), (images, painters)))| {
        let ents = entities_of(&at)?;
        Ok((ssf2_converter::box_map::keep(&reads, &flipped, &ents), ssf2_converter::image_map::keep(&images, &painters, &ents)))
    });
    let _ = std::fs::remove_dir_all(&staging);
    let kept = kept?;
    std::fs::write(&file, serde_json::to_string(&kept.0)?)?;
    std::fs::write(&images_file, serde_json::to_string(&kept.1)?)?;
    Ok(kept)
}

/// the picture files of a project, by the guid their `.meta` gives them: their path within it
fn pictures_by_guid(dir: &Path) -> std::collections::HashMap<String, String> {
    let mut metas = Vec::new();
    crate::trail_view::walk(&dir.join("library"), "meta", &mut metas);
    metas.into_iter().filter(|m| m.to_string_lossy().ends_with(".png.meta")).filter_map(|m| {
        let guid = serde_json::from_str::<Value>(&std::fs::read_to_string(&m).ok()?).ok()?["guid"].as_str()?.to_string();
        let png = m.with_extension("");
        Some((guid, png.strip_prefix(dir).unwrap_or(&png).to_string_lossy().replace('\\', "/")))
    }).collect()
}

/// where a project native to SSF2 keeps its palettes files as imported, within `source/`
const PALETTES: &str = "palettes.json";

/// the project's palettes files, by their path within it
fn palettes_of(dir: &Path) -> Result<std::collections::BTreeMap<String, Value>> {
    let mut files = Vec::new();
    crate::trail_view::walk(&dir.join("library"), "palettes", &mut files);
    files.iter().map(|f| {
        let rel = f.strip_prefix(dir).unwrap_or(f).to_string_lossy().replace('\\', "/");
        Ok((rel, serde_json::from_str(&std::fs::read_to_string(f)?).with_context(|| format!("reading {}", f.display()))?))
    }).collect()
}

/// the project's colours put in a copy of the game's costume table where they differ from the
/// import's (`costume_write`): the copy, in `out_dir` under the table's own file name, and what was
/// said, each file's under the name `package` declares for the fighter it was made for. a fighter the table has nothing
/// for is given an entry of its own there. (a project
/// imported before its palettes were kept keeps them as they are now.)
fn costumes_into(dir: &Path, fighters: &[String], package: &Path, out_dir: &Path) -> Result<(Option<PathBuf>, ssf2_converter::costume_write::Written)> {
    let mut said = ssf2_converter::costume_write::Written::default();
    let file = dir.join("source").join(PALETTES);
    let now = palettes_of(dir)?;
    let kept = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let Some(was) = kept.as_ref().and_then(|k| serde_json::from_value::<std::collections::BTreeMap<String, Value>>(k["files"].clone()).ok()) else {
        std::fs::write(&file, serde_json::to_string(&json!({ "files": now, "portrait": {} }))?)?;
        return Ok((None, said));
    };
    // (the slots that stand for the portrait's own colours, and the fighter each file was made for)
    let portrait: std::collections::BTreeMap<String, u32> = kept.as_ref().and_then(|k| serde_json::from_value(k["portrait"].clone()).ok()).unwrap_or_default();
    let owners: std::collections::BTreeMap<String, String> = kept.and_then(|k| serde_json::from_value(k["fighters"].clone()).ok()).unwrap_or_default();
    // (each file as imported: by its path, else, the file renamed or moved, by its guid)
    let before = |path: &str, v: &Value| was.get_key_value(path)
        .or_else(|| was.iter().find(|(p, w)| !now.contains_key(*p) && w["guid"].is_string() && w["guid"] == v["guid"]));
    for (path, w) in &was {
        if !now.contains_key(path) && !now.values().any(|v| w["guid"].is_string() && w["guid"] == v["guid"]) { said.not_written.push(format!("{path}: taken out, but its costumes stay in the game's table")); }
    }
    let edited: Vec<(&String, &Value)> = now.iter().filter(|(k, v)| before(k, v).map(|b| b.1) != Some(*v)).collect();
    if edited.is_empty() { return Ok((None, said)) }
    let model = std::fs::read(package).ok().and_then(|b| ssf2_converter::model::SourceModel::read(&b).ok());
    let from = crate::places::beside(dir, &ProjectTag::load(dir).0);
    // (the table beside where the package came from, else the linked game's own)
    let Some(table) = from.as_deref().and_then(ssf2_converter::costume_write::table_near)
        .or_else(|| crate::config::Config::load().ssf2_app().as_deref().and_then(ssf2_converter::shared_packages::data_of).as_deref().and_then(ssf2_converter::costume_write::table_near)) else {
        if crate::config::Config::load().ssf2_installed().is_none() { said.not_written.push("the colors go in the game's costume table, and SSF2 wasn't found. Set the SSF2 path in Settings".into()); }
        else { said.not_written.push(format!("the colours: no costume table of the game's beside {}, and none in a linked game", from.map(|f| f.display().to_string()).unwrap_or_else(|| "where the package was imported from".into()))); }
        return Ok((None, said));
    };
    let mut bytes = std::fs::read(&table).with_context(|| format!("reading the game's costume table {}", table.display()))?;
    // (a table an export of this project made, put in the game, has these edits already: they go in the one it was made from)
    let (made_file, made_from) = (dir.join("source/tables.json"), out_dir.join("table.from"));
    let mut made: Vec<String> = std::fs::read_to_string(&made_file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if made.contains(&digest_of(&table)) {
        let Ok(from) = std::fs::read(&made_from) else {
            said.not_written.push(format!("the colours: {} is one this project exported, and the one it was made from is gone. put the game's own back", table.display()));
            return Ok((None, said));
        };
        bytes = from;
    } else { made.clear(); }
    let from_bytes = bytes.clone();
    let mut any = false;
    for (path, palettes) in edited {
        let Some((kept_at, old)) = before(path, palettes) else { said.not_written.push(format!("{path}: a palette the import did not make")); continue };
        let Some(id) = owners.get(kept_at).or(fighters.first().filter(|_| fighters.len() == 1)) else { said.not_written.push(format!("{path}: the import kept no fighter for it")); continue };
        // (the name its stats give it, which its costumes are filed under; the package's id for it otherwise)
        let fighter = &model.as_ref()
            .and_then(|m| { let f = m.fighters().into_iter().find(|f| f.getter.to_lowercase() == format!("get{}", id.to_lowercase()))?; Some(f.stats.get("statsName")?.str()?.to_string()) })
            .unwrap_or_else(|| id.clone());
        let (next, w) = ssf2_converter::costume_write::write(&bytes, fighter, old, palettes, &portrait).with_context(|| format!("putting {path} in the costume table"))?;
        if let Some(next) = next { bytes = next; any = true; }
        said.changed.extend(w.changed.into_iter().map(|c| format!("{path}: {c}")));
        said.not_written.extend(w.not_written.into_iter().map(|c| format!("{path}: {c}")));
    }
    if !any { return Ok((None, said)) }
    let out = out_dir.join(table.file_name().ok_or_else(|| anyhow!("the costume table has no file name"))?);
    std::fs::create_dir_all(out_dir)?;
    crate::platform::write_atomic(&made_from, from_bytes)?;
    crate::platform::write_atomic(&out, bytes)?;
    let sha = digest_of(&out);
    if !made.contains(&sha) { made.push(sha); }
    crate::platform::write_atomic(&made_file, serde_json::to_string(&made)?)?;
    Ok((Some(out), said))
}

/// where a project native to SSF2 keeps what its pictures and sounds were as imported, within `source/`
const MEDIA: &str = "media.json";

/// a file as it was: its size and time (which, the same, say it was not touched) and its digest
fn mark_of(f: &Path) -> Value {
    let (len, at) = len_and_time(f);
    json!({ "len": len, "at": at, "sha": digest_of(f) })
}
fn len_and_time(f: &Path) -> (u64, u64) {
    let m = f.metadata().ok();
    (m.as_ref().map(|m| m.len()).unwrap_or(0),
     m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64))
}
fn digest_of(f: &Path) -> String {
    use sha2::Digest;
    std::fs::read(f).map(|b| format!("{:x}", sha2::Sha256::digest(&b))).unwrap_or_default()
}
/// whether a file is no longer what `mark` says it was (its digest read only when its size or time moved)
fn moved(f: &Path, mark: &Value) -> bool {
    let (len, at) = len_and_time(f);
    if mark["len"].as_u64() == Some(len) && mark["at"].as_u64() == Some(at) { return false }
    mark["sha"].as_str() != Some(digest_of(f).as_str())
}

/// the project's sound files, by their path within it
fn sounds_of(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    files_under(&dir.join("library"), &mut files);
    let mut out: Vec<(String, PathBuf)> = files.into_iter()
        .filter(|f| f.extension().and_then(|x| x.to_str()).is_some_and(|x| ["wav", "ogg", "mp3"].contains(&x.to_ascii_lowercase().as_str())))
        .map(|f| (f.strip_prefix(dir).unwrap_or(&f).to_string_lossy().replace('\\', "/"), f.clone())).collect();
    out.sort();
    out
}

/// what the project's pictures and sounds are now, for `media_into` to tell an edited one from one
/// left alone: each picture straight from one of the package's (`pictures`, by path: its id) with its
/// size, and every sound
fn media_marks(dir: &Path, pictures: &std::collections::BTreeMap<String, u16>, shapes: &std::collections::BTreeMap<String, (u16, (f64, f64))>) -> Value {
    // (each by the guid its file is known by, which a rename keeps)
    let guids: std::collections::HashMap<String, String> = pictures_by_guid(dir).into_iter().map(|(g, rel)| (rel, g)).collect();
    let mut pics = serde_json::Map::new();
    for (rel, id) in pictures {
        let f = dir.join(rel);
        let Ok((w, h)) = image::image_dimensions(&f) else { continue };
        let mut m = mark_of(&f);
        m["id"] = json!(id);
        m["size"] = json!([w, h]);
        m["guid"] = json!(guids.get(rel));
        pics.insert(rel.clone(), m);
    }
    // (and each picture drawn from one of its shapes: the shape, and where the picture sits in it)
    let drawn: serde_json::Map<String, Value> = shapes.iter().filter(|(rel, _)| dir.join(rel).exists())
        .map(|(rel, (id, at))| { let mut m = mark_of(&dir.join(rel)); m["id"] = json!(id); m["at"] = json!([at.0, at.1]); m["guid"] = json!(guids.get(rel)); (rel.clone(), m) }).collect();
    let sounds: serde_json::Map<String, Value> = sounds_of(dir).into_iter().map(|(rel, f)| (rel, mark_of(&f))).collect();
    json!({ "pictures": pics, "shapes": drawn, "sounds": sounds })
}

/// the class a sound file is played by: its id as its `.meta` gives it, else its name
fn sound_class(f: &Path) -> String {
    let id = std::fs::read_to_string(format!("{}.meta", f.display())).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|m| m["id"].as_str().filter(|s| !s.is_empty()).map(str::to_string))
        .unwrap_or_else(|| f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let id: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '$' { c } else { '_' }).collect();
    if id.starts_with(|c: char| c.is_ascii_digit()) { format!("_{id}") } else { id }
}

/// the project's pictures and sounds that differ from the import's put in the package
/// (`media_write`): the package, what was said, and the classes new sounds are played by (which
/// are the caller's to compile in). a project imported before they were kept keeps them as they are now.
fn media_into(dir: &Path, swf: Vec<u8>, new_pictures: &std::collections::BTreeMap<String, PathBuf>) -> Result<(Vec<u8>, ssf2_converter::costume_write::Written, Vec<as3c::Source>, std::collections::BTreeMap<String, u16>)> {
    let mut said = ssf2_converter::costume_write::Written::default();
    let file = dir.join("source").join(MEDIA);
    let Some(was) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        std::fs::write(&file, serde_json::to_string(&media_marks(dir, &Default::default(), &Default::default()))?)?;
        return Ok((swf, said, Vec::new(), Default::default()));
    };
    let mut media = ssf2_converter::media_write::Media::default();
    for (guid, f) in new_pictures {
        media.new_pictures.insert(guid.clone(), image::open(f).with_context(|| format!("reading {}", f.display()))?.to_rgba8());
        said.changed.push(format!("picture {}: new", f.strip_prefix(dir).unwrap_or(f).display()));
    }
    let mut classes = Vec::new();
    // (what the package holds: its pictures' sizes, and its sounds by the class each is played by)
    let parsed_buf = ssf2_converter::swf::decompress_swf(&swf[..])?;
    let parsed = ssf2_converter::swf::parse_swf(&parsed_buf)?;
    let sizes = ssf2_converter::image_extractor::picture_sizes(&parsed);
    let package_sounds: std::collections::HashMap<String, u16> = ssf2_converter::sound_extractor::parse_sounds(&parsed).into_iter().map(|s| (s.name, s.char_id)).collect();
    // (where a picture's file is now: a rename keeps its guid)
    let by_guid = pictures_by_guid(dir);
    let now_at = |rel: &String, mark: &Value| -> Option<String> {
        mark["guid"].as_str().and_then(|g| by_guid.get(g).cloned())
            .or_else(|| (crate::places::at(dir, rel).exists() && (mark["guid"].is_null() || !by_guid.values().any(|r| r == rel))).then(|| rel.clone()))
    };
    // (what each of the package's pictures and shapes is given, by the file it is from: several files can be drawn from one)
    let mut given: std::collections::BTreeMap<(&str, u16), (String, image::RgbaImage, Vec<String>)> = Default::default();
    let mut give = |kind: &'static str, id: u16, rel: String, img: image::RgbaImage, said: &mut ssf2_converter::costume_write::Written| -> bool {
        match given.get_mut(&(kind, id)) {
            Some((first, was, _)) if *was != img => { said.not_written.push(format!("{rel}: the package has one picture for it and {first}, which is put in")); false }
            Some((_, _, also)) => { said.changed.push(format!("picture {rel}")); also.push(rel); false }
            None => { said.changed.push(format!("picture {rel}")); given.insert((kind, id), (rel, img, Vec::new())); true }
        }
    };
    if let Some(pics) = was["pictures"].as_object() {
        for (rel, mark) in pics {
            let Some(at) = now_at(rel, mark) else { said.not_written.push(format!("{rel}: taken out, but the package's animations still show it")); continue };
            let (f, rel) = (crate::places::at(dir, &at), &at);
            if !moved(&f, mark) { continue }
            let (Some(id), Some(size)) = (mark["id"].as_u64().and_then(|i| u16::try_from(i).ok()), mark["size"].as_array()) else { continue };
            let size = (size.first().and_then(Value::as_u64).unwrap_or(0) as u32, size.get(1).and_then(Value::as_u64).unwrap_or(0) as u32);
            if sizes.get(&id) != Some(&size) { said.not_written.push(format!("{rel}: the package's picture {id} is not the one it was imported from")); continue }
            let img = image::open(&f).with_context(|| format!("reading {}", f.display()))?.to_rgba8();
            if img.dimensions() != size {
                said.not_written.push(format!("{rel}: now {}x{}, and the package's shapes paint it at {}x{}", img.width(), img.height(), size.0, size.1));
                continue;
            }
            if give("pictures", id, at, img.clone(), &mut said) { media.pictures.insert(id, img); }
        }
    }
    // (a picture drawn from one of its shapes: the shape drawn again as the picture, where the picture sat in it)
    for (rel, mark) in was["shapes"].as_object().into_iter().flatten() {
        let Some(rel) = now_at(rel, mark) else { said.not_written.push(format!("{rel}: taken out, but the package's animations still show it")); continue };
        let f = crate::places::at(dir, &rel);
        if !moved(&f, mark) { continue }
        let (Some(id), Some(at)) = (mark["id"].as_u64().and_then(|i| u16::try_from(i).ok()), mark["at"].as_array()) else { continue };
        let at = (at.first().and_then(Value::as_f64).unwrap_or(0.0), at.get(1).and_then(Value::as_f64).unwrap_or(0.0));
        let img = image::open(&f).with_context(|| format!("reading {}", f.display()))?.to_rgba8();
        if give("shapes", id, rel, img.clone(), &mut said) { media.repaint.insert(id, (img, at)); }
    }
    // (the files left alone that are drawn from a picture put in: they show it too)
    for ((kind, id), (first, _, also)) in &given {
        for (rel, mark) in was[*kind].as_object().into_iter().flatten().filter(|(_, m)| m["id"] == *id) {
            let Some(rel) = now_at(rel, mark).filter(|r| r != first && !also.contains(r)) else { continue };
            if !moved(&crate::places::at(dir, &rel), mark) { said.changed.push(format!("picture {rel}: the package has one picture for it and {first}, so it changes too")); }
        }
    }
    let sounds_was = was["sounds"].as_object().cloned().unwrap_or_default();
    let now = sounds_of(dir);
    for (rel, f) in &now {
        let class = sound_class(f);
        let known = sounds_was.get(rel);
        if known.is_some_and(|mark| !moved(f, mark)) { continue }
        match package_sounds.get(&class) {
            Some(&id) => {
                media.sounds.insert(id, ssf2_converter::sound_extractor::decode_file(f)?);
                said.changed.push(format!("sound {class}"));
            }
            None if known.is_some() => said.not_written.push(format!("{rel}: not one of the package's sounds")),
            None => {
                media.new_sounds.insert(class.clone(), ssf2_converter::sound_extractor::decode_file(f)?);
                classes.push(as3c::Source { path: format!("{rel}.as"), text: format!("package {{\n\timport flash.media.Sound;\n\n\tpublic dynamic class {class} extends Sound {{\n\t}}\n}}\n") });
                said.changed.push(format!("sound {class}: new"));
            }
        }
    }
    for rel in sounds_was.keys() {
        if !now.iter().any(|(r, _)| r == rel) { said.not_written.push(format!("{rel}: taken out, but it stays in the package for the code that plays it")); }
    }
    let (swf, shapes) = ssf2_converter::media_write::write(&swf, &media)?;
    Ok((swf, said, classes, shapes))
}

/// an error unless the project in this folder may have `feature` built (`can`).
pub fn require(project_dir: &Path, feature: &str) -> Result<()> {
    if can(project_dir).get(feature).copied().unwrap_or(false) { return Ok(()); }
    bail!("a {} project can't have {feature}, because {} files don't support it", format_of(project_dir), format_of(project_dir))
}

/// a project converted for Fraymakers is marked as native to it, with where it came from.
pub fn mark_fraymakers(project_dir: &Path, input: &Path) {
    let _ = ProjectTag(json!({ "native": Native::Fraymakers.name(), "from": crate::places::name(project_dir, input).unwrap_or_else(|| json!(input.file_name().unwrap_or_default().to_string_lossy())) })).save(project_dir);
}

/// the fighter and stage a project kept in SSF2's code is tested with, written into its Fraymakers
/// conversion `made` under the ids their own conversions are filed under. one whose conversion is not
/// in Fraymakers' `custom` folder is left out, so the game's default is used; with no folder to look
/// in, each is kept. what was left out or not looked for is said
fn carry_test(from: &Path, made: &Path, custom: Option<&Path>) -> Vec<String> {
    let (fighter, stage) = test_setup(from);
    let mut said = Vec::new();
    let mut test = serde_json::Map::new();
    for (key, kind, id) in [("fighter", "character", fighter), ("stage", "stage", stage.map(|s| crate::ssf2::converted_stage(&s)))] {
        let Some(id) = id else { continue };
        match custom {
            Some(c) if crate::platform::find_custom_package(c, &id, kind).is_none() => {
                said.push(format!("test {key} {id} is not installed in Fraymakers: the game's default is tested with"));
                continue;
            }
            None => said.push(format!("test {key} {id} was not checked: no Fraymakers install is set")),
            _ => {}
        }
        test.insert(key.into(), json!(id));
    }
    if !test.is_empty() {
        let mut t = ProjectTag::load(made);
        t["test"] = Value::Object(test);
        let _ = t.save(made);
    }
    said
}

fn copy_tree(from: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if skip(&src) { continue; }
        if src.is_dir() { copy_tree(&src, &dst, skip)?; continue; }
        // (a file already there with the same size and time is the same file: publishing again copies only what changed)
        let same = match (src.metadata(), dst.metadata()) {
            (Ok(a), Ok(b)) => a.len() == b.len() && a.modified().ok() <= b.modified().ok(),
            _ => false,
        };
        if !same { std::fs::copy(&src, &dst).with_context(|| format!("copying {}", src.display()))?; }
    }
    Ok(())
}

/// `name`, or the first of `name-2`, `name-3`... not taken yet, capitals aside: most disks take two names that
/// differ only by them as one
fn apart(taken: &mut std::collections::HashSet<String>, name: &str) -> String {
    std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name}-{n}")))
        .find(|n| taken.insert(n.replace('-', "_").to_lowercase())).unwrap_or_default()
}

/// the class a script's record names (`hero-2` is `hero`, where a class whose name differs only in capitals has the plain name)
fn class_in(key: &str) -> &str { key.split('-').next().unwrap_or(key) }

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { files_under(&p, out); } else { out.push(p); }
    }
}

/// a script the conversion wrote for Fraymakers: its translated behaviour and its translated
/// stats. the colours it wrote (`...Costumes`) are the project's own, like its pictures.
fn is_translated(script: &Path) -> bool {
    let meta: Value = std::fs::read_to_string(format!("{}.meta", script.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    script.extension().is_some_and(|x| x == "hx") && !meta["id"].as_str().unwrap_or("").ends_with("Costumes")
}

/// what stands in a project native to SSF2 for a script SSF2 has no code or values of
const NO_CODE: &str = "// the package has nothing of its own for this script\n";

/// the scripts of a project, by the guid their `.meta` gives them
fn scripts_by_guid(project_dir: &Path) -> std::collections::HashMap<String, PathBuf> {
    let mut metas = Vec::new();
    crate::trail_view::walk(&project_dir.join("library/scripts"), "meta", &mut metas);
    metas.into_iter().filter_map(|m| {
        let guid = serde_json::from_str::<Value>(&std::fs::read_to_string(&m).ok()?).ok()?["guid"].as_str()?.to_string();
        Some((guid, m.with_extension("")))
    }).collect()
}

/// what a project native to SSF2 declares for each of its fighters (by the id its package knows the
/// fighter by), read back from its stats scripts: the fighter's `CharacterStats`, `AnimationStats` and
/// `HitboxStats`, and each projectile's `Stats` and `HitboxStats`, which `peptide.json`'s `declared`
/// names by guid. each is one ActionScript object. a box is `hitbox<n>`, `n` the box it is for.
pub fn declared_of(project_dir: &Path) -> Result<std::collections::BTreeMap<String, ssf2_converter::declared::Declared>> {
    use ssf2_converter::model::declare::Value as Said;
    use ssf2_converter::abc_parser::{AttackData, CharStats, ProjectileData, BOX_INDEX_KEY};
    let t = ProjectTag::load(project_dir);
    let files = scripts_by_guid(project_dir);
    // (a script the record names: its path, and the object it is. a part the record gives no script has none)
    // (`as_imported` reads the copy of it kept from the import, `source/stats`)
    let read = |as_imported: bool, guid: &Value| -> Result<Option<(String, Said)>> {
        let Some(guid) = guid.as_str() else { return Ok(None) };
        let file = files.get(guid).ok_or_else(|| anyhow!("the project names a stats script that is not in the library (guid {guid})"))?;
        let file = if as_imported { crate::places::at(project_dir, format!("source/stats/{guid}.as")) } else { file.clone() };
        let rel = file.strip_prefix(project_dir).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        let said = as3c::literal::value(&std::fs::read_to_string(&file).with_context(|| format!("reading {rel}"))?).map_err(|e| anyhow!("{rel}: {e}"))?;
        Ok(Some((rel, said)))
    };
    // (scripts that keep everything a fighter states hold texts and lists too: only the numbers are read here)
    let numbers = |rel: &str, at: &str, whole: bool, fields: &Said| -> Result<std::collections::BTreeMap<String, f64>> {
        fields.entries().iter().filter_map(|(k, v)| match v {
            Said::Num(n) => Some(Ok((k.clone(), *n))),
            Said::Bool(b) => Some(Ok((k.clone(), f64::from(u8::from(*b))))),
            _ if whole => None,
            _ => Some(Err(anyhow!("{rel}: {at}.{k} is not a number"))),
        }).collect()
    };
    let boxes = |rel: &str, whole: bool, said: &Said| -> Result<Vec<std::collections::BTreeMap<String, f64>>> {
        said.entries().iter().map(|(name, fields)| {
            let mut hit = numbers(rel, name, whole, fields)?;
            if let Some(n) = name.strip_prefix("hitbox").and_then(|n| n.parse::<u32>().ok()) { hit.entry(BOX_INDEX_KEY.to_string()).or_insert(f64::from(n)); }
            Ok(hit)
        }).collect()
    };
    // (what an attack is kept by: the name it is read by, or its own where another of the scripts' has that one)
    let filed = |d: &ssf2_converter::declared::Declared, anim: &str, whole: bool| -> String {
        let key = ssf2_converter::abc_parser::normalize_attack_name(anim);
        if !whole && d.attacks.get(&key).is_some_and(|a| a.source != anim) { anim.to_string() } else { key }
    };
    let mut out = std::collections::BTreeMap::new();
    for (fighter, at) in t["declared"].as_object().into_iter().flatten() {
        let whole = at["whole"] == true;
        // (scripts that keep everything are read as they are and as they were imported)
        let mut readings = Vec::new();
        for as_imported in [false, true].into_iter().take(if whole { 2 } else { 1 }) {
        let mut d = ssf2_converter::declared::Declared::default();
        if let Some((_, said)) = read(as_imported, &at["stats"])?.filter(|(_, s)| *s != Said::Null) {
            let mut stats = CharStats { values: Default::default(), names: Default::default() };
            for (k, v) in said.entries() {
                match v {
                    Said::Str(text) | Said::Class(text) => { stats.names.insert(k.clone(), text.clone()); }
                    Said::Num(n) => { stats.values.insert(k.clone(), *n); }
                    Said::Bool(b) => { stats.values.insert(k.clone(), f64::from(u8::from(*b))); }
                    _ if whole => {}
                    _ => bail!("{fighter}'s stats: {k} is not a number or a text"),
                }
            }
            d.stats = Some(stats);
        }
        if let Some((rel, said)) = read(as_imported, &at["hitboxes"])? {
            for (anim, list) in said.entries() { d.attacks.entry(filed(&d, anim, whole)).or_insert_with(|| AttackData { hitboxes: Vec::new(), stats: Default::default(), source: anim.clone() }).hitboxes = boxes(&rel, whole, list)?; }
        }
        if let Some((rel, said)) = read(as_imported, &at["attacks"])? {
            for (anim, stats) in said.entries() {
                d.attacks.entry(filed(&d, anim, whole)).or_insert_with(|| AttackData { hitboxes: Vec::new(), stats: Default::default(), source: anim.clone() }).stats =
                    numbers(&rel, anim, whole, stats)?;
            }
        }
        for (name, at) in at["projectiles"].as_object().into_iter().flatten() {
            let mut p = ProjectileData::default();
            if let Some((rel, said)) = read(as_imported, &at["stats"])? {
                for (k, v) in said.entries() {
                    match v {
                        Said::Str(text) | Said::Class(text) => { p.names.insert(k.clone(), text.clone()); }
                        Said::Num(n) => { p.stats.insert(k.clone(), *n); }
                        Said::Bool(b) => { p.flags.insert(k.clone(), *b); }
                        _ if whole => {}
                        _ => bail!("{rel}: {k} is not a number, a text or true or false"),
                    }
                }
            }
            // (kept whole, its boxes are under the part of it that has them)
            if let Some((rel, said)) = read(as_imported, &at["hitboxes"])? {
                p.hitboxes = if whole { said.entries().iter().map(|(_, part)| boxes(&rel, true, part)).collect::<Result<Vec<_>>>()?.concat() } else { boxes(&rel, false, &said)? };
            }
            d.projectiles.insert(name.clone(), p);
        }
        readings.push(d);
        }
        // a script that keeps everything says more than a conversion reads from a package. what
        // the import read from the package (`source/declared`) stands wherever the scripts are as
        // imported, and what was changed in them since, or added, is read from them
        let d = if whole {
            fn carried(now: Option<&Value>, was: Option<&Value>, kept: Option<&Value>) -> Option<Value> {
                let Some(now) = now else { return if was.is_none() { kept.cloned() } else { None } };
                if Some(now) == was { return kept.cloned(); }
                // (a part the import read nothing of is read whole once it is changed)
                if kept.is_none() { return Some(now.clone()); }
                match now {
                    Value::Object(fields) => {
                        let names: std::collections::BTreeSet<&String> = fields.keys().chain(kept.and_then(Value::as_object).into_iter().flat_map(|k| k.keys())).collect();
                        Some(Value::Object(names.into_iter().filter_map(|k| Some((k.clone(), carried(fields.get(k), was.and_then(|w| w.get(k)), kept.and_then(|w| w.get(k)))?))).collect()))
                    }
                    Value::Array(items) => Some(Value::Array(items.iter().enumerate().filter_map(|(i, x)| carried(Some(x), was.and_then(|w| w.get(i)), kept.and_then(|w| w.get(i)))).collect())),
                    leaf => Some(leaf.clone()),
                }
            }
            let kept: Value = serde_json::from_str(&std::fs::read_to_string(crate::places::at(project_dir, format!("source/declared/{fighter}.json"))).with_context(|| format!("reading what {fighter}'s package declared as imported"))?)?;
            let (now, was) = (serde_json::to_value(&readings[0])?, serde_json::to_value(&readings[1])?);
            serde_json::from_value(carried(Some(&now), Some(&was), Some(&kept)).unwrap_or(Value::Null))?
        } else { readings.remove(0) };
        out.insert(fighter.clone(), d);
    }
    Ok(out)
}

/// what `fighter` declares written into the project's stats scripts, as `declared_of` reads it back.
/// each script is written whole, so this is for an import and for a project brought to this layout:
/// an edit made in the editor changes the script's own text.
pub fn declared_put(project_dir: &Path, fighter: &str, d: &ssf2_converter::declared::Declared) -> Result<()> {
    use ssf2_converter::abc_parser::BOX_INDEX_KEY;
    let t = ProjectTag::load(project_dir);
    let at = &t["declared"][fighter];
    if !at.is_object() { bail!("the project keeps no stats scripts for {fighter}"); }
    let files = scripts_by_guid(project_dir);
    let number = |v: f64| if v.is_nan() { "NaN".to_string() } else if v.is_infinite() { format!("{}Infinity", if v < 0.0 { "-" } else { "" }) }
        else if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v:?}") };
    let name = |k: &str| if !k.is_empty() && !k.starts_with(|c: char| c.is_ascii_digit()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') { k.to_string() } else { Value::from(k).to_string() };
    let lines = |fields: Vec<String>| if fields.is_empty() { "{\n}\n".to_string() } else { format!("{{\n\t{}\n}}\n", fields.join(",\n\t")) };
    let inline = |fields: Vec<String>| if fields.is_empty() { "{}".to_string() } else { format!("{{ {} }}", fields.join(", ")) };
    // (a box goes by the one it is for; one that says no box, or the same as another, keeps its own word for it)
    let boxes = |list: &[std::collections::BTreeMap<String, f64>]| -> Vec<String> {
        let of = |hit: &std::collections::BTreeMap<String, f64>| hit.get(BOX_INDEX_KEY).copied().filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n < 1e6);
        list.iter().enumerate().map(|(i, hit)| {
            let own = of(hit).filter(|n| list.iter().filter(|h| of(h) == Some(*n)).count() == 1);
            let fields = hit.iter().filter(|(k, _)| own.is_none() || *k != BOX_INDEX_KEY).map(|(k, v)| format!("{}: {}", name(k), number(*v))).collect();
            format!("{}: {}", own.map_or(format!("box{i}"), |n| format!("hitbox{n}")), inline(fields))
        }).collect()
    };
    // (an attack is filed under the name its package has for it, which is its animation's)
    let filed = |anim: &String, a: &ssf2_converter::abc_parser::AttackData| if a.source.is_empty() { anim.clone() } else { a.source.clone() };
    let put = |guid: &Value, what: &str, text: String| -> Result<()> {
        let guid = guid.as_str().ok_or_else(|| anyhow!("the project names no script for {what}"))?;
        let file = files.get(guid).ok_or_else(|| anyhow!("the script for {what} is not in the library (guid {guid})"))?;
        Ok(std::fs::write(file, format!("// {what}, as its package declares them\n{text}"))?)
    };
    put(&at["stats"], &format!("{fighter}'s stats"), match &d.stats {
        Some(s) => lines(s.values.iter().map(|(k, v)| format!("{}: {}", name(k), number(*v))).chain(s.names.iter().map(|(k, v)| format!("{}: {}", name(k), Value::from(v.as_str())))).collect()),
        None => "null\n".to_string(),
    })?;
    put(&at["attacks"], &format!("the stats of {fighter}'s attacks"), lines(d.attacks.iter().map(|(anim, a)|
        format!("{}: {}", name(&filed(anim, a)), inline(a.stats.iter().map(|(k, v)| format!("{}: {}", name(k), number(*v))).collect()))).collect()))?;
    put(&at["hitboxes"], &format!("the boxes of {fighter}'s attacks"), lines(d.attacks.iter().map(|(anim, a)| {
        let list = boxes(&a.hitboxes);
        format!("{}: {}", name(&filed(anim, a)), if list.is_empty() { "{}".to_string() } else { format!("{{\n\t\t{}\n\t}}", list.join(",\n\t\t")) })
    }).collect()))?;
    for (projectile, p) in &d.projectiles {
        let at = &at["projectiles"][projectile];
        put(&at["stats"], &format!("{projectile}'s stats"), lines(p.stats.iter().map(|(k, v)| format!("{}: {}", name(k), number(*v)))
            .chain(p.flags.iter().map(|(k, v)| format!("{}: {v}", name(k))))
            .chain(p.names.iter().map(|(k, v)| format!("{}: {}", name(k), Value::from(v.as_str())))).collect()))?;
        put(&at["hitboxes"], &format!("{projectile}'s boxes"), lines(boxes(&p.hitboxes)))?;
    }
    Ok(())
}

/// the id a script's `.meta` gives it
fn script_id(script: &Path) -> Option<String> {
    serde_json::from_str::<Value>(&std::fs::read_to_string(format!("{}.meta", script.display())).ok()?).ok()?["id"].as_str().map(str::to_string)
}

/// whether everything `a` states, `b` states the same: each field of an object in `b`'s object of
/// that name, in any order, and any other value equal
fn said_within(a: &ssf2_converter::model::declare::Value, b: &ssf2_converter::model::declare::Value) -> bool {
    use ssf2_converter::model::declare::Value as Said;
    match (a, b) {
        (Said::Obj(x), Said::Obj(_)) => x.iter().all(|(k, v)| b.get(k).is_some_and(|w| said_within(v, w))),
        (Said::Arr(x), Said::Arr(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| said_within(v, w) && said_within(w, v)),
        (Said::Num(x), Said::Num(y)) => x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()),
        _ => a == b,
    }
}

/// the value with each field an object states twice kept once, as the first of them: the one the
/// object ends up with, the last pair being put in first
fn said_once(v: &ssf2_converter::model::declare::Value) -> ssf2_converter::model::declare::Value {
    use ssf2_converter::model::declare::Value as Said;
    match v {
        Said::Obj(kv) => Said::Obj(kv.iter().enumerate().filter(|(i, (k, _))| !kv[..*i].iter().any(|(sooner, _)| sooner == k)).map(|(_, (k, x))| (k.clone(), said_once(x))).collect()),
        Said::Arr(items) => Said::Arr(items.iter().map(said_once).collect()),
        other => other.clone(),
    }
}

/// what a package states for its attacks (or for one projectile) as the two scripts that keep it:
/// each part with its own values, and each part's boxes, a box going by `hitbox<n>` for the
/// package's `attackBox`, `attackBox2` and on
fn said_filed(stated: &ssf2_converter::model::declare::Value) -> (ssf2_converter::model::declare::Value, ssf2_converter::model::declare::Value) {
    use ssf2_converter::model::declare::Value as Said;
    let (mut own, mut boxes) = (vec![], vec![]);
    for (part, v) in stated.entries() {
        let Some(list) = v.get("attackBoxes").filter(|l| matches!(l, Said::Obj(_))) else { own.push((part.clone(), v.clone())); continue };
        own.push((part.clone(), Said::Obj(v.entries().iter().filter(|(k, _)| k != "attackBoxes").cloned().collect())));
        boxes.push((part.clone(), Said::Obj(list.entries().iter().map(|(name, b)| {
            let n = match name.strip_prefix("attackBox") { Some("") => Some(0), Some(k) => k.parse::<u32>().ok().filter(|n| *n >= 2 && n.to_string() == k).map(|n| n - 1), None => None };
            (n.map_or(name.clone(), |n| format!("hitbox{n}")), b.clone())
        }).collect())));
    }
    (Said::Obj(own), Said::Obj(boxes))
}

/// the two scripts `said_filed` makes, as the package states them
fn said_stated(own: &ssf2_converter::model::declare::Value, boxes: &ssf2_converter::model::declare::Value) -> ssf2_converter::model::declare::Value {
    use ssf2_converter::model::declare::Value as Said;
    let of = |list: &Said| ("attackBoxes".to_string(), Said::Obj(list.entries().iter().map(|(name, b)| {
        let n = name.strip_prefix("hitbox").and_then(|k| k.parse::<u32>().ok().filter(|n| n.to_string() == k));
        (n.map_or(name.clone(), |n| if n == 0 { "attackBox".to_string() } else { format!("attackBox{}", n + 1) }), b.clone())
    }).collect()));
    let mut out: Vec<(String, Said)> = own.entries().iter().map(|(part, v)| match (v, boxes.get(part)) {
        (Said::Obj(fields), Some(list)) => (part.clone(), Said::Obj(fields.iter().cloned().chain([of(list)]).collect())),
        _ => (part.clone(), v.clone()),
    }).collect();
    out.extend(boxes.entries().iter().filter(|(part, _)| own.get(part).is_none()).map(|(part, list)| (part.clone(), Said::Obj(vec![of(list)]))));
    Said::Obj(out)
}

/// the scripts of `project_dir`'s fighters that keep everything the fighter states, as the values
/// a class names them for: each script's id, and what it stands for written out. `kept` reads the
/// scripts as they were imported (`source/stats`) in place of the library's
fn said_names(project_dir: &Path, kept: bool) -> Result<std::collections::BTreeMap<String, String>> {
    use ssf2_converter::model::declare::Value as Said;
    let t = ProjectTag::load(project_dir);
    let mut out = std::collections::BTreeMap::new();
    if !t["declared"].as_object().is_some_and(|d| d.values().any(|f| f["whole"] == true)) { return Ok(out); }
    let files = scripts_by_guid(project_dir);
    let read = |guid: &Value| -> Result<Option<(Vec<String>, Said)>> {
        let Some(guid) = guid.as_str() else { return Ok(None) };
        let file = files.get(guid).ok_or_else(|| anyhow!("the project names a stats script that is not in the library (guid {guid})"))?;
        let from = if kept { crate::places::at(project_dir, format!("source/stats/{guid}.as")) } else { file.clone() };
        let rel = from.strip_prefix(project_dir).unwrap_or(&from).to_string_lossy().replace('\\', "/");
        let said = as3c::literal::value(&std::fs::read_to_string(&from).with_context(|| format!("reading {rel}"))?).map_err(|e| anyhow!("{rel}: {e}"))?;
        // (the id its classes were given it by at import, and the one it has now)
        Ok(Some((t["ids"][guid].as_str().map(str::to_string).into_iter().chain(script_id(file)).collect(), said)))
    };
    let mut put = |ids: Vec<String>, said: &Said| { let text = as3c::literal::text(said, 0); for id in ids { out.entry(id).or_insert_with(|| text.clone()); } };
    for at in t["declared"].as_object().into_iter().flatten().map(|(_, at)| at).filter(|at| at["whole"] == true) {
        if let Some((ids, said)) = read(&at["stats"])? { put(ids, &said); }
        if let Some((ids, said)) = read(&at["items"])? { put(ids, &said); }
        if let (Some((ids, own)), Some((_, boxes))) = (read(&at["attacks"])?, read(&at["hitboxes"])?) { put(ids, &said_stated(&own, &boxes)); }
        for p in at["projectiles"].as_object().into_iter().flatten().map(|(_, p)| p) {
            if let (Some((ids, own)), Some((_, boxes))) = (read(&p["stats"])?, read(&p["hitboxes"])?) { put(ids, &said_stated(&own, &boxes)); }
        }
    }
    Ok(out)
}

/// the class that hands the game the fighter, of these (each one's name and text): its name, its method named for the
/// fighter that returns what the package states for it, and the values that method states
fn bundle_in(texts: impl Iterator<Item = (String, String)>, fighter: &str) -> Option<(String, String, Vec<as3c::literal::Stated>)> {
    let bundle = format!("get{fighter}").to_lowercase();
    texts.filter(|(_, text)| text.contains("cData")).find_map(|(class, text)| {
        let said: Vec<as3c::literal::Stated> = as3c::literal::stated(&text).into_iter().filter(|s| s.method.to_lowercase() == bundle).collect();
        let method = said.iter().find(|s| s.var.is_none() && s.value.get("cData").is_some())?.method.clone();
        Some((class, method, said))
    })
}

/// an attack put in a package whose project's scripts keep only the numbers of its fighter's: its name, the label it was
/// copied or renamed from, what the scripts state for it, whether it takes that label's place, and whether it is put over
/// one the package has under its name
struct NewAttack { name: String, label: Option<String>, stated: Option<ssf2_converter::abc_parser::AttackData>, instead: bool, over: bool }

/// the attack called `name`: by the name it is stated under, else by the one it is read by
fn attack_of<'a>(d: &'a ssf2_converter::declared::Declared, name: &str) -> Option<&'a ssf2_converter::abc_parser::AttackData> {
    let filed = ssf2_converter::abc_parser::normalize_attack_name(name);
    d.attacks.values().find(|a| a.source == name).or_else(|| d.attacks.get(&filed).filter(|a| a.source == filed))
}

/// the attacks the package needs beside its own: those the scripts have more, and those of the fighter's animations that
/// were renamed or copied and that the scripts never showed
fn attacks_wanted(dir: &Path, fighter: &str, entities: &[(String, Value)], want: &ssf2_converter::declared::Declared, has: &ssf2_converter::declared::Declared, new: &[String]) -> Vec<NewAttack> {
    let mut labels: std::collections::BTreeMap<String, String> = Default::default();
    let mut renamed = std::collections::BTreeSet::new();
    // (the animations are the main fighter's: another's of the package has only what its own scripts say)
    if let Some(f) = fighter_stats(dir).filter(|f| f.fighter == fighter) {
        for a in entities.iter().filter(|(p, _)| *p == f.entity).flat_map(|(_, e)| e["animations"].as_array().into_iter().flatten()) {
            let own = a["$id"].as_str().and_then(|i| f.labels.get(i));
            if let (Some(name), Some(own)) = (a["name"].as_str(), own) { if name != own { renamed.insert(name.to_string()); } }
            let label = own.cloned().or_else(|| a["pluginMetadata"][NOTES]["label"].as_str().map(str::to_string));
            if let (Some(name), Some(label)) = (a["name"].as_str(), label) { if name != label { labels.insert(name.to_string(), label); } }
        }
    }
    let mut out: Vec<NewAttack> = new.iter().filter_map(|k| want.attacks.get(k)).map(|a| {
        let label = labels.get(&a.source).cloned();
        NewAttack { instead: renamed.contains(&a.source) && label.as_ref().is_some_and(|l| attack_of(want, l).is_none()), name: a.source.clone(), label, stated: Some(a.clone()), over: false }
    }).collect();
    for (name, label) in &labels {
        if out.iter().any(|a| a.name == *name) { continue }
        let under = attack_of(want, label);
        if let Some(own) = attack_of(want, name) {
            // (renamed to a name the package has an attack under, as two that change places are: the scripts' entry came
            // along where the label's own is gone or is another renamed one's)
            if renamed.contains(name) && attack_of(has, label).is_some() && (under.is_none() || renamed.contains(label)) {
                out.push(NewAttack { name: name.clone(), label: Some(label.clone()), stated: Some(own.clone()), instead: under.is_none(), over: true });
            }
            continue
        }
        // (one the scripts showed and show no more was taken out of them)
        let stated = under.cloned();
        if stated.is_none() && attack_of(has, label).is_some() { continue }
        out.push(NewAttack { name: name.clone(), label: Some(label.clone()), stated, instead: false, over: false });
    }
    out
}

/// the attacks put in the package's own lists of them (the one the game is handed, and the one the fighter's class
/// returns), each as the package states the one it was copied from with the numbers of the project's scripts: the
/// package, what was written, and what was not
fn attacks_added(swf: Vec<u8>, fighter: &str, want: &ssf2_converter::declared::Declared, has: &ssf2_converter::declared::Declared, new: &[NewAttack]) -> Result<(Vec<u8>, Vec<String>, Vec<String>)> {
    use ssf2_converter::abc_parser::BOX_INDEX_KEY;
    use ssf2_converter::model::declare::Value as Said;
    type Numbers = std::collections::BTreeMap<String, f64>;
    let texts = crate::native_frames::class_texts(&swf)?;
    let bundle = bundle_in(texts.iter().map(|(c, t)| (c.clone(), t.clone())), fighter);
    // (the list a method returns, or a part of what it returns: the object in place, with what it is a part of, or the variable's)
    let list = |said: &[as3c::literal::Stated], method: &str, part: Option<&str>| -> Option<((usize, usize), Said, Option<Said>)> {
        let returned = said.iter().find(|s| s.method == method && s.var.is_none())?;
        let v = match part { Some(p) => returned.value.get(p)?, None => &returned.value };
        match v {
            Said::Class(var) => said.iter().rfind(|s| s.method == method && s.var.as_deref() == Some(var.as_str())).filter(|s| matches!(s.value, Said::Obj(_))).map(|s| (s.at, said_once(&s.value), None)),
            Said::Obj(_) => Some((returned.at, said_once(v), part.map(|_| returned.value.clone()))),
            _ => None,
        }
    };
    let mut sites = Vec::new();
    if let Some((main, method, said)) = &bundle {
        sites.extend(list(said, method, Some("aData")).map(|s| (main.clone(), s)));
        let stats = said.iter().find(|s| s.var.is_none()).and_then(|s| match s.value.get("cData")? { Said::Class(var) => said.iter().rfind(|s| s.var.as_deref() == Some(var.as_str())).map(|s| &s.value), v => Some(v) });
        if let Some((own, text)) = stats.and_then(|v| v.get("classAPI")?.class()).filter(|c| c != main).and_then(|c| texts.get_key_value(c)) {
            sites.extend(list(&as3c::literal::stated(text), "getAttackStats", None).map(|s| (own.clone(), s)));
        }
    }
    let refused = |why: &str| new.iter().filter(|a| a.stated.is_some()).map(|a| format!("{fighter} {}: its attack data is not in the package, {why}", a.name)).collect::<Vec<_>>();
    if sites.is_empty() { return Ok((swf, vec![], refused("whose code works its attacks out"))) }
    let put = |fields: &mut Vec<(String, Said)>, key: &str, v: Said| match fields.iter_mut().find(|(k, _)| k == key) { Some((_, was)) => *was = v, None => fields.push((key.to_string(), v)) };
    // (the numbers over the package's own: one the scripts have no more goes, a flag stays one)
    let over = |fields: &mut Vec<(String, Said)>, now: &Numbers, was: &[&Numbers]| {
        fields.retain(|(k, _)| k == BOX_INDEX_KEY || now.contains_key(k) || !was.iter().any(|w| w.contains_key(k)));
        for (k, n) in now.iter().filter(|(k, _)| *k != BOX_INDEX_KEY) {
            let flag = matches!(fields.iter().find(|(f, _)| f == k), Some((_, Said::Bool(_)))) && (*n == 0.0 || *n == 1.0);
            put(fields, k, if flag { Said::Bool(*n == 1.0) } else { Said::Num(*n) });
        }
    };
    let entry = |list: &Said, a: &NewAttack| -> Option<Said> {
        let (own, label) = (list.get(&a.name), a.label.as_deref().and_then(|l| list.get(l)));
        let from = if a.over { label.or(own) } else { own.or(label) };
        if from.is_none() && a.stated.is_none() { return None }
        let mut fields = from.map(|v| v.entries().to_vec()).unwrap_or_default();
        if let Some(stated) = &a.stated {
            // (what the package's own has now: as it was, with the numbers the scripts have for that name)
            let was: Vec<_> = a.label.as_deref().into_iter().flat_map(|l| [attack_of(want, l), attack_of(has, l).filter(|_| a.over)]).flatten().collect();
            over(&mut fields, &stated.stats, &was.iter().map(|w| &w.stats).collect::<Vec<_>>());
            let mut boxes = fields.iter().find(|(k, _)| k == "attackBoxes").map(|(_, v)| v.entries().to_vec()).unwrap_or_default();
            let index = |b: &Numbers| b.get(BOX_INDEX_KEY).map(|n| *n as u32);
            let called = |n: u32| if n == 0 { "attackBox".to_string() } else { format!("attackBox{}", n + 1) };
            let gone: Vec<String> = was.iter().flat_map(|w| &w.hitboxes).filter_map(index).filter(|n| !stated.hitboxes.iter().any(|b| index(b) == Some(*n))).map(called).collect();
            boxes.retain(|(k, _)| !gone.contains(k));
            for b in &stated.hitboxes {
                let Some(n) = index(b) else { continue };
                let mut one = boxes.iter().find(|(k, _)| *k == called(n)).map(|(_, v)| v.entries().to_vec()).unwrap_or_default();
                over(&mut one, b, &was.iter().filter_map(|w| w.hitboxes.iter().find(|h| index(h) == Some(n))).collect::<Vec<_>>());
                put(&mut boxes, &called(n), Said::Obj(one));
            }
            if !boxes.is_empty() { put(&mut fields, "attackBoxes", Said::Obj(boxes)); }
        }
        Some(Said::Obj(fields))
    };
    let (mut sources, mut done) = (Vec::new(), std::collections::BTreeSet::new());
    for (class, (at, list, within)) in sites {
        let mut all = list.entries().to_vec();
        for a in new {
            let Some(v) = entry(&list, a).filter(|v| list.get(&a.name) != Some(v)) else { continue };
            put(&mut all, &a.name, v);
            if let (true, Some(l)) = (a.instead, &a.label) { all.retain(|(k, _)| k != l); }
            done.insert(a.name.as_str());
        }
        let mut all = Said::Obj(all);
        if let Some(Said::Obj(mut parts)) = within { put(&mut parts, "aData", all); all = Said::Obj(parts); }
        let was = &texts[&class];
        let mut now = was.clone();
        now.replace_range(at.0..at.1, &as3c::literal::text(&all, 3));
        if let as3c::Narrowed::Members(text) = as3c::changed_members(was, &now, &ssf2_converter::as3_source::UNREAD).0 { sources.push(as3c::Source { path: format!("{class}.as"), text }); }
    }
    if sources.is_empty() { return Ok((swf, vec![], vec![])) }
    match as3c::into_package(&swf, &sources) {
        Ok((next, _)) => Ok((next, new.iter().filter(|a| done.contains(a.name.as_str())).map(|a| match &a.label {
            Some(l) => format!("{fighter} {}: its attack data, as {l}'s with the numbers of its scripts", a.name),
            None => format!("{fighter} {}: its attack data, the numbers of its scripts", a.name),
        }).collect(), vec![])),
        Err(e) => Ok((swf, vec![], refused(&format!("as it does not compile: {e:#}")))),
    }
}

/// a fighter's stats scripts made to keep everything its package states for it, texts and lists
/// with the numbers, and its classes made to name those scripts where they stated the same values
/// themselves. `Ok(false)`, and nothing changed, for a package that works some of it out in code,
/// states it in a shape the scripts do not keep, or has no script for a part of it.
fn said_whole(project_dir: &Path, fighter: &str, numbers: &ssf2_converter::declared::Declared) -> Result<bool> {
    use ssf2_converter::model::declare::Value as Said;
    let mut t = ProjectTag::load(project_dir);
    let files = scripts_by_guid(project_dir);
    let classes = project_dir.join("source/classes");
    let texts = std::fs::read_dir(&classes).into_iter().flatten().flatten().filter_map(|e| Some((e.path().file_stem()?.to_string_lossy().into_owned(), std::fs::read_to_string(e.path()).ok()?)));
    let Some((main, method, said)) = bundle_in(texts, fighter) else { return Ok(false) };
    let returned = &said.iter().find(|s| s.var.is_none()).ok_or_else(|| anyhow!("{main} returns nothing for {fighter}"))?.value;
    // (each of the four is a variable the method gave a stated value, that value in place, or nothing)
    let part = |key: &str| -> Option<Said> {
        match returned.get(key)? {
            Said::Class(var) => said.iter().rfind(|s| s.var.as_deref() == Some(var)).map(|s| said_once(&s.value)),
            Said::Null => Some(Said::Null),
            v @ Said::Obj(_) => Some(said_once(v)),
            _ => None,
        }
    };
    let (Some(stats), Some(attacks), Some(projectiles), Some(items)) = (part("cData"), part("aData"), part("pData"), part("iData")) else { return Ok(false) };
    let at = t["declared"][fighter].clone();
    let id_of = |guid: &Value| guid.as_str().and_then(|g| files.get(g)).and_then(|f| script_id(f))
        .filter(|id| !id.is_empty() && !id.starts_with(|c: char| c.is_ascii_digit()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    let (Some(stats_id), Some(attacks_id), Some(_)) = (id_of(&at["stats"]), id_of(&at["attacks"]), id_of(&at["hitboxes"])) else { return Ok(false) };
    if !matches!(stats, Said::Obj(_)) || !matches!(attacks, Said::Obj(_)) || !matches!(projectiles, Said::Obj(_) | Said::Null) { return Ok(false); }
    // what goes in each script, by its guid, and what each of the four is written as where a class states it
    let mut put: Vec<(String, String, Said)> = vec![(at["stats"].as_str().unwrap_or_default().to_string(), format!("{fighter}'s stats"), stats.clone())];
    let (own, boxes) = said_filed(&attacks);
    if !said_within(&said_stated(&own, &boxes), &attacks) || !said_within(&attacks, &said_stated(&own, &boxes)) { return Ok(false); }
    put.push((at["attacks"].as_str().unwrap_or_default().to_string(), format!("the stats of {fighter}'s attacks"), own));
    put.push((at["hitboxes"].as_str().unwrap_or_default().to_string(), format!("the boxes of {fighter}'s attacks"), boxes));
    let mut named: Vec<(String, Said, String)> = vec![(stats_id.clone(), stats.clone(), stats_id), (attacks_id.clone(), attacks.clone(), attacks_id)];
    let mut fired = vec![];
    for (name, p) in projectiles.entries() {
        let p_at = &at["projectiles"][name];
        // (one with no scripts of its own stays written out where a class states it)
        let (Some(id), Some(_)) = (id_of(&p_at["stats"]), id_of(&p_at["hitboxes"])) else { fired.push((name.clone(), p.clone())); continue };
        let (own, boxes) = said_filed(p);
        if !said_within(&said_stated(&own, &boxes), p) || !said_within(p, &said_stated(&own, &boxes)) { return Ok(false); }
        put.push((p_at["stats"].as_str().unwrap_or_default().to_string(), format!("{name}'s stats"), own));
        put.push((p_at["hitboxes"].as_str().unwrap_or_default().to_string(), format!("{name}'s boxes"), boxes));
        fired.push((name.clone(), Said::Class(id)));
    }
    // (a class that states some of the projectiles is written with each by its script's name)
    if fired.iter().any(|(_, v)| matches!(v, Said::Class(_))) { named.push((String::new(), projectiles.clone(), as3c::literal::text(&Said::Obj(fired.clone()), 2))); }
    // (what it states for its items is a script of its own, beside its stats)
    if matches!(items, Said::Obj(_)) {
        let Some(beside) = at["stats"].as_str().and_then(|g| files.get(g)).and_then(|f| f.parent()) else { return Ok(false) };
        let (file, guid, id) = (beside.join("ItemStats.as"), ssf2_converter::uuid_gen::det_uuid(&format!("declared:{fighter}:items")), format!("{fighter}ItemStats"));
        if id_of(&at["stats"]).is_none() || id.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '_')) || file.exists() { return Ok(false); }
        std::fs::write(&file, NO_CODE)?;
        std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
            "export": false, "guid": guid, "id": id,
            "language": crate::native_frames::LANGUAGE, "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
        t.0["declared"][fighter]["items"] = json!(guid);
        put.push((guid, format!("the stats of {fighter}'s items"), items.clone()));
        named.push((id.clone(), items.clone(), id));
    }
    let files = scripts_by_guid(project_dir);
    for (guid, what, said) in &put {
        let file = files.get(guid).ok_or_else(|| anyhow!("the script for {what} is not in the library (guid {guid})"))?;
        std::fs::write(file, format!("// {what}, as its package declares them\n{}\n", as3c::literal::text(said, 0)))?;
    }
    t.0["declared"][fighter]["whole"] = json!(true);
    // (the id each goes by in the classes, which a new one in its `.meta` does not change)
    for (guid, _, _) in &put { if let Some(id) = files.get(guid).and_then(|f| script_id(f)) { t.0["ids"][guid.as_str()] = json!(id); } }
    t.save(project_dir)?;
    std::fs::create_dir_all(project_dir.join("source/stats"))?;
    for (guid, _, _) in &put { std::fs::copy(&files[guid], crate::places::at(project_dir, format!("source/stats/{guid}.as")))?; }
    // (and the numbers the import read from the package, which a conversion of the project starts from)
    std::fs::create_dir_all(project_dir.join("source/declared"))?;
    std::fs::write(crate::places::at(project_dir, format!("source/declared/{fighter}.json")), serde_json::to_string(numbers)?)?;
    // the classes that state these values name the scripts for them: the one that hands them to
    // the game, where it gives each to a variable, and the fighter's own, where a method of the
    // game's own name for one of the four returns it (all of it, or some of what the scripts hold)
    let own_class = stats.get("classAPI").and_then(|v| v.class()).and_then(|own| t["code"].as_object().into_iter().flatten().filter_map(|(_, c)| c.as_str()).find(|c| class_in(c) == own)).map(str::to_string);
    let own_methods = [("getOwnStats", 0), ("getAttackStats", 1), ("getProjectileStats", usize::MAX), ("getItemStats", usize::MAX)];
    for (class, of_main) in [(Some(main.clone()), true), (own_class.filter(|c| *c != main), false)] {
        let Some(class) = class else { continue };
        let script = t["code"].as_object().into_iter().flatten().find(|(_, c)| c.as_str() == Some(class.as_str())).and_then(|(guid, _)| files.get(guid)).cloned();
        for file in [Some(classes.join(format!("{class}.as"))), script].into_iter().flatten() {
            let Ok(mut text) = std::fs::read_to_string(&file) else { continue };
            let said = as3c::literal::stated(&text);
            let mut sites: Vec<((usize, usize), String)> = vec![];
            if of_main {
                let Some(returned) = said.iter().find(|s| s.method == method && s.var.is_none()) else { continue };
                let naming = |v: &Said| named.iter().find(|(_, whole, _)| said_within(&said_once(v), whole) && said_within(whole, &said_once(v))).map(|(_, _, as_named)| as_named.clone());
                // (one stated in place is written over with the rest of what is returned)
                let mut handed = returned.value.entries().to_vec();
                for (key, v) in handed.iter_mut().filter(|(k, _)| ["cData", "aData", "pData", "iData"].contains(&k.as_str())) {
                    if matches!(v, Said::Obj(_)) { if let Some(as_named) = naming(v) { *v = Said::Class(as_named); } continue }
                    let Some(site) = returned.value.get(key).and_then(|v| v.class()).and_then(|var| said.iter().rfind(|s| s.method == method && s.var.as_deref() == Some(var))) else { continue };
                    if let Some(as_named) = naming(&site.value) { sites.push((site.at, as_named)); }
                }
                let handed = Said::Obj(handed);
                if handed != returned.value { sites.push((returned.at, as3c::literal::text(&handed, 3))); }
            } else {
                for (name, which) in own_methods {
                    let Some(returned) = said.iter().find(|s| s.method == name && s.var.is_none()) else { continue };
                    let site = match &returned.value { Said::Class(var) => said.iter().rfind(|s| s.method == name && s.var.as_deref() == Some(var.as_str())), _ => Some(returned) };
                    let Some(site) = site.filter(|s| !s.value.entries().is_empty()) else { continue };
                    let whole = if which < named.len() { Some(&named[which]) } else { named.iter().skip(2).find(|(id, _, _)| id.is_empty() == (name == "getProjectileStats")) };
                    let Some((id, _, _)) = whole.filter(|(_, whole, _)| said_within(&said_once(&site.value), whole)) else { continue };
                    // (the projectiles it states, each by its script's name)
                    let as_named = if id.is_empty() { as3c::literal::text(&Said::Obj(fired.iter().filter(|(p, _)| site.value.get(p).is_some()).cloned().collect()), 3) } else { id.clone() };
                    sites.push((site.at, as_named));
                }
            }
            sites.sort();
            for ((a, b), as_named) in sites.into_iter().rev() { text.replace_range(a..b, &as_named); }
            std::fs::write(&file, text)?;
        }
    }
    Ok(true)
}

/// the folder a conversion's project is in: the one its `.fraytools` file sits in (a single
/// fighter's run reports the output folder and writes the project a level down), or the run's own
/// folder when its files sit in more than one (one package made into several projects)
pub fn project_folder(summary: &ConversionSummary) -> PathBuf {
    let mut parents: Vec<PathBuf> = summary.fraytools_files.iter().filter_map(|f| f.parent().map(Path::to_path_buf)).collect();
    parents.sort();
    parents.dedup();
    match parents.as_slice() { [one] => one.clone(), _ => summary.project_dir.clone() }
}

/// the start of the error a conversion stops with when a project of the same name is already
/// where it goes and it was not told to replace it; the names follow, comma-separated
pub const PROJECT_EXISTS: &str = "already in this folder: ";

/// a conversion as the app runs it: the new project is made to one side and put in place only if
/// no project of that name is there, or `replace` says to replace it (the old one goes whole)
pub fn convert_new(mut opts: ConvertOptions, native: bool, replace: bool) -> Result<ConversionSummary> {
    let kind = kind_of(&opts.input);
    let (stage, other) = (kind == Some(ssf2_converter::classify::AssetKind::Stage), kind == Some(ssf2_converter::classify::AssetKind::Other));
    let (from, output) = (opts.input.clone(), opts.output.clone());
    put_back(&output);
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if native { return import_into(opts, replace, true); }
    let staging = aside(&output, "convert");
    opts.output = staging.clone();
    let done = (|| -> Result<ConversionSummary> {
        if other { ssf2_converter::progress::step(0.1, "Reading the music"); }
        let music = if other { ssf2_converter::stage_emit::emit_music(&opts.input, &staging)? } else { None };
        let mut summary = match music {
            Some((dir, file)) => ConversionSummary { project_dir: dir, characters: Vec::new(), multi_char: false, project_id: None, fraytools_files: vec![file], log_blocks: Vec::new(), warnings: Vec::new(), left_out: Vec::new(), missing: Default::default() },
            None if stage => stage_new(&opts, &staging)?,
            None => { let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner()); run_conversion(opts)? }
        };
        let made: Vec<PathBuf> = std::fs::read_dir(&staging)?.filter_map(|e| e.ok()).map(|e| e.path())
            .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
        if made.is_empty() { bail!("the conversion made no project"); }
        if other {
            for p in &made { drop_made_up_fighter(p, &mut summary)?; }
            // (what its scripts ask for, now that the made-up fighter's are gone)
            summary.warnings.retain(|w| !w.ends_with("which isn't in the project"));
            for p in &made { let more = ssf2_converter::convert::told_of(p, &summary.missing).1; summary.warnings.extend(more); }
        }
        let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let there: Vec<String> = made.iter().filter(|p| output.join(name(p)).exists()).map(name).collect();
        if !there.is_empty() && !replace { bail!("{PROJECT_EXISTS}{}", there.join(", ")); }
        ssf2_converter::progress::step(0.98, "Putting the project in place");
        for p in &made { mark_fraymakers(p, &from); }
        for p in &made { swap_in(p, &output.join(name(p)))?; }
        let moved = |f: &PathBuf| f.strip_prefix(&staging).map(|r| output.join(r)).unwrap_or_else(|_| f.clone());
        summary.fraytools_files = summary.fraytools_files.iter().map(moved).collect();
        summary.project_dir = match made.as_slice() { [one] => output.join(name(one)), _ => moved(&summary.project_dir) };
        Ok(summary)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// whether the package at `input` declares a fighter or a stage, or is neither (shared data: effects, menus, sounds)
fn kind_of(input: &Path) -> Option<ssf2_converter::classify::AssetKind> {
    ssf2_converter::classify::classify_ssf(input).ok().map(|c| c.kind)
}

/// a package that declares no fighter, made a project: the fighter the conversion makes for every package
/// taken out again (its manifest entries, and every file those name: its entity, scripts, colours),
/// so what is left is the package's own clips, pictures and sounds
fn drop_made_up_fighter(made: &Path, summary: &mut ConversionSummary) -> Result<()> {
    let library = made.join("library");
    let mut manifest = Manifest::load(&library).ok_or_else(|| anyhow!("the project's manifest did not read"))?;
    let Some(content) = manifest.content_mut() else { return Ok(()) };
    let fighter = |c: &Value| matches!(c["type"].as_str(), Some("character" | "characterAi"));
    let ids: std::collections::BTreeSet<String> = content.iter().filter(|c| fighter(c))
        .flat_map(|c| c.as_object().into_iter().flatten().filter(|(k, _)| *k == "id" || k.ends_with("Id")).filter_map(|(_, v)| v.as_str().map(str::to_string)).collect::<Vec<_>>())
        .collect();
    if ids.is_empty() { return Ok(()); }
    content.retain(|c| !fighter(c));
    manifest.save(&library)?;
    let mut files = Vec::new();
    files_under(&made.join("library"), &mut files);
    let pictures = pictures_by_guid(made);
    for f in &files {
        let name = f.to_string_lossy();
        let id = if let Some(of) = name.strip_suffix(".meta") {
            let meta: Value = std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            meta["id"].as_str().filter(|id| ids.contains(*id)).map(|_| PathBuf::from(of))
        } else if f.extension().is_some_and(|x| x == "entity") {
            let it: Value = std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            let named = it["id"].as_str().map(str::to_string).or_else(|| f.file_stem().map(|s| s.to_string_lossy().into_owned()));
            named.filter(|id| ids.contains(id)).map(|_| f.clone())
        } else { None };
        if let Some(of) = id {
            // (its colours show on a picture of their own)
            let shown: Option<Value> = of.extension().filter(|x| *x == "palettes").and_then(|_| serde_json::from_str(&std::fs::read_to_string(&of).ok()?).ok());
            let shown = shown.and_then(|p| pictures.get(p["imageAsset"].as_str()?)).map(|rel| crate::places::at(made, rel));
            for of in std::iter::once(of).chain(shown) {
                let _ = std::fs::remove_file(&of);
                let _ = std::fs::remove_file(format!("{}.meta", of.display()));
            }
        }
    }
    // (a folder its scripts were in, left empty)
    for entry in std::fs::read_dir(made.join("library/scripts")).into_iter().flatten().flatten() {
        let _ = std::fs::remove_dir(entry.path());
    }
    summary.characters.clear();
    summary.warnings.retain(|w| !w.contains("no fighter script") && !w.contains("attacks map is empty") && !w.contains("its costumes aren't in the costume table"));
    Ok(())
}

/// what a conversion left out because it found it nowhere, as a warning: with no SSF2 to look in, or in SSF2 neither
fn without_game(m: &ssf2_converter::Missing) -> Option<String> {
    let names: Vec<&str> = m.costumes.then_some("costumes").into_iter().chain(m.borrowed.iter().map(String::as_str)).collect();
    if names.is_empty() { return None; }
    Some(if m.searched_game { format!("Not found in SSF2, so left out: {}", names.join(", ")) } else { format!("SSF2 wasn't found, so these were left out: {}. Set the SSF2 path in Settings and convert again", names.join(", ")) })
}

/// what a project's Fraymakers version leaves out of its source, in one line: the first few, and where the rest is
fn left_out_line(left: &[String]) -> Option<String> {
    let first = left.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
    let more = if left.len() > 3 { format!("; and {} more, in port_report.json in build/translated", left.len() - 3) } else { String::new() };
    (!left.is_empty()).then(|| format!("Left out of the Fraymakers version: {first}{more}"))
}

/// an SSF2 stage converted to a Fraymakers project in `out`
fn stage_new(opts: &ConvertOptions, out: &Path) -> Result<ConversionSummary> {
    let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner());
    ssf2_converter::shared_packages::note_options(opts);
    ssf2_converter::shared_packages::take_stage_missing();
    ssf2_converter::progress::step(0.0, "Reading the stage");
    let mut model = ssf2_converter::parse_stage(&opts.input)?;
    ssf2_converter::progress::step(0.5, "Writing the stage");
    crate::ssf2::stage_id(&mut model, opts.id.clone());
    if let Some(name) = &opts.display_name { model.display_name = name.clone(); }
    let (dir, fraytools) = ssf2_converter::emit_stage(&model, out)?;
    // (what a stage borrows is only ever in the game: there is no file of it to ask for)
    let mut warnings = model.warnings.clone();
    let missing = ssf2_converter::shared_packages::take_stage_missing();
    let (left_out, unshipped) = ssf2_converter::convert::told_of(&dir, &missing);
    warnings.extend(unshipped);
    warnings.extend(without_game(&missing));
    Ok(ConversionSummary { project_dir: dir, characters: Vec::new(), multi_char: false, project_id: Some(model.id.clone()),
        fraytools_files: vec![fraytools], log_blocks: Vec::new(), warnings, left_out, missing: Default::default() })
}

/// a project kept in SSF2's code made into a new project in Fraymakers code: the package it
/// publishes, edits included, converted (`for_fraymakers`), put in `output` under its own name with
/// `-fraymakers` after it. the project itself is left as it is
pub fn convert_project(project: &Path, output: &Path, replace: bool, packages: &[PathBuf]) -> Result<ConversionSummary> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| anyhow!("the project has no folder name"))?;
    crate::places::sealed(dir)?;
    opened(project);
    if native_of(dir) != Native::Ssf2 { bail!("{folder} is in Fraymakers code already"); }
    put_back(output);
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    // (files picked for what it borrows are kept with the project, beside any picked before)
    if !packages.is_empty() {
        let _saving = crate::gui::SAVE_LOCK.lock();
        let mut t = ProjectTag::load(dir);
        crate::places::tidy(dir, &mut t.0);
        let mut kept: Vec<Value> = t["packages"].as_array().cloned().unwrap_or_default();
        // (the ones picked now are searched first: one may be a newer copy of one picked before)
        let mut now: Vec<Value> = Vec::new();
        for p in packages { let p = crate::places::keep(dir, p)?; if !now.contains(&p) { now.push(p); } }
        kept.retain(|k| !now.contains(k));
        now.extend(kept);
        t["packages"] = json!(now);
        t.save(dir)?;
    }
    ssf2_converter::progress::step(0.02, "Publishing the package");
    let (built, mut warnings, left_out) = { let _part = ssf2_converter::progress::part(0.05, 0.9); converted(project)? };
    ssf2_converter::progress::step(0.9, "Putting the project in place");
    let from = built.parent().ok_or_else(|| anyhow!("the translation has no folder"))?;
    let name = format!("{folder}-fraymakers");
    let dest = output.join(&name);
    if dest.exists() && !replace { bail!("{PROJECT_EXISTS}{name}"); }
    let staging = aside(output, "convert");
    let done = (|| -> Result<ConversionSummary> {
        let made = staging.join(&name);
        copy_tree(from, &made, &|_| false)?;
        mark_fraymakers(&made, &source_package(dir)?);
        let custom = crate::config::Config::load().fraymakers_root().map(|r| r.join("custom")).filter(|c| c.is_dir());
        warnings.extend(carry_test(dir, &made, custom.as_deref()));
        swap_in(&made, &dest)?;
        let file = dest.join(built.file_name().ok_or_else(|| anyhow!("the translation has no project file"))?);
        Ok(ConversionSummary { project_dir: dest, characters: fighters_of(dir), multi_char: false, project_id: None,
            fraytools_files: vec![file], log_blocks: Vec::new(), warnings, left_out, missing: missing_of(dir) })
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// import an SSF2 package as a project native to SSF2: the structure in the editor's format, the
/// package's own code in place of scripts, the package kept in `source/`. the options are a
/// conversion's. a project already at the destination, of either kind, is replaced only when
/// `replace` says so
fn import_into(mut opts: ConvertOptions, replace: bool, whole: bool) -> Result<ConversionSummary> {
    let (input, output) = (opts.input.clone(), opts.output.clone());
    let kind = kind_of(&input);
    let stage = kind == Some(ssf2_converter::classify::AssetKind::Stage);
    let other = stage || kind == Some(ssf2_converter::classify::AssetKind::Other);
    let staging = aside(&output, "import");
    let stage_opts = opts.clone();
    opts.output = staging.clone();
    let done = (|| -> Result<ConversionSummary> {
        // (what the package declares is written out as the conversion reads it)
        let declared = staging.join(".declared");
        let (mut summary, shown, labels, timelines) = {
            let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner());
            let _keep = ssf2_converter::declared::record_into(&declared);
            let _kept = ssf2_converter::kept::keep();
            let _frames = ssf2_converter::frame_map::record();
            let _boxes = ssf2_converter::box_map::record();
            let _images = ssf2_converter::image_map::record();
            let _portrait = ssf2_converter::palette_gen::record_portrait_slots();
            let _pictures = ssf2_converter::image_extractor::record_pictures();
            let _shapes = ssf2_converter::image_extractor::record_shapes();
            let s = { let _part = ssf2_converter::progress::part(0.0, 0.8); run_conversion(opts)? };
            (s, (ssf2_converter::frame_map::take(), (ssf2_converter::box_map::take(), ssf2_converter::palette_gen::take_portrait_slots(), ssf2_converter::image_extractor::take_pictures(), ssf2_converter::image_map::take()), ssf2_converter::image_extractor::take_shapes(), ssf2_converter::declared::links()), ssf2_converter::kept::order(), ssf2_converter::kept::timelines())
        };
        let (shown, (reads, portrait, pictures, (image_reads, painters)), shapes, links) = shown;
        let made = project_folder(&summary);
        let rel = made.strip_prefix(&staging).map_err(|_| anyhow!("the conversion wrote outside its folder"))?.to_path_buf();
        if rel.as_os_str().is_empty() { bail!("import: this package converts into several projects; import one fighter of it with --name"); }
        let dest = output.join(&rel);
        if !replace && dest.exists() { bail!("{PROJECT_EXISTS}{}", rel.display()); }
        if other { drop_made_up_fighter(&made, &mut summary)?; }
        // (a stage: what the stage conversion makes of it, so it opens as the stage it is)
        // (and where the package places each piece of its layout, so an export can move it)
        let stage_view = if stage {
            let _part = ssf2_converter::progress::part(0.8, 0.88);
            let _layout = ssf2_converter::layout_write::record();
            view_into(&staging.join(".stage"), &made, |at| stage_new(&stage_opts, at).map(Some))?
                .map(|mut v| { v["layout"] = json!(ssf2_converter::layout_write::take()); v })
        } else { None };
        // (a package of music: its track and a `music` content of it, so it opens as music)
        let music_view = if other && !stage {
            ssf2_converter::progress::step(0.8, "Reading the music");
            view_into(&staging.join(".music"), &made, |at| Ok(ssf2_converter::stage_emit::emit_music(&stage_opts.input, at)?.map(|(dir, file)| ConversionSummary {
                project_dir: dir, characters: Vec::new(), multi_char: false, project_id: None, fraytools_files: vec![file], log_blocks: Vec::new(), warnings: Vec::new(), left_out: Vec::new(), missing: Default::default() })))?
        } else { None };
        // the code: each script translated for Fraymakers gives its place, its id and its guid to what
        // the package itself has for it, as ActionScript: the class the script was translated from,
        // or the part of the declaration its stats were. one the package has nothing for is a note
        ssf2_converter::progress::step(0.9, "Keeping its own code");
        let scripts = made.join("library/scripts");
        let mut all = Vec::new();
        files_under(&scripts, &mut all);
        all.sort();
        let meta_of = |f: &Path| -> Value { std::fs::read_to_string(format!("{}.meta", f.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null) };
        // (each translated script by its id: the ActionScript file in its place, and that file's guid)
        let mut placed: std::collections::BTreeMap<String, (PathBuf, String)> = std::collections::BTreeMap::new();
        for f in all.iter().filter(|f| is_translated(f)) {
            let mut meta = meta_of(f);
            let to = f.with_extension("as");
            meta["language"] = json!(crate::native_frames::LANGUAGE);
            std::fs::write(&to, NO_CODE)?;
            std::fs::write(format!("{}.meta", to.display()), serde_json::to_string_pretty(&meta)?)?;
            std::fs::remove_file(f)?;
            std::fs::remove_file(format!("{}.meta", f.display()))?;
            if let (Some(id), Some(guid)) = (meta["id"].as_str(), meta["guid"].as_str()) { placed.insert(id.to_string(), (to, guid.to_string())); }
        }
        let source = scripts.join("Source");
        std::fs::create_dir_all(&source)?;
        // which script is which: the conversion noted the script it wrote for each fighter and
        // projectile, and the manifest names the stats scripts that go with it
        let content: Vec<Value> = Manifest::of_project(&made).map(|m| m.content().to_vec()).unwrap_or_default();
        let declared_said: std::collections::BTreeMap<String, ssf2_converter::declared::Declared> = if other { Default::default() } else {
            std::fs::read_dir(&declared).into_iter().flatten().flatten().filter_map(|e| {
                let d = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
                Some((e.path().file_stem()?.to_string_lossy().into_owned(), d))
            }).collect()
        };
        let mut record = serde_json::Map::new();
        // (the class each script is, by the class's name: the first script made from a class has it)
        let mut class_at: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        for link in links.iter().filter(|_| !other) {
            let script = meta_of(&scripts.join(&link.script).with_extension("as"))["id"].as_str().map(str::to_string);
            let Some(c) = script.as_ref().and_then(|id| content.iter().find(|c| c["scriptId"] == id.as_str())) else { continue };
            if let (Some(class), Some(id)) = (link.class.as_ref().or(link.clip.as_ref()), &script) { class_at.entry(class.clone()).or_insert_with(|| id.clone()); }
            let guid = |key: &str| c[key].as_str().and_then(|id| placed.get(id)).map(|(_, guid)| guid.clone());
            let Some(d) = declared_said.get(&link.fighter) else { continue };
            let fighter = record.entry(link.fighter.clone()).or_insert_with(|| json!({ "projectiles": {} }));
            match (&link.projectile, link.of_projectile) {
                (None, false) => for (part, key) in [("stats", "objectStatsId"), ("attacks", "animationStatsId"), ("hitboxes", "hitboxStatsId")] {
                    if fighter[part].is_null() { fighter[part] = json!(guid(key)); }
                },
                (Some(name), true) if d.projectiles.contains_key(name) && fighter["projectiles"][name].is_null() =>
                    fighter["projectiles"][name] = json!({ "stats": guid("objectStatsId"), "hitboxes": guid("hitboxStatsId"), "content": c["id"] }),
                _ => {}
            }
        }
        // (a part of the declaration no script was written for is kept as a script of its own, with the other classes)
        let mut taken = std::collections::HashSet::new();
        for (name, d) in &declared_said {
            let fighter = record.entry(name.clone()).or_insert_with(|| json!({ "projectiles": {} }));
            let mut homeless: Vec<(Vec<&str>, String)> = ["stats", "attacks", "hitboxes"].iter().filter(|part| fighter[**part].is_null()).map(|part| (vec![*part], format!("{name}_{part}"))).collect();
            for p in d.projectiles.keys() {
                homeless.extend(["stats", "hitboxes"].iter().filter(|part| fighter["projectiles"][p][**part].is_null()).map(|part| (vec!["projectiles", p.as_str(), *part], format!("{p}_{part}"))));
            }
            for (path, stem) in homeless {
                let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
                let stem = apart(&mut taken, &stem);
                let file = source.join(format!("{stem}.as"));
                let guid = ssf2_converter::uuid_gen::det_uuid(&format!("declared:{stem}"));
                std::fs::write(&file, NO_CODE)?;
                std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                    "export": false, "guid": guid, "id": format!("source_{}", stem.replace('-', "_")),
                    "language": crate::native_frames::LANGUAGE, "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
                let mut at = &mut *fighter;
                for key in path { at = &mut at[key]; }
                *at = json!(guid);
            }
        }
        let raw = std::fs::read(&input)?;
        let swf_bytes = ssf2_converter::ssf::decompress(&raw).unwrap_or(raw.clone());
        let swf = ssf2_converter::swf_parser::parse(&swf_bytes)?;
        let mut classes = 0;
        let mut imported = Vec::new();
        // (which class each script file holds, by the file's guid)
        let mut code = serde_json::Map::new();
        // the clip frames the animations show, by class: their code is on those frames
        let mut on_frames: std::collections::HashMap<String, std::collections::BTreeSet<u32>> = std::collections::HashMap::new();
        for s in &shown { on_frames.entry(s.class.clone()).or_default().extend(s.frames.iter().copied()); }
        let mut seen = std::collections::HashSet::new();
        for block in &swf.abc_blocks {
            let Ok(found) = ssf2_converter::as3_source::classes(block) else { continue };
            for class in found {
                let name: String = class.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
                // (of two classes with one name, the first has the script)
                if name.is_empty() || !seen.insert(class.name.clone()) { continue; }
                let full = class.name.replace("::", ".");
                let short = full.rsplit('.').next().unwrap_or(&full).to_string();
                // (a frame's code the animations show is edited on that frame, so the class goes without it)
                let mut text = class.text.clone();
                if let Some(shown_at) = on_frames.get(&full) {
                    let mut by_method: std::collections::BTreeMap<String, Vec<u32>> = std::collections::BTreeMap::new();
                    for (at, method) in crate::native_frames::frame_list(&text) { by_method.entry(method.trim_start_matches("this.").to_string()).or_default().push(at + 1); }
                    for (method, at) in by_method {
                        if !at.iter().all(|f| shown_at.contains(f)) { continue; }
                        if let Some((from, to, _)) = crate::native_frames::method_span(&text, &method) { text.replace_range(from..to, ""); }
                    }
                }
                // the class a fighter or a projectile runs by goes where its translated script was
                let home = class_at.get(&full).or_else(|| class_at.get(&short)).and_then(|id| placed.get(id)).filter(|(_, guid)| !code.contains_key(guid));
                let (file, guid, name) = match home {
                    Some((file, guid)) => (file.clone(), guid.clone(), apart(&mut taken, &name)),
                    None => {
                        // (a class with nothing of its own to edit, as a linked picture's or sound's is, stays in the package as it is)
                        let others = text.matches("function ").count() - usize::from(text.contains(&format!("function {short}(")));
                        let ctor_does = crate::native_frames::method_span(&text, &short).is_some_and(|(_, _, body)| text[body].lines().map(str::trim)
                            .any(|l| !l.is_empty() && !l.starts_with("super(") && !l.starts_with("addFrameScript(")));
                        if others == 0 && !ctor_does { continue; }
                        let name = apart(&mut taken, &name);
                        let file = source.join(format!("{name}.as"));
                        let guid = ssf2_converter::uuid_gen::det_uuid(&format!("source:{}", class.name));
                        std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                            "export": false, "guid": guid, "id": format!("source_{}", name.replace('-', "_")),
                            "language": crate::native_frames::LANGUAGE, "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
                        (file, guid, name)
                    }
                };
                std::fs::write(&file, &text)?;
                code.insert(guid, json!(name));
                imported.push((name.clone(), text.clone()));
                classes += 1;
            }
        }
        // (its animations a frame to each of the package's, as the package plays them)
        let mut shown = shown;
        crate::native_frames::at_package_rate(&made, &mut shown, ssf2_converter::entity_gen::FRAME_RATIO)?;
        // (a stage's view is kept as it is now, so export reads it as unedited)
        let mut stage_view = stage_view;
        if let Some(list) = stage_view.as_mut().and_then(|v| v["entities"].as_object_mut()) {
            for (path, digest) in list.iter_mut() {
                let file = made.join(path);
                *digest = json!(digest_of(&file));
                std::fs::copy(&file, made.join("source/view").join(path.trim_start_matches("library/")))?;
            }
        }
        // the frame code of the clips the animations show, on their frames, in the package's own language
        let shown = crate::native_frames::put(&made, &shown, &swf_bytes)?;
        crate::native_frames::keep_frame_code(&made, &shown)?;
        // the package itself, which is where its code is read from when the project is published
        let kept = made.join("source");
        std::fs::create_dir_all(&kept)?;
        // (and each class as it was written, so publishing can tell an edited one from one left alone)
        let as_written = kept.join("classes");
        std::fs::create_dir_all(&as_written)?;
        for (name, text) in &imported { std::fs::write(as_written.join(format!("{name}.as")), text)?; }
        // (and each box as it was made and the placement it came from, so publishing can put an edited one back)
        let entities = entities_of(&made)?;
        // (and which entities and animations there were, so one renamed is still found and a new one told)
        std::fs::write(kept.join(ENTITIES), serde_json::to_string(&entities.iter().map(|(p, e)| (p.clone(), json!({ "guid": e["guid"], "animations": animation_names(e) }))).collect::<std::collections::BTreeMap<_, _>>())?)?;
        // (and the clip each was made from, for a new animation to go on)
        let clips: std::collections::BTreeMap<String, Value> = timelines.iter().filter_map(|(f, clip, fighter)| Some((crate::native_frames::rel_of(f)?.to_string_lossy().into_owned(), json!({ "clip": clip, "fighter": fighter }))))
            .filter(|(p, _)| made.join(p).is_file()).collect();
        std::fs::write(kept.join(TIMELINES), serde_json::to_string(&clips)?)?;
        // (and their labels, points and other code, and the scripts the package is not made of)
        crate::native_marks::keep(&made, &entities, &shown)?;
        std::fs::write(kept.join(SCRIPTS), serde_json::to_string(&not_compiled(&made).iter().map(|s| &s.1).collect::<Vec<_>>())?)?;
        let kept_boxes = ssf2_converter::box_map::keep(&reads.0, &reads.1, &entities);
        // (and each picture of each animation, and the placement it came from)
        std::fs::write(kept.join(IMAGES), serde_json::to_string(&ssf2_converter::image_map::keep(&image_reads, &painters, &entities))?)?;
        std::fs::write(kept.join(BOXES), serde_json::to_string(&kept_boxes)?)?;
        // (and its colours, so publishing can tell an edited costume from one left alone)
        let palettes = palettes_of(&made)?;
        let owners: std::collections::BTreeMap<&String, &String> = palettes.iter().filter_map(|(path, v)| Some((path, portrait.1.get(v["guid"].as_str()?)?))).collect();
        std::fs::write(kept.join(PALETTES), serde_json::to_string(&json!({ "files": palettes, "portrait": portrait.0, "fighters": owners }))?)?;
        // (and its pictures and sounds, so publishing can tell an edited one from one left alone)
        std::fs::write(kept.join(MEDIA), serde_json::to_string(&media_marks(&made, &pictures, &shapes))?)?;
        let file = input.file_name().ok_or_else(|| anyhow!("the input has no file name"))?;
        std::fs::write(kept.join(file), &raw)?;
        let mut said = json!({
            "native": Native::Ssf2.name(), "source": format!("source/{}", file.to_string_lossy()), "classes": classes, "frameScripts": shown, "fps": PACKAGE_FPS,
            "declared": record, "code": code });
        // (and the files picked for what it borrows, which its conversion to Fraymakers searches too)
        if !stage_opts.packages.is_empty() {
            said["packages"] = json!(stage_opts.packages.iter().map(|p| crate::places::keep(&made, p)).collect::<Result<Vec<_>>>()?);
        }
        // (and where it came from, whose folder has its costumes and what it borrows: from anywhere but the game, a copy of
        // what was used of that folder is kept, each file by its own name)
        match crate::places::name(&made, &input) {
            Some(from) => said["from"] = from,
            None => {
                // (what the linked game has is there to be found again)
                let mut near: Vec<PathBuf> = summary.missing.neighbours.iter().filter(|f| crate::places::name(&made, f).is_none()).cloned().collect();
                let alone = near.is_empty();
                let table = std::fs::canonicalize(&input).ok().as_deref().and_then(Path::parent).filter(|_| !palettes.is_empty()).and_then(ssf2_converter::costume_write::table_near);
                let games = crate::config::Config::load().ssf2_app().as_deref().and_then(ssf2_converter::shared_packages::data_of).as_deref().and_then(ssf2_converter::costume_write::table_near);
                // (kept beside others whatever it is, or one of them would be taken for it)
                near.extend(table.filter(|t| !alone || games.is_none_or(|g| digest_of(&g) != digest_of(t))));
                if !near.is_empty() { std::fs::create_dir_all(made.join(crate::places::BESIDE))?; }
                for f in near { if let Some(own) = f.file_name() { std::fs::copy(&f, made.join(crate::places::BESIDE).join(own))?; } }
            }
        }
        // (and which animation each of the fighter's labels is, so a renamed one renames its label)
        if let (Some(clip), (_, labels)) = (labels.0, &labels) {
            if let Some((entity, json)) = entities.iter().find(|(_, j)| {
                let names: Vec<&str> = j["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect();
                !names.is_empty() && names == labels.iter().map(String::as_str).collect::<Vec<_>>()
            }) {
                let ids: serde_json::Map<String, Value> = json["animations"].as_array().into_iter().flatten()
                    .filter_map(|a| Some((a["$id"].as_str()?.to_string(), a["name"].clone()))).collect();
                said["labels"] = json!({ "entity": entity, "clip": clip, "ids": ids });
            }
        }
        if let Some(view) = stage_view { said["stage"] = view; }
        if let Some(view) = music_view { said["music"] = view; }
        // (and its content as imported: what each is called, so an export can tell a renamed one)
        said["named"] = Manifest::of_project(&made)
            .map(|m| json!(m.content().iter().map(|c| json!({ "id": c["id"], "type": c["type"], "name": c["name"], "title": c["title"], "artist": c["artist"], "description": c["description"] })).collect::<Vec<_>>()))
            .unwrap_or_default();
        ProjectTag(said).save_by(&made, |p, t| std::fs::write(p, t))?;
        // (it publishes as it came: FrayTools makes `./build` itself, and no other folder)
        if let Some(file) = crate::platform::find_project_file(&made) {
            let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
            v["publishFolders"] = json!([{ "id": if raw.first() == Some(&0x78) { "dat0" } else { "ssf0" }, "path": "./build" }]);
            std::fs::write(&file, serde_json::to_string_pretty(&v)?)?;
        }
        // what the package declares, in the stats scripts the tag now names
        for (fighter, d) in &declared_said {
            declared_put(&made, fighter, d)?;
            if whole { said_whole(&made, fighter, d)?; }
        }
        let _ = std::fs::remove_dir_all(made.join("build"));
        if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent)?; }
        swap_in(&made, &dest)?;
        summary.fraytools_files = summary.fraytools_files.iter().map(|f| f.strip_prefix(&staging).map(|r| output.join(r)).unwrap_or_else(|_| f.clone())).collect();
        summary.project_dir = dest;
        Ok(summary)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// a stage's view in the editor's format put in `made`: the stage conversion of `opts.input` made in
/// `scratch`, its files copied in beside the package's own (none written over) and its content added
/// to the manifest. its scripts are translated, so the import takes them out with the rest. what it
/// returns goes in the project's tag: the stage's id and each of its entities with its digest as made,
/// for export to leave them out (the package's stage is its code and clips, not these) and say which
/// were edited
fn view_into(scratch: &Path, made: &Path, make: impl FnOnce(&Path) -> Result<Option<ConversionSummary>>) -> Result<Option<Value>> {
    let _ = std::fs::remove_dir_all(scratch);
    std::fs::create_dir_all(scratch)?;
    let Some(summary) = make(scratch)? else { let _ = std::fs::remove_dir_all(scratch); return Ok(None) };
    let from = summary.project_dir.join("library");
    let mut files = Vec::new();
    files_under(&from, &mut files);
    let mut entities = serde_json::Map::new();
    for f in &files {
        let rel = f.strip_prefix(&from)?;
        if rel == Path::new("manifest.json") || rel == Path::new("manifest.json.meta") { continue; }
        let to = made.join("library").join(rel);
        if to.exists() { continue; }
        // (a sound the view gives a file of its own: that file in place of the import's)
        if let Some(stem) = to.file_stem().filter(|_| to.extension().is_some_and(|x| x == "ogg")) {
            for ext in ["wav", "mp3"] {
                let other = to.with_file_name(format!("{}.{ext}", stem.to_string_lossy()));
                if other.exists() { let _ = std::fs::remove_file(&other); let _ = std::fs::remove_file(format!("{}.meta", other.display())); }
            }
        }
        if let Some(parent) = to.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::copy(f, &to)?;
        if f.extension().is_some_and(|x| x == "entity") {
            entities.insert(format!("library/{}", rel.to_string_lossy().replace('\\', "/")), json!(digest_of(&to)));
            let kept = made.join("source/view").join(rel);
            if let Some(parent) = kept.parent() { std::fs::create_dir_all(parent)?; }
            std::fs::copy(f, kept)?;
        }
    }
    let library = made.join("library");
    let mut manifest = Manifest::load(&library).ok_or_else(|| anyhow!("the project's manifest did not read"))?;
    let theirs = Manifest::load(&from).ok_or_else(|| anyhow!("the package's manifest did not read"))?;
    if let Some(ours) = manifest.content_mut() {
        for c in theirs.content() { if !ours.iter().any(|o| o["id"] == c["id"]) { ours.push(c.clone()); } }
    }
    manifest.save(&library)?;
    let _ = std::fs::remove_dir_all(scratch);
    Ok(Some(json!({ "id": summary.project_id, "entities": entities })))
}

/// what a replaced project's folder is called while the new one is put in its place
const REPLACED: &str = ".replaced";

/// `made` put where `dest` is. the project already there is moved aside first and only deleted
/// once the new one is in place, so a rename that fails leaves the old project where it was.
/// a repository kept for that folder (by its whole path) was the old project's: the new one is not sent over it.
fn swap_in(made: &Path, dest: &Path) -> Result<()> {
    let _saving = crate::gui::SAVE_LOCK.lock();
    if !dest.exists() { std::fs::rename(made, dest)?; return crate::github::unlink(&std::path::absolute(dest)?).map_err(|e| anyhow!(e)); }
    let (Some(dir), Some(name)) = (dest.parent(), dest.file_name()) else { bail!("{} is no folder a project can go in", dest.display()) };
    let old = aside(dir, &format!("{}{REPLACED}", name.to_string_lossy()));
    std::fs::rename(dest, &old)?;
    if let Err(e) = std::fs::rename(made, dest) {
        // (put the old one back: the import failed, the project did not)
        let _ = std::fs::rename(&old, dest);
        return Err(e.into());
    }
    // (under another name first: one a delete left part of is not a project to put back)
    let gone = aside(dir, "gone");
    let _ = std::fs::remove_dir_all(if std::fs::rename(&old, &gone).is_ok() { &gone } else { &old });
    crate::github::unlink(&std::path::absolute(dest)?).map_err(|e| anyhow!(e))
}

/// a project moved aside in `dir` by a swap cut short, with nothing put in its place, moved back
pub fn put_back(dir: &Path) {
    // (one with this run's own number is a swap in hand)
    let mine = format!("{}-", std::process::id());
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((name, _)) = name.strip_prefix('.').and_then(|n| n.rsplit_once(&format!("{REPLACED}-"))).filter(|(_, by)| !by.starts_with(&mine)) else { continue };
        if !dir.join(name).exists() { let _ = std::fs::rename(e.path(), dir.join(name)); }
    }
}

/// what a project's files were when something was last made of them: names, sizes, change times
fn stamp_of(files: &[PathBuf]) -> String {
    let mut files = files.to_vec();
    files.sort();
    files.iter().map(|f| format!("{}:{}:{}", f.display(), f.metadata().map(|m| m.len()).unwrap_or(0),
        f.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis())))
        // (and the Peptide that made it: a build of the same version can make it differently)
        .chain([env!("CARGO_PKG_VERSION").to_string(), std::env::current_exe().ok().and_then(|e| e.metadata().ok()).map(|m| format!("{}:{:?}", m.len(), m.modified().ok())).unwrap_or_default()])
        .collect::<Vec<_>>().join("|")
}

/// the fighters a project native to SSF2 keeps stats for: the ids its package knows them by.
pub fn fighters_of(project_dir: &Path) -> Vec<String> {
    ProjectTag::load(project_dir)["declared"].as_object().map(|f| f.keys().cloned().collect()).unwrap_or_default()
}

/// a project native to SSF2, built as an SSF2 package: the package it keeps, with what its stats
/// scripts change written into it and nothing else touched. kept in `build/ssf2` under the package's
/// own file name, and made again only when the package or those files change.
pub struct Ssf2Package {
    pub path: PathBuf,
    pub written: ssf2_converter::declared_write::Written,
    /// the nested clips set to play other than by their own scripts (`clip_write`)
    pub played: Vec<String>,
    /// what the project's own ActionScript (`.as` files in its scripts) changed in the package's code
    pub code: Vec<String>,
    /// what the plugins the project uses put in (`plugins`)
    pub plugins: Vec<String>,
    /// the boxes put back where the package places them (`box_map`), and the box edits it has no place for
    pub boxes: Vec<String>,
    pub boxes_not: Vec<String>,
    /// the game's costume table with the project's colours put in, beside the package (`costume_write`);
    /// none when no colour changed. and the colours put in, and the colour edits it has no place for
    pub costumes: Option<PathBuf>,
    pub colours: Vec<String>,
    pub colours_not: Vec<String>,
    /// the pictures and sounds put in (`media_write`), and the edits to them it has no place for
    pub media: Vec<String>,
    pub media_not: Vec<String>,
    /// the fighter's labels renamed as its animations are
    pub labels: Vec<String>,
    /// false when the one from before was still current
    pub made: bool,
}

impl Ssf2Package {
    /// the project's edits that are not in the package, a line each
    pub fn not_written(&self) -> Vec<String> {
        // (one that says why itself has a colon, which no value's path has)
        self.written.not_written.iter().map(|w| if w.contains(": ") { format!("not written: {w}") } else { format!("not written (the package states no single value for it): {w}") })
            .chain(self.boxes_not.iter().map(|b| format!("box not written: {b}")))
            .chain(self.colours_not.iter().map(|c| format!("colour not written: {c}")))
            .chain(self.media_not.iter().map(|m| format!("not written: {m}"))).collect()
    }
}

/// the package a project native to SSF2 was imported from, kept in the project.
pub fn source_package(dir: &Path) -> Result<PathBuf> {
    if native_of(dir) != Native::Ssf2 { bail!("{} is not a project native to SSF2", dir.display()); }
    ProjectTag::load(dir).source(dir)
}

/// where a clip of the package goes in the library once it is brought in, its frames inside.
pub const CLIPS_DIR: &str = "library/sprites/clips";

/// a clip's folder name: its exported name, kept to what a file name can hold
pub fn clip_folder(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

/// the folder a clip the package exports comes in as: its name's, or a numbered one where another clip has that, capitals aside
pub fn clip_home(defs: &std::collections::BTreeMap<String, ssf2_converter::clip_frames::ClipDef>, name: &str) -> String {
    let at = format!("{CLIPS_DIR}/{}", clip_folder(name));
    std::iter::once(at.clone()).chain((2..).map(|n| format!("{at}_{n}")))
        .find(|p| defs.get(p).is_some_and(|d| d.root == name && d.path.is_empty()) || !defs.keys().any(|k| k.to_lowercase() == p.to_lowercase())).unwrap_or(at)
}

/// every clip the project's source package exports by name, and how many frames each has. read
/// once per package as it is on disk: the library is listed again after every change to it.
pub fn package_clips(dir: &Path) -> Result<Vec<ssf2_converter::clip_frames::Clip>> {
    use std::sync::Mutex;
    static SEEN: Mutex<Option<(String, Vec<ssf2_converter::clip_frames::Clip>)>> = Mutex::new(None);
    let source = source_package(dir)?;
    let stamp = format!("{}:{}", source.display(), stamp_of(std::slice::from_ref(&source)));
    if let Some((s, clips)) = SEEN.lock().map_err(|_| anyhow!("clip list poisoned"))?.as_ref() {
        if *s == stamp { return Ok(clips.clone()); }
    }
    let swf = ssf2_converter::ssf::decompress(&std::fs::read(&source)?)?;
    let clips = ssf2_converter::clip_frames::clips_in(&swf)?;
    *SEEN.lock().map_err(|_| anyhow!("clip list poisoned"))? = Some((stamp, clips.clone()));
    Ok(clips)
}

/// a clip of the project's source package as the game shows it, or as `def` sets it to play: each
/// picture, and how many of the game's frames (60 a second) it stays up for.
pub fn package_clip(dir: &Path, def: &ssf2_converter::clip_frames::ClipDef) -> Result<Vec<(image::RgbaImage, u32)>> {
    let swf = ssf2_converter::ssf::decompress(&std::fs::read(source_package(dir)?)?)?;
    ssf2_converter::clip_frames::shown_in(&swf, def)
}

/// the clips nested in the one `def` draws, one level below the placements `sub` leads to, and how
/// many frames the clip `sub` leads to has.
pub fn package_nested(dir: &Path, def: &ssf2_converter::clip_frames::ClipDef, sub: &[(u16, u16)]) -> Result<(usize, Vec<ssf2_converter::clip_frames::Nested>)> {
    require(dir, "nestedClips")?;
    let swf = ssf2_converter::ssf::decompress(&std::fs::read(source_package(dir)?)?)?;
    ssf2_converter::clip_frames::nested_in(&swf, def, sub)
}

/// every clip brought into the library, by its folder: what it draws and how it is set to play.
/// kept in `peptide.json`, so a change to how one plays draws it again from the package.
pub fn clip_defs(dir: &Path) -> std::collections::BTreeMap<String, ssf2_converter::clip_frames::ClipDef> {
    serde_json::from_value(ProjectTag::load(dir)["clips"].clone()).unwrap_or_default()
}

/// how the clip in `folder` is drawn, kept: the project's tag file with the clip brought in as `folder` set to play as `def`: where it is and its text, to be
/// written with the rest of a change
pub fn clip_def_text(dir: &Path, folder: &str, def: &ssf2_converter::clip_frames::ClipDef) -> Result<(PathBuf, String)> {
    let mut t = ProjectTag::load(dir);
    if !t.0.is_object() { bail!("the project's notes did not read"); }
    t["clips"][folder] = serde_json::to_value(def)?;
    Ok(t.files(dir, None)?.remove(0))
}

/// whether a script is ActionScript: its name ends `.as`, or its `.meta` says so
fn is_as3(script: &Path) -> bool {
    script.extension().is_some_and(|x| x.eq_ignore_ascii_case("as")) || std::fs::read_to_string(format!("{}.meta", script.display())).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|m| m["language"] == crate::native_frames::LANGUAGE)
}

/// where a project native to SSF2 keeps which scripts it was imported with that are not its package's code, within `source/`
const SCRIPTS: &str = "scripts.json";

/// the library's scripts that are not compiled into the package, each by its path and what it is known by (its guid, or that path)
fn not_compiled(dir: &Path) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for ext in ["as", "hx"] { crate::trail_view::walk(&dir.join("library"), ext, &mut all); }
    let own = dir.join("library/scripts");
    all.retain(|f| !(f.starts_with(&own) && is_as3(f)));
    all.sort();
    all.into_iter().map(|f| {
        let rel = f.strip_prefix(dir).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        let guid = std::fs::read_to_string(format!("{}.meta", f.display())).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|m| m["guid"].as_str().map(str::to_string));
        (rel.clone(), guid.unwrap_or(rel))
    }).collect()
}

/// the project's own ActionScript, to be compiled into its package: every script written as
/// ActionScript that holds code, cut to the members changed since the import wrote it
/// (`source/classes`, by the class `peptide.json`'s `code` says the file holds; one with no copy
/// there is compared whole with the package's own classes as they read now). an untouched class
/// costs nothing and leaves the package as it came. the stats scripts are values, not code
///
/// what a script changes that its package does not take is said beside them
fn own_code(dir: &Path, own: &[PathBuf], raw: &[u8]) -> Result<(Vec<as3c::Source>, Vec<String>)> {
    use ssf2_converter::as3_source::UNREAD;
    let norm = |t: &str| t.replace("\r\n", "\n").lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_string();
    let written = dir.join("source").join("classes");
    let t = ProjectTag::load(dir);
    let stats: std::collections::HashSet<&str> = t["declared"].as_object().into_iter().flat_map(|f| f.values())
        .flat_map(|f| [&f["stats"], &f["attacks"], &f["hitboxes"], &f["items"]].into_iter().chain(f["projectiles"].as_object().into_iter().flat_map(|p| p.values()).flat_map(|p| [&p["stats"], &p["hitboxes"]])))
        .filter_map(Value::as_str).collect();
    // (a stats script a class names is the value it holds: now, and as it was imported)
    let (said, said_was) = (said_names(dir, false)?, said_names(dir, true)?);
    let named = std::cell::RefCell::new(std::collections::HashSet::new());
    let mut shipped = None;
    let (mut out, mut not) = (Vec::new(), Vec::new());
    // (a file with no class of the package's to compare it to is taken whole, less what did not read)
    let whole = |text: String| -> (Option<String>, Vec<String>) {
        if !UNREAD.iter().any(|m| text.contains(m)) { return (Some(text), vec![]) }
        match as3c::changed_members("", &text, &UNREAD) {
            (as3c::Narrowed::Members(cut), left) => (Some(cut), left),
            (as3c::Narrowed::Unchanged, left) => (None, left),
            (as3c::Narrowed::Unread, _) => (Some(text), vec![]),
        }
    };
    let mut held = std::collections::HashSet::new();
    for f in own {
        let mut text = std::fs::read_to_string(f)?;
        // (a byte-order mark, which Windows editors start a file with)
        if text.starts_with('\u{feff}') { text.drain(..'\u{feff}'.len_utf8()); }
        let rel = f.strip_prefix(dir).unwrap_or(f).display().to_string();
        let meta: Value = std::fs::read_to_string(format!("{}.meta", f.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let guid = meta["guid"].as_str().unwrap_or_default();
        let class = t["code"][guid].as_str();
        held.extend(class);
        // (a stats script, and a script that is only a note, have nothing to compile)
        if stats.contains(guid) { continue; }
        let was = class.and_then(|class| std::fs::read_to_string(written.join(format!("{class}.as"))).ok());
        if text.lines().map(str::trim).all(|l| l.is_empty() || l.starts_with("//")) {
            if let (Some(class), Some(_)) = (class, was) { not.push(format!("{rel}: emptied, but {} stays in the package", class_in(class))); }
            continue;
        }
        if !said.is_empty() { text = as3c::literal::with_names(&text, &|n| { let v = said.get(n).cloned(); if v.is_some() { named.borrow_mut().insert(n.to_string()); } v }); }
        let (cut, left) = match was.map(|was| if said_was.is_empty() { was } else { as3c::literal::with_names(&was, &|n| said_was.get(n).cloned()) }) {
            // (only the members changed since it was written: the rest stay as the package has them)
            // (the same text is no change, and is told without parsing either)
            Some(was) if was == text => continue,
            Some(was) => match as3c::changed_members(&was, &text, &UNREAD) {
                (as3c::Narrowed::Unchanged, left) => (None, left),
                (as3c::Narrowed::Members(cut), left) => (Some(cut), left),
                (as3c::Narrowed::Unread, _) => whole(text),
            },
            None => {
                if shipped.is_none() {
                    let swf = ssf2_converter::swf_parser::parse(&ssf2_converter::ssf::decompress(raw)?)?;
                    shipped = Some(swf.abc_blocks.iter()
                        .flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap_or_default())
                        .map(|c| norm(&c.text)).collect::<std::collections::HashSet<_>>());
                }
                if shipped.as_ref().is_some_and(|s| s.contains(&norm(&text))) { continue; }
                whole(text)
            }
        };
        not.extend(left.into_iter().map(|l| format!("{rel}: {l}")));
        if let Some(text) = cut { out.push(as3c::Source { path: rel, text }); }
    }
    // (a class whose script is gone, and a stat changed in a script no class is given by. two classes whose names differ
    // only in their capitals can have one file between them)
    for f in std::fs::read_dir(&written).into_iter().flatten().flatten().map(|e| e.path()) {
        let class = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if t["code"].is_object() && !held.iter().any(|h| h.eq_ignore_ascii_case(&class)) { not.push(format!("{}: its script was taken out, but it stays in the package", class_in(&class))); }
    }
    let files = scripts_by_guid(dir);
    for (guid, id) in t["ids"].as_object().into_iter().flatten() {
        let (Some(id), Some(file)) = (id.as_str(), files.get(guid)) else { continue };
        if said.get(id) == said_was.get(id) || named.borrow().contains(id) || script_id(file).is_some_and(|now| named.borrow().contains(&now)) { continue }
        not.push(format!("{}: no class of the package is given these stats by its id", file.strip_prefix(dir).unwrap_or(file).display()));
    }
    Ok((out, not))
}

/// the names an entity's animations were imported with, by `$id`
pub fn animations_first(dir: &Path, entity: &str) -> std::collections::HashMap<String, String> {
    entities_of(dir).unwrap_or_default().into_iter().find(|(p, _)| p == entity).map(|(_, e)| e["animations"].as_array().into_iter().flatten()
        .filter_map(|a| Some((a["$id"].as_str()?.to_string(), a["name"].as_str()?.to_string()))).collect()).unwrap_or_default()
}

/// the project's own package imported again in `staging`, under the ids the project has. where it was made
fn import_again(project_dir: &Path, staging: &Path) -> Result<PathBuf> {
    let t = ProjectTag::load(project_dir);
    let mut opts = ConvertOptions::new(&t.source(project_dir)?);
    opts.output = staging.to_path_buf();
    opts.packages = crate::places::packages(project_dir, &t.0);
    opts.beside = crate::places::beside(project_dir, &t.0);
    opts.game = crate::config::Config::load().ssf2_app();
    // (one fighter of a package of several)
    if let Some(mut f) = t["declared"].as_object().map(|d| d.keys()).filter(|k| k.len() == 1) { opts.name = f.next().cloned(); }
    // (its stats scripts hold the numbers alone, as it kept them: its own classes state the rest)
    let made = import_into(opts.clone(), true, false)?.project_dir;
    // (imported under an id of its own: the scripts' ids follow it, so it is imported under that id again)
    let resource = |dir: &Path| Manifest::of_project(dir).and_then(|m| m.as_value()["resourceId"].as_str().map(str::to_string));
    if let (Some(mine), true) = (resource(project_dir), resource(project_dir) != resource(&made)) {
        opts.id = Some(mine);
        return Ok(import_into(opts, true, false)?.project_dir);
    }
    Ok(made)
}

/// a stage's view edited in a project imported before what it was made from was kept: each entity of it, and the digest it had
fn view_unkept(project_dir: &Path, t: &ProjectTag) -> Option<serde_json::Map<String, Value>> {
    let view = t["stage"]["entities"].as_object().filter(|_| t["stage"]["layout"].is_null() || !project_dir.join("source/view").is_dir())?;
    let moved = moved_entities(project_dir);
    view.iter().any(|(p, d)| d.as_str() != Some(digest_of(&crate::places::at(project_dir, moved.get(p).unwrap_or(p))).as_str())).then(|| view.clone())
}

/// a project imported before its labels, points and where its animations' frames are in the package were kept: the
/// package is imported again to one side for them, once
pub fn imported_ensure(project_dir: &Path) -> Result<()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let t = ProjectTag::load(project_dir);
    if t.native() != Native::Ssf2 || !t["source"].is_string() { return Ok(()) }
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let stats_at = crate::places::at(project_dir, "conversion_stats.json");
    let stats = |f: &Path| std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
    let had = stats(&stats_at);
    let view = view_unkept(project_dir, &t);
    if view.is_none() && crate::native_marks::kept(project_dir) && (had["clip_frames"].is_object() || t["labels"].is_null()) { return Ok(()) }
    let staging = aside(&std::env::temp_dir(), "peptide-again");
    let done = (|| -> Result<()> {
        let made = import_again(project_dir, &staging)?;
        let fresh = stats(&made.join("conversion_stats.json"));
        if let Some(view) = view {
            // (each entity that comes out as it did then; one that does not has nothing to compare an edit with)
            let stage = ProjectTag::load(&made)["stage"].clone();
            let kept = project_dir.join("source/view");
            std::fs::create_dir_all(&kept)?;
            for (path, _) in view.iter().filter(|(p, d)| stage["entities"][p.as_str()] == **d) {
                let rel = path.trim_start_matches("library/");
                let to = kept.join(rel);
                if let Some(up) = to.parent() { std::fs::create_dir_all(up)?; }
                std::fs::copy(made.join("source/view").join(rel), to)?;
            }
            let mut t = ProjectTag::load(project_dir);
            t["stage"]["layout"] = if stage["layout"].is_object() { stage["layout"].clone() } else { json!({}) };
            t.save(project_dir)?;
        }
        if !had["clip_frames"].is_object() && fresh["clip_frames"].is_object() {
            let mut now = if had.is_object() { had.clone() } else { json!({}) };
            now["clip_frames"] = fresh["clip_frames"].clone();
            crate::platform::write_atomic(&stats_at, serde_json::to_string_pretty(&now)?.as_bytes())?;
        }
        if crate::native_marks::kept(project_dir) { return Ok(()) }
        let entities = entities_of(project_dir)?;
        let mut was: std::collections::HashMap<String, String> = moved_entities(project_dir).into_iter().map(|(was, now)| (now, was)).collect();
        // (one imported before its entities were listed: by its layers)
        let (mut boxes, images) = kept_from_import(project_dir)?;
        let held = boxes.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str())).chain(images.layers.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str())));
        for (from, to) in ssf2_converter::box_map::entities_moved(held, &entities) { if let Some(to) = to { was.entry(to.clone()).or_insert_with(|| from.to_string()); } }
        let now: Vec<(String, &Value)> = entities.iter().map(|(p, e)| (was.get(p).unwrap_or(p).clone(), e)).collect();
        let (fresh_boxes, _) = kept_from_import(&made)?;
        let rate = (fps_of(project_dir) / fps_of(&made).max(1)).max(1) as u64;
        ssf2_converter::box_map::points_from(&mut boxes, &fresh_boxes, &now, rate);
        // (how long each layer was as it was imported)
        let long = boxes.iter().filter(|k| !k.read.frames.is_empty()).map(|k| (k.entity.as_str(), k.read.layer.as_str(), k.read.frames.len() as u64 * k.step))
            .chain(images.layers.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str(), k.read.frames.len() as u64 * k.step as u64))).map(|(e, l, n)| ((e, l), n)).collect();
        std::fs::write(project_dir.join("source").join(BOXES), serde_json::to_string(&boxes)?)?;
        crate::native_marks::keep_late(project_dir, &made, &now, rate, &long)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done.context("reading the project's package again")
}

/// the clip of the package each entity was made from, by where the entity is now, and whether it is a fighter's. a
/// project imported before these were kept is imported again to one side for them, once
pub fn timelines_of(project_dir: &Path) -> Result<std::collections::BTreeMap<String, (u16, bool)>> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let at = project_dir.join("source").join(TIMELINES);
    let read = |f: &Path| std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<std::collections::BTreeMap<String, Value>>(&t).ok());
    let was = match read(&at) {
        Some(had) => had,
        None => {
            let staging = aside(&std::env::temp_dir(), "peptide-clips");
            let done = (|| -> Result<_> {
                let made = import_again(project_dir, &staging)?;
                let fresh = read(&made.join("source").join(TIMELINES)).ok_or_else(|| anyhow!("the package's clips did not read"))?;
                // (by where each is, or else by its guid)
                let (mine, theirs) = (entities_of(project_dir)?, entities_imported(&made));
                let imported = entities_imported(project_dir);
                let found = |p: &String| -> Option<String> {
                    if imported.contains_key(p) || crate::places::at(project_dir, p).is_file() { return Some(p.clone()) }
                    let guid = theirs.get(p)?["guid"].as_str()?;
                    mine.iter().find(|(_, e)| e["guid"] == guid).map(|(p, _)| p.clone())
                };
                Ok(fresh.into_iter().filter_map(|(p, c)| Some((found(&p)?, c))).collect::<std::collections::BTreeMap<_, _>>())
            })();
            let _ = std::fs::remove_dir_all(&staging);
            let had = done.context("reading the project's package again")?;
            crate::platform::write_atomic(&at, serde_json::to_string(&had)?.as_bytes())?;
            had
        }
    };
    let mut moved = moved_entities(project_dir);
    Ok(was.into_iter().filter_map(|(p, c)| Some((moved.remove(&p).unwrap_or(p), (u16::try_from(c["clip"].as_u64()?).ok()?, c["fighter"] == true)))).collect())
}

/// the entities a new animation can go in, where that is known without reading the package again
pub fn takes_animations(project_dir: &Path) -> Option<Vec<String>> {
    project_dir.join("source").join(TIMELINES).is_file().then(|| timelines_of(project_dir).ok()).flatten().map(|t| t.into_keys().collect())
}

/// the animations of an entity that the import did not make, by `$id`
fn new_animations(path: &str, entity: &Value, imported: &std::collections::BTreeMap<String, Value>, moved: &std::collections::HashMap<String, String>, record: &crate::native_split::Record) -> Vec<String> {
    let all = entity["animations"].as_array().into_iter().flatten();
    let id = |a: &Value| a["$id"].as_str().map(str::to_string);
    if !imported.is_empty() {
        let Some(was) = imported.get(moved.iter().find(|(_, now)| *now == path).map_or(path, |(was, _)| was.as_str())) else { return vec![] };
        return all.filter_map(id).filter(|i| was["animations"].get(i).is_none()).collect()
    }
    // (one imported before they were listed: by its layers, none of which the import read)
    let known: std::collections::HashSet<&str> = record.boxes.iter().map(|k| (&k.entity, &k.read.layer)).chain(record.images.layers.iter().map(|k| (&k.entity, &k.read.layer))).filter(|(e, _)| *e == path).map(|(_, l)| l.as_str()).collect();
    if known.is_empty() { return vec![] }
    let drawn: std::collections::HashSet<&str> = entity["layers"].as_array().into_iter().flatten().filter(|l| ["IMAGE", "COLLISION_BOX", "POINT"].iter().any(|t| l["type"] == *t)).filter_map(|l| l["$id"].as_str()).collect();
    all.filter(|a| {
        let on: Vec<&str> = a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|l| drawn.contains(l)).collect();
        !on.is_empty() && on.iter().all(|l| !known.contains(l))
    }).filter_map(id).collect()
}

/// a project native to SSF2 kept the way an earlier Peptide laid it out (its classes as
/// `scripts/Source/*.hx`, what it declares as `library/stats/*.json`, the scripts its manifest
/// names missing), moved to this one: its package is imported afresh to one side for where each
/// script goes, and the project's own classes and stats, as edited, are put there. once: a project
/// whose `peptide.json` has `declared` is in this layout already.
pub fn layout_ensure(project_dir: &Path) -> Result<()> {
    // (one that keeps no package was not imported, so it was never laid out the old way)
    let done = |t: &ProjectTag| t.native() != Native::Ssf2 || !t["declared"].is_null() || !t["source"].is_string();
    if done(&ProjectTag::load(project_dir)) { return Ok(()) }
    let _saving = crate::gui::SAVE_LOCK.lock();
    let mut t = ProjectTag::load(project_dir);
    if done(&t) { return Ok(()) }
    let staging = aside(&std::env::temp_dir(), "peptide-layout");
    let done = (|| -> Result<()> {
        let made = import_again(project_dir, &staging)?;
        // its scripts as this layout has them, beside what the project has already
        let mut laid = Vec::new();
        files_under(&made.join("library/scripts"), &mut laid);
        for f in laid.iter().filter(|f| is_as3(f) || f.to_string_lossy().ends_with(".as.meta")) {
            let to = project_dir.join(f.strip_prefix(&made)?);
            if to.exists() { continue }
            if let Some(parent) = to.parent() { std::fs::create_dir_all(parent)?; }
            std::fs::copy(f, &to)?;
        }
        let now = ProjectTag::load(&made);
        // (by where the fresh import has each: the project still has its old file under the same guid)
        let files: std::collections::HashMap<String, PathBuf> = scripts_by_guid(&made).into_iter()
            .filter_map(|(guid, f)| Some((guid, project_dir.join(f.strip_prefix(&made).ok()?)))).collect();
        // each class the project kept, as it reads now, where that class is kept in this layout
        let old = project_dir.join("library/scripts/Source");
        for (guid, class) in now["code"].as_object().into_iter().flatten() {
            let Some(name) = class.as_str().map(class_in) else { continue };
            let was = old.join(format!("{name}.hx"));
            // (two classes whose names differ only in capitals can have one file between them: it is the one its id names)
            let its = format!("source_{name}");
            if script_id(&was).is_some_and(|id| id != its && id.eq_ignore_ascii_case(&its)) { continue }
            let (Ok(text), Some(to)) = (std::fs::read_to_string(&was), files.get(guid)) else { continue };
            std::fs::write(to, text)?;
            std::fs::remove_file(&was)?;
            let _ = std::fs::remove_file(format!("{}.meta", was.display()));
        }
        // (and a script of its own the import knows nothing of: the same script, named as ActionScript is)
        for was in std::fs::read_dir(&old).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "hx") && is_as3(f)) {
            let stem = was.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let to = std::iter::once(was.with_extension("as")).chain((2..).map(|n| old.join(format!("{stem}-{n}.as")))).find(|f| !f.exists()).unwrap_or_default();
            std::fs::rename(&was, &to)?;
            std::fs::rename(format!("{}.meta", was.display()), format!("{}.meta", to.display()))?;
        }
        t["declared"] = now["declared"].clone();
        t["code"] = now["code"].clone();
        t.save(project_dir)?;
        // what it declares, as its stats files have it now, in its stats scripts; the files go once
        // the scripts read back the same
        let stats = project_dir.join("library/stats");
        for file in std::fs::read_dir(&stats).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "json")) {
            let fighter = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let d: ssf2_converter::declared::Declared = serde_json::from_str(&std::fs::read_to_string(&file)?).with_context(|| format!("reading {}", file.display()))?;
            declared_put(project_dir, &fighter, &d).with_context(|| format!("moving {} into the project's stats scripts", file.display()))?;
            let back = declared_of(project_dir)?.remove(&fighter);
            if back.as_ref().map(serde_json::to_value).transpose()? != Some(serde_json::to_value(&d)?) { bail!("{}: its stats scripts do not read back what it holds", file.display()); }
        }
        let _ = std::fs::remove_dir_all(&stats);
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    // (cut short, it starts over: the project is in this layout only once the whole of it is)
    if done.is_err() {
        let mut t = ProjectTag::load(project_dir);
        if let Some(o) = t.0.as_object_mut() { o.remove("declared"); o.remove("code"); }
        let _ = t.save(project_dir);
    }
    done.context("moving the project to the layout its scripts are kept in now")
}

pub fn for_ssf2(project: &Path) -> Result<Ssf2Package> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    crate::places::sealed(dir)?;
    opened(project);
    if native_of(dir) != Native::Ssf2 { bail!("{} is not a project native to SSF2: it publishes for Fraymakers", project.display()); }
    let source = ProjectTag::load(dir).source(dir)?;
    let name = source.file_name().ok_or_else(|| anyhow!("the source package has no name"))?;
    let out_dir = dir.join("build/ssf2");
    let out = out_dir.join(name);
    layout_ensure(dir)?;
    let fighters = fighters_of(dir);
    let mut inputs = vec![source.clone()];
    // (and how its clips are set to play)
    inputs.extend(project_file(dir));
    inputs.push(dir.join(TAG));
    // (and everything in its library, each file's `.meta` with it: hidden files are not the project's)
    let mut library = Vec::new();
    files_under(&dir.join("library"), &mut library);
    inputs.extend(library.into_iter().filter(|f| !f.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))));
    // (and, where its colours were edited, the game's costume table they are put in, which `costumes_into` reads)
    let colours_were = std::fs::read_to_string(dir.join("source").join(PALETTES)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
    if colours_were["files"] != serde_json::to_value(palettes_of(dir)?)? {
        inputs.extend(crate::places::beside(dir, &ProjectTag::load(dir).0).as_deref().and_then(ssf2_converter::costume_write::table_near)
            .or_else(|| crate::config::Config::load().ssf2_app().as_deref().and_then(ssf2_converter::shared_packages::data_of).as_deref().and_then(ssf2_converter::costume_write::table_near)));
    }
    // (its own ActionScript: `.as` files, and the scripts its `.meta` says are ActionScript)
    let mut own = Vec::new();
    for ext in ["as", "hx"] { crate::trail_view::walk(&dir.join("library/scripts"), ext, &mut own); }
    own.retain(|f| is_as3(f));
    // (and the plugins' own code, built into Peptide)
    let stamp = format!("{} {}", stamp_of(&inputs), crate::plugins::digest());
    let report = out_dir.join("written.json");
    if out.exists() && std::fs::read_to_string(out_dir.join("stamp")).ok().as_deref() == Some(stamp.as_str()) {
        let written = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| ssf2_converter::declared_write::Written {
            changed: v["changed"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
            not_written: v["not_written"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
            ..Default::default()
        }).unwrap_or_default();
        let played = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| serde_json::from_value(v["played"].clone()).ok()).unwrap_or_default();
        let plugins = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| serde_json::from_value(v["plugins"].clone()).ok()).unwrap_or_default();
        let code = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| serde_json::from_value(v["code"].clone()).ok()).unwrap_or_default();
        let boxes = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| serde_json::from_value(v["boxes"].clone()).ok()).unwrap_or_default();
        let boxes_not = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| serde_json::from_value(v["boxes_not"].clone()).ok()).unwrap_or_default();
        let said = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
        let costumes = said["costumes"].as_str().and_then(|p| Path::new(p).file_name()).map(|n| out_dir.join(n)).filter(|p| p.is_file());
        let colours = serde_json::from_value(said["colours"].clone()).unwrap_or_default();
        let colours_not = serde_json::from_value(said["colours_not"].clone()).unwrap_or_default();
        let media = serde_json::from_value(said["media"].clone()).unwrap_or_default();
        let media_not = serde_json::from_value(said["media_not"].clone()).unwrap_or_default();
        let labels = serde_json::from_value(said["labels"].clone()).unwrap_or_default();
        return Ok(Ssf2Package { path: out, written, played, code, plugins, boxes, boxes_not, costumes, colours, colours_not, media, media_not, labels, made: false });
    }
    let raw = std::fs::read(&source)?;
    let mut swf = ssf2_converter::ssf::decompress(&raw)?;
    let mut written = ssf2_converter::declared_write::Written::default();
    // (what changed, fighter by fighter: each is read back out of its own fighter)
    let mut changed_of: Vec<Vec<String>> = Vec::new();
    let mut more_attacks = Vec::new();
    let declared = declared_of(dir)?;
    let tag = ProjectTag::load(dir);
    for (fighter, want) in &declared {
        // (one whose scripts keep everything it states is written by its classes, which name them)
        if tag["declared"][fighter]["whole"] == true { changed_of.push(vec![]); continue; }
        let has = ssf2_converter::declared_write::read_from(&swf, fighter)?;
        let (next, w) = ssf2_converter::declared_write::write_into(&swf, fighter, want)?;
        more_attacks.push((fighter.clone(), has, w.new_attacks));
        if !w.changed.is_empty() { swf = next; }
        changed_of.push(w.changed.clone());
        written.changed.extend(w.changed);
        written.not_written.extend(w.not_written);
    }
    // (what was written is read back the way an import reads it: a value that did not take is an error, not a quiet miss)
    if !written.changed.is_empty() {
        for ((fighter, want), changed) in declared.iter().zip(&changed_of) {
            if changed.is_empty() { continue; }
            let got = ssf2_converter::declared_write::read_from(&swf, fighter)?;
            let (want, got) = (serde_json::to_value(want)?, serde_json::to_value(&got)?);
            for path in changed.iter() {
                let at = |v: &Value| path.split('.').try_fold(v, |v, k| v.get(k).or_else(|| k.parse::<usize>().ok().and_then(|i| v.get(i)))).cloned();
                let w = at(&want).or_else(|| at(&want.get("stats").cloned().map(|s| json!({ "stats": s["values"].clone() })).unwrap_or(Value::Null)));
                let g = at(&got).or_else(|| at(&got.get("stats").cloned().map(|s| json!({ "stats": s["values"].clone() })).unwrap_or(Value::Null)));
                if w.is_none() || g.is_none() { bail!("{path}: not found reading the package back (wanted {w:?}, read {g:?})"); }
                if w.as_ref().and_then(Value::as_f64).or_else(|| w.as_ref().and_then(Value::as_bool).map(|b| b as u8 as f64)) != g.as_ref().and_then(Value::as_f64).or_else(|| g.as_ref().and_then(Value::as_bool).map(|b| b as u8 as f64)) {
                    bail!("{path}: written as {w:?} but the package reads {g:?}");
                }
            }
        }
    }
    // its pictures and sounds, where they differ from the import's (and pictures its animations show
    // that the package has none of, put in for them)
    let view = tag["stage"]["entities"].as_object().cloned().unwrap_or_default();
    // (an entity whose file was renamed is still the one the import made: by its guid, else by its layers)
    let mut moved = moved_entities(dir);
    let entities: Vec<(String, Value)> = entities_of(dir)?.into_iter().filter(|(path, _)| !view.contains_key(path) && !view.keys().any(|v| moved.get(v) == Some(path))).collect();
    let ensured = imported_ensure(dir);
    let (mut kept_boxes, mut kept_images) = kept_from_import(dir)?;
    let mut taken_out = Vec::new();
    {
        let all = kept_boxes.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str())).chain(kept_images.layers.iter().map(|k| (k.entity.as_str(), k.read.layer.as_str())));
        for (was, now) in ssf2_converter::box_map::entities_moved(all.filter(|(path, _)| !view.contains_key(*path) && !moved.contains_key(*path)), &entities) {
            // (one the package has nothing of was the conversion's own)
            let had = || kept_boxes.iter().any(|k| k.entity == was && !k.read.frames.is_empty()) || kept_images.layers.iter().any(|k| k.entity == was && !k.read.frames.is_empty());
            match now { Some(now) => { moved.insert(was.to_string(), now.clone()); } None if had() => taken_out.push(was.to_string()), None => {} }
        }
    }
    // (each once: two files can have swapped names)
    for at in kept_boxes.iter_mut().map(|k| &mut k.entity).chain(kept_images.layers.iter_mut().map(|k| &mut k.entity)) { if let Some(now) = moved.get(at) { *at = now.clone(); } }
    let by_guid = pictures_by_guid(dir);
    let ids: std::collections::HashMap<String, u16> = std::fs::read_to_string(dir.join("source").join(MEDIA)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|m| m["pictures"].as_object().map(|p| p.iter().filter_map(|(k, v)| Some((v["guid"].as_str().unwrap_or(k).to_string(), u16::try_from(v["id"].as_u64()?).ok()?))).collect())).unwrap_or_default();
    let mut painters: std::collections::HashMap<String, ssf2_converter::image_map::Painter> = by_guid.iter()
        .filter_map(|(g, rel)| { let id = *ids.get(g).or(ids.get(rel))?; Some((g.clone(), kept_images.painters.get(&id).copied().unwrap_or((id, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])))) }).collect();
    if ensured.is_err() { ssf2_converter::box_map::points_left(&mut kept_boxes, &entities); }
    // (the clips edited apart split, and each made as long as the animations showing it, and what it is compared with)
    let mut record = crate::native_split::Record { boxes: kept_boxes, images: kept_images, shown: frame_scripts(dir) };
    let root = crate::native_split::Root::of(&tag["labels"], |e| moved.get(e).cloned().unwrap_or_else(|| e.to_string()));
    let (apart, fit) = crate::native_split::fit(dir, &swf, &mut record, &entities, root.as_ref(), &painters)?;
    // (which animations are new, and the clip each one's entity was made from)
    let imported = entities_imported(dir);
    let mut timelines: Vec<crate::native_label::Timeline> = root.iter().filter_map(|r| {
        let (_, e) = entities.iter().find(|(p, _)| *p == r.entity)?;
        let known: std::collections::HashSet<&String> = r.timeline.1.values().collect();
        Some(crate::native_label::Timeline { entity: r.entity.clone(), clip: Ok(r.timeline.0), fighter: true, new: e["animations"].as_array().into_iter().flatten().filter_map(|a| a["$id"].as_str().map(str::to_string)).filter(|i| !known.contains(i)).collect() })
    }).collect();
    let others: Vec<(&String, Vec<String>)> = entities.iter().filter(|(p, _)| root.as_ref().is_none_or(|r| r.entity != *p)).map(|(p, e)| (p, new_animations(p, e, &imported, &moved, &record))).filter(|(_, n)| !n.is_empty()).collect();
    let mut again = ensured.is_err();
    if !others.is_empty() {
        let clips = timelines_of(dir).map_err(|e| format!("{e:#}"));
        again |= clips.is_err();
        timelines.extend(others.into_iter().map(|(p, new)| {
            let at = clips.as_ref().map_err(|e| e.clone()).and_then(|c| c.get(p).ok_or_else(|| "the package has no clip of this entity's".to_string()));
            crate::native_label::Timeline { entity: p.clone(), clip: at.clone().map(|c| c.0), fighter: at.is_ok_and(|c| c.1), new }
        }));
    }
    // (a picture only one that can't go in shows is not put in for it)
    let nowhere = crate::native_label::Added { refused: timelines.iter().filter(|t| t.clip.is_err()).flat_map(|t| t.new.iter().map(|n| (t.entity.clone(), n.clone()))).collect(), ..Default::default() };
    let new_pictures: std::collections::BTreeMap<String, PathBuf> = ssf2_converter::image_map::pictures_edited_in(&record.images, &nowhere.planned(&entities)).into_iter()
        .filter(|g| !painters.contains_key(g)).filter_map(|g| Some((g.clone(), dir.join(by_guid.get(&g)?)))).collect();
    let (swf, mut media, sound_classes, shapes) = media_into(dir, swf, &new_pictures).context("putting the pictures and sounds in the package")?;
    if let Err(e) = ensured { media.not_written.push(format!("label and point edits are not in the package: {e:#}")); }
    media.changed.extend(fit.written);
    media.changed.extend(apart.written);
    media.not_written.extend(apart.not_written);
    media.not_written.extend(fit.not_written);
    // (the new animations, each a label with an empty clip or empty frames, which their layers then go on)
    let mut lengths = fit.changes.clone();
    let added = crate::native_label::add(dir, swf, &record, &timelines, &entities, &apart.classes, &mut lengths, &apart.changes)?;
    media.changed.extend(added.written.iter().cloned());
    media.not_written.extend(added.not_written.iter().cloned());
    // (an entity or animation added, taken out or renamed: its package has the ones it came with, and
    // takes a new name only for the fighter's own, which are its labels)
    for (path, was) in imported.iter().filter(|(path, _)| !view.contains_key(*path)) {
        let at = moved.get(path).unwrap_or(path);
        let Some((_, entity)) = entities.iter().find(|(p, _)| p == at) else { media.not_written.push(format!("{path}: taken out, but it stays in the package")); continue };
        let mut names = animation_names(entity);
        for (id, name) in was["animations"].as_object().into_iter().flatten() {
            let name = name.as_str().unwrap_or_default();
            match names.remove(id) {
                None => media.not_written.push(format!("{at} {name}: taken out, but it stays in the package")),
                Some(now) if now != name && !(tag["labels"]["entity"] == path.as_str() && tag["labels"]["ids"][id].is_string()) => media.not_written.push(format!("{at} {now}: the package keeps its name, {name}")),
                _ => {}
            }
        }
        let mut new: Vec<String> = names.into_iter().filter(|(id, _)| { let key = (at.clone(), id.to_string()); !added.made.contains(&key) && !added.refused.contains(&key) }).map(|(_, n)| n).collect();
        new.sort();
        media.not_written.extend(new.iter().map(|n| format!("{at} {n}: a new animation, which the package has no clip for")));
    }
    media.not_written.extend(taken_out.iter().filter(|p| !imported.contains_key(*p)).map(|p| format!("{p}: taken out, but it stays in the package")));
    if !imported.is_empty() {
        media.not_written.extend(entities.iter().filter(|(p, _)| !imported.contains_key(p) && !moved.values().any(|m| m == p)).map(|(p, _)| format!("{p}: a new entity, which the package has no place for")));
    }
    // (a stage's layout: each piece the package places moved where the view moved it, any other edit said)
    use ssf2_converter::layout_write;
    let stage = ProjectTag::load(dir)["stage"].clone();
    let layout: layout_write::Layout = serde_json::from_value(stage["layout"].clone()).unwrap_or_default();
    let main = format!("library/entities/{}.entity", stage["id"].as_str().unwrap_or_default());
    let mut all = layout_write::Plan::default();
    for (path, was) in &view {
        let at = moved.get(path).unwrap_or(path);
        if was.as_str() == Some(digest_of(&crate::places::at(dir, at)).as_str()) { continue }
        let read = |f: PathBuf| -> Option<Value> { serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok() };
        let (Some(before), Some(now)) = (read(crate::places::at(&dir.join("source/view"), path.trim_start_matches("library/"))), read(crate::places::at(dir, at))) else {
            media.not_written.push(format!("{path}: the stage's layout is not written back to its package"));
            continue
        };
        // (the stage itself is read again for what its package has a place for. one read with other numbers than it was imported
        // with keeps the places it has)
        let plan = if *path != main { layout_write::plan(&Default::default(), None, &before, &now) } else {
            match ssf2_converter::stage_parser::parse_stage_opts(&source_package(dir)?, false).ok().map(|m| (layout_write::read(&m, &before), m)) {
                Some((fresh, m)) if layout.layers.is_empty() || (fresh.origin, fresh.scale) == (layout.origin, layout.scale) => layout_write::plan(&fresh, Some(&m), &before, &now),
                _ => layout_write::plan(&layout, None, &before, &now),
            }
        };
        media.not_written.extend(plan.not_written.iter().cloned());
        if *path == main { all = plan; }
    }
    let (swf, put_in) = layout_write::write(&added.swf, &all).context("putting the stage's layout in the package")?;
    media.changed.extend(all.written.iter().map(|l| format!("{l}: moved")).chain(put_in).chain(all.taken_out.iter().map(|l| format!("{l}: taken out"))));
    painters.extend(shapes.into_iter().map(|(g, s)| (g, (s, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]))));
    // its boxes and its animations' pictures, put back where the package places them (before the
    // clips are set to play, which can make new ones)
    let (swf, boxes, boxes_not) = {
        let entities = added.planned(&entities);
        let mut placed = ssf2_converter::box_map::names_placed(&swf)?;
        for c in &apart.changes { if let ssf2_converter::box_map::Change::Copy { of, id, .. } = c { let on = placed.get(of).cloned().unwrap_or_default(); placed.insert(*id, on); } }
        let plan = ssf2_converter::box_map::plan(&record.boxes, &entities, &added.fresh, &ssf2_converter::image_map::spots(&record.images), &placed)?;
        let pictures = ssf2_converter::image_map::plan(&record.images, &entities, &painters, &added.fresh)?;
        let changes: Vec<ssf2_converter::box_map::Change> = apart.changes.iter().chain(&lengths).chain(&plan.changes).chain(&pictures.changes).cloned().collect();
        let changes = crate::native_split::once(changes, &entities);
        media.changed.extend(pictures.written);
        media.not_written.extend(pictures.not_written);
        let (swf, notes, not) = ssf2_converter::box_map::write(&swf, &changes).context("putting the boxes and pictures back in the package")?;
        media.changed.extend(notes);
        media.not_written.extend(not);
        (swf, plan.written, plan.not_written)
    };
    // the labels inside its clips, and what else is edited on its animations that it has no place for
    let marks = crate::native_marks::into(dir, swf, &entities, &record, |p| moved.get(p).cloned().unwrap_or_else(|| p.to_string())).context("putting the labels in the package")?;
    media.changed.extend(marks.written);
    for said in marks.not_written { if !media.not_written.contains(&said) { media.not_written.push(said); } }
    let swf = marks.swf;
    // the fighter's labels, renamed as the project renamed their animations
    let (root_clip, renames) = label_renames(dir);
    let (swf, labels) = match root_clip {
        Some(clip) => ssf2_converter::clip_write::rename_labels(&swf, clip, &renames).context("renaming the fighter's labels")?,
        None => (swf, Vec::new()),
    };
    // its clips, played as the project sets them
    let defs: Vec<ssf2_converter::clip_frames::ClipDef> = clip_defs(dir).into_values().collect();
    let (swf, played) = ssf2_converter::clip_write::write_plays(&swf, &defs).context("setting how the package's clips play")?;
    // the project's own ActionScript compiled in: a class the package has takes the members a file states,
    // a class it has not is added (before the plugins, which start from the fighters' own code as it then is)
    let mut code = Vec::new();
    let (mut sources, code_not) = own_code(dir, &own, &raw)?;
    media.not_written.extend(code_not);
    // (a script put where its code is not read from. an import before these were kept can have left one that is no ActionScript)
    let scripts_were: Option<Vec<String>> = std::fs::read_to_string(dir.join("source").join(SCRIPTS)).ok().and_then(|t| serde_json::from_str(&t).ok());
    let lister = crate::trail_view::trail_scripts(&dir.join("library")).2.map(|(f, _)| f);
    media.not_written.extend(not_compiled(dir).into_iter().filter(|(rel, known)| {
        scripts_were.as_ref().map_or(rel.ends_with(".as"), |was| !was.contains(known)) && lister.as_deref() != Some(dir.join(rel).as_path())
    }).map(|(rel, _)| format!("{rel}: not in the package, which takes only the ActionScript in library/scripts")));
    // (and what its frame scripts change in the clips the animations show)
    let (frames, frames_not) = crate::native_frames::sources(dir, &record.shown, &fit.lengths, &apart.classes)?;
    media.not_written.extend(frames_not);
    // (and the classes new sounds are played by)
    sources.extend(sound_classes);
    // (the clips' frames after the classes: one clip's class can be changed in both)
    let mut swf = swf;
    let mut taken = std::collections::HashSet::new();
    let copied = apart.classes.iter().map(|(name, of)| (name.clone(), of.clone())).collect::<Vec<_>>();
    let (frames_of_copies, frames): (Vec<_>, Vec<_>) = frames.into_iter().partition(|s| apart.classes.keys().any(|c| s.path == format!("{c}.frames.as")));
    for (n, sources) in [sources, Vec::new(), frames, frames_of_copies, Vec::new()].into_iter().enumerate() {
        // (a class copied for a clip of its own, as the project's code leaves it, and at the end the new frames of the classes that got some)
        let sources = if n == 4 && !added.code.is_empty() {
            let texts = crate::native_frames::class_texts(&swf)?;
            added.code.iter().filter_map(|(class, new)| crate::native_frames::listing(texts.get(class)?, class, new).transpose()).collect::<Result<_>>()?
        } else if n == 1 && !copied.is_empty() {
            let texts = crate::native_frames::class_texts(&swf)?;
            copied.iter().filter_map(|(name, of)| Some(as3c::Source { path: format!("{name}.as"), text: crate::native_split::renamed(texts.get(of)?, of, name) })).collect()
        } else { sources };
        if sources.is_empty() { continue }
        let sources = &sources;
        let (next, changed) = as3c::into_package(&swf, sources).context("compiling the project's ActionScript into the package")?;
        swf = next;
        for m in changed.replaced.iter().chain(&changed.added) {
            if !taken.insert(m.clone()) && n != 1 && n != 4 { media.not_written.push(format!("{m}: changed in its script and on its animation, and the animation's is the one used")); }
        }
        code.extend(changed.replaced.iter().map(|m| format!("replaced {m}")));
        code.extend(changed.added.iter().map(|m| format!("added {m}")));
        code.extend(changed.classes.iter().map(|c| format!("added class {c}")));
    }
    // the attacks a project's scripts have more of than the package, or its animations need (once its own code is in)
    for (fighter, has, new) in more_attacks {
        let new = attacks_wanted(dir, &fighter, &entities, &declared[&fighter], &has, &new);
        if new.is_empty() { continue }
        let (next, put, not) = attacks_added(swf, &fighter, &declared[&fighter], &has, &new)?;
        swf = next;
        // (a renamed one's old entry went with it, and one put over another is all there)
        let settled: Vec<String> = new.iter().flat_map(|a| [a.label.as_ref().filter(|_| a.instead), a.over.then_some(&a.name)]).flatten().map(|n| format!("attacks.{}", ssf2_converter::abc_parser::normalize_attack_name(n))).collect();
        if !put.is_empty() { written.not_written.retain(|l| !settled.iter().any(|s| l.strip_prefix(s.as_str()).is_some_and(|r| r.is_empty() || r.starts_with([':', '.'])))); }
        media.changed.extend(put);
        media.not_written.extend(not);
    }
    // what its content is called, where the project renames it (once its own code, which can state it, is in): the one push of the old text in the
    // package's code that the import read it from, found by reading the package as the import does
    let now_named: Vec<Value> = Manifest::of_project(dir).map(|m| m.content().to_vec()).unwrap_or_default();
    for was in ProjectTag::load(dir)["named"].as_array().cloned().unwrap_or_default() {
        let id = was["id"].as_str().unwrap_or_default();
        let Some(now) = now_named.iter().find(|c| c["id"] == was["id"]) else {
            media.not_written.push(format!("{id}: the manifest has no content of this id, but it stays in the package as it was"));
            continue
        };
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
        let kind = was["type"].as_str().unwrap_or_default();
        // (a track's title is its name and its title: whichever was edited)
        let title = |v: &Value| if kind == "music" && text(now, "title") != text(&was, "title") { text(v, "title") } else { text(v, "name") };
        for (field, old, new) in [("name", title(&was), title(now)), ("artist", text(&was, "artist"), text(now, "artist")), ("description", text(&was, "description"), text(now, "description"))] {
            if old == new { continue }
            let fighter = ssf2_converter::model::SourceModel::read(&raw).ok().and_then(|m| m.fighters().iter()
                .position(|f| f.stats.get("displayName").and_then(|v| v.str()) == Some(old.as_str())));
            let read = |s: &[u8]| -> Option<String> {
                match (kind, field) {
                    ("character", "name") => ssf2_converter::model::SourceModel::read(s).ok()?.fighters().get(fighter?)?.stats.get("displayName")?.str().map(str::to_string),
                    ("music", "name") => ssf2_converter::sound_extractor::music_track_in(s, "").filter(|t| t.1).map(|t| t.0.title),
                    ("music", "artist") => ssf2_converter::sound_extractor::music_track_in(s, "").filter(|t| t.1).map(|t| t.0.artist),
                    _ => None,
                }
            };
            // (its own code can state the text too, as edited)
            if let Some(there) = read(&swf).filter(|t| *t != old) {
                if there == new { written.changed.push(format!("{id}.{field}")); }
                else { media.not_written.push(format!("{id}: its {field} is {new} in the manifest and {there} in its code, which the package goes by")); }
                continue
            }
            match ssf2_converter::declared_write::write_text(&swf, &old, &new, read)? {
                Some(next) => { swf = next; written.changed.push(format!("{id}.{field}")); }
                None if field == "description" => media.not_written.push(format!("{id}: SSF2 shows no description")),
                None if kind == "stage" => media.not_written.push(format!("{id}: SSF2 takes a stage's {field} from the game, not its package")),
                None => media.not_written.push(format!("{id}: its {field} is not one text of its package's code")),
            }
        }
    }
    // the plugins the project uses, their SSF2 halves compiled in
    let mut plugins = Vec::new();
    let new_labels: Vec<&str> = added.fresh.iter().filter(|f| root.as_ref().is_some_and(|r| r.entity == f.entity)).map(|f| f.anim.as_str()).collect();
    let (swf, trail) = match crate::plugins::trail_into_ssf2(dir, &swf, &renames, &new_labels).context("putting the trail in the package")? {
        Some((swf, t)) => {
            media.not_written.extend(t.missing.iter().map(|m| format!("{m}: its trail is not drawn, as where its frames are in the package isn't known")));
            plugins.push(format!("trail: {} moves, started from {}", t.moves, t.hooked.join(", ")));
            (swf, Some(t))
        }
        None => (swf, None),
    };
    // (nothing changed: the package as it came, byte for byte)
    let bytes = if written.changed.is_empty() && media.changed.is_empty() && boxes.is_empty() && played.is_empty() && labels.is_empty() && code.is_empty() && trail.is_none() { raw } else { ssf2_converter::ssf::rewrap(&raw, &swf) };
    std::fs::create_dir_all(&out_dir)?;
    crate::platform::write_atomic(&out, bytes)?;
    // its colours, in a copy of the game's costume table (which every fighter shares, so it is not the package's)
    let (costumes, colours) = costumes_into(dir, &fighters, &out, &out_dir)?;
    if costumes.is_none() {
        if let Ok(list) = std::fs::read_dir(&out_dir) {
            for f in list.flatten() { if f.path() != out && f.path().extension().is_some_and(|x| x == "ssf") { let _ = std::fs::remove_file(f.path()); } }
        }
    }
    let mut said = serde_json::to_value(&written)?;
    said["played"] = json!(played);
    said["code"] = json!(code);
    said["boxes"] = json!(boxes);
    said["boxes_not"] = json!(boxes_not);
    said["plugins"] = json!(plugins);
    said["costumes"] = json!(costumes.as_ref().map(|p| p.display().to_string()));
    said["colours"] = json!(colours.changed);
    said["colours_not"] = json!(colours.not_written);
    said["media"] = json!(media.changed);
    said["media_not"] = json!(media.not_written);
    said["labels"] = json!(labels);
    crate::platform::write_atomic(&report, serde_json::to_string_pretty(&said)?)?;
    // (the stamp goes last: a build cut short leaves the old stamp, so the next one builds again)
    // (one whose package could not be imported again is built again next time)
    if again { let _ = std::fs::remove_file(out_dir.join("stamp")); } else { crate::platform::write_atomic(&out_dir.join("stamp"), &stamp)?; }
    Ok(Ssf2Package { path: out, written, played, code, plugins, boxes, boxes_not, costumes, colours: colours.changed, colours_not: colours.not_written, media: media.changed, media_not: media.not_written, labels, made: true })
}

/// which file of an SSF2 project's a publish folder gets, said by its id, the one field of its own FrayTools keeps: `dat0`
/// the archive the game reads, `ssf0` and `swf0` the movie in it under either ending. no other id is a folder of SSF2's
pub fn form_of(id: &str) -> Option<&'static str> {
    let kind = id.trim_end_matches(|c: char| c.is_ascii_digit());
    ["dat", "ssf", "swf"].into_iter().find(|f| kind.eq_ignore_ascii_case(f))
}

/// the publish folders of a project file, each with the form it gets there
pub fn publish_folders(project: &Value) -> impl Iterator<Item = (Option<&'static str>, &str)> {
    project["publishFolders"].as_array().into_iter().flatten().filter_map(|f| Some((form_of(f["id"].as_str().unwrap_or("")), f["path"].as_str()?)))
}

/// what an export of an SSF2 project wrote and what it left out, a line each
pub struct Exported { pub wrote: Vec<PathBuf>, pub skipped: Vec<String>, pub built: Ssf2Package }

/// a project native to SSF2 exported: its package, built as `for_ssf2` builds it, put in each publish folder whose id says a
/// form, as that form (`everywhere`: in ones not allowed yet too). a project with none gets it in `export`, as it was imported
pub fn export_ssf(project: &Path, everywhere: bool) -> Result<Exported> {
    let built = for_ssf2(project)?;
    let home = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    let file: Value = serde_json::from_str(&std::fs::read_to_string(project)?)?;
    let raw = std::fs::read(&built.path)?;
    let swf = ssf2_converter::ssf::decompress(&raw)?;
    let own = PathBuf::from(built.path.file_name().ok_or_else(|| anyhow!("the package has no name"))?);
    let listed: Vec<(Option<&str>, PathBuf)> = publish_folders(&file).filter(|(form, _)| form.is_some()).map(|(form, p)| (form, home.join(p))).collect();
    let folders = if listed.is_empty() { vec![(None, home.join("export"))] } else { listed };
    // (the costume table an export before put in a folder goes, as long as it is still that one: what else is there is the user's)
    let put = home.join("build/ssf2/exported.json");
    let was: Value = std::fs::read_to_string(&put).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let old = was["table"].as_str().filter(|n| !n.contains(['/', '\\', ':']));
    let mut out = Exported { wrote: Vec::new(), skipped: Vec::new(), built };
    let mut failed = None;
    for (form, dir) in folders {
        let name = match form {
            Some("dat") => crate::ssf2::slot_of(&own, &fighters_of(home)).unwrap_or_else(|| {
                let name = own.with_extension("ssf");
                // (one opened from the game's own file has its name already)
                let games = own.file_stem().and_then(|s| s.to_str()?.strip_prefix("DAT")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                if !games && crate::config::Config::load().ssf2_installed().is_none() {
                    let why = format!("SSF2 wasn't found, so the name it reads this file by isn't known: written as {}. Set the SSF2 path in Settings", name.display());
                    if !out.skipped.contains(&why) { out.skipped.push(why); }
                }
                name
            }),
            Some(ext) => PathBuf::from(project.file_name().unwrap_or_default()).with_extension(ext),
            None => own.clone(),
        };
        let at = dir.join(name);
        if form.is_some() {
            if let Err(why) = crate::pack::may_write(home, &at, None, everywhere) { out.skipped.push(why.1); continue; }
        }
        if out.wrote.contains(&at) { out.skipped.push(format!("two publish folders write {}: give one a folder of its own", at.display())); continue; }
        let bytes = match form {
            // (one that is an archive already goes as it is)
            Some("dat") if ssf2_converter::ssf::rewrap_dat(&raw, &swf).is_none() => ssf2_converter::package_build::container(&swf),
            Some("ssf" | "swf") => swf.clone(),
            _ => raw.clone(),
        };
        let write = || -> Result<()> {
            std::fs::create_dir_all(&dir)?;
            crate::platform::write_atomic(&at, bytes)?;
            if let Some(old) = old.map(|n| dir.join(n)).filter(|f| !out.wrote.contains(f) && *f != at && f.is_file()) {
                if was["sha"].as_str() == Some(digest_of(&old).as_str()) { std::fs::remove_file(old)?; }
            }
            if let Some(table) = &out.built.costumes { std::fs::copy(table, dir.join(table.file_name().unwrap_or_default()))?; }
            Ok(())
        };
        // (a folder that cannot be written to leaves the others written)
        match write().with_context(|| format!("writing {}", at.display())) { Ok(()) => out.wrote.push(at), Err(e) => { out.skipped.push(format!("{e:#}")); failed = Some(e); } }
    }
    match &out.built.costumes {
        Some(table) => std::fs::write(&put, json!({ "table": table.file_name().unwrap_or_default().to_string_lossy(), "sha": digest_of(table) }).to_string())?,
        None => { let _ = std::fs::remove_file(&put); }
    }
    if out.wrote.is_empty() { return Err(failed.unwrap_or_else(|| anyhow!("no publish folder was written: {}", out.skipped.join("; ")))); }
    Ok(out)
}

/// a project as Fraymakers takes it. one kept in SSF2's format is the package it publishes, put
/// through the SSF2 to Fraymakers converter whole: its animations, code and stats as that makes them.
/// beside it, the edits its package could not take and what the converter warned of
pub fn for_fraymakers(project: &Path) -> Result<(PathBuf, Vec<String>)> {
    let (made, mut said, left) = converted(project)?;
    if made != project {
        said.extend(project.parent().and_then(|dir| without_game(&missing_of(dir))));
        said.extend(left_out_line(&left));
    }
    Ok((made, said))
}

/// what a project's Fraymakers version was found to be missing (a stage says it in its warnings)
fn missing_of(dir: &Path) -> ssf2_converter::Missing {
    std::fs::read_to_string(dir.join("build/translated").join(MISSING)).ok()
        .and_then(|m| serde_json::from_str::<Value>(&m).ok()).map(|m| ssf2_converter::Missing {
            costumes: m["costumes"].as_bool().unwrap_or(false),
            borrowed: m["borrowed"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect(),
            searched_game: m["searched_game"].as_bool().unwrap_or(false),
            neighbours: Vec::new(),
        }).unwrap_or_default()
}

/// the same, with what it leaves out of its source on its own and what it was missing not said (`missing_of`)
fn converted(project: &Path) -> Result<(PathBuf, Vec<String>, Vec<String>)> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    opened(project);
    // (one that does not read says nothing of the game it is for)
    if let Ok(text) = std::fs::read_to_string(project) { serde_json::from_str::<Value>(&text).with_context(|| format!("{} did not read", project.display()))?; }
    if native_of(dir) != Native::Ssf2 { return Ok((project.to_path_buf(), Vec::new(), Vec::new())); }
    let t = ProjectTag::load(dir);
    let built = for_ssf2(project)?;
    let mut said = built.not_written();
    let package = built.path;
    let translated = dir.join("build/translated");
    let packages = crate::places::packages(dir, &t.0);
    let game = crate::config::Config::load().ssf2_app();
    // (converted again only when the package it publishes, its costume table, or a file picked for it, changes)
    let files = stamp_of(&[package.clone()].into_iter().chain(built.costumes.clone()).chain(packages.iter().cloned()).collect::<Vec<_>>());
    // (and the game it borrows from: one set since has what was left out. one gone since leaves what was made with it)
    let data = game.as_deref().and_then(ssf2_converter::shared_packages::data_of);
    let files = format!("{files} {}", crate::plugins::digest());
    let stamp = data.as_ref().map_or(files.clone(), |d| format!("{files}|{}", d.display()));
    let project_in = || std::fs::read_dir(&translated).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.join("library").is_dir())
        .or_else(|| translated.join("library").is_dir().then(|| translated.clone())).ok_or_else(|| anyhow!("the conversion made no project"));
    if !std::fs::read_to_string(translated.join("stamp")).is_ok_and(|was| was == stamp || (data.is_none() && was.starts_with(&files))) {
        let _ = std::fs::remove_dir_all(&translated);
        let mut opts = ConvertOptions::new(&package);
        opts.output = translated.clone();
        // (its costumes and what it borrows from the game are looked for where the package was imported from)
        let from = crate::places::beside(dir, &t.0);
        // (the costume table with the project's colours in it, when it has any edited)
        opts.misc_ssf = built.costumes.clone().or_else(|| from.as_ref().map(|p| p.join("misc.ssf")).filter(|p| p.exists()));
        opts.beside = from;
        opts.game = game;
        opts.packages = packages;
        let mut found = json!({});
        if t["stage"].is_object() {
            std::fs::create_dir_all(&translated)?;
            let summary = stage_new(&opts, &translated).context("converting the stage for Fraymakers")?;
            (found["warnings"], found["left_out"]) = (json!(summary.warnings), json!(summary.left_out));
        } else if t["music"].is_object() {
            ssf2_converter::stage_emit::emit_music(&package, &translated).context("converting the music for Fraymakers")?;
        } else {
            let summary = { let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner()); run_conversion(opts) }.context("converting the project for Fraymakers")?;
            found = serde_json::to_value(&summary.missing)?;
            (found["warnings"], found["left_out"]) = (json!(summary.warnings), json!(summary.left_out));
            // (its trails, which its package runs as SSF2's code, are the plugin a Fraymakers project has)
            let renames = label_renames(dir).1;
            let fighter = fighter_entity(dir).unwrap_or_default();
            let entity = entities_of(dir)?.into_iter().find(|(p, _)| *p == fighter).map(|e| e.1).unwrap_or_default();
            let names: Vec<&str> = entity["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect();
            let not = crate::plugins::trails_converted(dir, &project_in()?, &renames, &names).context("putting its trails in the Fraymakers project")?;
            found["trails"] = json!(not);
        }
        std::fs::write(translated.join(MISSING), found.to_string())?;
        std::fs::write(translated.join("stamp"), &stamp)?;
    }
    let found = std::fs::read_to_string(translated.join(MISSING)).ok().and_then(|m| serde_json::from_str::<Value>(&m).ok()).unwrap_or_default();
    let of = |list: &str| serde_json::from_value::<Vec<String>>(found[list].clone()).unwrap_or_default();
    said.extend(of("warnings"));
    // (one the package has no place for either is said once)
    let had = said.clone();
    for l in of("trails") { if !had.iter().any(|s| s.trim_start_matches("not written: ").split(": ").next() == l.split(": ").next() && s.contains("its trail")) { said.push(l); } }
    let made = project_in()?;
    Ok((project_file(&made).ok_or_else(|| anyhow!("the conversion made no project file"))?, said, of("left_out")))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::OnceLock;
    use test_content::{costumes, misc, placed, rect, source, timeline, Fighter, Parts, Place, Stage, What};

    #[test]
    fn projects_sorted_into_folders_are_found() {
        let s = Scratch::new("projects_in");
        let put = |at: &str| { let p = s.0.join(at); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(&p, "{}").unwrap(); p };
        let mut want = vec![put("loose.fraytools"), put("fox/fox.fraytools"), put("stages/desert/workspace/desert.fraytools"), put("stages/snow/snow.fraytools")];
        // none of these is one of the folder's own projects: inside another, hidden, too deep, no project
        for other in ["fox/library/old/old.fraytools", ".trash/gone/gone.fraytools", "1/2/3/4/5/6/7/deep.fraytools", "stages/desert/assets/sky.png"] { put(other); }
        // a link back up is not followed round
        #[cfg(unix)]
        std::os::unix::fs::symlink(&s.0, s.0.join("stages/up")).unwrap();
        want.sort();
        assert_eq!(projects_in(&s.0), want);
        assert!(projects_in(&s.0.join("nowhere")).is_empty());
    }

    #[test]
    fn what_a_missing_game_left_out_is_said() {
        let of = |searched_game, borrowed: &[&str]| without_game(&ssf2_converter::Missing { costumes: false, borrowed: borrowed.iter().map(|b| b.to_string()).collect(), searched_game, neighbours: Vec::new() });
        assert!(of(false, &["Bumper", "boom"]).is_some_and(|w| w.contains("SSF2 wasn't found") && w.contains("Bumper, boom")));
        assert_eq!(of(true, &["Bumper"]).as_deref(), Some("Not found in SSF2, so left out: Bumper"));
        assert_eq!((of(true, &[]), of(false, &[])), (None, None));
        // (and what the conversion itself leaves out is one line: the first few, and where the rest is)
        let line = |n: usize| left_out_line(&["a", "b", "c", "d", "e"].map(String::from)[..n]);
        assert_eq!(line(0), None);
        assert_eq!(line(2).as_deref(), Some("Left out of the Fraymakers version: a; b"));
        assert_eq!(line(5).as_deref(), Some("Left out of the Fraymakers version: a; b; c; and 2 more, in port_report.json in build/translated"));
    }

    /// a statement with no Fraymakers form is said by the conversions that leave it out, and not by the import that keeps it
    #[test]
    fn what_a_conversion_leaves_out_is_said() {
        let left = "calls frobnicate, which Fraymakers has nothing for";
        let made = Imported::new("hero", Fighter::hero().edit(|f| f.of("a").code.push((3, "self.frobnicate(3);".into()))).package(), &[]);
        assert!(made.summary.left_out.is_empty(), "{:?}", made.summary.left_out);
        let mine = made.copy("left-out");
        let mut opts = ConvertOptions::new(test_content::write(&mine.root.0, "hero", &made.package));
        opts.output = mine.root.0.join("converted");
        assert_eq!(convert_new(opts, false, false).unwrap().left_out, [left]);
        // (published for Fraymakers, and made a Fraymakers project of)
        let said = for_fraymakers(&mine.project).unwrap().1;
        assert!(said.contains(&format!("Left out of the Fraymakers version: {left}")), "{said:?}");
        let summary = convert_project(&mine.project, &mine.root.0.join("fraymakers"), false, &[]).unwrap();
        assert_eq!(summary.left_out, [left]);
        assert!(!summary.warnings.iter().any(|w| w.contains("frobnicate")), "{:?}", summary.warnings);
    }

    /// a folder of this test's own, gone when the test is done with it
    pub(crate) struct Scratch(pub PathBuf);
    impl Scratch {
        pub fn new(name: &str) -> Scratch {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let d = std::env::temp_dir().join(format!("peptide-{name}-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Scratch(d)
        }
    }
    impl Drop for Scratch { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    /// a made-up package as its import made it: held in memory, so it is made once and each test writes out its own to edit
    pub(crate) struct Imported { pub package: Vec<u8>, folder: String, files: Vec<(PathBuf, Vec<u8>)>, pub summary: ConversionSummary }

    /// a copy of an imported project, in a folder of the test's own
    pub(crate) struct Mine { pub dir: PathBuf, pub project: PathBuf, pub root: Scratch }

    impl Imported {
        /// `package` as `<name>.ssf`, with the packages `beside` it, imported
        pub fn new(name: &str, package: Vec<u8>, beside: &[(&str, &[u8])]) -> Imported {
            let root = Scratch::new(&format!("import-{name}"));
            for (n, bytes) in beside { test_content::write(&root.0.join("from"), n, bytes); }
            let mut opts = ConvertOptions::new(test_content::write(&root.0.join("from"), name, &package));
            opts.output = root.0.join("made");
            let summary = convert_new(opts, true, false).unwrap();
            let mut files = Vec::new();
            files_under(&summary.project_dir, &mut files);
            let files = files.into_iter().map(|f| (f.strip_prefix(&summary.project_dir).unwrap().to_path_buf(), std::fs::read(&f).unwrap())).collect();
            Imported { package, folder: summary.project_dir.file_name().unwrap().to_string_lossy().into_owned(), files, summary }
        }
        pub fn copy(&self, test: &str) -> Mine {
            let root = Scratch::new(test);
            let dir = root.0.join("made").join(&self.folder);
            for (f, bytes) in &self.files {
                std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
                std::fs::write(dir.join(f), bytes).unwrap();
            }
            Mine { project: project_file(&dir).unwrap(), dir, root }
        }
    }

    impl Mine {
        pub fn text(&self, rel: &str) -> String { std::fs::read_to_string(self.dir.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}")) }
        pub fn json(&self, rel: &str) -> Value { serde_json::from_str(&self.text(rel)).unwrap() }
        pub fn put(&self, rel: &str, text: impl AsRef<[u8]>) { std::fs::write(self.dir.join(rel), text).unwrap(); }
        /// what an export says of these edits, and its package; the edits are then taken back
        fn with(&self, edits: &[(&str, String)]) -> (Vec<u8>, Ssf2Package) {
            let was: Vec<Option<Vec<u8>>> = edits.iter().map(|(rel, _)| std::fs::read(self.dir.join(rel)).ok()).collect();
            for (rel, text) in edits { self.put(rel, text); }
            let built = for_ssf2(&self.project).unwrap();
            for ((rel, _), was) in edits.iter().zip(was) { match was { Some(b) => self.put(rel, b), None => std::fs::remove_file(self.dir.join(rel)).unwrap() } }
            (std::fs::read(&built.path).unwrap(), built)
        }
    }

    /// `hero` with what a real fighter has besides: both its up specials showing the one clip, and code
    /// on the clip its shot shows
    fn hero_package(hero: Fighter) -> Vec<u8> {
        let clip = hero.clip_class("b_up");
        test_content::fighters_with(&[hero], |parts, sources| {
            let at = |parts: &Parts, class: &str| parts.clips.iter().position(|c| c.class.as_deref() == Some(class)).unwrap();
            let (up, main, shot) = (at(parts, &clip), at(parts, "hero_fighter"), at(parts, "hero_shot"));
            let air = *parts.clips[main].labels.iter().find(|(_, l)| *l == "b_up_air").unwrap().0;
            parts.clips[main].frames[air] = vec![placed(3, up, 0.0, 0.0, "stance")];
            let What::Clip(flying) = parts.clips[shot].frames[0][0].what else { panic!("the shot shows a clip") };
            parts.clips[flying].class = Some("hero_fla.Flying_40".into());
            // (a member besides its frames, so its class is a script of the project too)
            let rising = sources.iter_mut().find(|s| s.text.contains(&format!("class {} ", clip.rsplit('.').next().unwrap()))).unwrap();
            let end = rising.text.rfind("\t}\n}").unwrap();
            rising.text.insert_str(end, "\n\t\tpublic function risen():Boolean {\n\t\t\treturn currentFrame > 2;\n\t\t}\n");
            sources.push(timeline("hero_fla.Flying_40", "", &[(1, "trace(\"flying\");".into())]));
        })
    }

    /// `hero` with a move between its up specials, so each of them places their one clip itself, the air
    /// one a little off, and the air attack's picture at half its opacity on its third to fifth frames
    fn moves_package() -> Vec<u8> {
        let hero = Fighter::hero().edit(|f| { let i = f.moves.iter().position(|m| m.label == "b_up_air").unwrap(); f.moves.swap(i, i + 1); });
        let (up, air) = (hero.clip_class("b_up"), hero.clip_class("a_air"));
        test_content::fighters_with(&[hero], |parts, _| {
            let at = |parts: &Parts, class: &str| parts.clips.iter().position(|c| c.class.as_deref() == Some(class)).unwrap();
            let (up, air, main) = (at(parts, &up), at(parts, &air), at(parts, "hero_fighter"));
            let second = *parts.clips[main].labels.iter().find(|(_, l)| *l == "b_up_air").unwrap().0;
            parts.clips[main].frames[second] = vec![placed(3, up, 4.0, -2.0, "stance")];
            for f in &mut parts.clips[air].frames[2..5] { f[0].alpha = 0.5; }
        })
    }

    fn moves() -> &'static Imported {
        static ONE: OnceLock<Imported> = OnceLock::new();
        ONE.get_or_init(|| Imported::new("hero", moves_package(), &[]))
    }

    const MAIN: &str = "library/entities/Hero.entity";

    /// what an animation shows on each of its frames: its pictures (their pixels, pose and opacity),
    /// bottom first, its boxes by kind, and its code
    #[derive(Default, Debug)]
    struct Frame { pictures: Vec<(String, [f64; 6])>, boxes: Vec<(String, Vec<f64>)>, code: String }

    /// every animation of the fighter, frame by frame
    fn played(dir: &Path) -> std::collections::BTreeMap<String, Vec<Frame>> {
        let e: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(MAIN)).unwrap()).unwrap();
        let files = pictures_by_guid(dir);
        let entities = [(MAIN.to_string(), e.clone())];
        let images = ssf2_converter::image_map::keep(&[], &Default::default(), &entities);
        let boxes = ssf2_converter::box_map::keep(&[], &Default::default(), &entities);
        e["animations"].as_array().unwrap().iter().map(|a| {
            let name = a["name"].as_str().unwrap().to_string();
            let mut frames: Vec<Frame> = (0..crate::native_frames::total_of(&e, a)).map(|_| Frame::default()).collect();
            for l in a["layers"].as_array().unwrap() {
                if let Some(k) = images.layers.iter().find(|k| *l == k.read.layer) {
                    for (i, w) in k.was.iter().enumerate() {
                        let Some((guid, p)) = w else { continue };
                        frames[i].pictures.push((digest_of(&dir.join(&files[guid])), [p[0], p[1], p[2], p[3], p[4], k.alpha[i]]));
                    }
                }
                if let Some(k) = boxes.iter().find(|k| *l == k.read.layer) {
                    for (i, w) in k.was.iter().enumerate() { if let Some(b) = w { frames[i].boxes.push((k.kind.clone(), b.to_vec())); } }
                }
            }
            let mut at = 0;
            for (k, code) in scripts_of(&e, &name) {
                if !code.is_empty() { frames[at].code = code; }
                at += e["keyframes"][k]["length"].as_u64().unwrap() as usize;
            }
            for f in &mut frames { f.boxes.sort_by(|a, b| a.partial_cmp(b).unwrap()); }
            (name, frames)
        }).collect()
    }

    /// the package an edited project makes plays, imported again, as the project does
    fn plays_as(mine: &Mine, built: &Ssf2Package) {
        let again = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("again");
        let (want, got) = (played(&mine.dir), played(&again.dir));
        assert_eq!(want.keys().collect::<Vec<_>>(), got.keys().collect::<Vec<_>>());
        for (anim, want) in &want {
            let got = &got[anim];
            assert_eq!(want.len(), got.len(), "{anim}'s frames");
            for (i, (w, g)) in want.iter().zip(got).enumerate() {
                let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.06);
                let pictures = w.pictures.len() == g.pictures.len() && w.pictures.iter().zip(&g.pictures).all(|(a, b)| a.0 == b.0 && near(&a.1[..5], &b.1[..5]) && (a.1[5] - b.1[5]).abs() < 0.02);
                let boxes = w.boxes.len() == g.boxes.len() && w.boxes.iter().zip(&g.boxes).all(|(a, b)| a.0 == b.0 && near(&a.1, &b.1));
                assert!(pictures && boxes && w.code == g.code, "{anim} frame {}:\n{w:?}\n{g:?}", i + 1);
            }
        }
    }

    /// an animation's layers of a kind, in its order
    fn layers_on(e: &Value, anim: &str, kind: &str) -> Vec<String> {
        let a = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap();
        a["layers"].as_array().unwrap().iter().filter(|id| e["layers"].as_array().unwrap().iter().any(|l| l["$id"] == **id && l["type"] == kind)).map(|id| id.as_str().unwrap().to_string()).collect()
    }

    fn by_id<'a>(e: &'a mut Value, list: &str, id: &Value) -> &'a mut Value { e[list].as_array_mut().unwrap().iter_mut().find(|x| x["$id"] == *id).unwrap() }

    /// a picture or box layer with a keyframe and a symbol of its own on each frame, and those symbols' ids
    fn apart(e: &mut Value, layer: &str) -> Vec<Value> {
        let entities = [(String::new(), e.clone())];
        let images = ssf2_converter::image_map::keep(&[], &Default::default(), &entities).layers;
        let boxes = ssf2_converter::box_map::keep(&[], &Default::default(), &entities);
        let shown: Vec<Option<Value>> = match images.iter().find(|k| k.read.layer == layer) {
            Some(k) => k.was.iter().zip(&k.alpha).map(|(w, a)| w.as_ref().map(|(g, p)| json!({ "type": "IMAGE", "imageAsset": g, "x": p[0], "y": p[1], "scaleX": p[2], "scaleY": p[3], "rotation": p[4], "pivotX": 0, "pivotY": 0, "alpha": a }))).collect(),
            None => boxes.iter().find(|k| k.read.layer == layer).unwrap().was.iter()
                .map(|w| w.map(|b| json!({ "type": "COLLISION_BOX", "x": b[0], "y": b[1], "scaleX": b[2], "scaleY": b[3], "rotation": b[4], "pivotX": b[5], "pivotY": b[6], "alpha": null, "color": null }))).collect(),
        };
        let id = |i: usize| json!(format!("{layer}-{i}"));
        by_id(e, "layers", &json!(layer))["keyframes"] = (0..shown.len()).map(id).collect();
        let kind = by_id(e, "layers", &json!(layer))["type"].clone();
        for (i, s) in shown.into_iter().enumerate() {
            e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": id(i), "type": kind, "length": 1, "symbol": s.as_ref().map(|_| id(i)), "tweened": false, "tweenType": "LINEAR", "pluginMetadata": {} }));
            if let Some(mut s) = s { s["$id"] = id(i); e["symbols"].as_array_mut().unwrap().push(s); }
        }
        by_id(e, "layers", &json!(layer))["keyframes"].as_array().unwrap().clone()
    }

    /// a label placing the clip of a label before it shows that clip, where it places it
    #[test]
    fn a_clip_two_labels_place_is_on_both_animations() {
        let mine = moves().copy("two");
        let all = played(&mine.dir);
        let (up, air) = (&all["b_up"], &all["b_up_air"]);
        assert_eq!((up.len(), air.len()), (8, 8));
        for (u, a) in up.iter().zip(air) {
            let off = |x: &[f64], by: [f64; 2]| -> Vec<f64> { x.iter().enumerate().map(|(i, v)| v + by.get(i).unwrap_or(&0.0)).collect() };
            assert_eq!(u.pictures.iter().map(|p| (p.0.clone(), off(&p.1, [4.0, -2.0]))).collect::<Vec<_>>(), a.pictures.iter().map(|p| (p.0.clone(), p.1.to_vec())).collect::<Vec<_>>());
            assert_eq!(u.boxes.iter().map(|b| (b.0.clone(), off(&b.1, [4.0, -2.0]))).collect::<Vec<_>>(), a.boxes);
            assert_eq!(u.code, a.code);
        }
        assert!(std::fs::read(&for_ssf2(&mine.project).unwrap().path).unwrap() == moves().package);
    }

    /// an animation's labels are its clip's own
    #[test]
    fn an_animation_has_the_labels_of_its_clip() {
        let e = hero().copy("labels in").json(MAIN);
        let labels = |anim: &str| -> Vec<Vec<(u64, String)>> { layers_on(&e, anim, "LABEL").iter().map(|l| by_id(&mut e.clone(), "layers", &json!(l))["keyframes"].as_array().unwrap().iter().map(|k| {
            let k = by_id(&mut e.clone(), "keyframes", k).clone();
            (k["length"].as_u64().unwrap(), k["name"].as_str().unwrap().to_string())
        }).collect()).collect() };
        assert_eq!(labels("a_forwardsmash"), [[(3, "charging".to_string()), (6, "attack".to_string())]]);
        assert_eq!(labels("crouch"), [[(2, String::new())]]);
    }

    /// the labels inside a class's clip, by their frames (from 0)
    fn labels_in(built: &Ssf2Package, class: &str) -> Vec<(usize, String)> {
        use ssf2_converter::swf::Tag;
        let buf = ssf2_converter::swf::decompress_swf(&swf_of(&std::fs::read(&built.path).unwrap())[..]).unwrap();
        let swf = ssf2_converter::swf::parse_swf(&buf).unwrap();
        let id = swf.tags.iter().find_map(|t| match t { Tag::SymbolClass(l) => l.iter().find(|l| l.class_name.to_string_lossy(ssf2_converter::swf::UTF_8) == class).map(|l| l.id), _ => None }).unwrap();
        let (mut frame, mut out) = (0, vec![]);
        for t in swf.tags.iter().find_map(|t| match t { Tag::DefineSprite(s) if s.id == id => Some(&s.tags), _ => None }).unwrap() {
            match t { Tag::ShowFrame => frame += 1, Tag::FrameLabel(l) => out.push((frame, l.label.to_string_lossy(ssf2_converter::swf::UTF_8))), _ => {} }
        }
        out
    }

    /// a label given another name, moved or put on goes on the clip its animation shows, and an animation left alone that shows
    /// the same frame of that clip is said
    #[test]
    fn an_animations_edited_labels_go_on_its_clip() {
        let mine = hero().copy("labels out");
        let mut e = mine.json(MAIN);
        let of = |e: &mut Value, anim: &str| { let l = layers_on(e, anim, "LABEL").remove(0); by_id(e, "layers", &json!(l))["keyframes"].clone() };
        let kfs = of(&mut e, "a_forwardsmash");
        let first = by_id(&mut e, "keyframes", &kfs[0]);
        (first["name"], first["length"]) = (json!("ready"), json!(5));
        by_id(&mut e, "keyframes", &kfs[1])["length"] = json!(4);
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert_eq!(labels_in(&built, "hero_fla.A_forwardsmash_17"), [(0, "ready".to_string()), (5, "attack".into())]);
        // one placement both labels show
        let kfs = of(&mut e, "b_up");
        by_id(&mut e, "keyframes", &kfs[0])["name"] = json!("rise");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert_eq!(built.media_not, [crate::native_marks::beside(&format!("{MAIN} b_up_air"), &["b_up"])]);
        assert_eq!(labels_in(&built, "hero_fla.B_up_20"), [(0, "rise".to_string())]);
        let kfs = of(&mut e, "b_up_air");
        by_id(&mut e, "keyframes", &kfs[0])["name"] = json!("lift");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.media_not.len() == 1 && built.media_not[0].contains("its label lift is not written") && labels_in(&built, "hero_fla.B_up_20").len() == 1, "{:?}", built.media_not);
    }

    /// a project imported before its labels, points and animations' frames were kept: untouched it goes out as it came, and what
    /// is edited on it is written, with no import of the user's again
    #[test]
    fn a_project_imported_before_marks_were_kept_exports_its_edits() {
        let grabs = Fighter::hero().edit(|f| { let g = f.of("grab"); *g = g.clone().boxed("touchBox", [14.0, -36.0, 30.0, -20.0], 2, 3); });
        let made = Imported::new("hero", grabs.package(), &[]);
        // (as an older Peptide left it: each animation's own name for its first label, and no point among its boxes)
        let older = |name: &str| {
            let mine = made.copy(name);
            std::fs::remove_file(mine.dir.join("source/marks.json")).unwrap();
            let kept: Vec<Value> = serde_json::from_value(mine.json("source/boxes.json")).unwrap();
            assert!(kept.iter().any(|k| k["kind"] == ssf2_converter::box_map::HOLD));
            mine.put("source/boxes.json", serde_json::to_string(&kept.iter().filter(|k| k["kind"] != ssf2_converter::box_map::HOLD).collect::<Vec<_>>()).unwrap());
            let mut stats = mine.json("conversion_stats.json");
            stats.as_object_mut().unwrap().remove("clip_frames");
            mine.put("conversion_stats.json", stats.to_string());
            let mut e = mine.json(MAIN);
            let l = layers_on(&e, "grab", "LABEL").remove(0);
            let k = by_id(&mut e, "layers", &json!(l))["keyframes"][0].clone();
            by_id(&mut e, "keyframes", &k)["name"] = json!("grab");
            (mine, e)
        };
        let as_is = made.copy("as it came");
        let was = std::fs::read(&for_ssf2(&as_is.project).unwrap().path).unwrap();
        let (mine, e) = older("older");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty() && std::fs::read(&built.path).unwrap() == was, "{:?}", built.not_written());
        assert!(crate::native_marks::kept(&mine.dir) && mine.json("conversion_stats.json")["clip_frames"].is_object());
        // edited before it was exported, and after
        let edit = |e: &mut Value| {
            let l = layers_on(e, "a_forwardsmash", "LABEL").remove(0);
            let k = by_id(e, "layers", &json!(l))["keyframes"][1].clone();
            by_id(e, "keyframes", &k)["name"] = json!("swing");
            for s in points_on(e, "grab") { s["x"] = json!(num_of(s, "x") + 9.0); }
        };
        let (early, mut e) = older("edited early");
        edit(&mut e);
        early.put(MAIN, e.to_string());
        let mut late = mine.json(MAIN);
        edit(&mut late);
        mine.put(MAIN, late.to_string());
        for mine in [&early, &mine] {
            let built = for_ssf2(&mine.project).unwrap();
            assert!(built.not_written().is_empty(), "{:?}", built.not_written());
            assert!(labels_in(&built, "hero_fla.A_forwardsmash_17").iter().any(|l| l.1 == "swing"));
            let again = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("older again");
            let (mut want, mut got) = (as_is.json(MAIN), again.json(MAIN));
            let xs = |e: &mut Value| points_on(e, "grab").iter().map(|s| num_of(s, "x")).collect::<Vec<_>>();
            assert!(xs(&mut want).iter().zip(xs(&mut got)).all(|(a, b)| (a + 9.0 - b).abs() < 0.06));
        }
        // a point and a label taken out before then
        let (cut, mut e) = older("cut early");
        let point = layers_on(&e, "grab", "POINT").remove(0);
        let label = layers_on(&e, "a_forwardsmash", "LABEL").remove(0);
        for a in e["animations"].as_array_mut().unwrap() { a["layers"].as_array_mut().unwrap().retain(|l| *l != point.as_str()); }
        let keys = by_id(&mut e, "layers", &json!(label))["keyframes"].clone();
        let gone = by_id(&mut e, "keyframes", &keys[1])["name"].as_str().unwrap().to_string();
        by_id(&mut e, "keyframes", &keys[1])["name"] = json!("");
        cut.put(MAIN, e.to_string());
        let built = for_ssf2(&cut.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert!(!labels_in(&built, "hero_fla.A_forwardsmash_17").iter().any(|l| l.1 == gone));
        let mut got = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("cut again").json(MAIN);
        assert!(points_on(&mut got, "grab").is_empty());
    }

    fn num_of(s: &Value, key: &str) -> f64 { s[key].as_f64().unwrap_or(0.0) }

    /// the symbols of the points an animation has
    fn points_on<'a>(e: &'a mut Value, anim: &str) -> Vec<&'a mut Value> {
        let layers = layers_on(e, anim, "POINT");
        let keys: Vec<Value> = layers.iter().flat_map(|l| by_id(e, "layers", &json!(l))["keyframes"].as_array().unwrap().clone()).collect();
        let ids: Vec<Value> = keys.iter().map(|k| by_id(e, "keyframes", k)["symbol"].clone()).filter(Value::is_string).collect();
        e["symbols"].as_array_mut().unwrap().iter_mut().filter(|s| ids.contains(&s["$id"])).collect()
    }

    /// a point moved, taken out and put on: a grab's hold point is the package's own grab hold box, and any other a custom box
    #[test]
    fn points_are_boxes_in_the_package() {
        let grabs = Fighter::hero().edit(|f| { let g = f.of("grab"); *g = g.clone().boxed("touchBox", [14.0, -36.0, 30.0, -20.0], 2, 3); });
        let mine = Imported::new("hero", grabs.package(), &[]).copy("points");
        assert!(for_ssf2(&mine.project).unwrap().not_written().is_empty());
        let was = mine.json(MAIN);
        let point = layers_on(&was, "grab", "POINT").remove(0);
        // (the project the package makes: the points of an animation, and the middles of its custom boxes)
        let after = |e: &Value| {
            let built = mine.with(&[(MAIN, e.to_string())]).1;
            assert!(built.not_written().is_empty(), "{:?}", built.not_written());
            Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("points again").json(MAIN)
        };
        let mut e = was.clone();
        for s in points_on(&mut e, "grab") { (s["x"], s["y"]) = (json!(31.0), json!(-12.5)); }
        let mut got = after(&e);
        assert!(points_on(&mut got, "grab").iter().all(|s| (num_of(s, "x") - 31.0).abs() < 0.06 && (num_of(s, "y") + 12.5).abs() < 0.06));
        let mut e = was.clone();
        for s in points_on(&mut e, "grab") { s["rotation"] = json!(45); }
        assert!(mine.with(&[(MAIN, e.to_string())]).1.not_written().iter().any(|n| n.contains("its rotation is not written")));
        let mut e = was.clone();
        for a in e["animations"].as_array_mut().unwrap() { a["layers"].as_array_mut().unwrap().retain(|l| *l != point.as_str()); }
        let mut got = after(&e);
        assert!(points_on(&mut got, "grab").is_empty(), "{:?}", points_on(&mut got, "grab"));
        // (one of each on another animation, which has another name now, the custom one turned, and each a second time)
        let mut e = was.clone();
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "a").unwrap()["name"] = json!("poke");
        for (id, kind, x) in [("hold", "GRAB_HOLD_POINT", 8.0), ("muzzle", "ENTRANCE_POINT", -20.0), ("muzzle2", "ENTRANCE_POINT", -20.0)] {
            e["layers"].as_array_mut().unwrap().push(json!({ "$id": id, "name": id, "type": "POINT", "keyframes": [format!("{id}-k")], "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "pointType": kind } } }));
            e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("{id}-k"), "type": "POINT", "length": 2, "symbol": format!("{id}-s") }));
            e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("{id}-s"), "type": "POINT", "x": x, "y": -30, "rotation": if kind == "ENTRANCE_POINT" { 180 } else { 0 } }));
            e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "poke").unwrap()["layers"].as_array_mut().unwrap().push(json!(id));
        }
        let mut got = after(&e);
        let holds: Vec<(f64, f64)> = points_on(&mut got, "poke").iter().map(|s| (num_of(s, "x"), num_of(s, "y"))).collect();
        assert!(!holds.is_empty() && holds.iter().all(|(x, y)| (x - 8.0).abs() < 0.06 && (y + 30.0).abs() < 0.06), "{holds:?}");
        let named: Vec<&str> = got["layers"].as_array().unwrap().iter().filter_map(|x| x["name"].as_str()).filter(|n| n.starts_with("customboxb")).collect();
        assert_eq!(named.len(), 2, "{named:?}");
        let custom = layers_on(&got, "poke", "COLLISION_BOX").into_iter().find(|l| got["layers"].as_array().unwrap().iter().any(|x| x["$id"] == l.as_str() && x["name"] == "customboxb0")).expect("a custom box");
        let k = by_id(&mut got, "layers", &json!(custom))["keyframes"][0].clone();
        let s = by_id(&mut got, "keyframes", &k)["symbol"].clone();
        let s = by_id(&mut got, "symbols", &s);
        assert!((num_of(s, "x") + num_of(s, "scaleX") / 2.0 + 20.0).abs() < 0.06 && (num_of(s, "y") + num_of(s, "scaleY") / 2.0 + 30.0).abs() < 0.06, "{s}");
    }

    /// a box only SSF2 has is read as what it is, in a project imported before that was kept too, and one put in is in the
    /// package under its own name
    #[test]
    fn a_box_only_ssf2_has_is_that_box_in_the_package() {
        use std::collections::{BTreeMap, BTreeSet};
        use ssf2_converter::{box_map::own_kind, sprite_parser::{own_box_type, OWN_BOXES}};
        let boxed = Fighter::hero().edit(|f| { let g = f.of("grab"); for (i, (_, name)) in OWN_BOXES.iter().enumerate() { let x = i as f64 * 6.0; *g = g.clone().boxed(name, [x, -40.0, x + 10.0, -20.0], 1, 3); } });
        let mine = Imported::new("hero", boxed.package(), &[]).copy("own boxes");
        let kinds = |e: &Value, anim: &str| -> BTreeMap<String, String> {
            let on = layers_on(e, anim, "COLLISION_BOX");
            e["layers"].as_array().unwrap().iter().filter(|l| on.iter().any(|i| l["$id"] == i.as_str())).filter_map(|l| Some((own_kind(l)?.to_string(), l["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["collisionBoxType"].as_str()?.to_string()))).collect()
        };
        let all: BTreeMap<String, String> = OWN_BOXES.iter().map(|(k, _)| (k.to_string(), own_box_type(k).unwrap().to_string())).collect();
        let was = mine.json(MAIN);
        assert_eq!(kinds(&was, "grab"), all);
        // (as the editor reads a project that doesn't say)
        let mut bare = was.clone();
        for l in bare["layers"].as_array_mut().unwrap() { l["pluginMetadata"].as_object_mut().unwrap().remove(ssf2_converter::image_map::META); }
        std::fs::write(mine.dir.join(MAIN), bare.to_string()).unwrap();
        let stem = Path::new(MAIN).file_stem().unwrap().to_str().unwrap();
        let read = || -> BTreeSet<String> {
            let v: Value = serde_json::from_str(&crate::trail_view::anim_json(&mine.project, &format!("{stem}::grab"), &Default::default()).unwrap()).unwrap();
            let mut out = BTreeSet::new();
            fn seek(v: &Value, out: &mut BTreeSet<String>) { match v { Value::Object(m) => { if let Some(k) = m.get("keyframes").and(m.get("kind")).and_then(Value::as_str) { out.insert(k.into()); } m.values().for_each(|x| seek(x, out)) } Value::Array(a) => a.iter().for_each(|x| seek(x, out)), _ => () } }
            seek(&v, &mut out);
            out
        };
        assert!(all.keys().all(|k| read().contains(k)), "{:?}", read());
        std::fs::write(mine.dir.join(MAIN), was.to_string()).unwrap();
        // one of each put on another animation, and one of no kind
        let mut e = was.clone();
        let mut put = |id: &str, meta: Value, x: usize| {
            e["layers"].as_array_mut().unwrap().push(json!({ "$id": id, "name": id, "type": "COLLISION_BOX", "keyframes": [format!("{id}-k")], "pluginMetadata": meta }));
            e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("{id}-k"), "type": "COLLISION_BOX", "length": 2, "symbol": format!("{id}-s") }));
            e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("{id}-s"), "type": "COLLISION_BOX", "x": x, "y": -30, "scaleX": 10, "scaleY": 10, "pivotX": 5, "pivotY": if id == "ITEM_BOX" { 10 } else { 5 }, "rotation": 0 }));
            e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "a").unwrap()["layers"].as_array_mut().unwrap().push(json!(id));
        };
        for (i, (kind, fm)) in all.iter().enumerate() { put(kind, json!({ "com.fraymakers.FraymakersMetadata": { "collisionBoxType": fm, "index": 0 }, (ssf2_converter::image_map::META): { "box": kind } }), i * 12); }
        let built = mine.with(&[(MAIN, e.to_string())]).1;
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let mut got = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("own boxes again").json(MAIN);
        assert_eq!((kinds(&got, "a"), kinds(&got, "grab")), (all.clone(), all.clone()));
        for (i, kind) in all.keys().enumerate().filter(|(_, k)| *k != "ITEM_BOX") {
            let id = got["layers"].as_array().unwrap().iter().find(|l| own_kind(l) == Some(kind) && layers_on(&got, "a", "COLLISION_BOX").iter().any(|i| l["$id"] == i.as_str())).unwrap()["$id"].clone();
            let k = by_id(&mut got, "layers", &id)["keyframes"].as_array().unwrap().clone();
            let s = k.iter().map(|k| by_id(&mut got, "keyframes", k)["symbol"].clone()).find(|s| s.is_string()).unwrap();
            let s = by_id(&mut got, "symbols", &s);
            assert!((num_of(s, "x") - i as f64 * 12.0).abs() < 0.06 && (num_of(s, "y") + 30.0).abs() < 0.06 && (num_of(s, "scaleX") - 10.0).abs() < 0.06, "{kind}: {s}");
        }
        let mut e = was.clone();
        let mut l = e["layers"].as_array().unwrap().iter().find(|l| own_kind(l) == Some("ITEM_BOX")).unwrap().clone();
        l["$id"] = json!("plain"); l["name"] = json!("none0"); l["pluginMetadata"].as_object_mut().unwrap().remove(ssf2_converter::image_map::META);
        l["keyframes"] = json!(["plain-k"]);
        e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": "plain-k", "type": "COLLISION_BOX", "length": 2, "symbol": "plain-s" }));
        e["symbols"].as_array_mut().unwrap().push(json!({ "$id": "plain-s", "type": "COLLISION_BOX", "x": 3, "y": -9, "scaleX": 10, "scaleY": 10, "pivotX": 5, "pivotY": 5, "rotation": 0 }));
        e["layers"].as_array_mut().unwrap().push(l);
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "grab").unwrap()["layers"].as_array_mut().unwrap().push(json!("plain"));
        assert!(matches!(&mine.with(&[(MAIN, e.to_string())]).1.not_written()[..], [one] if one.contains("a box with no kind")));
    }

    /// in a project imported before its layers said which box only SSF2 has they are, an animation copied keeps them, and a new
    /// box takes no name of one its import made no layer of
    #[test]
    fn an_older_project_keeps_the_boxes_only_ssf2_has() {
        use std::collections::BTreeSet;
        use ssf2_converter::box_map::own_kind;
        let boxed = Fighter::hero().edit(|f| { let g = f.of("grab"); for (i, name) in ["itemBox", "hatBox", "pLockBox", "shieldProjectileBox", "homing"].into_iter().enumerate() { let x = i as f64 * 6.0; *g = g.clone().boxed(name, [x, -40.0, x + 10.0, -20.0], 1, 3); } });
        let mine = Imported::new("hero", boxed.package(), &[]).copy("older own boxes");
        // (as it was imported then: no layer says its box, a homing box has none, and no record)
        let mut e = mine.json(MAIN);
        let homing: Vec<Value> = e["layers"].as_array().unwrap().iter().filter(|l| own_kind(l) == Some("HOMING_BOX")).map(|l| l["$id"].clone()).collect();
        assert_eq!(homing.len(), 1);
        for a in e["animations"].as_array_mut().unwrap() { a["layers"].as_array_mut().unwrap().retain(|l| !homing.contains(l)); }
        e["layers"].as_array_mut().unwrap().retain(|l| !homing.contains(&l["$id"]));
        for l in e["layers"].as_array_mut().unwrap() { if own_kind(l).is_some() { l["pluginMetadata"].as_object_mut().unwrap().remove(ssf2_converter::image_map::META); } }
        std::fs::write(mine.dir.join(MAIN), serde_json::to_string_pretty(&e).unwrap()).unwrap();
        let at = mine.dir.join("source").join(super::BOXES);
        let mut kept: Value = serde_json::from_str(&std::fs::read_to_string(&at).unwrap()).unwrap();
        kept.as_array_mut().unwrap().retain(|k| k["read"]["name"] != "homing");
        std::fs::write(&at, kept.to_string()).unwrap();
        let stem = Path::new(MAIN).file_stem().unwrap().to_str().unwrap();
        let copy = |to: &str| crate::trail_view::library_op(&mine.project, &json!({ "op": "animation", "entity": stem, "do": "duplicate", "name": "grab", "to": to })).unwrap();
        // (one copied then says nothing either)
        copy("grab3");
        let mut e = mine.json(MAIN);
        for l in e["layers"].as_array_mut().unwrap() { if own_kind(l).is_some() { l["pluginMetadata"].as_object_mut().unwrap().remove(ssf2_converter::image_map::META); } }
        let item = e["layers"].as_array().unwrap().iter().find(|l| l["name"] == "itembox0" && layers_on(&e, "grab3", "COLLISION_BOX").iter().any(|i| l["$id"] == i.as_str())).unwrap()["$id"].clone();
        std::fs::write(mine.dir.join(MAIN), serde_json::to_string_pretty(&e).unwrap()).unwrap();
        copy("grab2");
        // (one copied now says it)
        let e = mine.json(MAIN);
        let on = layers_on(&e, "grab2", "COLLISION_BOX");
        assert_eq!(e["layers"].as_array().unwrap().iter().filter(|l| own_kind(l).is_some() && on.iter().any(|i| l["$id"] == i.as_str())).count(), 4);
        let (_, _, text) = crate::trail_view::prepare_entity(&mine.project, stem, &[&json!({ "list": "layers", "id": item, "set": { "name": "sword" } })]).unwrap();
        std::fs::write(mine.dir.join(MAIN), text).unwrap();
        let mut e = mine.json(MAIN);
        assert!(e["layers"].as_array().unwrap().iter().any(|l| l["$id"] == item && l["name"] == "sword" && own_kind(l) == Some("ITEM_BOX")));
        e["layers"].as_array_mut().unwrap().push(json!({ "$id": "h", "name": "homingbox0", "type": "COLLISION_BOX", "keyframes": ["h-k"], "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "collisionBoxType": "NONE", "index": 0 }, (ssf2_converter::image_map::META): { "box": "HOMING_BOX" } } }));
        e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": "h-k", "type": "COLLISION_BOX", "length": 2, "symbol": "h-s" }));
        e["symbols"].as_array_mut().unwrap().push(json!({ "$id": "h-s", "type": "COLLISION_BOX", "x": 0, "y": -30, "scaleX": 10, "scaleY": 10, "pivotX": 5, "pivotY": 5, "rotation": 0 }));
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "grab").unwrap()["layers"].as_array_mut().unwrap().push(json!("h"));
        std::fs::write(mine.dir.join(MAIN), serde_json::to_string_pretty(&e).unwrap()).unwrap();
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let package = std::fs::read(&built.path).unwrap();
        let mine = Imported::new("hero", package, &[]).copy("older own boxes again");
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(mine.dir.join("source").join(super::BOXES)).unwrap()).unwrap();
        let homing: BTreeSet<&str> = kept.as_array().unwrap().iter().filter_map(|k| k["read"]["name"].as_str()).filter(|n| n.starts_with("homing")).collect();
        assert_eq!(homing, BTreeSet::from(["homing", "homing2"]));
        let got = mine.json(MAIN);
        let on = |anim: &str| -> Vec<String> {
            let ids = layers_on(&got, anim, "COLLISION_BOX");
            let mut k: Vec<String> = got["layers"].as_array().unwrap().iter().filter(|l| ids.iter().any(|i| l["$id"] == i.as_str())).filter_map(|l| own_kind(l).map(str::to_string)).collect();
            k.sort();
            k
        };
        assert_eq!(on("grab"), ["HAT_BOX", "HOMING_BOX", "HOMING_BOX", "ITEM_BOX", "PLOCK_BOX", "SHIELD_PROJECTILE_BOX"]);
        for anim in ["grab2", "grab3"] { assert_eq!(on(anim), ["HAT_BOX", "ITEM_BOX", "PLOCK_BOX", "SHIELD_PROJECTILE_BOX"], "{anim}"); }
    }

    /// code put on an animation whose clip has none is said
    #[test]
    fn code_with_no_clip_to_go_on_is_said() {
        let mine = hero().copy("no class");
        // the clip its shot shows is linked to no class
        let coded: std::collections::BTreeSet<String> = frame_scripts(&mine.dir).iter().map(|s| s.entity.to_string_lossy().into_owned()).collect();
        let (path, mut shot) = entities_of(&mine.dir).unwrap().into_iter().find(|(p, _)| !coded.contains(p)).expect("an entity whose clip has no code");
        let layer = json!({ "$id": "code", "name": "Scripts", "type": "FRAME_SCRIPT", "keyframes": ["code"], "language": "" });
        shot["layers"].as_array_mut().unwrap().push(layer);
        shot["keyframes"].as_array_mut().unwrap().push(json!({ "$id": "code", "type": "FRAME_SCRIPT", "length": 1, "code": "trace(1);" }));
        shot["animations"][0]["layers"].as_array_mut().unwrap().push(json!("code"));
        let said = mine.with(&[(path.as_str(), shot.to_string())]).1.media_not;
        assert!(matches!(&said[..], [one] if one.contains("its frame scripts are not written")), "{said:?}");
    }

    /// a script the package takes no code from, and content its manifest no longer has, are said
    #[test]
    fn scripts_and_content_left_out_are_said() {
        let mine = hero().copy("left out");
        let class = "package {\n\tpublic class Extra {\n\t}\n}\n";
        let (_, built) = mine.with(&[("library/entities/Extra.as", class.into()), ("library/scripts/Extra.hx", class.into())]);
        assert!(matches!(&built.media_not[..], [a, b] if a.starts_with("library/entities/Extra.as: not in the package") && b.starts_with("library/scripts/Extra.hx: not in the package")), "{:?}", built.media_not);
        let mut m = mine.json("library/manifest.json");
        let shot = m["content"].as_array_mut().unwrap().iter_mut().find(|c| c["type"] == "projectile").unwrap();
        let was = shot["id"].as_str().unwrap().to_string();
        shot["id"] = json!("another");
        let (_, built) = mine.with(&[("library/manifest.json", m.to_string())]);
        assert!(built.media_not.iter().any(|n| n.starts_with(&format!("{was}: the manifest has no content of this id"))), "{:?}", built.media_not);
    }

    /// a trail on a renamed animation and one on a new one are drawn on the labels the package has for them, one on no
    /// animation is said, and so are all of them where Fraymakers' project is made
    #[test]
    fn trails_follow_the_animations_the_package_is_given() {
        let mine = moves().copy("trails");
        crate::plugins::trail_into_library(&mine.dir).unwrap();
        let list = crate::trail_view::trail_scripts(&mine.dir.join("library")).2.unwrap().0;
        assert!(for_ssf2(&mine.project).unwrap().not_written().is_empty(), "an empty list");
        std::fs::write(&list, "self.exports.trails = [\n\t{ move: \"swoop\", frontBox: CollisionBoxType.CUSTOMB },\n\t{ move: \"dash\", frontBox: CollisionBoxType.CUSTOMB },\n\t{ move: \"nowhere\", frontBox: CollisionBoxType.CUSTOMB }\n];\n").unwrap();
        let mut e = mine.json(MAIN);
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "a_air").unwrap()["name"] = json!("swoop");
        again(&mut e, "a_down", "dash");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(matches!(&built.media_not[..], [one] if one.starts_with("nowhere: its trail is not drawn")), "{:?}", built.media_not);
        assert!(built.plugins[0].starts_with("trail: 2 moves"), "{:?}", built.plugins);
        let table: String = classes_in(&std::fs::read(&built.path).unwrap())["peptide.trail.TrailData"].chars().filter(|c| !c.is_whitespace() && *c != '"').collect();
        assert!(table.contains("swoop:[swoop,0,") && table.contains("dash:[dash,0,-1]"), "{table}");
        // its Fraymakers project has the trail kit, the list and a texture of the project's own, each move by its name there
        let png = { let mut out = std::io::Cursor::new(Vec::new()); image::RgbaImage::from_pixel(64, 16, image::Rgba([90, 200, 40, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap(); out.into_inner() };
        let at = mine.dir.join(crate::trail_textures::FOLDER).join("wave.png");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, &png).unwrap();
        // (and one painted over the kit's own)
        std::fs::write(at.with_file_name("trail_fire.png"), &png).unwrap();
        std::fs::write(&list, "self.exports.trailDefaults = { length: 1.2 };\nself.exports.trails = [\n\t{ move: \"a_forwardsmash\", frontBox: CollisionBoxType.CUSTOMB, texture: \"wave\" },\n\t{ \"move\": \"a_down\", frontBox: CollisionBoxType.CUSTOMB, frames: [2, 3] },\n\t{ move: \"nowhere\", frontBox: CollisionBoxType.CUSTOMB }\n];\n").unwrap();
        let (made, said) = for_fraymakers(&mine.project).unwrap();
        assert_eq!(said.iter().filter(|s| s.contains("trail")).count(), 1, "{said:?}");
        let made = made.parent().unwrap();
        let code = crate::trail_view::trail_scripts(&made.join("library")).2.unwrap().1;
        assert_eq!(crate::trail_view::object_after(&code, "exports.trailDefaults").as_deref(), Some("{ length: 1.2 }"));
        let lines = crate::trail_view::list_after(&code, "exports.trails").unwrap();
        assert!(lines.iter().any(|l| l.contains("\"strong_forward_attack\"") && l.contains("texture: \"wave\"")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("strong_down") && l.contains("frames: [")) && !lines.iter().any(|l| l.contains("nowhere") || l.contains("a_down")), "{lines:?}");
        assert!(std::fs::read(made.join(crate::trail_textures::FOLDER).join("trail_fire.png")).unwrap() == png);
        assert!(made.join("library/entities/wave.entity").is_file() && code.contains("getContent(\"trail\")"));
    }

    /// a picture's opacity on one frame, over a tween, on a picture the package fades and on a new layer
    #[test]
    fn an_edited_opacity_is_in_the_package() {
        let mine = moves().copy("opacity");
        let mut e = mine.json(MAIN);
        // (the package's own fade came in, and untouched it goes out as it came)
        assert_eq!(played(&mine.dir)["a_air"].iter().map(|f| f.pictures[0].1[5]).collect::<Vec<_>>(), [1.0, 1.0, 0.5, 0.5, 0.5, 1.0, 1.0, 1.0]);
        assert!(std::fs::read(&for_ssf2(&mine.project).unwrap().path).unwrap() == moves().package);
        let air = layers_on(&e, "a_air", "IMAGE").remove(0);
        let ids = apart(&mut e, &air);
        for (i, a) in [(0, 0.7), (3, 0.25), (4, 1.0), (7, 0.1)] { by_id(&mut e, "symbols", &ids[i])["alpha"] = json!(a); }
        let tilt = layers_on(&e, "a_forward_tilt", "IMAGE").remove(0);
        let ids = apart(&mut e, &tilt);
        by_id(&mut e, "symbols", &ids[6])["alpha"] = json!(0.2);
        by_id(&mut e, "layers", &json!(tilt))["keyframes"] = json!([ids[0], ids[6]]);
        let first = by_id(&mut e, "keyframes", &ids[0]);
        (first["length"], first["tweened"]) = (json!(6), json!(true));
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        plays_as(&mine, &built);
        // a layer of its own: the crouch's picture again, beside itself (an import draws the two as one, so
        // what the clip places is read)
        let own = layers_on(&e, "crouch", "IMAGE").remove(0);
        let ids = apart(&mut e, &own);
        let mut new = by_id(&mut e, "layers", &json!(own)).clone();
        (new["$id"], new["name"], new["keyframes"]) = (json!("new"), json!("Shade"), json!(["new-0", "new-1"]));
        for (i, id) in ids.iter().enumerate() {
            let (mut k, mut s) = (by_id(&mut e, "keyframes", id).clone(), by_id(&mut e, "symbols", id).clone());
            (k["$id"], k["symbol"], s["$id"], s["x"], s["alpha"]) = (json!(format!("new-{i}")), json!(format!("new-{i}")), json!(format!("new-{i}")), json!(30 + i), json!([0.6, 1.0][i]));
            e["keyframes"].as_array_mut().unwrap().push(k);
            e["symbols"].as_array_mut().unwrap().push(s);
        }
        e["layers"].as_array_mut().unwrap().push(new);
        let crouch = e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "crouch").unwrap();
        crouch["layers"].as_array_mut().unwrap().push(json!("new"));
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let swf = ssf2_converter::swf::decompress_swf(&swf_of(&std::fs::read(&built.path).unwrap())[..]).unwrap();
        let crouch = clip_of(&ssf2_converter::swf::parse_swf(&swf).unwrap(), "hero_fla.Crouch_9");
        assert_eq!(crouch.iter().map(|f| f.iter().filter(|p| p.name.is_none()).map(|p| (p.matrix.tx, (p.alpha * 10.0).round() / 10.0)).collect::<Vec<_>>()).collect::<Vec<_>>(), [[(-10.0, 1.0), (30.0, 0.6)], [(-9.0, 1.0), (31.0, 1.0)]]);
    }

    /// an animation's keyframes on every layer, `frames` longer from its first frame, or (less than none) cut short at its end
    fn stretch(e: &mut Value, anim: &str, frames: i64) {
        let layers = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap()["layers"].clone();
        for l in layers.as_array().unwrap() {
            let mut kfs = by_id(e, "layers", l)["keyframes"].as_array().unwrap().clone();
            let mut left = frames;
            while left != 0 {
                let k = by_id(e, "keyframes", if left > 0 { &kfs[0] } else { kfs.last().unwrap() });
                let n = k["length"].as_i64().unwrap() + left;
                if n > 0 { k["length"] = json!(n); left = 0; } else { kfs.pop(); left = n; }
            }
            by_id(e, "layers", l)["keyframes"] = json!(kfs);
        }
    }

    /// the frames a class's constructor gives code (0-based)
    fn frames_with_code(built: &Ssf2Package, class: &str) -> Vec<u32> {
        crate::native_frames::frame_list(&crate::native_frames::class_texts(&swf_of(&std::fs::read(&built.path).unwrap())).unwrap()[class]).into_keys().collect()
    }

    fn clip_in(built: &Ssf2Package, class: &str) -> (u16, usize) {
        use ssf2_converter::swf::Tag;
        let buf = ssf2_converter::swf::decompress_swf(&swf_of(&std::fs::read(&built.path).unwrap())[..]).unwrap();
        let swf = ssf2_converter::swf::parse_swf(&buf).unwrap();
        let id = swf.tags.iter().find_map(|t| match t { Tag::SymbolClass(l) => l.iter().find(|l| l.class_name.to_string_lossy(ssf2_converter::swf::UTF_8) == class).map(|l| l.id), _ => None }).unwrap();
        let count = swf.tags.iter().find_map(|t| match t { Tag::DefineSprite(s) if s.id == id => Some(s.num_frames), _ => None }).unwrap();
        (count, clip_of(&swf, class).len())
    }

    /// an animation made longer: its clip has the frames it was given, with what each layer shows there
    #[test]
    fn an_animation_made_longer_makes_its_clip_longer() {
        let mine = moves().copy("longer");
        let mut e = mine.json(MAIN);
        stretch(&mut e, "a_down", 2);
        // on the new last frames: the picture moved then gone, a box moved then gone, one put on
        let image = layers_on(&e, "a_down", "IMAGE").remove(0);
        let ids = apart(&mut e, &image);
        by_id(&mut e, "symbols", &ids[7])["x"] = json!(55);
        by_id(&mut e, "symbols", &ids[7])["alpha"] = json!(0.4);
        by_id(&mut e, "keyframes", &ids[6])["symbol"] = Value::Null;
        let boxes = layers_on(&e, "a_down", "COLLISION_BOX");
        let hurt = boxes.iter().find(|l| by_id(&mut e, "layers", &json!(l))["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["collisionBoxType"] == "HURT_BOX").unwrap().clone();
        let ids = apart(&mut e, &hurt);
        by_id(&mut e, "symbols", &ids[7])["y"] = json!(-70);
        by_id(&mut e, "keyframes", &ids[8])["symbol"] = Value::Null;
        let hit = boxes.iter().find(|l| **l != hurt).unwrap().clone();
        let ids = apart(&mut e, &hit);
        let at = ids.iter().position(|k| by_id(&mut e, "keyframes", k)["symbol"].is_string()).unwrap();
        by_id(&mut e, "keyframes", &ids[8])["symbol"] = ids[at].clone();
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert_eq!((clip_in(&built, "hero_fla.A_down_16"), frames_with_code(&built, "hero_fla.A_down_16").last().copied()), ((9, 9), Some(8)));
        plays_as(&mine, &built);
        // held longer and nothing else: the clip's last frame, held
        let mine = moves().copy("held");
        let mut e = mine.json(MAIN);
        stretch(&mut e, "crouch", 3);
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty() && clip_in(&built, "hero_fla.Crouch_9") == (5, 5), "{:?}", built.not_written());
        plays_as(&mine, &built);
    }

    /// a clip a label shows that its import could not read there: its length changes for the other animation alone
    #[test]
    fn a_clip_a_label_shows_at_another_size_keeps_its_length_there() {
        for (own, name) in [(true, "own"), (false, "held")] {
            let hero = Fighter::hero().edit(|f| if own { let i = f.moves.iter().position(|m| m.label == "b_up_air").unwrap(); f.moves.swap(i, i + 1); });
            let up = hero.clip_class("b_up");
            let package = test_content::fighters_with(&[hero], |parts, _| {
                let (main, up) = (main_clip(parts), parts.clips.iter().position(|c| c.class.as_deref() == Some(&up)).unwrap());
                let second = *parts.clips[main].labels.iter().find(|(_, l)| *l == "b_up_air").unwrap().0;
                parts.clips[main].frames[second] = vec![Place { matrix: [2.0, 0.0, 0.0, 2.0, 0.0, 0.0], ..placed(3, up, 0.0, 0.0, "stance") }];
            });
            let mine = Imported::new("hero", package.clone(), &[]).copy(name);
            let built = for_ssf2(&mine.project).unwrap();
            assert!(built.not_written().is_empty() && std::fs::read(&built.path).unwrap() == package, "{name}: {:?}", built.not_written());
            let mut e = mine.json(MAIN);
            stretch(&mut e, "b_up", 2);
            mine.put(MAIN, e.to_string());
            let built = for_ssf2(&mine.project).unwrap();
            assert_eq!(clip_in(&built, "hero_fla.B_up_20").0, 8, "{name}");
            // (placed for itself, it keeps the clip and the longer one has a copy; one placement for both keeps its length)
            if own { assert!(built.not_written().is_empty() && clip_in(&built, "hero_fla.B_up_20_2").0 == 10, "{:?}", built.not_written()); }
            else { assert!(built.not_written().iter().any(|n| n.contains("its clip keeps its 8: ") && n.contains("b_up_air")), "{:?}", built.not_written()); }
        }
    }

    /// an animation made shorter: its clip ends there, where nothing else shows the frames taken off
    #[test]
    fn an_animation_made_shorter_ends_its_clip() {
        let mine = moves().copy("shorter");
        let mut e = mine.json(MAIN);
        stretch(&mut e, "a_down", -2);
        // (its end code on the frame that is now the last)
        let scripts = layers_on(&e, "a_down", "FRAME_SCRIPT").remove(0);
        let kfs = by_id(&mut e, "layers", &json!(scripts))["keyframes"].clone();
        let last = by_id(&mut e, "keyframes", kfs.as_array().unwrap().last().unwrap());
        let mut end = last.clone();
        last["length"] = json!(last["length"].as_u64().unwrap() - 1);
        (end["$id"], end["length"], end["code"]) = (json!("end"), json!(1), json!("self.endAttack();"));
        e["keyframes"].as_array_mut().unwrap().push(end);
        by_id(&mut e, "layers", &json!(scripts))["keyframes"].as_array_mut().unwrap().push(json!("end"));
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert_eq!((clip_in(&built, "hero_fla.A_down_16"), frames_with_code(&built, "hero_fla.A_down_16").last().copied()), ((5, 5), Some(4)));
        plays_as(&mine, &built);
        // the end cut off with its code: said, as the clip then plays round
        let mine = moves().copy("cut");
        let mut e = mine.json(MAIN);
        stretch(&mut e, "a_down", -2);
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert_eq!((built.not_written().len(), clip_in(&built, "hero_fla.A_down_16").0), (1, 5), "{:?}", built.not_written());
        assert!(built.not_written()[0].contains("ends on a frame with no code"), "{:?}", built.not_written());
        // two animations showing one clip: it ends where the longer does
        for (up, air, clip) in [(-3, 0, 8), (-3, -2, 6), (-2, -2, 6), (1, 0, 8), (1, 1, 9)] {
            let mine = hero().copy(&format!("both{up}{air}"));
            let mut e = mine.json(MAIN);
            stretch(&mut e, "b_up", up);
            stretch(&mut e, "b_up_air", air);
            mine.put(MAIN, e.to_string());
            let built = for_ssf2(&mine.project).unwrap();
            let said = built.not_written().iter().any(|n| n.contains(" b_up: "));
            assert_eq!((clip_in(&built, "hero_fla.B_up_20").0, said), (clip, up != air), "{:?}", built.not_written());
        }
        // a label on a frame cut off
        let mine = moves().copy("label");
        let mut e = mine.json(MAIN);
        let frames = played(&mine.dir)["a_forwardsmash"].len() as i64;
        stretch(&mut e, "a_forwardsmash", 2 - frames);
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().iter().any(|n| n.contains("its label attack is on a frame taken off")), "{:?}", built.not_written());
    }

    /// an animation's picture and one box moved on its third frame
    fn change(e: &mut Value, anim: &str, by: f64) {
        for kind in ["IMAGE", "COLLISION_BOX"] {
            let layer = layers_on(e, anim, kind).remove(0);
            let ids = apart(e, &layer);
            let s = by_id(e, "symbols", &ids[2]);
            s["x"] = json!(s["x"].as_f64().unwrap() + by);
        }
    }

    /// code put on an animation's second frame
    fn recode(e: &mut Value, anim: &str, code: &str) {
        let layer = layers_on(e, anim, "FRAME_SCRIPT").remove(0);
        let kfs: Vec<Value> = by_id(e, "layers", &json!(layer))["keyframes"].as_array().unwrap().clone();
        let mut at: Vec<(String, u64)> = Vec::new();
        for k in &kfs { let k = by_id(e, "keyframes", k); at.push((k["code"].as_str().unwrap_or_default().into(), k["length"].as_u64().unwrap())); }
        let all: Vec<String> = at.into_iter().flat_map(|(c, n)| (0..n).map(move |i| if i == 0 { c.clone() } else { String::new() })).enumerate().map(|(i, c)| if i == 1 { code.to_string() } else { c }).collect();
        for (i, c) in all.iter().enumerate() {
            let mut k = by_id(e, "keyframes", &kfs[0]).clone();
            (k["$id"], k["length"], k["code"]) = (json!(format!("{anim}-code-{i}")), json!(1), json!(c));
            e["keyframes"].as_array_mut().unwrap().push(k);
        }
        by_id(e, "layers", &json!(layer))["keyframes"] = (0..all.len()).map(|i| json!(format!("{anim}-code-{i}"))).collect();
    }

    /// a layer again on its animation, on top and `by` to the side
    fn beside(e: &mut Value, anim: &str, layer: &str, by: f64) {
        let ids = apart(e, layer);
        let new = format!("{layer}-new");
        let mut l = by_id(e, "layers", &json!(layer)).clone();
        (l["$id"], l["name"], l["keyframes"]) = (json!(new), json!("Beside"), (0..ids.len()).map(|i| json!(format!("{new}-{i}"))).collect());
        e["layers"].as_array_mut().unwrap().push(l);
        for (i, id) in ids.iter().enumerate() {
            let mut k = by_id(e, "keyframes", id).clone();
            k["$id"] = json!(format!("{new}-{i}"));
            if k["symbol"].is_string() {
                let mut s = by_id(e, "symbols", id).clone();
                (s["$id"], s["x"], k["symbol"]) = (k["$id"].clone(), json!(s["x"].as_f64().unwrap() + by), k["$id"].clone());
                e["symbols"].as_array_mut().unwrap().push(s);
            }
            e["keyframes"].as_array_mut().unwrap().push(k);
        }
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == anim).unwrap()["layers"].as_array_mut().unwrap().push(json!(new));
    }

    /// how many clips and classes a package has
    fn counts(package: &[u8]) -> (usize, usize) {
        let buf = ssf2_converter::swf::decompress_swf(&swf_of(package)[..]).unwrap();
        let clips = ssf2_converter::swf::parse_swf(&buf).unwrap().tags.iter().filter(|t| matches!(t, ssf2_converter::swf::Tag::DefineSprite(_))).count();
        (clips, classes_in(package).len())
    }

    /// two animations whose labels place one clip each for itself, changed differently: the second has a
    /// copy of the clip and of its class
    #[test]
    fn animations_placing_one_clip_each_are_edited_apart() {
        let (clips, classes) = counts(&moves().package);
        type Edit = fn(&mut Value);
        let cases: [(&str, (usize, usize), Edit); 7] = [
            ("all", (1, 1), |e| { change(e, "b_up", 5.0); recode(e, "b_up", "self.endAttack();"); change(e, "b_up_air", -7.0); recode(e, "b_up_air", "self.setXSpeed(3);"); }),
            ("look", (1, 1), |e| { change(e, "b_up", 5.0); change(e, "b_up_air", -7.0); }),
            ("longer", (1, 1), |e| stretch(e, "b_up", 2)),
            ("shorter", (1, 1), |e| stretch(e, "b_up_air", -1)),
            // (alike, the off-set placement and all: one clip still)
            ("alike", (0, 0), |e| for a in ["b_up", "b_up_air"] { change(e, a, 5.0); recode(e, a, "self.endAttack();"); }),
            // (a new layer on both, alike)
            ("both new", (0, 0), |e| for a in ["b_up", "b_up_air"] { let l = layers_on(e, a, "COLLISION_BOX").remove(0); beside(e, a, &l, 9.0); }),
            ("both longer", (0, 0), |e| for a in ["b_up", "b_up_air"] { stretch(e, a, 1); }),
        ];
        for (name, more, edit) in cases {
            let mine = moves().copy(name);
            let mut e = mine.json(MAIN);
            edit(&mut e);
            mine.put(MAIN, e.to_string());
            let built = for_ssf2(&mine.project).unwrap();
            assert!(built.not_written().iter().all(|n| name == "shorter" && n.contains("ends on a frame with no code")), "{name}: {:?}", built.not_written());
            assert_eq!(counts(&std::fs::read(&built.path).unwrap()), (clips + more.0, classes + more.1), "{name}");
            plays_as(&mine, &built);
        }
        // a new picture on both, alike: placed once (an import draws two pictures as one, so the clip is read)
        let mine = moves().copy("both pictures");
        let mut e = mine.json(MAIN);
        for a in ["b_up", "b_up_air"] { let l = layers_on(&e, a, "IMAGE").remove(0); beside(&mut e, a, &l, 30.0); }
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let swf = ssf2_converter::swf::decompress_swf(&swf_of(&std::fs::read(&built.path).unwrap())[..]).unwrap();
        let clip = clip_of(&ssf2_converter::swf::parse_swf(&swf).unwrap(), "hero_fla.B_up_20");
        assert!(clip.iter().all(|f| f.iter().filter(|p| p.name.is_none()).count() == 2), "{clip:?}");
        // only one of them edited: their one clip has the edit
        let mine = moves().copy("one");
        let mut e = mine.json(MAIN);
        change(&mut e, "b_up", 5.0);
        recode(&mut e, "b_up", "self.endAttack();");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert_eq!(counts(&std::fs::read(&built.path).unwrap()), (clips, classes));
        assert_eq!(built.media_not, [crate::native_marks::beside(&format!("{MAIN} b_up_air"), &["b_up"])]);
        // one placement both labels show: the first's edits are in the package, the second's said
        let mine = hero().copy("held apart");
        let mut e = mine.json(MAIN);
        change(&mut e, "b_up", 5.0);
        recode(&mut e, "b_up", "self.endAttack();");
        change(&mut e, "b_up_air", -7.0);
        recode(&mut e, "b_up_air", "self.setXSpeed(3);");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert_eq!(counts(&std::fs::read(&built.path).unwrap()), counts(&hero().package));
        assert_eq!(built.not_written().len(), 3, "{:?}", built.not_written());
        let again = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("held again");
        let (want, got) = (played(&mine.dir), played(&again.dir));
        for anim in ["b_up", "b_up_air"] {
            assert_eq!(got[anim][1].code, want["b_up"][1].code);
            assert!((got[anim][2].pictures[0].1[0] - want["b_up"][2].pictures[0].1[0]).abs() < 0.06);
        }
    }

    /// an animation again under a new name, with layers, keyframes and symbols of its own
    fn again(e: &mut Value, anim: &str, name: &str) {
        let mut a = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap().clone();
        let new = |id: &Value| json!(format!("{name}-{}", id.as_str().unwrap()));
        for l in a["layers"].as_array_mut().unwrap() {
            let mut layer = by_id(e, "layers", l).clone();
            for k in layer["keyframes"].as_array_mut().unwrap() {
                let mut key = by_id(e, "keyframes", k).clone();
                if key["symbol"].is_string() {
                    let mut s = by_id(e, "symbols", &key["symbol"].clone()).clone();
                    s["$id"] = new(k);
                    key["symbol"] = s["$id"].clone();
                    e["symbols"].as_array_mut().unwrap().push(s);
                }
                key["$id"] = new(k);
                e["keyframes"].as_array_mut().unwrap().push(key);
                *k = new(k);
            }
            layer["$id"] = new(l);
            e["layers"].as_array_mut().unwrap().push(layer);
            *l = new(l);
        }
        (a["$id"], a["name"]) = (json!(format!("{name}-anim")), json!(name));
        e["animations"].as_array_mut().unwrap().push(a);
    }

    /// the animations of the fighter's entity, in its order
    fn anims(dir: &Path) -> Vec<String> {
        let e: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(MAIN)).unwrap()).unwrap();
        e["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect()
    }

    /// an animation added to a fighter: a label at the end of its timeline, with a clip and a class of its own
    #[test]
    fn a_new_animation_is_a_label_with_a_clip_of_its_own() {
        let mine = moves().copy("new");
        let before = anims(&mine.dir);
        let mut e = mine.json(MAIN);
        // four frames of the down attack, its picture moving, fading and gone for one, its boxes and a script
        again(&mut e, "a_down", "spin");
        stretch(&mut e, "spin", -3);
        let ids = { let l = layers_on(&e, "spin", "IMAGE").remove(0); apart(&mut e, &l) };
        for (i, (x, a)) in [(0, (3.0, 1.0)), (1, (8.0, 0.5)), (3, (-6.0, 0.25))] { let s = by_id(&mut e, "symbols", &ids[i]); (s["x"], s["alpha"]) = (json!(x), json!(a)); }
        by_id(&mut e, "keyframes", &ids[2])["symbol"] = Value::Null;
        // (and another picture on its second)
        let other = { let l = layers_on(&e, "crouch", "IMAGE").remove(0); let k = by_id(&mut e, "layers", &json!(l))["keyframes"][0].clone(); let s = by_id(&mut e, "keyframes", &k)["symbol"].clone(); by_id(&mut e, "symbols", &s)["imageAsset"].clone() };
        by_id(&mut e, "symbols", &ids[1])["imageAsset"] = other;
        recode(&mut e, "spin", "self.setXSpeed(4);\nif (self.isOnFloor()) {\n\tself.endAttack();\n}");
        // and another beside it, its clip with labels its code goes to
        again(&mut e, "a_forwardsmash", "smash 2");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert!(built.media.iter().any(|m| m.contains("spin: a label and a clip of its own, 4 frame(s)")), "{:?}", built.media);
        let (was, now) = (counts(&moves().package), counts(&std::fs::read(&built.path).unwrap()));
        assert_eq!(now, (was.0 + 2, was.1 + 2));
        let second = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("new again");
        assert_eq!(anims(&second.dir), [before, vec!["spin".into(), "smash 2".into()]].concat());
        plays_as(&mine, &built);
        let labels = |class: &str| {
            let buf = ssf2_converter::swf::decompress_swf(&swf_of(&std::fs::read(&built.path).unwrap())[..]).unwrap();
            let swf = ssf2_converter::swf::parse_swf(&buf).unwrap();
            let id = swf.tags.iter().find_map(|t| match t { ssf2_converter::swf::Tag::SymbolClass(l) => l.iter().find(|l| l.class_name.to_string_lossy(ssf2_converter::swf::UTF_8) == class).map(|l| l.id), _ => None }).unwrap();
            let clip = swf.tags.iter().find_map(|t| match t { ssf2_converter::swf::Tag::DefineSprite(s) if s.id == id => Some(&s.tags), _ => None }).unwrap();
            let (mut at, mut out) = (0, vec![]);
            for t in clip { match t { ssf2_converter::swf::Tag::ShowFrame => at += 1, ssf2_converter::swf::Tag::FrameLabel(l) => out.push((at, l.label.to_string_lossy(ssf2_converter::swf::UTF_8))), _ => {} } }
            out
        };
        assert!(!labels("hero_fla.Smash_2_1").is_empty());
        assert_eq!(labels("hero_fla.Smash_2_1"), labels(&Fighter::hero().clip_class("a_forwardsmash")));
        // (and it goes on from there: the project the package makes publishes it as it is)
        assert!(std::fs::read(&for_ssf2(&second.project).unwrap().path).unwrap() == std::fs::read(&built.path).unwrap());
        // where one label's frame runs more than the others, a new one runs what most do
        let package = test_content::fighters_with(&[Fighter::hero()], |_, sources| {
            let s = sources.iter_mut().find(|s| s.text.contains("this.xframe = \"crouch\";")).unwrap();
            s.text = s.text.replace("this.xframe = \"crouch\";", "this.xframe = \"crouch\";\nthis.alpha = 1;");
        });
        let mine = Imported::new("hero", package, &[]).copy("odd label");
        let mut e = mine.json(MAIN);
        again(&mut e, "crouch", "spin");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let main = texts(&built).remove("hero_fighter").unwrap();
        let frame = main.split("function ").find(|m| m.contains("\"spin\"")).unwrap_or_else(|| panic!("{main}"));
        assert!(!frame.contains("alpha"), "{frame}");
        assert!(built.labels.iter().chain(&built.media).any(|w| w.contains("most of the other labels' frames")), "{:?} {:?}", built.labels, built.media);
        // one whose name is taken is not put in
        let mine = moves().copy("refused");
        let mut e = mine.json(MAIN);
        again(&mut e, "crouch", "b_up");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().len() == 1 && built.not_written()[0].contains("whose name another label has"), "{:?}", built.not_written());
        assert_eq!(counts(&std::fs::read(&built.path).unwrap()), counts(&moves().package));
    }

    /// an animation of another entity copied to the fighter is in its package, as a new one is, and one of the
    /// fighter's copied to an effect. not one the package has no clip of
    #[test]
    fn an_animation_copied_to_the_fighter_is_in_its_package() {
        let mine = moves().copy("across");
        assert_eq!(fighter_entity(&mine.dir).as_deref(), Some(MAIN));
        let others: Vec<(String, Value)> = entities_of(&mine.dir).unwrap().into_iter().filter(|(p, _)| p != MAIN).collect();
        let (path, name) = others.iter().find_map(|(p, e)| e["animations"].as_array()?.iter().filter_map(|a| a["name"].as_str()).find(|n| !layers_on(e, n, "IMAGE").is_empty()).map(|n| (p.clone(), n.to_string()))).unwrap();
        let key = |p: &str| Path::new(p).file_stem().unwrap().to_string_lossy().to_string();
        let op = |entity: &str, names: Value, more: Value| { let mut o = json!({ "op": "animations", "entity": key(entity), "names": names }); for (k, v) in more.as_object().unwrap() { o[k] = v.clone(); } crate::trail_view::library_op(&mine.project, &o) };
        for (from, more) in [(path.as_str(), json!({ "into": key(MAIN), "move": true })), (path.as_str(), json!({ "make": "library/entities/Apart.entity" }))] {
            let said = op(from, json!([name]), more.clone()).unwrap_err();
            assert!(said.contains("animationsAnywhere"), "{more}: {said}");
        }
        let before = anims(&mine.dir);
        op(&path, json!([name]), json!({ "into": key(MAIN) })).unwrap();
        let came = anims(&mine.dir).last().unwrap().clone();
        op(MAIN, json!(["crouch"]), json!({ "into": key(&path) })).unwrap();
        let built = for_ssf2(&mine.project).unwrap();
        // (the move's own code asks for its fighter, which an effect's class does not have)
        assert!(built.not_written().len() == 1 && built.not_written()[0].contains("crouch: its code uses self, which"), "{:?}", built.not_written());
        let again = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("across again");
        assert_eq!(anims(&again.dir), [before, vec![came.clone()]].concat());
        assert!(!layers_on(&again.json(MAIN), &came, "IMAGE").is_empty());
        // (an import reads an effect's pictures only, as it has no boxes)
        let mut was = seen(&mine.dir, &path, "crouch");
        was.iter_mut().for_each(|f| f.retain(|p| !p.0.ends_with("_BOX")));
        assert_eq!(seen(&again.dir, &path, "crouch")[..was.len()], was[..]);
        // one the package has no clip of (a menu, or another package's) takes none, and one made there is said once
        let mine = moves().copy("no clip");
        let kept = mine.dir.join("source").join(TIMELINES);
        let mut clips: Value = serde_json::from_str(&std::fs::read_to_string(&kept).unwrap()).unwrap();
        clips.as_object_mut().unwrap().remove(&path).unwrap();
        std::fs::write(&kept, clips.to_string()).unwrap();
        let said = crate::trail_view::library_op(&mine.project, &json!({ "op": "animations", "entity": key(MAIN), "names": ["crouch"], "into": key(&path) })).unwrap_err();
        assert!(said.contains("has no clip of"), "{said}");
        another(&mine, &path, &name, "extra", 5.0, "");
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().len() == 1 && built.not_written()[0].contains("extra: a new animation, not put in the package: the package has no clip"), "{:?}", built.not_written());
        assert!(std::fs::read(&built.path).unwrap() == moves().package);
    }

    /// a project whose scripts keep only the numbers of its fighter's attacks: a move copied or renamed there has its
    /// attack in the package, as the one it was made from with the numbers its scripts have
    #[test]
    fn a_move_copied_in_a_project_of_numbers_has_its_attack() {
        let root = Scratch::new("numbers");
        let package = hero_package(Fighter::hero());
        let mut opts = ConvertOptions::new(test_content::write(&root.0.join("from"), "hero", &package));
        opts.output = root.0.join("made");
        let dir = import_into(opts, true, false).unwrap().project_dir;
        let project = project_file(&dir).unwrap();
        let f = fighter_stats(&dir).unwrap();
        assert!(!f.whole);
        let (attacks, hits) = (dir.join(f.attacks.unwrap()), dir.join(f.hitboxes.unwrap()));
        assert_eq!(std::fs::read(for_ssf2(&project).unwrap().path).unwrap(), package);
        let op = |what: &str, name: &str, to: &str| crate::trail_view::library_op(&project, &json!({ "op": "animation", "entity": "Hero", "do": what, "name": name, "to": to })).unwrap();
        op("duplicate", "a_down", "spin");
        op("rename", "a_air", "twirl");
        op("duplicate", "a_forwardsmash", "slam");
        op("new", "pose", "");
        let text = |p: &Path| std::fs::read_to_string(p).unwrap();
        assert!(["spin", "twirl", "slam"].iter().all(|n| text(&attacks).contains(&format!("{n}: ")) && text(&hits).contains(&format!("{n}: "))) && !text(&hits).contains("a_air: ") && !text(&attacks).contains("pose"), "{}\n{}", text(&attacks), text(&hits));
        // (the copy hits harder than the one it was made from, and its second box is gone)
        let said = text(&hits);
        let at = said.find("spin: ").unwrap();
        let end = at + said[at..].find("\n\t}").unwrap();
        let spin: String = said[at..end].replace("damage: 6", "damage: 21").lines().filter(|l| !l.contains("hitbox1")).collect::<Vec<_>>().join("\n");
        std::fs::write(&hits, format!("{}{}{}", &said[..at], spin.trim_end_matches(','), &said[end..])).unwrap();
        let built = for_ssf2(&project).unwrap();
        // (a new animation of nothing is not an attack, and nothing else is left out)
        assert!(built.not_written().iter().all(|l| l.contains("pose")), "{:?}", built.not_written());
        assert!(built.media.iter().any(|l| l.contains("hero spin: its attack data")), "{:?}", built.media);
        let again = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("numbers again");
        let g = fighter_stats(&again.dir).unwrap();
        let read = |p: &Option<String>| as3c::literal::value(&again.text(p.as_ref().unwrap())).unwrap();
        let (attacks, hits) = (read(&g.attacks), read(&g.hitboxes));
        let num = |v: &ssf2_converter::model::declare::Value, at: &[&str]| at.iter().try_fold(v, |v, k| v.get(k)).cloned();
        use ssf2_converter::model::declare::Value as Said;
        assert_eq!((num(&hits, &["spin", "hitbox0", "damage"]), num(&hits, &["spin", "hitbox0", "effect_id"]), num(&hits, &["spin", "hitbox1"])), (Some(Said::Num(21.0)), Some(Said::Str("effect_hit1".into())), None));
        assert_eq!((num(&hits, &["a_down", "hitbox0", "damage"]), num(&attacks, &["slam", "chargetime_max"])), (Some(Said::Num(6.0)), Some(Said::Num(30.0))));
        assert_eq!((num(&hits, &["twirl", "hitbox0", "damage"]), num(&hits, &["a_air"]), num(&attacks, &["pose"])), (Some(Said::Num(10.0)), None, None));
    }

    /// moves of a project of numbers that change names with each other, or take one read as another's is, keep all of
    /// their attacks, and the package's other fighter has none of it
    #[test]
    fn a_renamed_move_takes_its_whole_attack_along() {
        use ssf2_converter::model::declare::Value as Said;
        let (mut hero, mut rival) = (Fighter::hero(), Fighter::rival());
        for (damage, name) in [(3, "a"), (6, "a_down"), (9, "a_down"), (10, "a_air")] {
            let at = hero.attacks.find(&format!("damage: {damage},")).unwrap();
            let on = at + hero.attacks[at..].find("effect_hit1").unwrap();
            hero.attacks.replace_range(on..on + "effect_hit1".len(), &format!("effect_{name}"));
        }
        rival.attacks = hero.attacks.clone();
        let root = Scratch::new("renamed numbers");
        let mut opts = ConvertOptions::new(test_content::write(&root.0.join("from"), "both", &test_content::fighters(&[hero, rival])));
        opts.output = root.0.join("made");
        let dir = import_into(opts, true, false).unwrap().project_dir;
        let project = project_file(&dir).unwrap();
        let f = fighter_stats(&dir).unwrap();
        assert_eq!((f.whole, f.fighter.as_str(), f.entity.as_str()), (false, "rival", RIVAL));
        for (what, name, to) in [("rename", "a_down", "tmp"), ("rename", "a_air", "a_down"), ("rename", "tmp", "a_air"), ("rename", "a", "a_tilt"), ("duplicate", "a_down", "spin")] {
            crate::trail_view::library_op(&project, &json!({ "op": "animation", "entity": "Rival", "do": what, "name": name, "to": to })).unwrap();
        }
        let built = for_ssf2(&project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert!(!built.media.iter().any(|l| l.contains("hero ")), "{:?}", built.media);
        let texts = crate::native_frames::class_texts(&swf_of(&std::fs::read(&built.path).unwrap())).unwrap();
        let list = |fighter: &str| -> Said {
            let (_, method, said) = bundle_in(texts.iter().map(|(c, t)| (c.clone(), t.clone())), fighter).unwrap();
            let v = said.iter().find(|s| s.method == method && s.var.is_none()).unwrap().value.get("aData").unwrap().clone();
            match v { Said::Class(var) => said.iter().rfind(|s| s.var.as_deref() == Some(var.as_str())).unwrap().value.clone(), v => v }
        };
        let hit = |l: &Said, name: &str, b: &str| -> Option<(String, f64)> {
            let b = l.get(name)?.get("attackBoxes")?.get(b)?;
            Some((match b.get("effect_id")? { Said::Str(s) => s.clone(), _ => return None }, match b.get("damage")? { Said::Num(n) => *n, _ => return None }))
        };
        let (hero, rival) = (list("hero"), list("rival"));
        let is = |e: &str, d: f64| Some((e.to_string(), d));
        assert_eq!([hit(&rival, "a_down", "attackBox"), hit(&rival, "a_down", "attackBox2")], [is("effect_a_air", 10.0), None]);
        assert_eq!([hit(&rival, "a_air", "attackBox"), hit(&rival, "a_air", "attackBox2")], [is("effect_a_down", 6.0), is("effect_a_down", 9.0)]);
        assert_eq!([hit(&rival, "a_tilt", "attackBox"), hit(&rival, "a", "attackBox")], [is("effect_a", 3.0), None]);
        assert_eq!(hit(&rival, "spin", "attackBox"), is("effect_a_air", 10.0));
        assert!(hero.get("spin").is_none() && hero.get("a_tilt").is_none() && hit(&hero, "a_down", "attackBox") == is("effect_a_down", 6.0));
        // (one read by the name another's is keeps its own numbers)
        let two = declared_of(&dir).unwrap();
        assert_eq!(two["rival"].attacks["jab1"].source, "a_tilt");
        crate::trail_view::library_op(&project, &json!({ "op": "animation", "entity": "Rival", "do": "duplicate", "name": "a_tilt", "to": "a" })).unwrap();
        let two = declared_of(&dir).unwrap();
        assert_eq!((two["rival"].attacks["jab1"].source.as_str(), two["rival"].attacks["a"].source.as_str()), ("a_tilt", "a"));
    }

    /// a new animation of `like`'s on the entity at `path`, its first picture `by` to the right, with `code` on it
    fn another(mine: &Mine, path: &str, like: &str, name: &str, by: f64, code: &str) {
        let mut e = mine.json(path);
        again(&mut e, like, name);
        let l = layers_on(&e, name, "IMAGE").remove(0);
        let k = by_id(&mut e, "layers", &json!(l))["keyframes"][0].clone();
        let sym = by_id(&mut e, "keyframes", &k)["symbol"].clone();
        let x = by_id(&mut e, "symbols", &sym)["x"].as_f64().unwrap();
        by_id(&mut e, "symbols", &sym)["x"] = json!(x + by);
        if !code.is_empty() {
            if layers_on(&e, name, "FRAME_SCRIPT").is_empty() {
                // (an effect has no script layer of its own)
                let anim = e["animations"].as_array().unwrap().iter().position(|a| a["name"] == name).unwrap();
                let long = crate::native_frames::total_of(&e, &e["animations"][anim]);
                let (l, k) = (format!("{name}-code"), format!("{name}-code-key"));
                e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": k, "type": "FRAME_SCRIPT", "length": long, "code": "", "pluginMetadata": {} }));
                e["layers"].as_array_mut().unwrap().push(json!({ "$id": l, "name": "Scripts", "type": "FRAME_SCRIPT", "hidden": false, "locked": false, "keyframes": [k], "language": "", "pluginMetadata": {} }));
                e["animations"][anim]["layers"].as_array_mut().unwrap().push(json!(l));
            }
            recode(&mut e, name, code);
        }
        mine.put(path, e.to_string());
    }

    /// what an animation of the entity at `path` shows, frame by frame: each picture and where it is, and its boxes
    fn seen(dir: &Path, path: &str, anim: &str) -> Vec<Vec<(String, [i64; 2])>> {
        let e: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(path)).unwrap()).unwrap();
        let entities = [(path.to_string(), e.clone())];
        let files = pictures_by_guid(dir);
        let a = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap_or_else(|| panic!("{path} has no {anim}: {:?}", e["animations"].as_array().unwrap().iter().map(|a| &a["name"]).collect::<Vec<_>>()));
        let on = |l: &String| a["layers"].as_array().unwrap().iter().any(|x| x == l);
        let mut out = vec![vec![]; crate::native_frames::total_of(&e, a) as usize];
        for k in ssf2_converter::image_map::keep(&[], &Default::default(), &entities).layers.iter().filter(|k| on(&k.read.layer)) {
            for (i, w) in k.was.iter().enumerate() { if let Some((g, p)) = w { out[i].push((digest_of(&dir.join(&files[g])), [(p[0] * 10.0).round() as i64, (p[1] * 10.0).round() as i64])); } }
        }
        for k in ssf2_converter::box_map::keep(&[], &Default::default(), &entities).iter().filter(|k| on(&k.read.layer)) {
            for (i, w) in k.was.iter().enumerate() { if let Some(b) = w { out[i].push((k.kind.clone(), [(b[0] * 10.0).round() as i64, (b[1] * 10.0).round() as i64])); } }
        }
        out.iter_mut().for_each(|f| f.sort());
        out
    }

    const RIVAL: &str = "library/entities/Rival.entity";
    const SHOT: &str = "library/entities/shotProjectile.entity";
    const SPARK: &str = "library/entities/hero_spark.entity";
    const SMOKE: &str = "library/entities/hero_smoke.entity";

    #[test]
    fn a_new_animation_goes_on_any_entity_the_package_has_a_clip_for() {
        let both = test_content::fighters(&[Fighter::hero(), Fighter::rival()]);
        let mine = Imported::new("both", both.clone(), &[]).copy("anywhere");
        // (a project from before the clips were kept reads its package again for them, and only for a new animation)
        std::fs::remove_file(mine.dir.join("source").join(TIMELINES)).unwrap();
        assert_eq!(std::fs::read(for_ssf2(&mine.project).unwrap().path).unwrap(), both);
        assert!(!mine.dir.join("source").join(TIMELINES).exists());
        for (path, like, name, by, code) in [(MAIN, "a_down", "spin", 5.0, ""), (RIVAL, "a_down", "spin", 9.0, ""), (SHOT, "projectileIdle", "burst", 7.0, "self.setXSpeed(3);"),
            (SPARK, "active", "glow", 4.0, "trace(\"glow\");"), (SPARK, "active", "dim", 6.0, ""), (SMOKE, "active", "puff", 8.0, "")] { another(&mine, path, like, name, by, code); }
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert!(mine.dir.join("source").join(TIMELINES).is_file());
        let again = Imported::new("both", std::fs::read(&built.path).unwrap(), &[]).copy("anywhere again");
        // (an effect's own frames stand still for one more before the first of the new ones. what is after a new one's last is empty)
        for (path, was, now) in [(MAIN, "spin", "spin"), (RIVAL, "spin", "spin"), (SHOT, "burst", "projectile_burst"), (SHOT, "projectileIdle", "projectileIdle"), (SPARK, "active", "active"), (SPARK, "glow", "glow"), (SPARK, "dim", "dim"), (SMOKE, "puff", "puff")] {
            let (was, mut got) = (seen(&mine.dir, path, was), seen(&again.dir, path, now));
            assert!(got.len() - was.len() <= 2, "{path} {now}: {} and {}", was.len(), got.len());
            got.truncate(was.len());
            assert_eq!(got, was, "{path} {now}");
        }
        let texts = texts(&built);
        let runs = |class: &str| -> Vec<(u32, String)> { let t = &texts[class]; crate::native_frames::frame_list(t).into_iter().map(|(f, m)| (f, crate::native_frames::method_body(t, &m).unwrap())).collect() };
        let is = |l: &[(u32, &str)]| -> Vec<(u32, String)> { l.iter().map(|(f, c)| (*f, c.to_string())).collect() };
        assert_eq!(runs("hero_spark"), is(&[(3, "gotoAndPlay(1);"), (5, "trace(\"glow\");"), (7, "gotoAndPlay(\"glow\");"), (8, "gotoAndPlay(1);"), (12, "gotoAndPlay(\"dim\");")]));
        assert_eq!(runs("hero_smoke"), is(&[(2, "gotoAndPlay(1);"), (5, "gotoAndPlay(\"puff\");")]));
        // (its one label ran on to nothing. now there is another after it)
        assert_eq!(runs("hero_shot"), is(&[(0, "stop();"), (1, "stop();")]));
        // the project the package makes publishes it as it is
        assert!(std::fs::read(&for_ssf2(&again.project).unwrap().path).unwrap() == std::fs::read(&built.path).unwrap());
    }

    #[test]
    fn a_new_animation_beside_other_edits_of_its_clip() {
        let hero = |change: &dyn Fn(&mut Parts, &mut Vec<as3c::Source>)| Imported::new("hero", test_content::fighters_with(&[Fighter::hero()], |p, s| change(p, s)), &[]);
        // an effect one frame longer, its own code kept, and one with no list of what it was imported with
        let imported = hero(&|_, sources| { let s = sources.iter_mut().find(|s| s.text.contains("class hero_spark ")).unwrap(); *s = timeline("hero_spark", "", &[(2, "stop();".into())]); });
        let mine = imported.copy("longer");
        another(&mine, SPARK, "active", "glow", 4.0, "");
        let mut e = mine.json(SPARK);
        stretch(&mut e, "active", 1);
        mine.put(SPARK, e.to_string());
        std::fs::remove_file(mine.dir.join("source").join(ENTITIES)).unwrap();
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.media.iter().any(|m| m.contains("hero_spark.entity glow: a label at the end of its own clip, 3 frame(s)")), "{:?} {:?}", built.media, built.not_written());
        let again = Imported::new("hero", std::fs::read(&built.path).unwrap(), &[]).copy("longer again");
        for anim in ["active", "glow"] { let was = seen(&mine.dir, SPARK, anim); assert_eq!(seen(&again.dir, SPARK, anim)[..was.len()], was[..], "{anim}"); }
        let text = &texts(&built)["hero_spark"];
        assert!(text.contains("stop();") && text.contains("gotoAndPlay(\"glow\")"), "{text}");
        // an effect made shorter, with a new one whose code jumps by number and by label: what ran on the frames it lost runs
        // no more, the jumps are to the new one's own frames and labels, and what its clip's class has not is said
        let mine = imported.copy("shorter");
        let labelled = |e: &mut Value, anim: &str| {
            let (l, k) = (format!("{anim}-label"), format!("{anim}-label-key"));
            e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": k, "type": "LABEL", "length": 3, "name": "round", "pluginMetadata": {} }));
            e["layers"].as_array_mut().unwrap().push(json!({ "$id": l, "name": "Labels", "type": "LABEL", "hidden": false, "locked": false, "keyframes": [k], "pluginMetadata": {} }));
            e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == anim).unwrap()["layers"].as_array_mut().unwrap().push(json!(l));
        };
        another(&mine, SPARK, "active", "glow", 4.0, "gotoAndPlay(3); other.gotoAndPlay(3); gotoAndPlay(\"round\");");
        another(&mine, SPARK, "active", "dim", 5.0, "this.gotoAndStop(\"round\"); gotoAndPlay(9); xframe = \"dim\";");
        let mut e = mine.json(SPARK);
        labelled(&mut e, "glow");
        labelled(&mut e, "dim");
        stretch(&mut e, "active", -1);
        mine.put(SPARK, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        let text = &texts(&built)["hero_spark"];
        let runs: Vec<(u32, String)> = crate::native_frames::frame_list(text).into_iter().map(|(f, m)| (f, crate::native_frames::method_body(text, &m).unwrap().split_whitespace().collect::<Vec<_>>().join(" "))).collect();
        // (two frames, one still, three of glow and its last, one still, three of dim and its last)
        assert_eq!(runs, [(2, "gotoAndPlay(1);"), (4, "gotoAndPlay(6); other.gotoAndPlay(3); gotoAndPlay(\"round\");"), (6, "gotoAndPlay(\"glow\");"), (7, "gotoAndPlay(1);"),
            (9, "gotoAndStop(\"dim_round\"); gotoAndPlay(17); this.xframe = \"dim\";"), (11, "gotoAndPlay(\"dim\");")].map(|(f, c)| (f, c.to_string())), "{:?}", built.not_written());
        assert!(built.not_written().iter().any(|n| n.contains("dim: its code uses xframe, which the class of its clip has not")), "{:?}", built.not_written());
        assert!(built.not_written().iter().any(|n| n.contains("dim: its code goes to frame 9 by number")) && !built.not_written().iter().any(|n| n.contains("glow: its code goes")), "{:?}", built.not_written());
        assert!(built.media.iter().any(|m| m.contains("its label round is dim_round there")), "{:?}", built.media);
        // a timeline that plays on past its last label
        let imported = hero(&|parts, sources| {
            let root = parts.clips.iter_mut().find(|c| c.class.as_deref() == Some("hero_shot")).unwrap();
            let again = root.frames[0].clone();
            root.frames.push(again);
            let s = sources.iter_mut().find(|s| s.text.contains("class hero_shot ")).unwrap();
            *s = timeline("hero_shot", "", &[(0, "trace(1);".into())]);
        });
        let mine = imported.copy("plays on");
        let shot = entities_of(&mine.dir).unwrap().into_iter().map(|e| e.0).find(|p| p.contains("shot")).unwrap();
        another(&mine, &shot, "projectileIdle", "burst", 7.0, "");
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().iter().any(|n| n.contains("burst: a new animation, not put in the package: its timeline plays on past its last label")), "{:?}", built.not_written());
        assert!(std::fs::read(&built.path).unwrap() == imported.package);
        // one whose name is taken, and one whose clip's code counts its frames
        let imported = hero(&|_, sources| { let s = sources.iter_mut().find(|s| s.text.contains("class hero_spark ")).unwrap(); *s = timeline("hero_spark", "", &[(0, "trace(totalFrames);".into())]); });
        let mine = imported.copy("counted");
        another(&mine, SPARK, "active", "glow", 4.0, "");
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().iter().any(|n| n.contains("goes by how many frames it has")), "{:?}", built.not_written());
    }

    fn main_clip(parts: &Parts) -> usize { parts.clips.iter().position(|c| c.class.as_deref() == Some("hero_fighter")).unwrap() }

    /// the package's classes as source
    fn texts(built: &Ssf2Package) -> std::collections::HashMap<String, String> { crate::native_frames::class_texts(&swf_of(&std::fs::read(&built.path).unwrap())).unwrap() }

    /// a new animation goes by the clip its animations show, whatever else the fighter's timeline has
    #[test]
    fn a_new_animation_goes_by_the_clip_the_others_show() {
        // (a named clip under every label's)
        let under = test_content::fighters_with(&[Fighter::hero()], |parts, _| {
            let main = main_clip(parts);
            for f in &mut parts.clips[main].frames { f.insert(0, placed(1, 0, 0.0, 0.0, "aura")); }
        });
        let mine = Imported::new("hero", under, &[]).copy("under");
        let mut e = mine.json(MAIN);
        again(&mut e, "a_down", "spin");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        plays_as(&mine, &built);
        // the methods a class's constructor calls come with it
        let calls = test_content::fighters_with(&[Fighter::hero()], |_, src| for s in src.iter_mut().filter(|s| s.text.contains("package hero_fla")) {
            s.text = s.text.replacen("super();", "super();\n\t\t\tsetUp();", 1);
            let end = s.text.rfind("\t}\n}").unwrap();
            s.text.insert_str(end, "\n\t\tinternal function setUp():* {\n\t\t\tthis.alpha = 1;\n\t\t}\n");
        });
        let mine = Imported::new("hero", calls, &[]).copy("calls");
        let mut e = mine.json(MAIN);
        again(&mut e, "a_down", "spin");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert!(texts(&built)["hero_fla.Spin_1"].contains("function setUp("));
        // a move copied with the methods, fields and constants only its own clip's class has, though another clip's is the model
        let own = test_content::fighters_with(&[Fighter::hero()], |_, src| for s in src.iter_mut().filter(|s| s.text.contains("class A_down_") && s.text.contains("frame1()")) {
            let end = s.text.rfind("\t}\n}").unwrap();
            s.text.insert_str(end, "\n\t\tinternal function lunge():* {\n\t\t\tthis.reach = FAR;\n\t\t}\n");
            s.text = s.text.replacen("\t\tpublic function ", "\t\tpublic static const FAR:int = 7;\n\t\tpublic var reach:int = 2;\n\n\t\tpublic function ", 1);
            let at = s.text.find("function frame1()").and_then(|i| s.text[i..].find('{').map(|o| i + o + 1)).unwrap();
            s.text.insert_str(at, "\n\t\t\tlunge();");
        });
        let mine = Imported::new("hero", own, &[]).copy("own methods");
        let mut e = mine.json(MAIN);
        again(&mut e, "a_down", "spin");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let made = &texts(&built)["hero_fla.Spin_1"];
        assert!(["lunge();", "function lunge(", "var reach", "FAR"].iter().all(|w| made.contains(w)) && made.contains("const FAR"), "{made}");
        // an imported animation's layers on one that is not it: said, and nothing put in
        let mine = moves().copy("moved");
        let mut e = mine.json(MAIN);
        let a = e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "a_down").unwrap();
        (a["$id"], a["name"]) = (json!("other"), json!("spin"));
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().iter().any(|n| n.contains("spin: a new animation, not put in the package: which has a layer of one taken out")), "{:?}", built.not_written());
        assert_eq!(counts(&std::fs::read(&built.path).unwrap()), counts(&moves().package));
    }

    /// the fighter's own constructor edited beside a new animation: the new label's frame still runs its code
    #[test]
    fn a_new_animations_label_runs_beside_an_edited_constructor() {
        let mine = moves().copy("constructor");
        let mut files = Vec::new();
        files_under(&mine.dir.join("library/scripts"), &mut files);
        let main = files.iter().find(|f| f.extension().is_some_and(|e| e == "as") && std::fs::read_to_string(f).unwrap().contains("class hero_fighter")).unwrap();
        std::fs::write(main, std::fs::read_to_string(main).unwrap().replacen("super();", "super();\n\t\t\tthis.alpha = 1;", 1)).unwrap();
        let mut e = mine.json(MAIN);
        again(&mut e, "a_down", "spin");
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        let text = &texts(&built)["hero_fighter"];
        let (frame, method) = crate::native_frames::frame_list(text).pop_last().unwrap();
        assert_eq!(frame as usize + 1, moves_timeline(&built));
        assert!(text.contains("alpha = 1") && text[crate::native_frames::method_span(text, &method).unwrap().2].contains("\"spin\""), "{text}");
    }

    /// how many frames the fighter's timeline has
    fn moves_timeline(built: &Ssf2Package) -> usize { clip_in(built, "hero_fighter").1 }

    /// a package a clip was copied in is edited again, each of the two alone, the same way every time
    #[test]
    fn a_package_with_a_copied_clip_is_edited_again() {
        let mine = moves().copy("copied");
        let mut e = mine.json(MAIN);
        change(&mut e, "b_up", 5.0); change(&mut e, "b_up_air", -7.0);
        mine.put(MAIN, e.to_string());
        let second = Imported::new("hero", std::fs::read(&for_ssf2(&mine.project).unwrap().path).unwrap(), &[]);
        assert!(std::fs::read(&for_ssf2(&second.copy("as it is").project).unwrap().path).unwrap() == second.package);
        type Edit = fn(&mut Value);
        let cases: [(&str, Edit); 4] = [("longer", |e| stretch(e, "b_up", 2)), ("air longer", |e| stretch(e, "b_up_air", 2)), ("air shorter", |e| stretch(e, "b_up_air", -3)),
            ("code", |e| { recode(e, "b_up", "self.endAttack();"); recode(e, "b_up_air", "self.setXSpeed(3);"); })];
        for (name, edit) in cases {
            let mine = second.copy(name);
            let mut e = mine.json(MAIN);
            edit(&mut e);
            mine.put(MAIN, e.to_string());
            let built = for_ssf2(&mine.project).unwrap();
            assert!(built.not_written().iter().all(|n| name == "air shorter" && n.contains("ends on a frame with no code")), "{name}: {:?}", built.not_written());
            plays_as(&mine, &built);
        }
    }

    /// a label that is not plain letters is read the same way by the import and the export
    #[test]
    fn a_clip_is_copied_for_a_label_of_any_letters() {
        let hero = Fighter::hero().edit(|f| { let i = f.moves.iter().position(|m| m.label == "b_up_air").unwrap(); f.moves.swap(i, i + 1); });
        let up = hero.clip_class("b_up");
        let package = test_content::fighters_with(&[hero], |parts, _| {
            let (main, up) = (main_clip(parts), parts.clips.iter().position(|c| c.class.as_deref() == Some(&up)).unwrap());
            let second = *parts.clips[main].labels.iter().find(|(_, l)| *l == "b_up_air").unwrap().0;
            parts.clips[main].labels.insert(second, "n\u{e9}".into());
            parts.clips[main].frames[second] = vec![placed(3, up, 4.0, -2.0, "stance")];
        });
        let mine = Imported::new("hero", package.clone(), &[]).copy("letters");
        let name = anims(&mine.dir).into_iter().find(|a| !a.is_ascii()).unwrap();
        let mut e = mine.json(MAIN);
        change(&mut e, "b_up", 5.0); change(&mut e, &name, -7.0);
        mine.put(MAIN, e.to_string());
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty(), "{:?}", built.not_written());
        assert_eq!(counts(&std::fs::read(&built.path).unwrap()).0, counts(&package).0 + 1);
        plays_as(&mine, &built);
    }

    /// a clip put in another's place with no place of its own stands where that one did
    #[test]
    fn a_clip_put_in_anothers_place_is_imported_where_it_stands() {
        use ssf2_converter::swf::{PlaceObjectAction, Tag, Twips};
        let mut shift = None;
        let package = test_content::media::edited(&moves_package(), |tags| {
            let main = tags.iter().find_map(|t| match t { Tag::SymbolClass(l) => l.iter().find(|l| l.class_name.to_string_lossy(ssf2_converter::swf::UTF_8) == "hero_fighter").map(|l| l.id), _ => None }).unwrap();
            let clip = tags.iter_mut().find_map(|t| match t { Tag::DefineSprite(s) if s.id == main => Some(s), _ => None }).unwrap();
            let at = clip.tags.iter().position(|t| matches!(t, Tag::FrameLabel(l) if l.label.to_string_lossy(ssf2_converter::swf::UTF_8) == "b_up_air")).unwrap();
            // (the frame before it takes its clip out: kept in, and moved, so the second goes in its place)
            let put = at + clip.tags[at..].iter().position(|t| matches!(t, Tag::PlaceObject(_))).unwrap();
            let Tag::PlaceObject(p) = &mut clip.tags[put] else { unreachable!() };
            let (PlaceObjectAction::Place(id) | PlaceObjectAction::Replace(id)) = p.action else { panic!("{p:?}") };
            (p.action, p.matrix) = (PlaceObjectAction::Replace(id), None);
            let depth = p.depth;
            clip.tags.retain({ let mut i = 0; move |t| { i += 1; !(i - 1 < put && i - 1 + 4 > at && matches!(t, Tag::RemoveObject(r) if r.depth == depth)) } });
            let before = clip.tags.iter().take(at).rposition(|t| matches!(t, Tag::PlaceObject(p) if p.depth == depth)).unwrap();
            let Tag::PlaceObject(p) = &mut clip.tags[before] else { unreachable!() };
            let m = p.matrix.get_or_insert(ssf2_converter::swf::Matrix::IDENTITY);
            (m.tx, m.ty) = (Twips::from_pixels(9.0), Twips::from_pixels(-6.0));
            shift = Some([9.0, -6.0]);
        });
        let by = shift.unwrap();
        let all = played(&Imported::new("hero", package, &[]).copy("in place").dir);
        for (u, a) in all["b_up"].iter().zip(&all["b_up_air"]) {
            for (u, a) in u.pictures.iter().zip(&a.pictures) { assert!((a.1[0] - u.1[0] - by[0]).abs() < 0.06 && (a.1[1] - u.1[1] - by[1]).abs() < 0.06, "{u:?} {a:?}"); }
        }
    }

    /// an animation whose clip shows nothing has no layer its clip's length could go by, and that is said
    #[test]
    fn a_blank_animations_new_length_is_said() {
        let blank = test_content::fighters_with(&[Fighter::hero()], |parts, _| {
            let c = parts.clips.iter().position(|c| c.class.as_deref() == Some(&Fighter::hero().clip_class("flying"))).unwrap();
            for f in &mut parts.clips[c].frames { f.clear(); }
        });
        let i = Imported::new("hero", blank, &[]);
        let mine = i.copy("blank");
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.not_written().is_empty() && std::fs::read(&built.path).unwrap() == i.package, "{:?}", built.not_written());
        for by in [-1, 2] {
            let mine = i.copy("blank edit");
            let mut e = mine.json(MAIN);
            stretch(&mut e, "flying", by);
            mine.put(MAIN, e.to_string());
            let built = for_ssf2(&mine.project).unwrap();
            assert!(built.not_written().len() == 1 && built.not_written()[0].contains("flying: ") && built.not_written()[0].contains("it shows nothing to go by"), "{:?}", built.not_written());
        }
    }

    /// what the clip linked to a class shows on each of its frames
    fn clip_of(swf: &ssf2_converter::swf::Swf, class: &str) -> Vec<Vec<ssf2_converter::swf_timeline::Placed>> {
        use ssf2_converter::swf::Tag;
        let id = swf.tags.iter().find_map(|t| match t { Tag::SymbolClass(l) => l.iter().find(|l| l.class_name.to_string_lossy(ssf2_converter::swf::UTF_8) == class).map(|l| l.id), _ => None }).unwrap();
        swf.tags.iter().find_map(|t| match t { Tag::DefineSprite(s) if s.id == id => Some(ssf2_converter::swf_timeline::frames(&s.tags)), _ => None }).unwrap()
    }

    /// `hero` imported from a folder of its own
    pub(crate) fn hero() -> &'static Imported {
        static ONE: OnceLock<Imported> = OnceLock::new();
        ONE.get_or_init(|| Imported::new("hero", hero_package(Fighter::hero()), &[]))
    }

    fn swf_of(package: &[u8]) -> Vec<u8> { ssf2_converter::ssf::decompress(package).unwrap() }
    /// each class of a package by its name, as ActionScript
    fn classes_in(package: &[u8]) -> std::collections::BTreeMap<String, String> { crate::native_frames::class_texts(&swf_of(package)).unwrap().into_iter().collect() }
    type Table = std::collections::BTreeMap<String, Vec<ssf2_converter::abc_parser::CostumeData>>;
    /// the costume table a package holds
    fn table_in(package: &[u8]) -> Table {
        ssf2_converter::swf_parser::parse(&swf_of(package)).unwrap().abc_blocks.iter().filter_map(|b| ssf2_converter::abc_parser::parse(b).ok())
            .map(|a| ssf2_converter::abc_parser::scan_all_costume_methods(&a)).find(|t| !t.is_empty()).expect("a costume table")
    }
    fn paint(file: &Path, rgba: [u8; 4]) {
        let mut img = image::open(file).unwrap().to_rgba8();
        for p in img.pixels_mut() { p.0 = rgba; }
        img.save(file).unwrap();
    }

    #[test]
    fn a_folders_id_says_its_form_and_no_other_word_does() {
        assert_eq!(["dat0", "SSF", "swf12", "build0", "data0", "fraymakers", ""].map(super::form_of), [Some("dat"), Some("ssf"), Some("swf"), None, None, None, None]);
    }

    #[test]
    fn a_project_sets_what_it_is_tested_with_or_leaves_it_to_the_default() {
        let dir = std::env::temp_dir().join(format!("peptide-test-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::test_setup(&dir), (None, None));
        std::fs::write(dir.join(super::TAG), r#"{ "native": "ssf2", "test": { "fighter": " mario ", "stage": "" } }"#).unwrap();
        assert_eq!(super::test_setup(&dir), (Some("mario".into()), None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_conversion_is_tested_with_the_converted_names_that_fraymakers_has() {
        let root = std::env::temp_dir().join(format!("peptide-carry-test-{}", std::process::id()));
        let (from, made, custom) = (root.join("from"), root.join("made"), root.join("custom"));
        for d in [&from, &made, &custom.join("battlefieldssf2")] { std::fs::create_dir_all(d).unwrap(); }
        std::fs::write(from.join(super::TAG), r#"{ "native": "ssf2", "test": { "fighter": "mario", "stage": "battlefield" } }"#).unwrap();
        std::fs::write(custom.join("battlefieldssf2/battlefieldssf2.fra"), "").unwrap();
        super::mark_fraymakers(&made, &from.join("a.ssf"));
        // (the stage's conversion is installed, under its converted id; the fighter's is not)
        let said = super::carry_test(&from, &made, Some(&custom));
        assert_eq!(super::test_setup(&made), (None, Some("battlefieldssf2".into())));
        assert_eq!(super::native_of(&made), super::Native::Fraymakers);
        assert!(said.len() == 1 && said[0].contains("mario"), "{said:?}");
        // (with no install to look in, both are kept, and said to be unchecked)
        let said = super::carry_test(&from, &made, None);
        assert_eq!(super::test_setup(&made), (Some("mario".into()), Some("battlefieldssf2".into())));
        assert_eq!(said.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// a package of no fighter (clips others share) kept in its code: no fighter made up for it, it
    /// exports as it came, and a picture drawn from one of its shapes, edited, is what that shape draws
    #[test]
    fn shared_data_imports_with_no_fighter_and_exports_an_edited_picture() {
        let mut parts = Parts::default();
        let clip = |class: &str, frames| test_content::Clip { class: Some(class.into()), frames, labels: Default::default() };
        // (one of two shapes, one of a picture)
        parts.clips.push(clip("fx_spark", vec![vec![rect(1, [-6.0, -6.0, 6.0, 6.0], [240, 200, 80])], vec![rect(1, [-9.0, -4.0, 9.0, 4.0], [240, 170, 80])]]));
        parts.clips.push(clip("fx_ring", vec![vec![test_content::picture(1, "ring", -5.0, -5.0)]]));
        parts.pictures.insert("ring".into(), test_content::flat(10, 10, [90, 200, 240]));
        let main = "package {\n\tpublic dynamic class Main extends SSF2Asset {\n\t\tpublic function Main() {\n\t\t\tsuper();\n\t\t\tregister(\"id\", \"shared\");\n\t\t\tregister(\"guid\", \"0-1\");\n\t\t\tregister(\"resources\", { movieclips: [\"fx_spark\", \"fx_ring\"], sounds: [] });\n\t\t}\n\t}\n}\n";
        let made = Imported::new("shared", test_content::package(parts, &[source("Main", main), timeline("fx_spark", "", &[]), timeline("fx_ring", "", &[])]), &[]);
        let mine = made.copy("shared");
        assert_eq!(mine.json("library/manifest.json")["content"], json!([]), "no fighter made up");
        assert!(fighters_of(&mine.dir).is_empty());
        assert!(made.summary.characters.is_empty() && made.summary.warnings.is_empty(), "{:?}", made.summary.warnings);
        // (converted for Fraymakers, it has no fighter either, nor any file of one: its own clips are left)
        let mut opts = ConvertOptions::new(test_content::write(&mine.root.0, "shared", &made.package));
        opts.output = mine.root.0.join("converted");
        let converted = convert_new(opts, false, false).unwrap();
        assert_eq!(Manifest::of_project(&converted.project_dir).unwrap().content(), &[] as &[Value]);
        assert!(converted.characters.is_empty() && converted.warnings.is_empty(), "{:?} {:?}", converted.characters, converted.warnings);
        let mut left = Vec::new();
        files_under(&converted.project_dir.join("library"), &mut left);
        let mut left: Vec<String> = left.iter().map(|f| f.strip_prefix(&converted.project_dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
        // (the notes beside a file went with it)
        for note in left.iter().filter_map(|f| f.strip_suffix(".meta")) { assert!(left.iter().any(|f| f == note), "{note}.meta is left with no {note}"); }
        left.retain(|f| !f.ends_with(".meta"));
        left.sort();
        assert_eq!(left, ["entities/fx_ring.entity", "entities/fx_spark.entity", "manifest.json", "sprites/bitmap_1.png", "sprites/shared_vec_3.png", "sprites/shared_vec_4.png"].map(|f| format!("library/{f}")));
        // (untouched, it exports as it came)
        let built = for_ssf2(&mine.project).unwrap();
        assert!(std::fs::read(&built.path).unwrap() == made.package);
        // (a picture drawn from one of its shapes, edited)
        let marks = mine.json(&format!("source/{MEDIA}"));
        let shapes = marks["shapes"].as_object().unwrap();
        assert_eq!(shapes.values().map(|m| m["at"].clone()).collect::<Vec<_>>(), [json!([-6.0, -6.0]), json!([-9.0, -4.0])]);
        let (rel, mark) = shapes.iter().next().unwrap();
        paint(&mine.dir.join(rel), [0, 255, 0, 255]);
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.media == [format!("picture {rel}")] && built.media_not.is_empty(), "{:?} {:?}", built.media, built.media_not);
        let swf = swf_of(&std::fs::read(&built.path).unwrap());
        let buf = ssf2_converter::swf::decompress_swf(&swf[..]).unwrap();
        let parsed = ssf2_converter::swf::parse_swf(&buf).unwrap();
        // (it paints the edited picture, the other shape is the colour it was)
        for (_, m) in shapes {
            let drawn = parsed.tags.iter().find_map(|t| match t { ssf2_converter::swf::Tag::DefineShape(s) if m["id"] == s.id => Some(s), _ => None }).expect("the shape is still there");
            assert_eq!(matches!(drawn.styles.fill_styles.first(), Some(ssf2_converter::swf::FillStyle::Bitmap { .. })), m["id"] == mark["id"], "{:?}", drawn.styles.fill_styles);
        }
    }

    /// two classes whose names differ only in their capitals each have a script, and an edit to one goes to that one
    #[test]
    fn classes_named_alike_but_for_capitals_each_have_a_script() {
        let text = |name: &str, n: u32| format!("package {{\n\timport flash.display.MovieClip;\n\n\tpublic dynamic class {name} extends MovieClip {{\n\t\tpublic function {name}() {{\n\t\t\tsuper();\n\t\t}}\n\n\t\tpublic function burst():* {{\n\t\t\ttrace(\"burst {n}\");\n\t\t}}\n\t}}\n}}\n");
        let package = test_content::fighters_with(&[Fighter::hero()], |_, sources| for (n, name) in [(1, "HeroBurst"), (2, "heroBurst")] { sources.push(test_content::source(name, text(name, n))); });
        let imported = Imported::new("hero", package, &[]);
        let made = imported.copy("as it came");
        let tag = ProjectTag::load(&made.dir);
        let files = scripts_by_guid(&made.dir);
        let two: std::collections::BTreeMap<String, String> = tag["code"].as_object().unwrap().iter().filter_map(|(g, c)| c.as_str().filter(|c| c.to_lowercase().starts_with("heroburst")).map(|c| (class_in(c).to_string(), files[g].strip_prefix(&made.dir).unwrap().to_string_lossy().into_owned()))).collect();
        assert_eq!(two.keys().collect::<Vec<_>>(), ["HeroBurst", "heroBurst"]);
        assert_eq!(two.values().map(|f| f.to_lowercase()).collect::<std::collections::HashSet<_>>().len(), 2, "{two:?}");
        for (class, f) in &two { assert!(made.text(f).contains(&format!("class {class} ")), "{f}"); }
        assert!(std::fs::read(&for_ssf2(&made.project).unwrap().path).unwrap() == imported.package);
        let was = classes_in(&imported.package);
        for (class, f) in &two {
            let mine = imported.copy(&format!("edited {}", two.keys().position(|c| c == class).unwrap()));
            mine.put(f, mine.text(f).replace("burst ", "changed "));
            let built = for_ssf2(&mine.project).unwrap();
            assert!(built.not_written().is_empty(), "{:?}", built.not_written());
            let now = classes_in(&std::fs::read(&built.path).unwrap());
            assert_eq!(now.iter().filter(|(c, t)| was.get(*c) != Some(*t)).map(|(c, _)| c).collect::<Vec<_>>(), [class]);
            // (and taken out, it is the one named)
            std::fs::remove_file(mine.dir.join(f)).unwrap();
            let not = for_ssf2(&mine.project).unwrap().not_written();
            assert!(not.len() == 1 && not[0].contains(&format!(" {class}: ")), "{not:?}");
        }
        // names taken, capitals aside, and as an id has them
        let mut taken = std::collections::HashSet::new();
        assert_eq!(["a", "A", "a_2", "a"].map(|n| super::apart(&mut taken, n)), ["a", "A-2", "a_2-2", "a-3"]);
        // a clip's folder, beside one of another's
        let clip = |name: &str| ssf2_converter::clip_frames::ClipDef::of(name);
        let home = |defs: &[(&str, &str)], name: &str| clip_home(&defs.iter().map(|(p, n)| (format!("{CLIPS_DIR}/{p}"), clip(n))).collect(), name).trim_start_matches(CLIPS_DIR).to_string();
        assert_eq!((home(&[], "Arm"), home(&[("Arm", "Arm")], "arm"), home(&[("Arm", "Arm")], "Arm"), home(&[("Arm", "Arm"), ("arm", "arm")], "arm")), ("/Arm".into(), "/arm_2".into(), "/Arm".into(), "/arm".into()));
    }

    /// a stage opened in the app is made a stage project, kept in its code or not. kept in its code,
    /// it exports as it came, is a stage again for Fraymakers, and a piece of its layout moved is moved
    /// in the package; what it cannot take is said, not written
    #[test]
    fn a_stage_opened_or_converted_is_a_stage_project() {
        let stage = Stage::yard();
        let made = Imported::new("yard", stage.package(), &[]);
        let mine = made.copy("yard");
        let kinds = |dir: &Path| -> Vec<String> { Manifest::of_project(dir).unwrap().content().iter().map(|c| c["type"].as_str().unwrap().to_string()).collect() };
        let want = ["stage", "customGameObject", "customGameObject", "customGameObject"];
        assert_eq!(kinds(&mine.dir), want);
        assert_eq!(native_of(&mine.dir), Native::Ssf2);
        // (converted outright, it is one of Fraymakers')
        let mut opts = ConvertOptions::new(test_content::write(&mine.root.0, "yard", &made.package));
        opts.output = mine.root.0.join("converted");
        let converted = convert_new(opts, false, false).unwrap().project_dir;
        assert_eq!(kinds(&converted), want);
        assert_eq!(native_of(&converted), Native::Fraymakers);
        // (untouched, it exports as it came)
        let built = for_ssf2(&mine.project).unwrap();
        assert!(std::fs::read(&built.path).unwrap() == made.package, "{:?} {:?}", built.media, built.media_not);
        // (for Fraymakers, a stage with its translated code)
        let fm = for_fraymakers(&mine.project).unwrap().0;
        let fm = fm.parent().unwrap();
        assert!(kinds(fm).contains(&"stage".into()));
        let mut scripts = Vec::new();
        crate::trail_view::walk(&fm.join("library/scripts"), "hx", &mut scripts);
        assert!(scripts.iter().any(|f| !f.starts_with(fm.join("library/scripts/Source")) && std::fs::read_to_string(f).unwrap().contains("ticks")), "the stage's own code translated: {scripts:?}");
        // its layout edited: the death box and a spawn point moved in the view are moved in the
        // package, and the package reads back as a stage with them moved
        let parse = |f: &Path| ssf2_converter::stage_parser::parse_stage_opts(f, false).unwrap();
        let was = parse(&source_of(&mine.dir).unwrap());
        let rel = format!("library/entities/{}.entity", ProjectTag::load(&mine.dir)["stage"]["id"].as_str().unwrap());
        let as_made = mine.text(&rel);
        // (what a layer shows moved by so much)
        let shift = |layer: &str, x: f64, y: f64| {
            let mut e = mine.json(&rel);
            let find = |list: &str, key: &str, v: &str| e[list].as_array().unwrap().iter().find(|l| l[key] == v).unwrap_or_else(|| panic!("no {layer}")).clone();
            let shown = find("keyframes", "$id", find("layers", "name", layer)["keyframes"][0].as_str().unwrap())["symbol"].clone();
            for s in e["symbols"].as_array_mut().unwrap().iter_mut().filter(|s| s["$id"] == shown) { for (k, by) in [("x", x), ("y", y)] { s[k] = json!(s[k].as_f64().unwrap() + by); } }
            mine.put(&rel, e.to_string());
        };
        shift("Death Box", 26.0, 0.0);
        shift("Entrance 0", 13.0, -6.5);
        let built = for_ssf2(&mine.project).unwrap();
        assert!(built.media == ["Entrance 0: moved", "Death Box: moved"] && built.media_not.is_empty(), "{:?} {:?}", built.media, built.media_not);
        let again = parse(&built.path);
        let near = |a: f64, b: f64| (a - b).abs() < 0.2;
        let (a, b) = (was.death_box.unwrap(), again.death_box.unwrap());
        assert!(near(a.x, stage.death[0] * was.scale) && near(b.x, a.x + 26.0) && near(b.y, a.y) && near(b.w, a.w) && near(b.h, a.h), "{a:?} {b:?}");
        for (a, b) in was.entrances.iter().zip(&again.entrances) {
            let (x, y) = if a.index == 0 { (13.0, -6.5) } else { (0.0, 0.0) };
            assert!(near(b.x, a.x + x) && near(b.y, a.y + y), "{}: {} {} -> {} {}", a.index, a.x, a.y, b.x, b.y);
        }
        assert_eq!(was.camera_box, again.camera_box);
        // (and an edit to art drawn from more than one place of the package: said, not written)
        let layers: Vec<String> = mine.json(&rel)["layers"].as_array().unwrap().iter().filter(|l| l["type"] == "IMAGE").map(|l| l["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(layers, ["Background 653 1", "Background 653 2", "Shadow Mask 0", "Shadow Mask 1", "Shadow Mask 2", "Shadow Mask 3", "Parallax 0", "Parallax 1"]);
        for l in ["Background 653 1", "Parallax 1"] {
            mine.put(&rel, &as_made);
            shift(l, 5.0, 0.0);
            let built = for_ssf2(&mine.project).unwrap();
            assert_eq!((built.media.len(), built.media_not), (0, vec![format!("{l}: drawn from the package's clips, not placed as one piece")]));
        }
        mine.put(&rel, &as_made);
        // (its content renamed: the game names a stage, so that is said, not written)
        let mut m = mine.json("library/manifest.json");
        m["content"].as_array_mut().unwrap().iter_mut().find(|c| c["type"] == "stage").unwrap()["name"] = json!("Yard Two");
        let (bytes, built) = mine.with(&[("library/manifest.json", m.to_string())]);
        assert_eq!(built.media_not, ["yardssf2: SSF2 takes a stage's name from the game, not its package"]);
        assert!(bytes == made.package);
    }

    /// a point of a stage's view put somewhere, as the editor does it (points drawn as one symbol: this one gets its own)
    fn point_to(e: &mut Value, layer: &str, x: f64, y: f64, turn: f64) {
        let key = e["layers"].as_array().unwrap().iter().find(|l| l["name"] == layer).unwrap_or_else(|| panic!("no {layer}"))["keyframes"][0].clone();
        let shown = e["keyframes"].as_array_mut().unwrap().iter_mut().find(|k| k["$id"] == key).unwrap();
        let was = std::mem::replace(&mut shown["symbol"], json!(format!("own {layer}")));
        let mut s = e["symbols"].as_array().unwrap().iter().find(|s| s["$id"] == was).unwrap().clone();
        (s["$id"], s["x"], s["y"], s["rotation"]) = (json!(format!("own {layer}")), json!(x), json!(y), json!(turn));
        e["symbols"].as_array_mut().unwrap().push(s);
    }
    fn point_add(e: &mut Value, layer: &str, kind: &str, x: f64, y: f64, turn: f64) {
        let n = e["layers"].as_array().unwrap().len();
        let first = e["layers"].as_array().unwrap().iter().find(|l| l["name"] == "Camera Box").unwrap()["$id"].clone();
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["layers"].as_array().unwrap().contains(&first)).unwrap()["layers"].as_array_mut().unwrap().push(json!(format!("l{n}")));
        e["layers"].as_array_mut().unwrap().push(json!({ "$id": format!("l{n}"), "name": layer, "type": "POINT", "hidden": false, "locked": false, "keyframes": [format!("k{n}")],
            "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "pointType": kind, "index": 9 } } }));
        e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": format!("k{n}"), "type": "POINT", "length": 1, "tweened": false, "tweenType": "LINEAR", "pluginMetadata": {}, "symbol": format!("s{n}") }));
        e["symbols"].as_array_mut().unwrap().push(json!({ "$id": format!("s{n}"), "type": "POINT", "alpha": 1, "color": "0xff0000", "pluginMetadata": {}, "x": x, "y": y, "rotation": turn }));
    }
    fn point_drop(e: &mut Value, layer: &str) { e["layers"].as_array_mut().unwrap().retain(|l| l["name"] != layer); }

    /// a stage project, and what its export says and gives after an edit of its view (the edit is then taken back)
    struct Ground { made: Imported, mine: Mine, rel: String }
    impl Ground {
        fn new(stage: &Stage) -> Ground {
            let made = Imported::new(&stage.id, stage.package(), &[]);
            let mine = made.copy(&stage.id);
            let rel = format!("library/entities/{}.entity", ProjectTag::load(&mine.dir)["stage"]["id"].as_str().unwrap());
            Ground { made, mine, rel }
        }
        fn export(&self, edit: impl FnOnce(&mut Value)) -> (ssf2_converter::StageModel, Vec<u8>, Vec<String>, Vec<String>) {
            let mut e = self.mine.json(&self.rel);
            edit(&mut e);
            let (bytes, built) = self.mine.with(&[(&self.rel, e.to_string())]);
            let at = test_content::write(&self.mine.root.0.join("again"), &self.made.folder, &bytes);
            (ssf2_converter::parse_stage_opts(&at, false).unwrap(), bytes, built.media, built.media_not)
        }
    }
    fn beacons(list: &[ssf2_converter::SpawnPoint]) -> Vec<(usize, i64, i64, bool)> { list.iter().map(|b| (b.index, b.x.round() as i64, b.y.round() as i64, b.face_left)).collect() }

    /// a stage whose package has one start: the others the view shows stand for it until one is moved apart or put in,
    /// which is a start of its own
    #[test]
    fn a_player_a_stage_has_no_start_for_gets_one() {
        let stage = Stage::plain().edit(|s| { s.id = "alone".into(); s.starts.truncate(1); s.spawns.clear(); });
        let g = Ground::new(&stage);
        let all: Vec<String> = ["Entrance", "Respawn"].iter().flat_map(|w| (0..4).map(move |i| format!("{w} {i}"))).collect();
        let (m, bytes, said, not) = g.export(|_| ());
        assert!(bytes == g.made.package && said.is_empty() && not.is_empty(), "{said:?} {not:?}");
        assert_eq!((beacons(&m.entrances), m.respawns.len()), (vec![(0, -195, 130, false)], 0));
        // (all moved together, the one is; it alone, and the rest are said to follow it)
        let (m, _, said, not) = g.export(|e| for l in &all { point_to(e, l, -100.0, 90.0, 90.0) });
        assert_eq!((beacons(&m.entrances), said, not), (vec![(0, -100, 90, false)], vec!["Entrance 0: moved".into()], vec![]));
        let (m, _, said, not) = g.export(|e| point_to(e, "Entrance 0", -100.0, 90.0, 270.0));
        assert_eq!((beacons(&m.entrances), said), (vec![(0, -100, 90, true)], vec!["Entrance 0: moved".into()]));
        assert_eq!(not, ["Entrance 1, Entrance 2, Entrance 3: the package has no start for those players, so opened again they are where Entrance 0 is",
            "Respawn 0, Respawn 1, Respawn 2, Respawn 3: the package has no respawn for those players, so opened again they are where Entrance 0 is"]);
        // (one of the others moved, and one put in: the first player without)
        let (m, _, said, not) = g.export(|e| { point_to(e, "Entrance 2", 65.0, 130.0, 270.0); point_to(e, "Respawn 2", 65.0, 130.0, 270.0); point_add(e, "entrancepoint0", "ENTRANCE_POINT", 13.0, 130.0, 90.0); });
        assert_eq!((beacons(&m.entrances), m.respawns.len()), (vec![(0, -195, 130, false), (1, 13, 130, false), (2, 65, 130, true)], 0));
        assert_eq!(said, ["Entrance 2: added as player 3's start", "entrancepoint0: added as player 2's start"]);
        assert_eq!(not, ["Respawn 1: the package has no respawn for that player, so opened again it is where entrancepoint0 is"]);
        // (a respawn put in, and a made up one taken out)
        let (m, _, said, not) = g.export(|e| { point_drop(e, "Entrance 3"); point_add(e, "back", "RESPAWN_POINT", 0.0, -100.0, 90.0); });
        assert_eq!((m.entrances.len(), beacons(&m.respawns)), (1, vec![(0, 0, -100, false)]));
        assert_eq!((said, not), (vec!["back: added as player 1's respawn".into()], vec!["Entrance 3: taken out, but the view shows a start for each of the four players".into()]));
        // (and turned some other way, only its side is written)
        let (m, _, _, not) = g.export(|e| point_to(e, "Entrance 1", 0.0, 0.0, 200.0));
        assert_eq!((m.entrances[1].face_left, not[0].as_str()), (true, "Entrance 1: only which way it faces is written, not its angle"));
    }

    /// a point put into a stage that has every start is a clip placed under its name: it comes back as the point it was, its
    /// place is what the stage's code reads, and nothing else of the stage differs
    #[test]
    fn a_point_put_into_a_stage_is_a_clip_its_code_reads() {
        for named in [false, true] {
            let stage = Stage::yard().edit(|s| { s.id = if named { "yardb" } else { "yarda" }.into(); s.named = named; });
            let g = Ground::new(&stage);
            let (was, bytes, ..) = g.export(|_| ());
            assert!(bytes == g.made.package);
            assert_eq!((was.entrances.len(), was.respawns.len()), (4, 4));
            // (a start's layer taken out and another put in is that start, moved)
            let (m, _, said, not) = g.export(|e| { point_drop(e, "Entrance 1"); point_add(e, "in", "ENTRANCE_POINT", 100.0, 50.0, 270.0); });
            assert_eq!((beacons(&m.entrances)[1], m.entrances.len(), m.points.len()), ((1, 100, 50, true), 4, 0));
            assert!(said == ["in: moved"] && not.is_empty(), "{said:?} {not:?}");
            let (m, _, said, not) = g.export(|e| point_drop(e, "Entrance 1"));
            assert!(m.entrances.len() == 4 && said.is_empty() && not == ["Entrance 1: taken out, but the package still places it"], "{said:?} {not:?}");

            let (m, bytes, said, not) = g.export(|e| {
                point_add(e, "fifth", "ENTRANCE_POINT", 10.0, 20.0, 270.0);
                point_add(e, "my point", "PIVOT_POINT", -65.0, -26.0, 30.0);
                for n in ["my point", "ground", "deathBoundary", "p5_start_x", "2nd"] { point_add(e, n, "GRAB_HOLD_POINT", 39.0, -52.0, 0.0); }
                point_add(e, "lamp", "SHADOW_LIGHT_POINT", 0.0, -650.0, 0.0);
            });
            let reads = |l: &str, n: &str| format!("{l}: added as {n}, which the stage's code reads with getCollisionBoundary(\"{n}\")");
            assert_eq!(said, [reads("fifth", "fifth") + " (the package has a start for each of its four players)", reads("my point", "my_point"), reads("my point (2)", "my_point__2_"),
                reads("ground", "ground_point"), reads("deathBoundary", "deathBoundary_point"), reads("p5_start_x", "p5_start_x"), reads("2nd", "_2nd"), reads("lamp", "lamp")]);
            assert!(not.is_empty(), "{not:?}");
            let points: Vec<(String, String, i64, i64, i64)> = m.points.iter().map(|p| (p.name.clone(), p.kind.clone(), p.x.round() as i64, p.y.round() as i64, p.rotation.round() as i64)).collect();
            assert_eq!(points[..2], [("fifth".into(), "ENTRANCE_POINT".into(), 10, 20, 270), ("my_point".into(), "PIVOT_POINT".into(), -65, -26, 30)]);
            assert!(points[2..7].iter().all(|p| (p.2, p.3, p.4) == (39, -52, 0)) && points[7].1 == "SHADOW_LIGHT_POINT", "{points:?}");
            let rest = |m: &ssf2_converter::StageModel| format!("{:?} {:?} {:?} {:?} {:?} {:?} {:?}", m.platforms, m.death_box, m.camera_box, beacons(&m.entrances), beacons(&m.respawns), m.ledges, m.hazards);
            assert_eq!(rest(&m), rest(&was));
            let at = m.named_boxes["my_point"];
            assert_eq!(((at.x + at.w / 2.0).round(), (at.y + at.h / 2.0).round()), (-65.0, -26.0));
            // the package opened again: the points are layers, and stay as they are unless edited
            let again = Imported::new("again", bytes, &[]);
            let mine = again.copy("again");
            let g = Ground { rel: format!("library/entities/{}.entity", ProjectTag::load(&mine.dir)["stage"]["id"].as_str().unwrap()), made: again, mine };
            let (_, bytes, said, not) = g.export(|_| ());
            assert!(bytes == g.made.package && said.is_empty() && not.is_empty());
            let (m, _, said, not) = g.export(|e| { point_to(e, "my_point", 26.0, 13.0, 120.0); point_drop(e, "ground_point"); });
            assert!(said == ["my_point: moved", "ground_point: taken out"] && not.is_empty(), "{said:?} {not:?}");
            let p = m.points.iter().find(|p| p.name == "my_point").unwrap();
            assert_eq!((p.x.round(), p.y.round(), p.rotation.round(), m.points.len()), (26.0, 13.0, 120.0, 7));
            assert_eq!(rest(&m), rest(&was));
            // (a new name is what the code asks for it by, and two can change names)
            let called = |e: &mut Value, l: &str, n: &str| e["layers"].as_array_mut().unwrap().iter_mut().find(|x| x["name"] == l).unwrap()["name"] = json!(n);
            let (m, _, said, _) = g.export(|e| { called(e, "my_point", "tmp"); called(e, "fifth", "my_point"); called(e, "tmp", "fifth"); called(e, "_2nd", "door"); });
            let at = |n: &str| m.points.iter().find(|p| p.name == n).map(|p| (p.kind.as_str(), p.x.round(), p.y.round(), p.rotation.round()));
            assert_eq!((at("fifth"), at("my_point"), at("door"), at("_2nd"), m.points.len()), (Some(("PIVOT_POINT", -65.0, -26.0, 30.0)), Some(("ENTRANCE_POINT", 10.0, 20.0, 270.0)), Some(("GRAB_HOLD_POINT", 39.0, -52.0, 0.0)), None, 8), "{said:?}");
            assert_eq!(rest(&m), rest(&was));
        }
        // one named as a clip's class is, or with a word in it the package's reader goes by, is given another name
        let g = Ground::new(&Stage::yard().edit(|s| s.id = "yardc".into()));
        let class = crate::native_frames::class_texts(&swf_of(&g.made.package)).unwrap().into_keys().map(|c| c.rsplit('.').next().unwrap().to_string()).filter(|c| c.contains("terrain")).min().unwrap();
        let (_, _, said, _) = g.export(|e| for n in [class.as_str(), "my_shadowMask", "light_source"] { point_add(e, n, "PIVOT_POINT", 5.0, 5.0, 0.0); });
        for (l, n) in [(class.clone(), format!("{class}_2")), ("my_shadowMask".into(), "point".into()), ("light_source".into(), "point_2".into())] {
            assert!(said.iter().any(|s| s.starts_with(&format!("{l}: added as {n},"))), "{l} {n}: {said:?}");
        }
    }

    /// what a stage's package has no place for is said: a point on another animation than the stage's own, a floor
    #[test]
    fn what_a_stage_cannot_take_is_said() {
        let g = Ground::new(&Stage::plain().edit(|s| s.id = "bounds".into()));
        let (_, bytes, said, not) = g.export(|e| {
            point_add(e, "off", "PIVOT_POINT", 0.0, 0.0, 0.0);
            let l = e["layers"].as_array().unwrap().last().unwrap()["$id"].clone();
            for a in e["animations"].as_array_mut().unwrap() { a["layers"].as_array_mut().unwrap().retain(|x| *x != l); }
            e["animations"].as_array_mut().unwrap().last_mut().unwrap()["layers"].as_array_mut().unwrap().push(l);
            point_add(e, "Floor 9", "PIVOT_POINT", 0.0, 0.0, 0.0);
            let floor = e["layers"].as_array_mut().unwrap().last_mut().unwrap();
            (floor["type"], floor["pluginMetadata"]) = (json!("LINE_SEGMENT"), json!({}));
            point_to(e, "Shadow Light 0", 1.0, 2.0, 0.0);
        });
        assert!(bytes == g.made.package && said.is_empty());
        assert_eq!(not, ["off: added, but only the stage's own animation takes points", "Shadow Light 0: the package has no light there, so the view works one out",
            "Floor 9: added, but the only new pieces a stage's package takes are points"]);
    }

    /// a stage project imported before its layout was kept is read again when its view is edited, once, and not before
    #[test]
    fn an_older_stage_project_takes_points_too() {
        let g = Ground::new(&Stage::plain().edit(|s| s.id = "older".into()));
        let old = || { let mut t = ProjectTag::load(&g.mine.dir); t["stage"].as_object_mut().unwrap().remove("layout"); t.save(&g.mine.dir).unwrap(); let _ = std::fs::remove_dir_all(g.mine.dir.join("source/view")); };
        old();
        let bytes = std::fs::read(for_ssf2(&g.mine.project).unwrap().path).unwrap();
        assert!(bytes == g.made.package && !g.mine.dir.join("source/view").exists());
        let (m, _, said, not) = g.export(|e| { point_to(e, "Respawn 1", 0.0, -130.0, 90.0); point_add(e, "here", "PIVOT_POINT", 0.0, 0.0, 0.0); });
        assert!(said.len() == 2 && not.is_empty(), "{said:?} {not:?}");
        assert_eq!((beacons(&m.respawns)[1], m.points.len()), ((1, 0, -130, false), 1));
        // (made another way than it would be now: nothing to hold an edit against)
        old();
        let mut t = ProjectTag::load(&g.mine.dir);
        t["stage"]["entities"][g.rel.as_str()] = json!("0");
        t.save(&g.mine.dir).unwrap();
        for _ in 0..2 {
            let (_, bytes, _, not) = g.export(|e| point_to(e, "Respawn 1", 0.0, -130.0, 90.0));
            assert!(bytes == g.made.package && not == [format!("{}: the stage's layout is not written back to its package", g.rel)], "{not:?}");
            assert!(ProjectTag::load(&g.mine.dir)["stage"]["layout"].is_object());
        }
    }

    /// a fighter renamed in a project kept in SSF2 code is renamed in its package: the package reads
    /// back, as an import reads it, with the new name
    #[test]
    fn a_renamed_fighter_is_renamed_in_its_package() {
        let mine = hero().copy("rename");
        let mut m = mine.json("library/manifest.json");
        let fighter = m["content"].as_array_mut().unwrap().iter_mut().find(|c| c["type"] == "character").expect("the fighter");
        assert_eq!(fighter["name"], "Hero");
        fighter["name"] = json!("Hero Two");
        let (bytes, built) = mine.with(&[("library/manifest.json", m.to_string())]);
        assert!(built.written.changed == ["hero.name"] && built.not_written().is_empty(), "{:?} {:?}", built.written, built.media_not);
        let read = ssf2_converter::model::SourceModel::read(&bytes).unwrap();
        let names: Vec<String> = read.fighters().iter().filter_map(|f| f.stats.get("displayName").and_then(|v| v.str()).map(str::to_string)).collect();
        assert_eq!(names, ["Hero Two"]);
    }

    /// a project kept in SSF2 code has the fighter's frame labels as its animations, in the
    /// timeline's order; renaming one renames the label in its package, and the frame code shown on
    /// it follows it
    #[test]
    fn its_animations_are_the_labels_and_a_renamed_one_is_renamed_in_its_package() {
        let mine = hero().copy("labels");
        let t = ProjectTag::load(&mine.dir);
        let rel = t["labels"]["entity"].as_str().expect("the fighter's labels");
        let mut json = mine.json(rel);
        let labels_of = |package: &[u8]| -> Vec<String> {
            let buf = ssf2_converter::swf::decompress_swf(&swf_of(package)[..]).unwrap();
            let parsed = ssf2_converter::swf::parse_swf(&buf).unwrap();
            let clip = t["labels"]["clip"].as_u64().unwrap() as u16;
            parsed.tags.iter().find_map(|tg| match tg { ssf2_converter::swf::Tag::DefineSprite(s) if s.id == clip => Some(s.tags.iter().filter_map(|x| match x {
                ssf2_converter::swf::Tag::FrameLabel(l) => Some(String::from_utf8_lossy(l.label.as_bytes()).into_owned()), _ => None }).collect::<Vec<_>>()), _ => None }).unwrap()
        };
        let mut want: Vec<String> = Fighter::hero().moves.iter().map(|m| m.label.clone()).collect();
        let names: Vec<&str> = json["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
        assert_eq!(names, want);
        assert_eq!(labels_of(&hero().package), want);
        // (one that shows a clip with frame code, renamed)
        let shows = |anim: &str| frame_scripts(&mine.dir).iter().filter(|s| s.anim == anim).map(|s| s.class.clone()).collect::<Vec<_>>();
        assert_eq!(shows("a_down"), ["hero_fla.A_down_16"]);
        let a = json["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == "a_down").unwrap();
        a["name"] = json!("a_down_two");
        mine.put(rel, json.to_string());
        assert_eq!((shows("a_down_two"), shows("a_down")), (vec!["hero_fla.A_down_16".to_string()], vec![]));
        let built = for_ssf2(&mine.project).unwrap();
        assert_eq!(built.labels, ["a_down to a_down_two"]);
        *want.iter_mut().find(|l| *l == "a_down").unwrap() = "a_down_two".into();
        assert_eq!(labels_of(&std::fs::read(&built.path).unwrap()), want);
    }

    /// a package of SSF2 music opened in the app is a music project: its track, and a `music` content
    /// of it. kept in its code, it exports as it came, and a renamed track is renamed in its package
    #[test]
    fn music_opened_is_a_music_project() {
        let made = Imported::new("tune", test_content::music(), &[]);
        let mine = made.copy("tune");
        let is_music = |dir: &Path| {
            let m = Manifest::of_project(dir).unwrap();
            let [c] = m.content() else { panic!("{:?}", m.content()) };
            assert_eq!((c["type"].as_str(), c["name"].as_str()), (Some("music"), Some("A Tune")), "{c}");
            assert!(dir.join(format!("library/audio/{}.ogg", c["audioId"].as_str().unwrap())).is_file());
        };
        is_music(&mine.dir);
        let mut opts = ConvertOptions::new(test_content::write(&mine.root.0, "tune", &made.package));
        opts.output = mine.root.0.join("converted");
        let converted = convert_new(opts, false, false).unwrap();
        assert!(converted.fraytools_files[0].is_file());
        is_music(&converted.project_dir);
        // (untouched, it exports as it came)
        let built = for_ssf2(&mine.project).unwrap();
        assert!(std::fs::read(&built.path).unwrap() == made.package, "{:?} {:?}", built.media, built.media_not);
        // (renamed: the package's own registration of the song names it anew, and leaves the rest)
        let mut m = mine.json("library/manifest.json");
        m["content"][0]["name"] = json!("A Tune Two");
        let (bytes, built) = mine.with(&[("library/manifest.json", m.to_string())]);
        let (track, music) = ssf2_converter::sound_extractor::music_track_in(&swf_of(&bytes), "").unwrap();
        assert!(music, "{:?} {:?}", built.written, built.media_not);
        assert_eq!((track.title.as_str(), track.artist.as_str(), track.loop_ms), ("A Tune Two", "Peptide", 250.0));
        // (and for Fraymakers, music again)
        is_music(for_fraymakers(&mine.project).unwrap().0.parent().unwrap());
    }

    #[test]
    fn the_editor_builds_only_what_the_format_a_project_is_kept_in_can_carry() {
        let table = super::publish_features();
        assert!(table.contains_key("fraymakers") && table.contains_key("ssf2"), "both engines listed: {table:?}");
        let keys: Vec<Vec<&String>> = table.values().map(|f| f.keys().collect()).collect();
        assert!(keys.windows(2).all(|w| w[0] == w[1]), "every engine says yes or no to every feature: {table:?}");
        let dir = std::env::temp_dir().join(format!("peptide-can-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a Fraymakers project: no nested clips
        assert!(!super::can(&dir)["nestedClips"]);
        assert!(super::require(&dir, "nestedClips").is_err());
        assert!(["points", "stagePieces", "manifestLinks"].iter().all(|k| super::can(&dir)[*k]));
        // a project kept as an SSF2 package: nested clips are the package's own
        std::fs::write(dir.join(super::TAG), r#"{ "native": "ssf2", "source": "source/a.ssf" }"#).unwrap();
        assert!(super::can(&dir)["nestedClips"]);
        assert!(super::require(&dir, "nestedClips").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reimport_replaces_the_project_and_a_failed_one_keeps_the_old() {
        let root = std::env::temp_dir().join(format!("peptide-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (made, dest) = (root.join("made"), root.join("dest"));
        std::fs::create_dir_all(&made).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(made.join("new"), "").unwrap();
        std::fs::write(dest.join("old"), "").unwrap();
        let _store = crate::github::tests::STORE.lock().unwrap_or_else(|e| e.into_inner());
        crate::github::set_link(&dest, Some(json!({ "owner": "me", "repo": "old" }))).unwrap();
        // (a copy of the user's own beside it)
        std::fs::create_dir_all(root.join("dest.old")).unwrap();
        std::fs::write(root.join("dest.old/notes.txt"), "mine").unwrap();
        // (a save's lock can be held by the one that asks for it)
        { let _saving = crate::gui::SAVE_LOCK.lock(); swap_in(&made, &dest).unwrap(); }
        assert!(crate::github::link(&dest).is_none(), "the old project's repository is not the new one's");
        assert!(dest.join("new").exists() && !dest.join("old").exists() && !made.exists());
        let left = || std::fs::read_dir(&root).unwrap().flatten().filter(|e| e.file_name() != "dest" && e.file_name() != "dest.old").count();
        assert_eq!(left(), 0, "the old project is deleted once the new one is in");
        // (nothing to move in: the rename fails, and the project there stays)
        assert!(swap_in(&made, &dest).is_err());
        assert!(dest.join("new").exists() && left() == 0);
        assert_eq!(std::fs::read_to_string(root.join("dest.old/notes.txt")).unwrap(), "mine");
        // (a swap cut short by another run left the only copy aside: it is put back, and one with a project in its place is left)
        std::fs::rename(&dest, root.join(".dest.replaced-0-7")).unwrap();
        std::fs::create_dir_all(root.join(".dest.old.replaced-0-8")).unwrap();
        put_back(&root);
        assert!(dest.join("new").exists() && root.join(".dest.old.replaced-0-8").exists() && root.join("dest.old/notes.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_project_says_which_game_it_is_native_to_and_only_translated_code_counts_as_code() {
        let dir = std::env::temp_dir().join(format!("peptide-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(native_of(&dir), Native::Fraymakers);
        mark_fraymakers(&dir, Path::new("a.ssf"));
        assert_eq!(native_of(&dir), Native::Fraymakers);
        std::fs::write(dir.join(TAG), r#"{ "native": "ssf2", "source": "source/a.ssf" }"#).unwrap();
        assert_eq!(native_of(&dir), Native::Ssf2);
        for (file, id) in [("Script.hx", "aScript"), ("HitboxStats.hx", "aHitboxStats"), ("Costumes.hx", "aCostumes")] {
            std::fs::write(dir.join(file), "").unwrap();
            std::fs::write(dir.join(format!("{file}.meta")), format!(r#"{{ "id": "{id}" }}"#)).unwrap();
        }
        assert!(is_translated(&dir.join("Script.hx")));
        assert!(is_translated(&dir.join("HitboxStats.hx")));
        assert!(!is_translated(&dir.join("Costumes.hx")));
        // a project native to Fraymakers is packed as it is
        std::fs::write(dir.join(TAG), r#"{ "native": "fraymakers" }"#).unwrap();
        assert_eq!(for_fraymakers(&dir.join("a.fraytools")).unwrap().0, dir.join("a.fraytools"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a fighter whose package states everything outright has stats scripts that keep all of it,
    /// its classes name them, a conversion reads the numbers the import read until a script is
    /// changed, and a class is the script's value again where it is compiled
    #[test]
    fn a_projects_notes_are_kept_in_its_own_files_and_an_old_file_of_them_is_taken_in() {
        let dir = std::env::temp_dir().join(format!("peptide-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
        std::fs::write(dir.join("hero.fraytools"), r#"{ "pluginMetadata": { "other.Tool": { "kept": 1 } }, "version": 16 }"#).unwrap();
        for (file, guid) in [("Script.as", "g-Script"), ("CharacterStats.as", "g-Stats"), ("Shot.as", "g-Shot")] {
            std::fs::write(dir.join("library/scripts/Hero").join(format!("{file}.meta")), json!({ "guid": guid, "pluginMetadata": { "other.Tool": {} } }).to_string()).unwrap();
        }
        let old = json!({ "native": "ssf2", "source": "source/a.ssf", "code": { "g-Script": "HeroExt" },
            "declared": { "hero": { "stats": "g-Stats", "projectiles": { "shot": { "stats": "g-Shot" } } } } });
        std::fs::write(dir.join(TAG), old.to_string()).unwrap();
        assert_eq!(ProjectTag::load(&dir).0, old);
        notes_move(&dir).unwrap();
        assert!(!dir.join(TAG).exists());
        let read = |rel: &str| serde_json::from_str::<Value>(&std::fs::read_to_string(dir.join(rel)).unwrap()).unwrap();
        let project = read("hero.fraytools");
        assert_eq!(project["version"], 16);
        assert_eq!(project["pluginMetadata"]["other.Tool"]["kept"], 1, "another tool's notes stay");
        // (what is kept by script is in that script's file, and nowhere else)
        assert_eq!(project["pluginMetadata"][NOTES], json!({ "native": "ssf2", "source": "source/a.ssf", "code": {}, "declared": { "hero": { "projectiles": { "shot": {} } } } }));
        assert_eq!(read("library/scripts/Hero/Script.as.meta")["pluginMetadata"][NOTES], json!({ "class": "HeroExt" }));
        assert_eq!(read("library/scripts/Hero/CharacterStats.as.meta")["pluginMetadata"][NOTES], json!({ "declared": ["hero", "stats"] }));
        assert_eq!(read("library/scripts/Hero/Shot.as.meta")["pluginMetadata"], json!({ "other.Tool": {}, NOTES: { "declared": ["hero", "projectiles", "shot", "stats"] } }));
        assert_eq!(ProjectTag::load(&dir).0, old, "and they read back as they were");
        // (a script that is gone takes what was said of it with it)
        std::fs::remove_file(dir.join("library/scripts/Hero/Shot.as.meta")).unwrap();
        assert!(ProjectTag::load(&dir)["declared"]["hero"]["projectiles"]["shot"]["stats"].is_null());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_projects_in_one_folder_each_take_the_notes_they_shared() {
        let dir = std::env::temp_dir().join(format!("peptide-notes-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts")).unwrap();
        let (one, two, meta) = (dir.join("hero.fraytools"), dir.join("hero copy.fraytools"), dir.join("library/scripts/Script.as.meta"));
        std::fs::write(&one, "{ \"version\": 16 }").unwrap();
        std::fs::write(&two, "{ <<<<<<<").unwrap();
        std::fs::write(&meta, r#"{ "guid": "g" }"#).unwrap();
        let notes = json!({ "native": "ssf2", "source": "source/a.ssf", "code": { "g": "HeroExt" } });
        std::fs::write(dir.join(TAG), notes.to_string()).unwrap();
        let has = |p: &Path| { opened(p); let t = ProjectTag::load(&dir); (t["native"] == notes["native"], t["source"] == notes["source"], t["code"] == notes["code"]) };
        opened(&one);
        notes_move(&dir).unwrap();
        assert!(dir.join(TAG).is_file(), "one that does not read has not been told yet");
        std::fs::write(&two, "{ \"version\": 15 }").unwrap();
        assert_eq!((has(&one), has(&two)), ((true, true, true), (true, true, true)));
        opened(&one);
        notes_move(&dir).unwrap();
        assert!(!dir.join(TAG).exists());
        assert_eq!((has(&one), has(&two)), ((true, true, true), (true, true, true)));
        assert_eq!(read_json(&two).unwrap()["version"], 15);
        // (a third with no notes, given some, leaves what the others keep in the scripts)
        let three = dir.join("other.fraytools");
        std::fs::write(&three, "{}").unwrap();
        opened(&three);
        ProjectTag(json!({ "test": { "stage": "s" } })).save(&dir).unwrap();
        assert_eq!(has(&one), (true, true, true));
        // (and an old file of notes that does not read is not passed over and thrown away)
        std::fs::remove_file(&three).unwrap();
        std::fs::write(&three, "{}").unwrap();
        std::fs::write(dir.join(TAG), "{ <<<<<<<").unwrap();
        opened(&three);
        assert!(notes_move(&dir).is_err() && ProjectTag(json!({ "test": {} })).save(&dir).is_err());
        assert_eq!((std::fs::read_to_string(&three).unwrap(), std::fs::read_to_string(dir.join(TAG)).unwrap()), ("{}".to_string(), "{ <<<<<<<".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fighter_stated_outright_is_kept_whole_in_its_stats_scripts_and_named_by_its_classes() {
        let dir = std::env::temp_dir().join(format!("peptide-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (scripts, classes) = (dir.join("library/scripts/Hero"), dir.join("source/classes"));
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::create_dir_all(&classes).unwrap();
        for name in ["CharacterStats", "AnimationStats", "HitboxStats", "ShotStats", "ShotHitboxStats", "Script", "Main"] {
            std::fs::write(scripts.join(format!("{name}.as")), NO_CODE).unwrap();
            std::fs::write(scripts.join(format!("{name}.as.meta")), json!({ "id": format!("hero{name}"), "guid": format!("g-{name}"), "language": "as3" }).to_string()).unwrap();
        }
        let main = "package {\n\tpublic class Main {\n\t\tpublic function getHero():Object {\n\t\t\tvar local1 = { classAPI: HeroExt, statsName: \"hero\", weight1: 90, weight1: 100, list: [1, 2] };\n\t\t\tvar local2 = { a: { refreshRate: -1, sound: \"swing\", attackBoxes: { attackBox: { damage: 2, effect_id: \"hit\" }, attackBox2: { damage: 3 } } }, b: { chargetime_max: 40 } };\n\t\t\tvar local3 = { shot: { time_max: 90, attack_idle: { attackBoxes: { attackBox: { damage: 7 } } } }, loose: { time_max: 5 } };\n\t\t\treturn { cData: local1, aData: local2, pData: local3, iData: null };\n\t\t}\n\t}\n}\n";
        let own = "package {\n\tpublic class HeroExt {\n\t\toverride public function getOwnStats():Object {\n\t\t\treturn { statsName: \"hero\", weight1: 90 };\n\t\t}\n\t\toverride public function getAttackStats():Object {\n\t\t\tvar local1 = { b: { chargetime_max: 40 } };\n\t\t\treturn local1;\n\t\t}\n\t\tpublic function other():Object {\n\t\t\treturn { statsName: \"hero\" };\n\t\t}\n\t}\n}\n";
        for (class, script, text) in [("Main", "Main", main), ("HeroExt", "Script", own)] {
            std::fs::write(classes.join(format!("{class}.as")), text).unwrap();
            std::fs::write(scripts.join(format!("{script}.as")), text).unwrap();
        }
        std::fs::write(dir.join(TAG), json!({ "native": "ssf2", "code": { "g-Main": "Main", "g-Script": "HeroExt" },
            "declared": { "hero": { "stats": "g-CharacterStats", "attacks": "g-AnimationStats", "hitboxes": "g-HitboxStats",
            "projectiles": { "shot": { "stats": "g-ShotStats", "hitboxes": "g-ShotHitboxStats", "content": "heroShot" } } } } }).to_string()).unwrap();
        // (what the import read from the package: less than the scripts keep)
        let numbers: ssf2_converter::declared::Declared = serde_json::from_value(json!({
            "stats": { "values": { "weight1": 90.0 }, "names": { "statsName": "hero" } },
            "attacks": { "jab1": { "source": "a", "hitboxes": [{ "__box": 0.0, "damage": 2.0 }, { "__box": 1.0, "damage": 3.0 }], "stats": { "refreshRate": -1.0 } } },
            "projectiles": { "shot": { "stats": { "time_max": 90.0 }, "flags": {}, "names": {}, "hitboxes": [{ "__box": 0.0, "damage": 7.0 }] } } })).unwrap();
        declared_put(&dir, "hero", &numbers).unwrap();
        assert!(said_whole(&dir, "hero", &numbers).unwrap());

        let read = |name: &str| std::fs::read_to_string(scripts.join(format!("{name}.as"))).unwrap();
        // (a field stated twice is kept as the first, a text and a list are kept, boxes go by the box they are for)
        assert!(read("CharacterStats").contains("weight1: 90,") && !read("CharacterStats").contains("100") && read("CharacterStats").contains("list: [1, 2]"), "{}", read("CharacterStats"));
        assert!(read("AnimationStats").contains("a: { refreshRate: -1, sound: \"swing\" }"), "{}", read("AnimationStats"));
        assert!(read("HitboxStats").contains("hitbox0: { damage: 2, effect_id: \"hit\" }") && read("HitboxStats").contains("hitbox1: { damage: 3 }") && !read("HitboxStats").contains("\tb:"), "{}", read("HitboxStats"));
        assert!(read("ShotStats").contains("attack_idle: {}") && read("ShotHitboxStats").contains("attack_idle: {"), "{}", read("ShotHitboxStats"));
        // the classes name the scripts; a projectile with none stays written out, and so does a method that is not one of the four
        assert!(read("Main").contains("var local1 = heroCharacterStats;") && read("Main").contains("var local2 = heroAnimationStats;"), "{}", read("Main"));
        assert!(read("Main").contains("shot: heroShotStats") && read("Main").contains("loose: { time_max: 5 }"), "{}", read("Main"));
        assert!(read("Script").contains("return heroCharacterStats;") && read("Script").contains("var local1 = heroAnimationStats;") && read("Script").contains("return { statsName: \"hero\" };"), "{}", read("Script"));
        assert_eq!(read("Main"), std::fs::read_to_string(classes.join("Main.as")).unwrap());

        // untouched, a conversion reads what the import read, and no class differs
        assert_eq!(serde_json::to_value(&declared_of(&dir).unwrap()["hero"]).unwrap(), serde_json::to_value(&numbers).unwrap());
        assert_eq!(said_names(&dir, false).unwrap(), said_names(&dir, true).unwrap());
        let whole = as3c::literal::with_names(&read("Main"), &|n| said_names(&dir, false).unwrap().get(n).cloned());
        let got = as3c::literal::stated(&whole);
        let attacks = &got.iter().find(|s| s.var.as_deref() == Some("local2")).unwrap().value;
        assert_eq!(attacks.get("a").and_then(|a| a.get("attackBoxes")).and_then(|b| b.get("attackBox2")).and_then(|b| b.get("damage")), Some(&ssf2_converter::model::declare::Value::Num(3.0)));
        let fired = &got.iter().find(|s| s.var.as_deref() == Some("local3")).unwrap().value;
        assert_eq!(fired.get("shot").and_then(|a| a.get("attack_idle")).and_then(|a| a.get("attackBoxes")).and_then(|b| b.get("attackBox")).and_then(|b| b.get("damage")), Some(&ssf2_converter::model::declare::Value::Num(7.0)));

        // a changed number, and a stat the import did not read once it is changed, are read; the rest stand
        std::fs::write(scripts.join("HitboxStats.as"), read("HitboxStats").replace("damage: 3", "damage: 8")).unwrap();
        std::fs::write(scripts.join("AnimationStats.as"), read("AnimationStats").replace("chargetime_max: 40", "chargetime_max: 55")).unwrap();
        let now = serde_json::to_value(&declared_of(&dir).unwrap()["hero"]).unwrap();
        assert_eq!(now["attacks"]["jab1"]["hitboxes"][1]["damage"], 8.0);
        assert_eq!(now["attacks"]["jab1"]["hitboxes"][0], json!({ "__box": 0.0, "damage": 2.0 }));
        assert_ne!(said_names(&dir, false).unwrap()["heroAnimationStats"], said_names(&dir, true).unwrap()["heroAnimationStats"]);
        assert_eq!(said_names(&dir, false).unwrap()["heroCharacterStats"], said_names(&dir, true).unwrap()["heroCharacterStats"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// what a fighter declares goes into its stats scripts and reads back the same: every number,
    /// text and true-or-false, each box by the box it is for, and the boxes in their order
    #[test]
    fn what_a_fighter_declares_reads_back_from_its_stats_scripts_as_it_was_put() {
        let dir = std::env::temp_dir().join(format!("peptide-declared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let scripts = dir.join("library/scripts/Hero");
        std::fs::create_dir_all(&scripts).unwrap();
        for name in ["CharacterStats", "AnimationStats", "HitboxStats", "ShotStats", "ShotHitboxStats"] {
            std::fs::write(scripts.join(format!("{name}.as")), NO_CODE).unwrap();
            std::fs::write(scripts.join(format!("{name}.as.meta")), json!({ "id": name, "guid": format!("g-{name}"), "language": "as3" }).to_string()).unwrap();
        }
        std::fs::write(dir.join(TAG), json!({ "native": "ssf2", "declared": { "hero": { "stats": "g-CharacterStats", "attacks": "g-AnimationStats", "hitboxes": "g-HitboxStats",
            "projectiles": { "hero_shot": { "stats": "g-ShotStats", "hitboxes": "g-ShotHitboxStats", "content": "heroShot" } } } } }).to_string()).unwrap();
        assert_eq!(fighters_of(&dir), vec!["hero".to_string()]);
        assert_eq!(content_names(&dir).get("heroshot").map(String::as_str), Some("heroShot"));
        let said: ssf2_converter::declared::Declared = serde_json::from_value(json!({
            "stats": { "values": { "weight1": 100.0, "decel_rate": -1.35, "max_jump": 2.0, "tiny": 1.5e-7, "huge": 1e21 }, "names": { "statsName": "he \"ro\"", "linkage_id": "hero" } },
            "attacks": {
                // (kept by the name the conversion has for it, filed under the package's own)
                "jab1": { "source": "a", "hitboxes": [
                    { "__box": 1.0, "damage": 4.0, "direction": 361.0 }, { "__box": 0.0, "damage": 2.5, "power": -3.0 },
                    // (two for one box, and one that names none: each keeps what it said)
                    { "__box": 4.0, "damage": 1.0 }, { "__box": 4.0, "damage": 9.0 }, { "damage": 7.0 } ],
                    "stats": { "chargetime_max": 60.0, "1odd key": 1.0 } },
                "special_neutral_air": { "source": "b_air", "hitboxes": [], "stats": {} } },
            "projectiles": { "hero_shot": { "stats": { "time_max": 600.0, "xspeed": 12.25 }, "flags": { "ghost": true, "canBeReversed": false }, "names": { "linkage_id": "hero_shot_mc" },
                "hitboxes": [{ "__box": 0.0, "damage": 3.0 }] } } })).unwrap();
        declared_put(&dir, "hero", &said).unwrap();
        let back = declared_of(&dir).unwrap();
        assert_eq!(serde_json::to_value(&back["hero"]).unwrap(), serde_json::to_value(&said).unwrap());
        // (the scripts are ActionScript objects, a box under the name the editor finds it by)
        let boxes = std::fs::read_to_string(scripts.join("HitboxStats.as")).unwrap();
        assert!(boxes.contains("\ta: {") && boxes.contains("\tb_air: {}"), "{boxes}");
        assert!(boxes.contains("hitbox1: { damage: 4, direction: 361 }") && boxes.contains("hitbox0: { damage: 2.5, power: -3 }"), "{boxes}");
        // an edit to a script's text is what is read; a box added by hand is the box its name says
        std::fs::write(scripts.join("HitboxStats.as"), boxes.replace("damage: 4,", "damage: 5, // harder\n").replace("b_air: {}", "b_air: { hitbox2: { damage: 8 } }")).unwrap();
        let stats = std::fs::read_to_string(scripts.join("CharacterStats.as")).unwrap();
        std::fs::write(scripts.join("CharacterStats.as"), stats.replace("weight1: 100", "weight1: 101")).unwrap();
        let back = declared_of(&dir).unwrap().remove("hero").unwrap();
        assert_eq!(back.attacks["jab1"].hitboxes[0]["damage"], 5.0);
        assert_eq!(serde_json::to_value(&back.attacks["special_neutral_air"].hitboxes).unwrap(), json!([{ "__box": 2.0, "damage": 8.0 }]));
        assert_eq!(back.stats.unwrap().values["weight1"], 101.0);
        // a script that is not one object says where
        std::fs::write(scripts.join("ShotStats.as"), "{ time_max: }").unwrap();
        let e = format!("{:#}", declared_of(&dir).err().expect("not an object"));
        assert!(e.contains("library/scripts/Hero/ShotStats.as"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// an imported fighter is the project its conversion for Fraymakers is: the same scripts in the
    /// same places under the same ids and guids, each holding what the package itself has for it,
    /// as ActionScript. it checks clean, publishes the package it came from while nothing is
    /// edited, and a stat or a line of its class edited in those scripts is what its package then
    /// holds.
    #[test]
    fn an_imported_fighter_is_laid_out_as_its_conversion_and_its_scripts_are_what_it_publishes() {
        let mine = hero().copy("layout");
        let (dir, project) = (mine.dir.clone(), mine.project.clone());
        // every id the manifest names is a script: nothing for FrayTools to trip on
        let errors: Vec<String> = crate::project_check::check(&project).into_iter().filter(|p| p.level == "error").map(|p| p.message).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        // its scripts, by where they are: the id and guid each has
        let placed = |root: &Path, ext: &str| -> std::collections::BTreeMap<String, (String, String)> {
            let mut metas = Vec::new();
            crate::trail_view::walk(&root.join("library/scripts"), "meta", &mut metas);
            metas.iter().filter_map(|m| {
                let rel = m.strip_prefix(root.join("library/scripts")).ok()?.to_string_lossy().replace('\\', "/");
                let at = rel.strip_suffix(&format!(".{ext}.meta"))?.to_string();
                let meta: Value = serde_json::from_str(&std::fs::read_to_string(m).ok()?).ok()?;
                Some((at, (meta["id"].as_str()?.to_string(), meta["guid"].as_str()?.to_string())))
            }).collect()
        };
        let kept = placed(&dir, "as");
        assert!(placed(&dir, "hx").is_empty() && !dir.join("library/stats").exists());
        let translated = for_fraymakers(&project).unwrap().0;
        let fm = translated.parent().unwrap();
        let theirs = placed(fm, "hx");
        let laid = |at: &str, all: &[&str]| all.iter().map(|n| format!("{at}{n}")).collect::<Vec<_>>();
        assert_eq!(theirs.keys().cloned().collect::<Vec<_>>(), [laid("Hero/", &["AiScript", "AnimationStats", "CharacterStats", "HitboxStats", "Script"]), laid("Projectile/HeroShot", &["AnimationStats", "HitboxStats", "Script", "Stats"])].concat());
        for (at, said) in &theirs { assert_eq!(kept.get(at), Some(said), "{at}"); }
        let named = |root: &Path| Manifest::of_project(root).unwrap().content().iter().map(|c| json!([c["id"], c["type"], c["scriptId"], c["objectStatsId"], c["animationStatsId"], c["hitboxStatsId"], c["costumesId"]])).collect::<Vec<_>>();
        assert_eq!(named(&dir), named(fm));
        // (and each says it is ActionScript)
        let mut metas = Vec::new();
        crate::trail_view::walk(&dir.join("library/scripts"), "meta", &mut metas);
        assert!(metas.iter().all(|m| serde_json::from_str::<Value>(&std::fs::read_to_string(m).unwrap()).unwrap()["language"] == "as3"));
        let file = |id: &Value| dir.join("library/scripts").join(format!("{}.as", kept.iter().find(|(_, said)| id == said.0.as_str()).expect("a script of that id").0));
        let content = Manifest::of_project(&dir).unwrap().content().to_vec();
        let fighter = content.iter().find(|c| c["type"] == "character").unwrap();
        let (class_file, stats_file) = (file(&fighter["scriptId"]), file(&fighter["objectStatsId"]));
        let class = std::fs::read_to_string(&class_file).unwrap();
        assert!(class.contains(" extends ") && !class.contains("self."), "the fighter's own class: {}", &class[..class.len().min(300)]);
        assert_eq!(std::fs::read_to_string(file(&content.iter().find(|c| c["type"] == "characterAi").unwrap()["scriptId"])).unwrap(), NO_CODE);
        // what it declares reads back from its stats scripts as its package has it
        let raw = hero().package.clone();
        let swf = swf_of(&raw);
        let declared = declared_of(&dir).unwrap();
        assert_eq!(declared.keys().collect::<Vec<_>>(), ["hero"]);
        assert_eq!((declared["hero"].attacks.len(), declared["hero"].projectiles.keys().map(String::as_str).collect::<Vec<_>>()), (8, vec!["hero_shot"]));
        for (id, d) in &declared {
            assert_eq!(serde_json::to_value(d).unwrap(), serde_json::to_value(ssf2_converter::declared_write::read_from(&swf, id).unwrap()).unwrap(), "{id}");
        }
        // no frame of it carries translated code
        for (path, e) in entities_of(&dir).unwrap() {
            let coded: std::collections::HashSet<&str> = e["keyframes"].as_array().unwrap().iter().filter(|k| k["code"].as_str().is_some_and(|c| !c.is_empty())).filter_map(|k| k["$id"].as_str()).collect();
            assert!(e["layers"].as_array().unwrap().iter().all(|l| l["language"] == crate::native_frames::LANGUAGE || !l["keyframes"].as_array().unwrap().iter().any(|k| coded.contains(k.as_str().unwrap()))), "{path}");
        }
        // nothing edited: the package as it came
        let built = for_ssf2(&project).unwrap();
        assert!(built.written.changed.is_empty() && built.code.is_empty(), "{:?} {:?}", built.written, built.code);
        assert!(std::fs::read(&built.path).unwrap() == raw, "an unedited project publishes its package byte for byte");
        // a stat, a box and a line of the class, edited in the scripts
        let text = std::fs::read_to_string(&stats_file).unwrap();
        assert!(text.contains("\tweight1: 95,"), "{text}");
        std::fs::write(&stats_file, text.replace("\tweight1: 95,", "\tweight1: 98,")).unwrap();
        let line = "\t\tpublic var fuel:Number = 100;";
        assert_eq!(class.matches(line).count(), 1, "{class}");
        let edited = line.replace("= 100;", "= 123;");
        std::fs::write(&class_file, class.replace(line, &edited)).unwrap();
        let built = for_ssf2(&project).unwrap();
        // (the classes are given the stats by their script, so it is their code that changes)
        assert!(built.written.changed.is_empty() && built.not_written().is_empty(), "{:?} {:?}", built.written, built.not_written());
        let mut code = built.code.clone();
        code.sort();
        assert_eq!(code, ["replaced Main.gethero", "replaced heroExt.fuel", "replaced heroExt.getOwnStats"]);
        let now = ssf2_converter::ssf::decompress(&std::fs::read(&built.path).unwrap()).unwrap();
        let mut want = serde_json::to_value(&declared["hero"]).unwrap();
        want["stats"]["values"]["weight1"] = json!(98.0);
        assert_eq!(serde_json::to_value(ssf2_converter::declared_write::read_from(&now, "hero").unwrap()).unwrap(), want);
        let texts = |swf: &[u8]| -> std::collections::BTreeMap<String, String> {
            ssf2_converter::swf_parser::parse(swf).unwrap().abc_blocks.iter().flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap_or_default()).map(|c| (c.name, c.text)).collect()
        };
        let (before, after) = (texts(&swf), texts(&now));
        // (two classes read differently: the fighter's, by that line among others, and the one that declares the stat)
        let changed: Vec<&String> = before.keys().filter(|k| before.get(*k) != after.get(*k)).collect();
        let lines = |k: &String| before[k].lines().zip(after[k].lines()).filter(|(a, b)| a != b).map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).collect::<Vec<_>>();
        assert_eq!(changed.len(), 2, "{changed:?}");
        let own = (line.trim().to_string(), edited.trim().to_string());
        let theirs: Vec<(String, String)> = changed.iter().flat_map(|k| lines(k)).collect();
        assert!(theirs.contains(&own), "{theirs:?}");
        assert_eq!(before.len(), after.len());
    }

    /// a project laid out as an earlier Peptide imported it (its classes in `scripts/Source` as
    /// `.hx`, what it declares in `library/stats`, no script where its manifest names one) is moved
    /// to this layout when it is published, with the class and the stat edited there kept. and a
    /// fighter imported with no costume table near has the one costume its art is drawn in
    #[test]
    fn a_project_laid_out_the_old_way_is_moved_to_this_one_with_its_edits() {
        let mine = hero().copy("moved");
        let (dir, project) = (mine.dir.clone(), mine.project.clone());
        let maps: Vec<Value> = palettes_of(&dir).unwrap().values().flat_map(|p| p["maps"].as_array().unwrap().clone()).map(|m| m["name"].clone()).collect();
        assert_eq!(maps, ["Default"]);
        let scripts = dir.join("library/scripts");
        let listing = || { let mut all = Vec::new(); files_under(&scripts, &mut all); all.sort(); all };
        let laid = listing();
        let tag = ProjectTag::load(&dir);
        let mut declared = declared_of(&dir).unwrap();
        // (the fighter's class: the one its script holds)
        let script_id = Manifest::of_project(&dir).unwrap().content().iter().find(|c| c["type"] == "character").unwrap()["scriptId"].clone();
        let class_guid = laid.iter().filter(|f| f.extension().is_some_and(|x| x == "meta")).filter_map(|f| serde_json::from_str::<Value>(&std::fs::read_to_string(f).ok()?).ok())
            .find(|m| m["id"] == script_id).and_then(|m| m["guid"].as_str().map(str::to_string)).expect("the fighter's script");
        let class_name = tag["code"][&class_guid].as_str().expect("the class it holds").to_string();
        // the old layout: every class in Source as .hx, the stats as json, nothing else
        let shipped: std::collections::BTreeMap<String, String> = classes_in(&hero().package).into_iter().map(|(k, t)| (k.replace('.', "_"), t)).collect();
        let old = scripts.join("Source");
        let laid_at = scripts_by_guid(&dir);
        for (guid, class) in tag["code"].as_object().unwrap() {
            let at = laid_at[guid].clone();
            let was = old.join(format!("{}.hx", class.as_str().unwrap()));
            let meta: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}.meta", at.display())).unwrap()).unwrap();
            std::fs::write(&was, &shipped[class.as_str().unwrap()]).unwrap();
            std::fs::write(format!("{}.meta", was.display()), json!({ "export": false, "guid": if at.starts_with(&old) { meta["guid"].clone() } else { json!(format!("old-{guid}")) },
                "id": format!("source_{}", class.as_str().unwrap()), "language": "as3", "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }).to_string()).unwrap();
        }
        for f in &laid { std::fs::remove_file(f).unwrap(); }
        std::fs::create_dir_all(dir.join("library/stats")).unwrap();
        // (which say nothing of the state a projectile's boxes are stated under)
        for (fighter, d) in &mut declared {
            d.projectiles.values_mut().for_each(|p| p.box_states.clear());
            std::fs::write(dir.join("library/stats").join(format!("{fighter}.json")), serde_json::to_string_pretty(d).unwrap()).unwrap();
        }
        let mut t = ProjectTag::load(&dir);
        for k in ["declared", "code", "ids"] { t.0.as_object_mut().unwrap().remove(k); }
        for d in ["classes", "stats", "declared"] { std::fs::remove_dir_all(dir.join("source").join(d)).unwrap(); }
        t.save(&dir).unwrap();
        assert!(fighters_of(&dir).is_empty() && crate::project_check::check(&project).iter().any(|p| p.level == "error"));
        // edited there: a line of the fighter's class, and a stat
        let class_file = old.join(format!("{class_name}.hx"));
        let class = std::fs::read_to_string(&class_file).unwrap();
        assert!(class.contains("= false;"), "{}", &class[..class.len().min(400)]);
        let edited = class.replacen("= false;", "= true;", 1);
        std::fs::write(&class_file, &edited).unwrap();
        let (fighter, d) = declared.iter().next().unwrap();
        assert_eq!((fighter.as_str(), d.stats.as_ref().unwrap().values["weight1"]), ("hero", 95.0));
        let stats_json = dir.join("library/stats").join(format!("{fighter}.json"));
        let mut said: Value = serde_json::from_str(&std::fs::read_to_string(&stats_json).unwrap()).unwrap();
        said["stats"]["values"]["weight1"] = json!(97.0);
        std::fs::write(&stats_json, said.to_string()).unwrap();
        // and a class already in its new place, edited there (a move cut short), is not laid over
        let (begun_guid, begun_class) = tag["code"].as_object().unwrap().iter().find(|(_, c)| *c == "hero_fighter").unwrap();
        let begun = laid_at[begun_guid].clone();
        let begun_text = format!("// mine\n{}", shipped[begun_class.as_str().unwrap()]);
        std::fs::create_dir_all(begun.parent().unwrap()).unwrap();
        std::fs::write(&begun, &begun_text).unwrap();
        for f in ["hx", "hx.meta"] { std::fs::remove_file(old.join(format!("{}.{f}", begun_class.as_str().unwrap()))).unwrap(); }
        // published, with the save's lock held as the editor holds it: moved first
        let built = { let _saving = crate::gui::SAVE_LOCK.lock(); for_ssf2(&project).unwrap() };
        let moved = listing();
        assert_eq!(moved, laid, "every script where a fresh import puts it, and nothing more");
        assert!(!dir.join("library/stats").exists());
        let now = ProjectTag::load(&dir);
        let (was, is) = (&tag["declared"][fighter], &now["declared"][fighter]);
        assert!(["stats", "attacks", "hitboxes"].iter().all(|k| was[k].is_string()) && was["projectiles"]["hero_shot"]["stats"].is_string(), "{was}");
        for k in ["stats", "attacks", "hitboxes", "projectiles"] { assert_eq!(was[k], is[k]); }
        assert_eq!(tag["code"], now["code"]);
        let errors: Vec<String> = crate::project_check::check(&project).into_iter().filter(|p| p.level == "error").map(|p| p.message).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        let at = scripts_by_guid(&dir);
        assert_eq!(std::fs::read_to_string(&at[&class_guid]).unwrap(), edited);
        assert_eq!(std::fs::read_to_string(&begun).unwrap(), begun_text);
        assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(format!("{}.meta", at[&class_guid].display())).unwrap()).unwrap()["id"], script_id);
        let kept = serde_json::to_value(&declared_of(&dir).unwrap()[fighter]).unwrap();
        assert_eq!(kept, said);
        assert!(built.written.changed == ["stats.weight1"] && built.not_written().is_empty(), "{:?} {:?}", built.written, built.not_written());
        assert!(!built.code.is_empty() && built.code.iter().all(|c| c.starts_with("replaced heroExt.") || c.starts_with("replaced hero_fighter.")), "{:?}", built.code);
        let package = std::fs::read(&built.path).unwrap();
        said["projectiles"]["hero_shot"]["box_states"] = json!(["attack_idle"]);
        assert_eq!(serde_json::to_value(ssf2_converter::declared_write::read_from(&swf_of(&package), "hero").unwrap()).unwrap(), said);
        assert!(classes_in(&package)["heroExt"].contains("public var charged:Boolean = true;"));
        // (and once is enough)
        layout_ensure(&dir).unwrap();
        assert_eq!(listing(), moved);
    }

    /// colours edited for a fighter the game's costume table has nothing for go into a copy of the
    /// table as that fighter's own entry
    #[test]
    fn the_colours_of_a_fighter_the_games_table_lacks_are_put_in_a_copy_of_it() {
        let own = Scratch::new("own-colours");
        let dir = own.0.clone();
        for d in ["source/beside", "library"] { std::fs::create_dir_all(dir.join(d)).unwrap(); }
        let games = misc(&costumes());
        std::fs::write(dir.join("source/beside/misc.ssf"), &games).unwrap();
        std::fs::write(dir.join(TAG), json!({ "native": "ssf2" }).to_string()).unwrap();
        let ids = ["a", "b", "c", "d"];
        let art = ["0xFF102030", "0xFF405060", "0xFF708090", "0xFFA0B0C0"];
        let palette = |first: &str| json!({ "colors": ids.iter().zip(art).map(|(id, c)| json!({ "$id": id, "color": c })).collect::<Vec<_>>(),
            "maps": [{ "name": "Default", "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "isBase": true } },
                "colors": ids.iter().zip([first, art[1], art[2], art[3]]).map(|(id, c)| json!({ "paletteColorId": id, "targetColor": c })).collect::<Vec<_>>() }] });
        std::fs::write(dir.join("source").join(PALETTES), json!({ "files": { "library/costumes.palettes": palette(art[0]) }, "portrait": {} }).to_string()).unwrap();
        std::fs::write(dir.join("library/costumes.palettes"), palette(art[0]).to_string()).unwrap();
        // (as imported: nothing to write)
        let (copy, said) = costumes_into(&dir, &["zzhero".to_string()], &dir.join("none.swf"), &dir.join("build")).unwrap();
        assert!(copy.is_none() && said.changed.is_empty() && said.not_written.is_empty(), "{said:?}");
        std::fs::write(dir.join("library/costumes.palettes"), palette("0xFFEE1122").to_string()).unwrap();
        let (copy, said) = costumes_into(&dir, &["zzhero".to_string()], &dir.join("none.swf"), &dir.join("build")).unwrap();
        assert!(said.not_written.is_empty() && said.changed.len() == 1, "{said:?}");
        let table = |f: &Path| table_in(&std::fs::read(f).unwrap());
        let (before, mut after) = (table_in(&games), table(&copy.expect("a copy of the table")));
        assert_eq!(before.keys().collect::<Vec<_>>(), ["game and watch", "hero", "rival", "shade"]);
        let own = after.remove("zzhero").expect("the fighter's own entry");
        assert_eq!(own.len(), 1);
        assert_eq!((own[0].name.as_str(), &own[0].colors, &own[0].replacements), ("Default", &vec![0xFF102030, 0xFF405060, 0xFF708090, 0xFFA0B0C0], &vec![0xFFEE1122, 0xFF405060, 0xFF708090, 0xFFA0B0C0]));
        assert!(after == before, "every other fighter's costumes as they were");
        // (renamed: found by its guid, and still written)
        let named = |v: Value| { let mut v = v; v["guid"] = json!("g"); v };
        std::fs::write(dir.join("source").join(PALETTES), json!({ "files": { "library/costumes.palettes": named(palette(art[0])) }, "portrait": {} }).to_string()).unwrap();
        std::fs::remove_file(dir.join("library/costumes.palettes")).unwrap();
        std::fs::write(dir.join("library/mine.palettes"), named(palette("0xFFEE1122")).to_string()).unwrap();
        let export = || costumes_into(&dir, &["zzhero".to_string()], &dir.join("none.swf"), &dir.join("build")).unwrap();
        let (copy, said) = export();
        assert!(copy.is_some() && said.not_written.is_empty(), "{said:?}");
        // (put in the game, a later export's edits go in once, whichever export's table is there)
        let mut v = named(palette("0xFFEE1122"));
        let mut night = v["maps"][0].clone();
        night["name"] = json!("Night");
        night["pluginMetadata"] = json!({});
        v["maps"].as_array_mut().unwrap().push(night);
        std::fs::write(dir.join("library/mine.palettes"), v.to_string()).unwrap();
        let first = std::fs::read(export().0.unwrap()).unwrap();
        std::fs::write(dir.join("source/beside/misc.ssf"), &first).unwrap();
        for _ in 0..2 { assert_eq!(table(&export().0.expect("a copy of the table"))["zzhero"].len(), 2); }
        v["maps"][1]["colors"][0]["targetColor"] = json!("0xFF00FF00");
        std::fs::write(dir.join("library/mine.palettes"), v.to_string()).unwrap();
        for _ in 0..2 {
            let own = table(&export().0.expect("a copy of the table")).remove("zzhero").unwrap();
            assert_eq!((own.len(), own[1].replacements[0]), (2, 0xFF00FF00));
        }
        // (the one it was made from gone: said, and nothing written over)
        std::fs::remove_file(dir.join("build/table.from")).unwrap();
        let (copy, said) = export();
        assert!(copy.is_none() && said.changed.is_empty() && said.not_written.len() == 1, "{said:?}");
    }

    /// a package of two fighters: colours edited in the second one's file go into its own costumes and
    /// not the first's, and a file nobody's is said
    #[test]
    fn each_fighters_colours_go_into_its_own_costumes() {
        // (both of them drawn, crouching, as the one shape)
        let package = test_content::fighters_with(&[Fighter::hero(), Fighter::rival()], |parts, _| {
            for c in parts.clips.iter_mut().filter(|c| c.class.as_ref().is_some_and(|c| c.contains("Crouch"))) { for f in &mut c.frames { *f = vec![rect(1, [-8.0, -20.0, 8.0, 0.0], [90, 20, 140])]; } }
        });
        let games = misc(&costumes());
        let mine = Imported::new("two", package, &[("misc", &games)]).copy("two-fighters");
        let dir = mine.dir.clone();
        let fighters = fighters_of(&dir);
        assert_eq!(fighters, ["hero", "rival"]);
        let package = source_of(&dir).unwrap();
        let kept = mine.json(&format!("source/{PALETTES}"));
        let file = kept["fighters"].as_object().unwrap().iter().find(|(_, f)| *f == "rival").expect("a file of the second one's colours").0.clone();
        let mut v = mine.json(&file);
        assert_eq!(v["colors"][0]["color"], "0xFFAA3C32");
        v["maps"][0]["colors"][0]["targetColor"] = json!("0xFF12FE34");
        mine.put(&file, v.to_string());
        let (copy, said) = costumes_into(&dir, &fighters, &package, &dir.join("build")).unwrap();
        assert!(said.not_written.is_empty() && !said.changed.is_empty(), "{said:?}");
        let (mut before, mut after) = (table_in(&games), table_in(&std::fs::read(copy.expect("a copy of the table")).unwrap()));
        let (was, is) = (before.remove("rival").unwrap(), after.remove("rival").unwrap());
        assert_eq!((was[0].replacements[0], is[0].replacements[0]), (0xFFAA3C32, 0xFF12FE34));
        assert!(is[0].replacements[1..] == was[0].replacements[1..] && is[1..] == was[1..], "one colour of one costume: {is:?}");
        assert!(after == before, "the other fighter's costumes, and everyone else's, as they were");
        // (nothing kept of whose it is: said, and nobody's costumes touched)
        let mut k = kept;
        k["fighters"] = json!({});
        mine.put(&format!("source/{PALETTES}"), k.to_string());
        let (copy, said) = costumes_into(&dir, &fighters, &package, &dir.join("build")).unwrap();
        assert!(copy.is_none() && said.changed.is_empty() && said.not_written.len() == 1, "{said:?}");
        // two files drawn from one of the package's pictures: painted alike they are one edit, painted
        // apart one is written and the other said, and one painted alone says what else it changes
        let marks = mine.json(&format!("source/{MEDIA}"));
        let shapes: Vec<(&String, &Value)> = marks["shapes"].as_object().unwrap().iter().map(|(k, m)| (k, &m["id"])).collect();
        let [(a, one), (b, two)] = shapes[..] else { panic!("two files: {shapes:?}") };
        assert_eq!(one, two, "of one shape");
        let paint = |rel: &str, c: [u8; 4]| paint(&dir.join(rel), c);
        let swf = swf_of(&std::fs::read(&package).unwrap());
        let said = || media_into(&dir, swf.clone(), &Default::default()).unwrap().1;
        paint(a, [255, 0, 0, 255]);
        let s = said();
        assert!(s.not_written.is_empty() && s.changed.len() == 2 && s.changed[1].contains(b.as_str()), "{s:?}");
        paint(b, [255, 0, 0, 255]);
        let s = said();
        assert!(s.not_written.is_empty() && s.changed.len() == 2, "{s:?}");
        paint(b, [0, 0, 255, 255]);
        let s = said();
        assert!(s.not_written.len() == 1 && s.changed.len() == 1, "{s:?}");
    }

    /// an entity's and a picture's files renamed in the library write nothing by themselves, and edits
    /// made to them after still go in the package
    #[test]
    fn renamed_files_are_still_what_they_were_imported_as() {
        let mine = hero().copy("renamed-files");
        let (dir, project) = (mine.dir.clone(), mine.project.clone());
        // (entities whose clips have no frame code of theirs, which is found by path elsewhere)
        let (entity, other) = ("library/entities/hero_smoke.entity".to_string(), "library/entities/hero_spark.entity".to_string());
        let (boxes, images) = kept_from_import(&dir).unwrap();
        assert!([&entity, &other].iter().all(|e| images.layers.iter().any(|k| k.entity == **e && k.read.frames.iter().any(Option::is_some)) && frame_scripts(&dir).iter().all(|s| s.entity != Path::new(e.as_str()))));
        let mv = |from: &str, to: &str| for x in ["", ".meta"] { let (f, t) = (dir.join(format!("{from}{x}")), dir.join(format!("{to}{x}"))); if f.exists() { std::fs::rename(f, t).unwrap(); } };
        // two that swapped names are each still themselves
        let swap = || { mv(&entity, "library/entities/Between.entity"); mv(&other, &entity); mv("library/entities/Between.entity", &other); };
        swap();
        let built = for_ssf2(&project).unwrap();
        assert!(built.media.is_empty() && built.media_not.is_empty() && built.boxes.is_empty() && built.boxes_not.is_empty(), "{:?} {:?} {:?}", built.media, built.media_not, built.boxes_not);
        swap();
        mv(&entity, "library/entities/Renamed.entity");
        let rel = mine.json(&format!("source/{MEDIA}"))["pictures"].as_object().unwrap().keys().next().expect("a picture").clone();
        mv(&rel, "library/sprites/renamed_pic.png");
        let built = for_ssf2(&project).unwrap();
        assert!(built.media_not.is_empty() && built.boxes_not.is_empty() && built.media.is_empty(), "{:?} {:?} {:?}", built.media_not, built.boxes_not, built.media);
        assert!(std::fs::read(&built.path).unwrap() == hero().package);
        // edited where they are now
        let f = dir.join("library/sprites/renamed_pic.png");
        let mut img = image::open(&f).unwrap().to_rgba8();
        for p in img.pixels_mut() { p.0 = [0, 255, 0, 255]; }
        img.save(&f).unwrap();
        let f = dir.join("library/entities/Renamed.entity");
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        for s in v["symbols"].as_array_mut().unwrap() { if s["type"] == "IMAGE" { s["x"] = json!(s["x"].as_f64().unwrap() + 20.0); } }
        std::fs::write(&f, v.to_string()).unwrap();
        let built = for_ssf2(&project).unwrap();
        assert!(built.media.iter().any(|m| m == "picture library/sprites/renamed_pic.png") && built.media.iter().any(|m| m.contains("Renamed.entity") && m.contains("picture frame(s)")), "{:?} {:?}", built.media, built.media_not);
        // taken out of the project: said
        std::fs::remove_file(&f).unwrap();
        let built = for_ssf2(&project).unwrap();
        assert_eq!(built.media_not.iter().filter(|m| m.starts_with(entity.as_str())).count(), 1, "{:?}", built.media_not);
        assert!(boxes.iter().all(|k| k.entity != "library/entities/Renamed.entity"));
    }

    /// the notes read are those of the project file that is open, or of the one named as its folder is
    #[test]
    fn two_project_files_in_a_folder_are_told_apart_by_which_is_open() {
        let root = std::env::temp_dir().join(format!("peptide-two-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("hero");
        std::fs::create_dir_all(&dir).unwrap();
        let of = |native: &str| json!({ "pluginMetadata": { NOTES: { "native": native } } }).to_string();
        std::fs::write(dir.join("hero.fraytools"), of("ssf2")).unwrap();
        std::fs::write(dir.join("hero copy.fraytools"), of("fraymakers")).unwrap();
        std::fs::write(dir.join("._hero.fraytools"), [0u8, 5, 22, 7]).unwrap();
        assert_eq!(native_of(&dir), Native::Ssf2);
        opened(&dir.join("hero copy.fraytools"));
        assert_eq!(native_of(&dir), Native::Fraymakers);
        opened(&dir.join("hero.fraytools"));
        assert_eq!(native_of(&dir), Native::Ssf2);
        // (the open one is written, and the other left as it was)
        let mut t = ProjectTag::load(&dir);
        t["fps"] = json!(24);
        t.save(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("hero copy.fraytools")).unwrap(), of("fraymakers"));
        assert_eq!(fps_of(&dir), 24);
        // (one that does not read is an error, never a Fraymakers project)
        std::fs::write(dir.join("hero.fraytools"), "{").unwrap();
        assert!(format!("{:#}", for_fraymakers(&dir.join("hero.fraytools")).unwrap_err()).contains("did not read"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// two scripts that say they are the same part of a fighter: the one the import kept a copy of is it
    #[test]
    fn a_copied_scripts_claim_does_not_take_the_place_of_the_imported_one() {
        let dir = std::env::temp_dir().join(format!("peptide-claims-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
        std::fs::create_dir_all(dir.join("source/stats")).unwrap();
        std::fs::write(dir.join("hero.fraytools"), json!({ "pluginMetadata": { NOTES: { "native": "ssf2", "declared": { "hero": {} } } } }).to_string()).unwrap();
        std::fs::write(dir.join("source/stats/g-Stats.as"), "{}").unwrap();
        for (file, guid) in [("Abc.as", "g-Abc"), ("CharacterStats.as", "g-Stats"), ("Zed.as", "g-Zed")] {
            std::fs::write(dir.join("library/scripts/Hero").join(format!("{file}.meta")), json!({ "guid": guid, "pluginMetadata": { NOTES: { "declared": ["hero", "stats"] } } }).to_string()).unwrap();
        }
        assert_eq!(ProjectTag::load(&dir)["declared"]["hero"]["stats"], "g-Stats");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_save_that_fails_partway_leaves_the_project_file_whole() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("peptide-cut-save-{}", std::process::id()));
        let scripts = dir.join("library/scripts/Hero");
        std::fs::create_dir_all(&scripts).unwrap();
        let project = dir.join("hero.fraytools");
        std::fs::write(&project, "{ \"version\": 16 }").unwrap();
        std::fs::write(scripts.join("Script.as.meta"), json!({ "guid": "g" }).to_string()).unwrap();
        std::fs::set_permissions(&scripts, std::fs::Permissions::from_mode(0o555)).unwrap();
        let said = ProjectTag(json!({ "native": "ssf2", "code": { "g": "HeroExt" } })).save(&dir);
        std::fs::set_permissions(&scripts, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(said.is_err());
        assert_eq!(std::fs::read_to_string(&project).unwrap(), "{ \"version\": 16 }");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// a fighter that is not written whole is an error, so nothing is put in another project's place
    #[test]
    fn a_conversion_that_cannot_write_a_fighter_fails() {
        let root = Scratch::new("cut-short");
        let ssf = test_content::write(&root.0, "rival", &Fighter::rival().package());
        let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner());
        let to = |at: &str| { let mut opts = ConvertOptions::new(&ssf); opts.output = root.0.join(at); run_conversion(opts) };
        assert!(to("free").is_ok() && root.0.join("free/rival/library/manifest.json").is_file());
        std::fs::create_dir_all(root.0.join("taken/rival")).unwrap();
        std::fs::write(root.0.join("taken/rival/library"), "a file where its library goes").unwrap();
        assert!(to("taken").is_err());
    }

    const SCRIPT: &str = "library/scripts/Hero/Script.as";

    /// an edit to a fighter's own class is in the package it exports, the call to the method it
    /// overrides with it; a method taken out or a script emptied is said, and nothing written
    #[test]
    fn an_edit_to_its_class_is_in_the_package_or_said_not_to_be() {
        let mine = hero().copy("class-edits");
        let (bytes, built) = mine.with(&[]);
        assert!(bytes == hero().package && built.not_written().is_empty(), "{:?}", built.not_written());
        // a number in a method that calls the one it overrides: the call is still there
        let code = mine.text(SCRIPT);
        assert!(code.contains("super.recover(arg0)") && code.contains("- arg0 < LIMIT"), "{code}");
        let (bytes, built) = mine.with(&[(SCRIPT, code.replace("- arg0 < LIMIT", "- arg0 < 60"))]);
        assert_eq!(built.code, ["replaced heroExt.recover"]);
        let (was, own) = (classes_in(&hero().package)["heroExt"].clone(), classes_in(&bytes)["heroExt"].clone());
        assert_eq!(own, was.replace("- arg0 < LIMIT", "- arg0 < 60"));
        assert_eq!(serde_json::to_value(ssf2_converter::declared_write::read_from(&swf_of(&bytes), "hero").unwrap()).unwrap(), serde_json::to_value(&declared_of(&mine.dir).unwrap()["hero"]).unwrap());
        // saved with a byte-order mark and Windows line ends: no change by itself, and the same edit with one
        let saved = |t: &str| format!("\u{feff}{}", t.replace('\n', "\r\n"));
        let (same, built) = mine.with(&[(SCRIPT, saved(&code))]);
        assert!(same == hero().package && built.code.is_empty() && built.not_written().is_empty(), "{:?}", built.not_written());
        assert!(mine.with(&[(SCRIPT, saved(&code.replace("- arg0 < LIMIT", "- arg0 < 60")))]).0 == bytes);
        // a method taken out, and a script emptied
        let (from, to, _) = crate::native_frames::method_span(&code, "recover").unwrap();
        for (text, said) in [(format!("{}{}", &code[..from], &code[to..]), "heroExt.recover: taken out"), ("// nothing\n".into(), "emptied")] {
            let (bytes, built) = mine.with(&[(SCRIPT, text)]);
            assert!(bytes == hero().package && built.media_not.len() == 1 && built.media_not[0].contains(said), "{:?}", built.media_not);
        }
        // for Fraymakers, the edits its package could not take are said, built anew or not
        mine.put(SCRIPT, "// nothing\n");
        for _ in 0..2 { assert!(for_fraymakers(&mine.project).unwrap().1.iter().any(|m| m.contains("emptied"))); }
    }

    /// a class with an instruction there are no words for: the rest of it can be edited, and an edit to
    /// the method that has it is said, the package keeping its own
    #[test]
    fn a_method_that_did_not_read_is_left_as_the_package_has_it() {
        let hero = Fighter::hero().edit(|h| h.members += "\n\t\tpublic function strange(arg0:*):* {\n\t\t\ttrace(12345);\n\t\t\treturn arg0.hidden;\n\t\t}\n");
        // (a property's name looked up within a thing in place of on it: the same operand, and nothing Peptide's compiler writes)
        let mut swf = swf_of(&hero.package());
        let at = swf.windows(3).position(|w| w == [0x25, 0xB9, 0x60]).expect("the number the method traces");
        let get = at + swf[at..].iter().position(|b| *b == 0x66).unwrap();
        swf[get] = 0x59;
        let made = Imported::new("hero", ssf2_converter::package_build::container(&swf), &[("other", &test_content::music())]);
        let mine = made.copy("unread");
        let tag = ProjectTag::load(&mine.dir);
        let guid = tag["code"].as_object().unwrap().iter().find(|(_, c)| *c == "heroExt").expect("its class").0;
        let script = scripts_by_guid(&mine.dir)[guid].strip_prefix(&mine.dir).unwrap().to_string_lossy().into_owned();
        let code = mine.text(&script);
        let unread = code.lines().find(|l| l.contains("/* ? */")).expect("code that did not read");
        let (bytes, built) = mine.with(&[(&script, code.replace(unread, &format!("trace(1);\n{unread}")))]);
        assert!(bytes == made.package && built.media_not.iter().any(|m| m.contains("strange") && m.contains("did not read")), "{:?}", built.media_not);
        let (bytes, built) = mine.with(&[(&script, code.replace("- arg0 < LIMIT", "- arg0 < 60"))]);
        assert!(built.code == ["replaced heroExt.recover"] && built.media_not.is_empty(), "{:?} {:?}", built.code, built.media_not);
        assert_eq!(classes_in(&bytes)["heroExt"], classes_in(&made.package)["heroExt"].replace("- arg0 < LIMIT", "- arg0 < 60"));
    }

    /// a fighter's name in the manifest and its stats in a script both go in; the two naming it
    /// differently is said, and a stats script given another id is still the one its classes name
    #[test]
    fn a_new_name_and_a_new_stat_both_go_in() {
        let mine = hero().copy("name-and-stats");
        let stats = "library/scripts/Hero/CharacterStats.as";
        let heavier = mine.text(stats).replace("weight1: 95", "weight1: 99");
        assert_ne!(heavier, mine.text(stats));
        let mut manifest = mine.json("library/manifest.json");
        manifest["content"].as_array_mut().unwrap().iter_mut().find(|c| c["type"] == "character").unwrap()["name"] = "Sparky".into();
        let named = ("library/manifest.json", manifest.to_string());
        let fighter = |bytes: &[u8]| {
            let m = ssf2_converter::model::SourceModel::read(bytes).unwrap();
            let f = m.fighters();
            (f[0].stats.get("displayName").and_then(|v| v.str()).map(str::to_string).unwrap(), f[0].stats.get("weight1").cloned().unwrap())
        };
        let weighs = |n: f64| ssf2_converter::model::declare::Value::Num(n);
        assert_eq!(fighter(&hero().package), ("Hero".into(), weighs(95.0)));
        let (bytes, built) = mine.with(&[(stats, heavier.clone()), named.clone()]);
        assert_eq!(fighter(&bytes), ("Sparky".into(), weighs(99.0)), "{:?}", built.media_not);
        let (_, built) = mine.with(&[(stats, mine.text(stats).replace("displayName: \"Hero\"", "displayName: \"Zed\"")), named]);
        assert!(built.media_not.iter().any(|m| m.contains("Sparky") && m.contains("Zed")), "{:?}", built.media_not);
        let meta = format!("{stats}.meta");
        let other = mine.text(&meta).replace("\"heroCharacterStats\"", "\"heroCharacterStats2\"");
        assert_ne!(other, mine.text(&meta));
        let (bytes, _) = mine.with(&[(stats, heavier), (&meta, other)]);
        assert_eq!(fighter(&bytes).1, weighs(99.0));
    }

    /// where each script of an animation is among its entity's keyframes, and the code it holds
    fn scripts_of(e: &Value, anim: &str) -> Vec<(usize, String)> {
        let a = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap();
        let ids: Vec<&Value> = e["layers"].as_array().unwrap().iter().filter(|l| l["type"] == "FRAME_SCRIPT" && a["layers"].as_array().unwrap().contains(&l["$id"])).flat_map(|l| l["keyframes"].as_array().unwrap()).collect();
        ids.iter().map(|id| { let k = e["keyframes"].as_array().unwrap().iter().position(|k| k["$id"] == **id).unwrap(); (k, e["keyframes"][k]["code"].as_str().unwrap().to_string()) }).collect()
    }

    /// a clip two animations show: a script changed or cleared on one of them is changed on the clip,
    /// beside what its class's script changes, and what the package has no place for is said
    #[test]
    fn a_frames_code_goes_onto_the_clip_its_animations_share() {
        let mine = hero().copy("frame-edits");
        let shown = frame_scripts(&mine.dir);
        let one = shown.iter().find(|s| s.anim == "b_up").unwrap();
        assert_eq!((one.class.as_str(), one.frames.len(), one.step), ("hero_fla.B_up_20", 8, 1));
        assert!(shown.iter().any(|s| s.anim == "b_up_air" && s.class == one.class));
        let main = one.entity.to_string_lossy().into_owned();
        let e = mine.json(&main);
        let scripts = scripts_of(&e, "b_up");
        let coded: Vec<&(usize, String)> = scripts.iter().filter(|(_, c)| !c.is_empty()).collect();
        assert_eq!(coded.iter().map(|(_, c)| c.as_str()).collect::<Vec<_>>(), ["self = SSF2API.getCharacter(this);", "self.setYSpeed(-14);", "self.toHelpless();"]);
        let (second, body) = coded[1];
        // its class's script changed as well as its frame's: both go in, and one method changed in both
        // is the animation's, which is said
        let clip = "library/scripts/Source/hero_fla_B_up_20.as";
        let text = mine.text(clip);
        let end = text.rfind("\t}\n}").unwrap();
        let member = |m: &str| format!("{}\n\t\t{m}\n{}", &text[..end], &text[end..]);
        let mut both = e.clone();
        both["keyframes"][*second]["code"] = format!("trace(\"frame\");\n{body}").into();
        let (bytes, built) = mine.with(&[(&main, both.to_string()), (clip, member("public function extra():void { trace(\"class\"); }"))]);
        let made = classes_in(&bytes)[&one.class].clone();
        assert!(made.contains("frame2():* {\n\t\t\ttrace(\"frame\");\n\t\t\tself.setYSpeed(-14);\n\t\t}") && made.contains("trace(\"class\")"), "{made}");
        assert_eq!(built.media_not, [crate::native_marks::beside(&format!("{main} b_up_air"), &["b_up"])]);
        let (bytes, built) = mine.with(&[(&main, both.to_string()), (clip, member("internal function frame2():* { trace(\"class\"); }"))]);
        let made = classes_in(&bytes)[&one.class].clone();
        assert!(made.contains("trace(\"frame\")") && !made.contains("trace(\"class\")") && built.media_not.iter().any(|m| m.contains("changed in its script and on its animation")), "{:?}", built.media_not);
        // cleared: the clip runs nothing there
        let mut none = e.clone();
        none["keyframes"][*second]["code"] = "".into();
        let (bytes, built) = mine.with(&[(&main, none.to_string())]);
        assert_eq!(built.code, ["replaced hero_fla.B_up_20.constructor"], "{:?}", built.media_not);
        assert!(classes_in(&bytes)[&one.class].contains("addFrameScript(0, frame1, 7, frame8);"));
        // a script past the clip's end, and an animation the package has no clip for
        let mut e = e;
        let last = scripts.last().unwrap().0;
        e["keyframes"][last]["length"] = json!(e["keyframes"][last]["length"].as_u64().unwrap() + 8);
        let id = e["keyframes"][last]["$id"].clone();
        e["keyframes"].as_array_mut().unwrap().push(json!({ "$id": "late", "type": "FRAME_SCRIPT", "length": 1, "code": "self.endAttack();" }));
        for l in e["layers"].as_array_mut().unwrap() { if l["keyframes"].as_array().unwrap().contains(&id) { l["keyframes"].as_array_mut().unwrap().push("late".into()); } }
        e["animations"].as_array_mut().unwrap().push(json!({ "$id": "new", "name": "b_up_copy", "layers": [] }));
        let (_, built) = mine.with(&[(&main, e.to_string())]);
        assert!(built.media_not.iter().any(|m| m.contains("b_up frame") && m.contains("past the end")), "{:?}", built.media_not);
        assert!(built.media_not.iter().any(|m| m.contains("b_up_copy: a new animation")), "{:?}", built.media_not);
    }

    /// another entity's file renamed, its animation renamed, and code changed on it: the code is in, the
    /// names are said. a new sound is played by the id its `.meta` gives it
    #[test]
    fn a_renamed_entitys_code_and_a_new_sound_go_in() {
        let mine = hero().copy("entity-edits");
        let shown = frame_scripts(&mine.dir);
        let shot = shown.iter().find(|s| s.class == "hero_fla.Flying_40" && !scripts_of(&mine.json(&s.entity.to_string_lossy()), &s.anim).iter().all(|(_, c)| c.is_empty())).expect("the shot's clip");
        let rel = shot.entity.to_string_lossy().into_owned();
        let mut e = mine.json(&rel);
        let (k, code) = scripts_of(&e, &shot.anim).into_iter().find(|(_, c)| !c.is_empty()).unwrap();
        assert_eq!(code, "trace(\"flying\");");
        e["keyframes"][k]["code"] = format!("{code}\nvar more = 1;").into();
        e["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["$id"] == shot.id.as_str()).unwrap()["name"] = "another".into();
        let away = mine.root.0.join("away.entity");
        std::fs::rename(mine.dir.join(&rel), &away).unwrap();
        let (_, built) = mine.with(&[("library/entities/Another.entity", e.to_string())]);
        assert_eq!(built.code, ["replaced hero_fla.Flying_40.frame2"], "{:?}", built.media_not);
        assert!(built.media_not.iter().any(|m| m.contains("Another.entity another: the package keeps its name")) && !built.media_not.iter().any(|m| m.contains("new entity")), "{:?}", built.media_not);
        assert!(!built.media.iter().any(|m| m.ends_with(": new")), "none of its pictures is a new one: {:?}", built.media);
        // (and taken out)
        assert!(for_ssf2(&mine.project).unwrap().media_not.iter().any(|m| *m == format!("{rel}: taken out, but it stays in the package")));
        std::fs::rename(&away, mine.dir.join(&rel)).unwrap();
        // a sound whose name ends in capitals, and the id its `.meta` gives it
        std::fs::create_dir_all(mine.dir.join("library/audio")).unwrap();
        ssf2_converter::sound_extractor::write_wav(&test_content::tone(600.0, 0.1), &mine.dir.join("library/audio/Boop.WAV")).unwrap();
        for id in ["boop", "kaboom"] {
            let (bytes, built) = mine.with(&[("library/audio/Boop.WAV.meta", json!({ "id": id, "guid": "g-boop" }).to_string())]);
            assert_eq!(built.media, [format!("sound {id}: new")]);
            assert!(ssf2_converter::sound_extractor::sound_names_in_movie(&swf_of(&bytes)).contains(&id.to_string()));
        }
        // (and one kept as ogg, as a converted sound is)
        std::fs::remove_file(mine.dir.join("library/audio/Boop.WAV")).unwrap();
        ssf2_converter::sound_extractor::write_ogg(&test_content::tone(600.0, 0.1), "chime", &mine.dir.join("library/audio/chime.ogg")).unwrap();
        let (bytes, built) = mine.with(&[]);
        assert_eq!(built.media, ["sound chime: new"]);
        assert!(ssf2_converter::sound_extractor::sound_names_in_movie(&swf_of(&bytes)).contains(&"chime".to_string()));
    }

    /// a fighter's edited colours go in a copy of the game's costume table, exported beside the
    /// package, and only that file is cleared again
    #[test]
    fn edited_colours_are_exported_beside_the_package() {
        let games = misc(&costumes());
        let mine = Imported::new("hero", Fighter::hero().package(), &[("misc", &games)]).copy("colours");
        let palettes = "library/costumes.palettes";
        assert_eq!(palettes_of(&mine.dir).unwrap().keys().collect::<Vec<_>>(), [palettes]);
        let plain = mine.text(palettes);
        let mut colours = mine.json(palettes);
        assert_eq!(colours["maps"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Default", "Alt 1", "Alt 2", "Alt 3", "Red", "Green", "Blue"]);
        colours["maps"][0]["colors"][0]["targetColor"] = "0xFF12FE34".into();
        let colours = colours.to_string();
        let export = || export_ssf(&mine.project, false).unwrap().built;
        let copy = mine.dir.join("build/misc.ssf");
        mine.put(palettes, &colours);
        let built = export();
        assert!(built.costumes.is_some() && built.colours_not.is_empty(), "{:?}", built.colours_not);
        let (mut was, mut is) = (table_in(&games), table_in(&std::fs::read(&copy).unwrap()));
        assert_eq!(is.remove("hero").unwrap()[0].replacements[0], 0xFF12FE34);
        was.remove("hero");
        assert!(is == was, "the others' as they were");
        // (another table of the game's: the colours go in that one)
        let mut other = games.clone();
        other.push(0);
        mine.put("source/beside/misc.ssf", other);
        assert!(!mine.dir.join("source/from").exists() && for_ssf2(&mine.project).unwrap().made && !for_ssf2(&mine.project).unwrap().made);
        mine.put("build/mine.ssf", "mine");
        mine.put(palettes, &plain);
        export();
        assert!(mine.dir.join("build/mine.ssf").is_file() && !copy.exists());
        // (one the user changed since is theirs)
        mine.put(palettes, &colours);
        export();
        assert!(copy.is_file());
        mine.put("build/misc.ssf", "by hand");
        mine.put(palettes, &plain);
        export();
        assert_eq!(mine.text("build/misc.ssf"), "by hand");
    }

    /// each publish folder gets the form its id says, one the user has yet to allow nothing, and one
    /// of no form nothing either
    #[test]
    fn each_publish_folder_gets_the_form_its_id_says() {
        let mine = hero().copy("folders");
        let away = mine.root.0.join("made/away");
        std::fs::create_dir_all(&away).unwrap();
        let folders = |v: Value| { let mut f: Value = serde_json::from_str(&std::fs::read_to_string(&mine.project).unwrap()).unwrap(); f["publishFolders"] = v; std::fs::write(&mine.project, f.to_string()).unwrap(); };
        folders(json!([{ "id": "DAT", "path": "build/a" }, { "id": "ssf0", "path": "build/b" }, { "id": "swf12", "path": "build/b" }, { "id": "dat1", "path": "../away" }, { "id": "build0", "path": "build/c" }]));
        let out = export_ssf(&mine.project, false).unwrap();
        let first = |f: &Path| std::fs::read(f).unwrap()[..3].to_vec();
        assert_eq!(out.wrote.len(), 3);
        assert!(first(&out.wrote[0])[0] == 0x78 && first(&out.wrote[1])[1..] == *b"WS" && first(&out.wrote[2])[1..] == *b"WS");
        assert_eq!(swf_of(&std::fs::read(&out.wrote[0]).unwrap()), std::fs::read(&out.wrote[2]).unwrap());
        assert!(out.wrote[1].extension().unwrap() == "ssf" && out.wrote[2].extension().unwrap() == "swf" && !mine.dir.join("build/c").exists());
        // (one skipped, and that the name the game reads isn't known with no game to look in)
        assert!(out.skipped.len() == 2 && out.skipped[0].starts_with("SSF2 wasn't found") && crate::pack::to_ask(&mine.project).len() == 1 && std::fs::read_dir(&away).unwrap().next().is_none());
        assert_eq!(export_ssf(&mine.project, true).unwrap().wrote.len(), 4);
        // (a project that names none has it where it always went)
        folders(json!([{ "id": "build0", "path": "./build" }]));
        assert_eq!(export_ssf(&mine.project, false).unwrap().wrote, [mine.dir.join("export").join(out.built.path.file_name().unwrap())]);
    }
}

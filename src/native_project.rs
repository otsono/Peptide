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

const TAG: &str = "peptide.json";

/// held while a fighter's conversion runs. what an import has a conversion record (what the
/// package declares, its frames, boxes and pictures) is kept for the whole program, so a second
/// conversion running beside it would record into it too
static CONVERTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// what the last conversion to Fraymakers found no package carrying, beside its output
const MISSING: &str = "missing.json";

/// `peptide.json`: how Peptide keeps a project, read once. what Peptide reads in it by name has a
/// method here; what an import or a publish records for itself is reached by key (`tag["stage"]`).
/// a file that is missing or unreadable reads as empty: a project native to Fraymakers, tested with
/// the game's defaults
pub struct ProjectTag(Value);

impl ProjectTag {
    pub fn load(project_dir: &Path) -> Self {
        ProjectTag(std::fs::read_to_string(project_dir.join(TAG)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null))
    }

    pub fn save(&self, project_dir: &Path) -> Result<()> {
        Ok(std::fs::write(project_dir.join(TAG), serde_json::to_string_pretty(&self.0)?)?)
    }

    /// the game the project's code is written for (Fraymakers, where nothing says otherwise)
    pub fn native(&self) -> Native {
        if matches!(self.0["native"].as_str(), Some("ssf2")) { Native::Ssf2 } else { Native::Fraymakers }
    }

    /// the package a project native to SSF2 publishes from, in its folder
    pub fn source(&self, project_dir: &Path) -> Result<PathBuf> {
        Ok(project_dir.join(self.0["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?))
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
    let (_, renamed) = label_renames(project_dir);
    for s in &mut shown { if let Some(now) = renamed.get(&s.anim) { s.anim = now.clone(); } }
    shown
}

/// the fighter's own timeline, and each of its labels whose animation the project has renamed (the
/// label as imported, to the animation's name now)
fn label_renames(project_dir: &Path) -> (Option<u16>, std::collections::BTreeMap<String, String>) {
    let t = ProjectTag::load(project_dir);
    let l = &t["labels"];
    let mut out = std::collections::BTreeMap::new();
    let Some(entity) = l["entity"].as_str() else { return (None, out) };
    let Some(json) = std::fs::read_to_string(project_dir.join(entity)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return (None, out) };
    for a in json["animations"].as_array().into_iter().flatten() {
        let (Some(id), Some(now)) = (a["$id"].as_str(), a["name"].as_str()) else { continue };
        if let Some(was) = l["ids"][id].as_str() { if was != now && !now.is_empty() { out.insert(was.to_string(), now.to_string()); } }
    }
    (l["clip"].as_u64().map(|c| c as u16), out)
}

/// a project native to SSF2 imported before its animations carried their clips' frame code: the
/// package read again for which clip each animation shows, and that code put on its frames. once.
pub fn frame_scripts_ensure(project_dir: &Path) -> Result<()> {
    let mut t = ProjectTag::load(project_dir);
    if t.native() != Native::Ssf2 || !t["frameScripts"].is_null() { return Ok(()) }
    let source = t.source(project_dir)?;
    let staging = std::env::temp_dir().join(format!("peptide-frames-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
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
    let staging = std::env::temp_dir().join(format!("peptide-boxes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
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
/// said, the fighter's under the name `package` declares for it. a fighter the table has nothing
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
    // (the slots that stand for the portrait's own colours)
    let portrait: std::collections::BTreeMap<String, u32> = kept.and_then(|k| serde_json::from_value(k["portrait"].clone()).ok()).unwrap_or_default();
    let edited: Vec<(&String, &Value)> = now.iter().filter(|(k, v)| was.get(*k) != Some(*v)).collect();
    if edited.is_empty() { return Ok((None, said)) }
    let Some(fighter) = fighters.first() else { return Ok((None, said)) };
    // (the name its stats give it, which its costumes are filed under; the package's id for it otherwise)
    let fighter = &std::fs::read(package).ok().and_then(|b| ssf2_converter::model::SourceModel::read(&b).ok())
        .and_then(|m| { let f = m.fighters().into_iter().find(|f| f.getter.to_lowercase() == format!("get{}", fighter.to_lowercase()))?; Some(f.stats.get("statsName")?.str()?.to_string()) })
        .unwrap_or_else(|| fighter.clone());
    let from = ProjectTag::load(dir)["from"].as_str().map(PathBuf::from);
    // (the table beside where the package came from, else the linked game's own)
    let Some(table) = from.as_ref().and_then(|f| f.parent()).and_then(ssf2_converter::costume_write::table_near)
        .or_else(|| crate::config::Config::load().ssf2_app().as_deref().and_then(ssf2_converter::shared_packages::data_of).as_deref().and_then(ssf2_converter::costume_write::table_near)) else {
        said.not_written.push(format!("the colours: no costume table of the game's beside {}, and none in a linked game", from.map(|f| f.display().to_string()).unwrap_or_else(|| "where the package was imported from".into())));
        return Ok((None, said));
    };
    let mut bytes = std::fs::read(&table).with_context(|| format!("reading the game's costume table {}", table.display()))?;
    let mut any = false;
    for (path, palettes) in edited {
        let Some(old) = was.get(path) else { said.not_written.push(format!("{path}: a palette the import did not make")); continue };
        let (next, w) = ssf2_converter::costume_write::write(&bytes, fighter, old, palettes, &portrait).with_context(|| format!("putting {path} in the costume table"))?;
        if let Some(next) = next { bytes = next; any = true; }
        said.changed.extend(w.changed.into_iter().map(|c| format!("{path}: {c}")));
        said.not_written.extend(w.not_written.into_iter().map(|c| format!("{path}: {c}")));
    }
    if !any { return Ok((None, said)) }
    let out = out_dir.join(table.file_name().ok_or_else(|| anyhow!("the costume table has no file name"))?);
    std::fs::create_dir_all(out_dir)?;
    crate::platform::write_atomic(&out, bytes)?;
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
    let mut pics = serde_json::Map::new();
    for (rel, id) in pictures {
        let f = dir.join(rel);
        let Ok((w, h)) = image::image_dimensions(&f) else { continue };
        let mut m = mark_of(&f);
        m["id"] = json!(id);
        m["size"] = json!([w, h]);
        pics.insert(rel.clone(), m);
    }
    // (and each picture drawn from one of its shapes: the shape, and where the picture sits in it)
    let drawn: serde_json::Map<String, Value> = shapes.iter().filter(|(rel, _)| dir.join(rel).exists())
        .map(|(rel, (id, at))| { let mut m = mark_of(&dir.join(rel)); m["id"] = json!(id); m["at"] = json!([at.0, at.1]); (rel.clone(), m) }).collect();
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
    if let Some(pics) = was["pictures"].as_object() {
        for (rel, mark) in pics {
            let f = dir.join(rel);
            if !f.exists() { said.not_written.push(format!("{rel}: taken out, but the package's animations still show it")); continue }
            if !moved(&f, mark) { continue }
            let (Some(id), Some(size)) = (mark["id"].as_u64().and_then(|i| u16::try_from(i).ok()), mark["size"].as_array()) else { continue };
            let size = (size.first().and_then(Value::as_u64).unwrap_or(0) as u32, size.get(1).and_then(Value::as_u64).unwrap_or(0) as u32);
            if sizes.get(&id) != Some(&size) { said.not_written.push(format!("{rel}: the package's picture {id} is not the one it was imported from")); continue }
            let img = image::open(&f).with_context(|| format!("reading {}", f.display()))?.to_rgba8();
            if img.dimensions() != size {
                said.not_written.push(format!("{rel}: now {}x{}, and the package's shapes paint it at {}x{}", img.width(), img.height(), size.0, size.1));
                continue;
            }
            media.pictures.insert(id, img);
            said.changed.push(format!("picture {rel}"));
        }
    }
    // (a picture drawn from one of its shapes: the shape drawn again as the picture, where the picture sat in it)
    for (rel, mark) in was["shapes"].as_object().into_iter().flatten() {
        let f = dir.join(rel);
        if !f.exists() { said.not_written.push(format!("{rel}: taken out, but the package's animations still show it")); continue }
        if !moved(&f, mark) { continue }
        let (Some(id), Some(at)) = (mark["id"].as_u64().and_then(|i| u16::try_from(i).ok()), mark["at"].as_array()) else { continue };
        let at = (at.first().and_then(Value::as_f64).unwrap_or(0.0), at.get(1).and_then(Value::as_f64).unwrap_or(0.0));
        media.repaint.insert(id, (image::open(&f).with_context(|| format!("reading {}", f.display()))?.to_rgba8(), at));
        said.changed.push(format!("picture {rel}"));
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
    bail!("a {} project cannot have {feature}: {} files do not carry it", format_of(project_dir), format_of(project_dir))
}

/// a project converted for Fraymakers is marked as native to it, with where it came from.
pub fn mark_fraymakers(project_dir: &Path, input: &Path) {
    let _ = ProjectTag(json!({ "native": Native::Fraymakers.name(), "from": input.display().to_string() })).save(project_dir);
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
        let file = files.get(guid).ok_or_else(|| anyhow!("{TAG} names a stats script that is not in the library (guid {guid})"))?;
        let file = if as_imported { project_dir.join("source/stats").join(format!("{guid}.as")) } else { file.clone() };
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
            for (anim, list) in said.entries() { d.attacks.entry(ssf2_converter::abc_parser::normalize_attack_name(anim)).or_insert_with(|| AttackData { hitboxes: Vec::new(), stats: Default::default(), source: anim.clone() }).hitboxes = boxes(&rel, whole, list)?; }
        }
        if let Some((rel, said)) = read(as_imported, &at["attacks"])? {
            for (anim, stats) in said.entries() {
                d.attacks.entry(ssf2_converter::abc_parser::normalize_attack_name(anim)).or_insert_with(|| AttackData { hitboxes: Vec::new(), stats: Default::default(), source: anim.clone() }).stats =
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
            let kept: Value = serde_json::from_str(&std::fs::read_to_string(project_dir.join("source/declared").join(format!("{fighter}.json"))).with_context(|| format!("reading what {fighter}'s package declared as imported"))?)?;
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
    if !at.is_object() { bail!("{TAG} keeps no stats scripts for {fighter}"); }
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
        let guid = guid.as_str().ok_or_else(|| anyhow!("{TAG} names no script for {what}"))?;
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

/// the value with each field an object states twice kept once, as the last of them: the one the
/// object ends up with
fn said_once(v: &ssf2_converter::model::declare::Value) -> ssf2_converter::model::declare::Value {
    use ssf2_converter::model::declare::Value as Said;
    match v {
        Said::Obj(kv) => Said::Obj(kv.iter().enumerate().filter(|(i, (k, _))| !kv[i + 1..].iter().any(|(later, _)| later == k)).map(|(_, (k, x))| (k.clone(), said_once(x))).collect()),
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
    let read = |guid: &Value| -> Result<Option<(String, Said)>> {
        let Some(guid) = guid.as_str() else { return Ok(None) };
        let file = files.get(guid).ok_or_else(|| anyhow!("{TAG} names a stats script that is not in the library (guid {guid})"))?;
        let from = if kept { project_dir.join("source/stats").join(format!("{guid}.as")) } else { file.clone() };
        let rel = from.strip_prefix(project_dir).unwrap_or(&from).to_string_lossy().replace('\\', "/");
        let said = as3c::literal::value(&std::fs::read_to_string(&from).with_context(|| format!("reading {rel}"))?).map_err(|e| anyhow!("{rel}: {e}"))?;
        Ok(script_id(file).map(|id| (id, said)))
    };
    for at in t["declared"].as_object().into_iter().flatten().map(|(_, at)| at).filter(|at| at["whole"] == true) {
        if let Some((id, said)) = read(&at["stats"])? { out.insert(id, as3c::literal::text(&said, 0)); }
        if let Some((id, said)) = read(&at["items"])? { out.insert(id, as3c::literal::text(&said, 0)); }
        if let (Some((id, own)), Some((_, boxes))) = (read(&at["attacks"])?, read(&at["hitboxes"])?) { out.insert(id, as3c::literal::text(&said_stated(&own, &boxes), 0)); }
        for p in at["projectiles"].as_object().into_iter().flatten().map(|(_, p)| p) {
            if let (Some((id, own)), Some((_, boxes))) = (read(&p["stats"])?, read(&p["hitboxes"])?) { out.insert(id, as3c::literal::text(&said_stated(&own, &boxes), 0)); }
        }
    }
    Ok(out)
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
    // the class that hands the game the fighter: its method named for the fighter returns the four
    let bundle = format!("get{fighter}").to_lowercase();
    let mut found = None;
    for e in std::fs::read_dir(&classes).into_iter().flatten().flatten() {
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        if !text.contains("cData") { continue; }
        let said: Vec<as3c::literal::Stated> = as3c::literal::stated(&text).into_iter().filter(|s| s.method.to_lowercase() == bundle).collect();
        let Some(method) = said.iter().find(|s| s.var.is_none() && s.value.get("cData").is_some()).map(|s| s.method.clone()) else { continue };
        found = Some((e.path().file_stem().unwrap_or_default().to_string_lossy().into_owned(), method, said));
        break;
    }
    let Some((main, method, said)) = found else { return Ok(false) };
    let returned = &said.iter().find(|s| s.var.is_none()).ok_or_else(|| anyhow!("{main} returns nothing for {fighter}"))?.value;
    // (each of the four is a variable the method gave a stated value, or nothing)
    let part = |key: &str| -> Option<Said> {
        match returned.get(key)? {
            Said::Class(var) => said.iter().rfind(|s| s.var.as_deref() == Some(var)).map(|s| said_once(&s.value)),
            Said::Null => Some(Said::Null),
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
    t.save(project_dir)?;
    let as_imported = project_dir.join("source/stats");
    std::fs::create_dir_all(&as_imported)?;
    for (guid, _, _) in &put { std::fs::copy(&files[guid], as_imported.join(format!("{guid}.as")))?; }
    // (and the numbers the import read from the package, which a conversion of the project starts from)
    std::fs::create_dir_all(project_dir.join("source/declared"))?;
    std::fs::write(project_dir.join("source/declared").join(format!("{fighter}.json")), serde_json::to_string(numbers)?)?;
    // the classes that state these values name the scripts for them: the one that hands them to
    // the game, where it gives each to a variable, and the fighter's own, where a method of the
    // game's own name for one of the four returns it (all of it, or some of what the scripts hold)
    let own_class = stats.get("classAPI").and_then(|v| v.class()).map(str::to_string);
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
                for key in ["cData", "aData", "pData", "iData"] {
                    let Some(site) = returned.value.get(key).and_then(|v| v.class()).and_then(|var| said.iter().rfind(|s| s.method == method && s.var.as_deref() == Some(var))) else { continue };
                    if let Some((_, _, as_named)) = named.iter().find(|(_, whole, _)| said_within(&said_once(&site.value), whole) && said_within(whole, &said_once(&site.value))) { sites.push((site.at, as_named.clone())); }
                }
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
    if native { return import_into(opts, Some(replace)); }
    let (from, output) = (opts.input.clone(), opts.output.clone());
    let staging = output.join(format!(".convert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    opts.output = staging.clone();
    let done = (|| -> Result<ConversionSummary> {
        if other { ssf2_converter::progress::step(0.1, "Reading the music"); }
        let music = if other { ssf2_converter::stage_emit::emit_music(&opts.input, &staging)? } else { None };
        let mut summary = match music {
            Some((dir, file)) => ConversionSummary { project_dir: dir, characters: Vec::new(), multi_char: false, project_id: None, fraytools_files: vec![file], log_blocks: Vec::new(), warnings: Vec::new(), missing: Default::default() },
            None if stage => stage_new(&opts, &staging)?,
            None => { let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner()); run_conversion(opts)? }
        };
        let made: Vec<PathBuf> = std::fs::read_dir(&staging)?.filter_map(|e| e.ok()).map(|e| e.path())
            .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
        if made.is_empty() { bail!("the conversion made no project"); }
        if other { for p in &made { drop_made_up_fighter(p, &mut summary)?; } }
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
            let _ = std::fs::remove_file(&of);
            let _ = std::fs::remove_file(format!("{}.meta", of.display()));
        }
    }
    // (a folder its scripts were in, left empty)
    for entry in std::fs::read_dir(made.join("library/scripts")).into_iter().flatten().flatten() {
        let _ = std::fs::remove_dir(entry.path());
    }
    summary.characters.clear();
    summary.warnings.retain(|w| !w.contains("no fighter script") && !w.contains("attacks map is empty"));
    Ok(())
}

/// an SSF2 stage converted to a Fraymakers project in `out`
fn stage_new(opts: &ConvertOptions, out: &Path) -> Result<ConversionSummary> {
    if let Some(game) = &opts.game { ssf2_converter::shared_packages::note_game(game); }
    ssf2_converter::progress::step(0.0, "Reading the stage");
    let mut model = ssf2_converter::parse_stage(&opts.input)?;
    ssf2_converter::progress::step(0.5, "Writing the stage");
    crate::ssf2::stage_id(&mut model, opts.id.clone());
    if let Some(name) = &opts.display_name { model.display_name = name.clone(); }
    let (dir, fraytools) = ssf2_converter::emit_stage(&model, out)?;
    Ok(ConversionSummary { project_dir: dir, characters: Vec::new(), multi_char: false, project_id: Some(model.id.clone()),
        fraytools_files: vec![fraytools], log_blocks: Vec::new(), warnings: model.warnings.clone(), missing: Default::default() })
}

/// a project kept in SSF2's code made into a new project in Fraymakers code: the package it
/// publishes, edits included, converted (`for_fraymakers`), put in `output` under its own name with
/// `-fraymakers` after it. the project itself is left as it is
pub fn convert_project(project: &Path, output: &Path, replace: bool, packages: &[PathBuf]) -> Result<ConversionSummary> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| anyhow!("the project has no folder name"))?;
    if native_of(dir) != Native::Ssf2 { bail!("{folder} is in Fraymakers code already"); }
    // (files picked for what it borrows are kept with the project, beside any picked before)
    if !packages.is_empty() {
        let mut t = ProjectTag::load(dir);
        let mut kept: Vec<String> = t["packages"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect();
        for p in packages { let p = p.display().to_string(); if !kept.contains(&p) { kept.push(p); } }
        t["packages"] = json!(kept);
        t.save(dir)?;
    }
    ssf2_converter::progress::step(0.02, "Publishing the package");
    let built = { let _part = ssf2_converter::progress::part(0.05, 0.9); for_fraymakers(project)? };
    ssf2_converter::progress::step(0.9, "Putting the project in place");
    let from = built.parent().ok_or_else(|| anyhow!("the translation has no folder"))?;
    let name = format!("{folder}-fraymakers");
    let dest = output.join(&name);
    if dest.exists() && !replace { bail!("{PROJECT_EXISTS}{name}"); }
    let staging = output.join(format!(".convert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let done = (|| -> Result<ConversionSummary> {
        let made = staging.join(&name);
        copy_tree(from, &made, &|_| false)?;
        mark_fraymakers(&made, &source_package(dir)?);
        let custom = crate::config::Config::load().fraymakers_root().map(|r| r.join("custom")).filter(|c| c.is_dir());
        let warnings = carry_test(dir, &made, custom.as_deref());
        swap_in(&made, &dest)?;
        let file = dest.join(built.file_name().ok_or_else(|| anyhow!("the translation has no project file"))?);
        let missing = std::fs::read_to_string(dir.join("build/translated").join(MISSING)).ok()
            .and_then(|m| serde_json::from_str::<Value>(&m).ok()).map(|m| ssf2_converter::Missing {
                costumes: m["costumes"].as_bool().unwrap_or(false),
                borrowed: m["borrowed"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect(),
                searched_game: m["searched_game"].as_bool().unwrap_or(false),
            }).unwrap_or_default();
        Ok(ConversionSummary { project_dir: dest, characters: fighters_of(dir), multi_char: false, project_id: None,
            fraytools_files: vec![file], log_blocks: Vec::new(), warnings, missing })
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// import an SSF2 package as a project native to SSF2: the structure in the editor's format, the
/// package's own code in place of scripts, the package kept in `source/`. the options are a
/// conversion's. a Fraymakers-native project already at the destination is left alone.
pub fn import(opts: ConvertOptions) -> Result<ConversionSummary> { import_into(opts, None) }

/// `import`, or with `replace` given, the app's way: a project already at the destination, of
/// either kind, is replaced only when `replace` says so
fn import_into(mut opts: ConvertOptions, replace: Option<bool>) -> Result<ConversionSummary> {
    let (input, output) = (opts.input.clone(), opts.output.clone());
    let kind = kind_of(&input);
    let stage = kind == Some(ssf2_converter::classify::AssetKind::Stage);
    let other = stage || kind == Some(ssf2_converter::classify::AssetKind::Other);
    let staging = output.join(format!(".import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let stage_opts = opts.clone();
    opts.output = staging.clone();
    let done = (|| -> Result<ConversionSummary> {
        // (what the package declares is written out as the conversion reads it)
        let declared = staging.join(".declared");
        let (mut summary, shown, labels) = {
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
            (s, (ssf2_converter::frame_map::take(), (ssf2_converter::box_map::take(), ssf2_converter::palette_gen::take_portrait_slots(), ssf2_converter::image_extractor::take_pictures(), ssf2_converter::image_map::take()), ssf2_converter::image_extractor::take_shapes(), ssf2_converter::declared::links()), ssf2_converter::kept::order())
        };
        let (shown, (reads, portrait, pictures, (image_reads, painters)), shapes, links) = shown;
        let made = project_folder(&summary);
        let rel = made.strip_prefix(&staging).map_err(|_| anyhow!("the conversion wrote outside its folder"))?.to_path_buf();
        if rel.as_os_str().is_empty() { bail!("import: this package converts into several projects; import one fighter of it with --name"); }
        let dest = output.join(&rel);
        if replace == Some(false) && dest.exists() { bail!("{PROJECT_EXISTS}{}", rel.display()); }
        if replace.is_none() && dest.exists() && native_of(&dest) != Native::Ssf2 {
            bail!("import: {} already holds a project native to Fraymakers. import under another id (--id), or move that project", dest.display());
        }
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
                project_dir: dir, characters: Vec::new(), multi_char: false, project_id: None, fraytools_files: vec![file], log_blocks: Vec::new(), warnings: Vec::new(), missing: Default::default() })))?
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
        for (name, d) in &declared_said {
            let fighter = record.entry(name.clone()).or_insert_with(|| json!({ "projectiles": {} }));
            let mut homeless: Vec<(Vec<&str>, String)> = ["stats", "attacks", "hitboxes"].iter().filter(|part| fighter[**part].is_null()).map(|part| (vec![*part], format!("{name}_{part}"))).collect();
            for p in d.projectiles.keys() {
                homeless.extend(["stats", "hitboxes"].iter().filter(|part| fighter["projectiles"][p][**part].is_null()).map(|part| (vec!["projectiles", p.as_str(), *part], format!("{p}_{part}"))));
            }
            for (path, stem) in homeless {
                let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
                let file = source.join(format!("{stem}.as"));
                let guid = ssf2_converter::uuid_gen::det_uuid(&format!("declared:{stem}"));
                std::fs::write(&file, NO_CODE)?;
                std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                    "export": false, "guid": guid, "id": format!("source_{stem}"),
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
        for block in &swf.abc_blocks {
            let Ok(found) = ssf2_converter::as3_source::classes(block) else { continue };
            for class in found {
                let name: String = class.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
                if name.is_empty() { continue; }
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
                let (file, guid) = match home {
                    Some((file, guid)) => (file.clone(), guid.clone()),
                    None => {
                        // (a class with nothing of its own to edit, as a linked picture's or sound's is, stays in the package as it is)
                        let others = text.matches("function ").count() - usize::from(text.contains(&format!("function {short}(")));
                        let ctor_does = crate::native_frames::method_span(&text, &short).is_some_and(|(_, _, body)| text[body].lines().map(str::trim)
                            .any(|l| !l.is_empty() && !l.starts_with("super(") && !l.starts_with("addFrameScript(")));
                        if others == 0 && !ctor_does { continue; }
                        let file = source.join(format!("{name}.as"));
                        let guid = ssf2_converter::uuid_gen::det_uuid(&format!("source:{}", class.name));
                        std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                            "export": false, "guid": guid, "id": format!("source_{name}"),
                            "language": crate::native_frames::LANGUAGE, "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
                        (file, guid)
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
        let kept_boxes = ssf2_converter::box_map::keep(&reads.0, &reads.1, &entities);
        // (and each picture of each animation, and the placement it came from)
        std::fs::write(kept.join(IMAGES), serde_json::to_string(&ssf2_converter::image_map::keep(&image_reads, &painters, &entities))?)?;
        std::fs::write(kept.join(BOXES), serde_json::to_string(&kept_boxes)?)?;
        // (and its colours, so publishing can tell an edited costume from one left alone)
        std::fs::write(kept.join(PALETTES), serde_json::to_string(&json!({ "files": palettes_of(&made)?, "portrait": portrait }))?)?;
        // (and its pictures and sounds, so publishing can tell an edited one from one left alone)
        std::fs::write(kept.join(MEDIA), serde_json::to_string(&media_marks(&made, &pictures, &shapes))?)?;
        let file = input.file_name().ok_or_else(|| anyhow!("the input has no file name"))?;
        std::fs::write(kept.join(file), &raw)?;
        let mut said = json!({
            "native": Native::Ssf2.name(), "source": format!("source/{}", file.to_string_lossy()), "from": std::fs::canonicalize(&input).unwrap_or(input.clone()).display().to_string(), "classes": classes, "frameScripts": shown, "fps": PACKAGE_FPS,
            "declared": record, "code": code });
        // (and the files picked for what it borrows, which its conversion to Fraymakers searches too)
        if !stage_opts.packages.is_empty() {
            said["packages"] = json!(stage_opts.packages.iter().map(|p| p.display().to_string()).collect::<Vec<_>>());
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
        ProjectTag(said).save(&made)?;
        // what the package declares, in the stats scripts the tag now names
        for (fighter, d) in &declared_said {
            declared_put(&made, fighter, d)?;
            said_whole(&made, fighter, d)?;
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

/// `made` put where `dest` is. the project already there is moved aside first and only deleted
/// once the new one is in place, so a rename that fails leaves the old project where it was.
fn swap_in(made: &Path, dest: &Path) -> Result<()> {
    if !dest.exists() { return Ok(std::fs::rename(made, dest)?); }
    let mut aside = dest.as_os_str().to_os_string();
    aside.push(".old");
    let aside = PathBuf::from(aside);
    // (one left over from a swap cut short is the older of the two, so it goes)
    if aside.exists() { std::fs::remove_dir_all(&aside)?; }
    std::fs::rename(dest, &aside)?;
    if let Err(e) = std::fs::rename(made, dest) {
        // (put the old one back: the import failed, the project did not)
        let _ = std::fs::rename(&aside, dest);
        return Err(e.into());
    }
    let _ = std::fs::remove_dir_all(&aside);
    Ok(())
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
    if !t.0.is_object() { bail!("{TAG} did not read"); }
    t["clips"][folder] = serde_json::to_value(def)?;
    Ok((dir.join(TAG), serde_json::to_string_pretty(&t.0)?))
}

/// whether a script is ActionScript: its name ends `.as`, or its `.meta` says so
fn is_as3(script: &Path) -> bool {
    script.extension().is_some_and(|x| x.eq_ignore_ascii_case("as")) || std::fs::read_to_string(format!("{}.meta", script.display())).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|m| m["language"] == crate::native_frames::LANGUAGE)
}

/// the project's own ActionScript, to be compiled into its package: every script written as
/// ActionScript that holds code, cut to the members changed since the import wrote it
/// (`source/classes`, by the class `peptide.json`'s `code` says the file holds; one with no copy
/// there is compared whole with the package's own classes as they read now). an untouched class
/// costs nothing and leaves the package as it came. the stats scripts are values, not code
fn own_code(dir: &Path, own: &[PathBuf], raw: &[u8]) -> Result<Vec<as3c::Source>> {
    let norm = |t: &str| t.replace("\r\n", "\n").lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_string();
    let written = dir.join("source").join("classes");
    let t = ProjectTag::load(dir);
    let stats: std::collections::HashSet<&str> = t["declared"].as_object().into_iter().flat_map(|f| f.values())
        .flat_map(|f| [&f["stats"], &f["attacks"], &f["hitboxes"], &f["items"]].into_iter().chain(f["projectiles"].as_object().into_iter().flat_map(|p| p.values()).flat_map(|p| [&p["stats"], &p["hitboxes"]])))
        .filter_map(Value::as_str).collect();
    // (a stats script a class names is the value it holds: now, and as it was imported)
    let (said, said_was) = (said_names(dir, false)?, said_names(dir, true)?);
    let mut shipped = None;
    let mut out = Vec::new();
    for f in own {
        let mut text = std::fs::read_to_string(f)?;
        let meta: Value = std::fs::read_to_string(format!("{}.meta", f.display())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let guid = meta["guid"].as_str().unwrap_or_default();
        // (a stats script, and a script that is only a note, have nothing to compile)
        if stats.contains(guid) || text.lines().map(str::trim).all(|l| l.is_empty() || l.starts_with("//")) { continue; }
        if !said.is_empty() { text = as3c::literal::with_names(&text, &|n| said.get(n).cloned()); }
        match t["code"][guid].as_str().and_then(|class| std::fs::read_to_string(written.join(format!("{class}.as"))).ok())
            .map(|was| if said_was.is_empty() { was } else { as3c::literal::with_names(&was, &|n| said_was.get(n).cloned()) }) {
            // (only the members changed since it was written: the rest stay as the package has them)
            // (the same text is no change, and is told without parsing either)
            Some(was) if was == text => continue,
            Some(was) => match as3c::changed_members(&was, &text) {
                as3c::Narrowed::Unchanged => continue,
                as3c::Narrowed::Members(cut) => text = cut,
                as3c::Narrowed::Unread => {}
            },
            None => {
                if shipped.is_none() {
                    let swf = ssf2_converter::swf_parser::parse(&ssf2_converter::ssf::decompress(raw)?)?;
                    shipped = Some(swf.abc_blocks.iter()
                        .flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap_or_default())
                        .map(|c| norm(&c.text)).collect::<std::collections::HashSet<_>>());
                }
                if shipped.as_ref().is_some_and(|s| s.contains(&norm(&text))) { continue; }
            }
        }
        out.push(as3c::Source { path: f.strip_prefix(dir).unwrap_or(f).display().to_string(), text });
    }
    Ok(out)
}

/// a project native to SSF2 kept the way an earlier Peptide laid it out (its classes as
/// `scripts/Source/*.hx`, what it declares as `library/stats/*.json`, the scripts its manifest
/// names missing), moved to this one: its package is imported afresh to one side for where each
/// script goes, and the project's own classes and stats, as edited, are put there. once: a project
/// whose `peptide.json` has `declared` is in this layout already.
pub fn layout_ensure(project_dir: &Path) -> Result<()> {
    let mut t = ProjectTag::load(project_dir);
    // (one that keeps no package was not imported, so it was never laid out the old way)
    if t.native() != Native::Ssf2 || !t["declared"].is_null() || !t["source"].is_string() { return Ok(()) }
    let source = t.source(project_dir)?;
    let staging = std::env::temp_dir().join(format!("peptide-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let done = (|| -> Result<()> {
        let mut opts = ConvertOptions::new(&source);
        opts.output = staging.clone();
        opts.packages = t["packages"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(PathBuf::from)).collect();
        opts.beside = t["from"].as_str().map(PathBuf::from).and_then(|f| f.parent().map(Path::to_path_buf)).filter(|p| p.is_dir());
        opts.game = crate::config::Config::load().ssf2_app();
        let mut made = import_into(opts.clone(), Some(true))?.project_dir;
        // (imported under an id of its own: the scripts' ids follow it, so it is imported under that id again)
        let resource = |dir: &Path| Manifest::of_project(dir).and_then(|m| m.as_value()["resourceId"].as_str().map(str::to_string));
        if let (Some(mine), true) = (resource(project_dir), resource(project_dir) != resource(&made)) {
            opts.id = Some(mine);
            made = import_into(opts, Some(true))?.project_dir;
        }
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
            let was = old.join(format!("{}.hx", class.as_str().unwrap_or_default()));
            let (Ok(text), Some(to)) = (std::fs::read_to_string(&was), files.get(guid)) else { continue };
            std::fs::write(to, text)?;
            std::fs::remove_file(&was)?;
            let _ = std::fs::remove_file(format!("{}.meta", was.display()));
        }
        // (and a script of its own the import knows nothing of: the same script, named as ActionScript is)
        for was in std::fs::read_dir(&old).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "hx") && is_as3(f)) {
            std::fs::rename(&was, was.with_extension("as"))?;
            std::fs::rename(format!("{}.meta", was.display()), format!("{}.meta", was.with_extension("as").display()))?;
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
    if native_of(dir) != Native::Ssf2 { bail!("{} is not a project native to SSF2: it publishes for Fraymakers", project.display()); }
    let source = ProjectTag::load(dir).source(dir)?;
    let name = source.file_name().ok_or_else(|| anyhow!("the source package has no name"))?;
    let out_dir = dir.join("build/ssf2");
    let out = out_dir.join(name);
    layout_ensure(dir)?;
    let fighters = fighters_of(dir);
    let mut inputs = vec![source.clone()];
    // (and how its clips are set to play)
    inputs.push(dir.join(TAG));
    // (and its content, an edit of which is said)
    inputs.push(dir.join("library/manifest.json"));
    // (and what the plugins it uses read: its scripts and entities)
    for (folder, ext) in [("library/scripts", "hx"), ("library/scripts", "as"), ("library/entities", "entity")] { crate::trail_view::walk(&dir.join(folder), ext, &mut inputs); }
    // (and its colours)
    crate::trail_view::walk(&dir.join("library"), "palettes", &mut inputs);
    // (and its pictures and sounds)
    for ext in ["png", "wav", "ogg", "mp3"] { crate::trail_view::walk(&dir.join("library"), ext, &mut inputs); }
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
        let costumes = said["costumes"].as_str().map(PathBuf::from).filter(|p| p.exists());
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
    let declared = declared_of(dir)?;
    let tag = ProjectTag::load(dir);
    for (fighter, want) in &declared {
        // (one whose scripts keep everything it states is written by its classes, which name them)
        if tag["declared"][fighter]["whole"] == true { changed_of.push(vec![]); continue; }
        let (next, w) = ssf2_converter::declared_write::write_into(&swf, fighter, want)?;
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
    // what its content is called, where the project renames it: the one push of the old text in the
    // package's code that the import read it from, found by reading the package as the import does
    let now_named: Vec<Value> = Manifest::of_project(dir).map(|m| m.content().to_vec()).unwrap_or_default();
    let mut named_not = Vec::new();
    for was in ProjectTag::load(dir)["named"].as_array().cloned().unwrap_or_default() {
        let Some(now) = now_named.iter().find(|c| c["id"] == was["id"]) else { continue };
        let id = was["id"].as_str().unwrap_or_default();
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
        let kind = was["type"].as_str().unwrap_or_default();
        // (a track's title is its name and its title: whichever was edited)
        let title = |v: &Value| if kind == "music" && text(now, "title") != text(&was, "title") { text(v, "title") } else { text(v, "name") };
        for (field, old, new) in [("name", title(&was), title(now)), ("artist", text(&was, "artist"), text(now, "artist")), ("description", text(&was, "description"), text(now, "description"))] {
            if old == new { continue }
            let fighter = ssf2_converter::model::SourceModel::read(&swf).ok().and_then(|m| m.fighters().iter()
                .position(|f| f.stats.get("displayName").and_then(|v| v.str()) == Some(old.as_str())));
            let read = |s: &[u8]| -> Option<String> {
                match (kind, field) {
                    ("character", "name") => ssf2_converter::model::SourceModel::read(s).ok()?.fighters().get(fighter?)?.stats.get("displayName")?.str().map(str::to_string),
                    ("music", "name") => ssf2_converter::sound_extractor::music_track_in(s, "").filter(|t| t.1).map(|t| t.0.title),
                    ("music", "artist") => ssf2_converter::sound_extractor::music_track_in(s, "").filter(|t| t.1).map(|t| t.0.artist),
                    _ => None,
                }
            };
            match ssf2_converter::declared_write::write_text(&swf, &old, &new, read)? {
                Some(next) => { swf = next; written.changed.push(format!("{id}.{field}")); }
                None if field == "description" => named_not.push(format!("{id}: SSF2 shows no description")),
                None if kind == "stage" => named_not.push(format!("{id}: SSF2 takes a stage's {field} from the game, not its package")),
                None => named_not.push(format!("{id}: its {field} is not one text of its package's code")),
            }
        }
    }
    // its pictures and sounds, where they differ from the import's (and pictures its animations show
    // that the package has none of, put in for them)
    let view = ProjectTag::load(dir)["stage"]["entities"].as_object().cloned().unwrap_or_default();
    let entities: Vec<(String, Value)> = entities_of(dir)?.into_iter().filter(|(path, _)| !view.contains_key(path)).collect();
    let (kept_boxes, kept_images) = kept_from_import(dir)?;
    let by_guid = pictures_by_guid(dir);
    let ids: std::collections::HashMap<String, u16> = std::fs::read_to_string(dir.join("source").join(MEDIA)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|m| m["pictures"].as_object().map(|p| p.iter().filter_map(|(k, v)| Some((k.clone(), u16::try_from(v["id"].as_u64()?).ok()?))).collect())).unwrap_or_default();
    let mut painters: std::collections::HashMap<String, ssf2_converter::image_map::Painter> = by_guid.iter()
        .filter_map(|(g, rel)| { let id = *ids.get(rel)?; Some((g.clone(), kept_images.painters.get(&id).copied().unwrap_or((id, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])))) }).collect();
    let new_pictures: std::collections::BTreeMap<String, PathBuf> = ssf2_converter::image_map::pictures_edited_in(&kept_images, &entities).into_iter()
        .filter(|g| !painters.contains_key(g)).filter_map(|g| Some((g.clone(), dir.join(by_guid.get(&g)?)))).collect();
    let (swf, mut media, sound_classes, shapes) = media_into(dir, swf, &new_pictures).context("putting the pictures and sounds in the package")?;
    media.not_written.extend(named_not);
    // (a stage's layout: each piece the package places moved where the view moved it, any other edit said)
    let layout: ssf2_converter::layout_write::Layout = serde_json::from_value(ProjectTag::load(dir)["stage"]["layout"].clone()).unwrap_or_default();
    let mut moves = Vec::new();
    for (path, was) in &view {
        if was.as_str() == Some(digest_of(&dir.join(path)).as_str()) { continue }
        let read = |f: PathBuf| -> Option<Value> { serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok() };
        let (Some(before), Some(now)) = (read(dir.join("source/view").join(path.trim_start_matches("library/"))), read(dir.join(path))) else {
            media.not_written.push(format!("{path}: the stage's layout is not written back to its package"));
            continue
        };
        let plan = ssf2_converter::layout_write::plan(&layout, &before, &now);
        moves.extend(plan.moves);
        media.changed.extend(plan.written.iter().map(|l| format!("{l}: moved")));
        media.not_written.extend(plan.not_written);
    }
    let swf = ssf2_converter::layout_write::write(&swf, &moves).context("moving the stage's layout in the package")?;
    painters.extend(shapes.into_iter().map(|(g, s)| (g, (s, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]))));
    // its boxes and its animations' pictures, put back where the package places them (before the
    // clips are set to play, which can make new ones)
    let (swf, boxes, boxes_not) = {
        let plan = ssf2_converter::box_map::plan(&kept_boxes, &entities)?;
        let pictures = ssf2_converter::image_map::plan(&kept_images, &entities, &painters)?;
        let changes: Vec<ssf2_converter::box_map::Change> = plan.changes.iter().chain(&pictures.changes).cloned().collect();
        media.changed.extend(pictures.written);
        media.not_written.extend(pictures.not_written);
        let (swf, notes) = ssf2_converter::box_map::write(&swf, &changes).context("putting the boxes and pictures back in the package")?;
        media.changed.extend(notes);
        (swf, plan.written, plan.not_written)
    };
    // the fighter's labels, renamed as the project renamed their animations
    let (swf, labels) = match label_renames(dir) {
        (Some(clip), renames) => ssf2_converter::clip_write::rename_labels(&swf, clip, &renames).context("renaming the fighter's labels")?,
        _ => (swf, Vec::new()),
    };
    // its clips, played as the project sets them
    let defs: Vec<ssf2_converter::clip_frames::ClipDef> = clip_defs(dir).into_values().collect();
    let (swf, played) = ssf2_converter::clip_write::write_plays(&swf, &defs).context("setting how the package's clips play")?;
    // the project's own ActionScript compiled in: a class the package has takes the members a file states,
    // a class it has not is added (before the plugins, which start from the fighters' own code as it then is)
    let mut code = Vec::new();
    let mut sources = own_code(dir, &own, &raw)?;
    // (and what its frame scripts change in the clips the animations show)
    sources.extend(crate::native_frames::sources(dir, &frame_scripts(dir))?);
    // (and the classes new sounds are played by)
    sources.extend(sound_classes);
    let swf = if sources.is_empty() { swf } else {
        let (swf, changed) = as3c::into_package(&swf, &sources).context("compiling the project's ActionScript into the package")?;
        code.extend(changed.replaced.iter().map(|m| format!("replaced {m}")));
        code.extend(changed.added.iter().map(|m| format!("added {m}")));
        code.extend(changed.classes.iter().map(|c| format!("added class {c}")));
        swf
    };
    // the plugins the project uses, their SSF2 halves compiled in
    let mut plugins = Vec::new();
    let (swf, trail) = match crate::plugins::trail_into_ssf2(dir, &swf).context("putting the trail in the package")? {
        Some((swf, t)) => {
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
    crate::platform::write_atomic(&out_dir.join("stamp"), &stamp)?;
    Ok(Ssf2Package { path: out, written, played, code, plugins, boxes, boxes_not, costumes, colours: colours.changed, colours_not: colours.not_written, media: media.changed, media_not: media.not_written, labels, made: true })
}

/// a project native to SSF2 exported: its package, built as `for_ssf2` builds it, put in the
/// project's `export` folder under the package's own name.
pub fn export_ssf(project: &Path) -> Result<(PathBuf, Ssf2Package)> {
    let built = for_ssf2(project)?;
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?.join("export");
    std::fs::create_dir_all(&dir)?;
    let at = dir.join(built.path.file_name().ok_or_else(|| anyhow!("the package has no name"))?);
    std::fs::copy(&built.path, &at)?;
    // (and the costume table with its colours, under the game's own name for it; one from before goes)
    for f in std::fs::read_dir(&dir)?.flatten() { if f.path() != at && f.path().extension().is_some_and(|x| x == "ssf") { let _ = std::fs::remove_file(f.path()); } }
    if let Some(table) = &built.costumes { std::fs::copy(table, dir.join(table.file_name().unwrap_or_default()))?; }
    Ok((at, built))
}

/// a project as Fraymakers takes it. one kept in SSF2's format is the package it publishes, put
/// through the SSF2 to Fraymakers converter whole: its animations, code and stats as that makes them
pub fn for_fraymakers(project: &Path) -> Result<PathBuf> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    if native_of(dir) != Native::Ssf2 { return Ok(project.to_path_buf()); }
    let t = ProjectTag::load(dir);
    let built = for_ssf2(project)?;
    let package = built.path;
    let translated = dir.join("build/translated");
    let packages: Vec<PathBuf> = t["packages"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(PathBuf::from)).collect();
    // (converted again only when the package it publishes, its costume table, or a file picked for it, changes)
    let stamp = stamp_of(&[package.clone()].into_iter().chain(built.costumes.clone()).chain(packages.iter().cloned()).collect::<Vec<_>>());
    if std::fs::read_to_string(translated.join("stamp")).ok().as_deref() != Some(stamp.as_str()) {
        let _ = std::fs::remove_dir_all(&translated);
        let mut opts = ConvertOptions::new(&package);
        opts.output = translated.clone();
        // (its costumes and what it borrows from the game are looked for where the package was imported from)
        let from = t["from"].as_str().map(PathBuf::from);
        // (the costume table with the project's colours in it, when it has any edited)
        opts.misc_ssf = built.costumes.clone().or_else(|| from.as_ref().and_then(|f| f.parent()).map(|p| p.join("misc.ssf")).filter(|p| p.exists()));
        opts.beside = from.as_ref().and_then(|f| f.parent()).filter(|p| p.is_dir()).map(Path::to_path_buf);
        opts.game = crate::config::Config::load().ssf2_app();
        opts.packages = packages;
        if t["stage"].is_object() {
            std::fs::create_dir_all(&translated)?;
            stage_new(&opts, &translated).context("converting the stage for Fraymakers")?;
        } else if t["music"].is_object() {
            ssf2_converter::stage_emit::emit_music(&package, &translated).context("converting the music for Fraymakers")?;
        } else {
            let summary = { let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner()); run_conversion(opts) }.context("converting the project for Fraymakers")?;
            std::fs::write(translated.join(MISSING), serde_json::to_string(&summary.missing)?)?;
        }
        std::fs::write(translated.join("stamp"), &stamp)?;
    }
    let made = std::fs::read_dir(&translated)?.flatten().map(|e| e.path()).find(|p| p.join("library").is_dir())
        .or_else(|| translated.join("library").is_dir().then(|| translated.clone())).ok_or_else(|| anyhow!("the conversion made no project"))?;
    std::fs::read_dir(&made)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "fraytools")).ok_or_else(|| anyhow!("the conversion made no project file"))
}

#[cfg(test)]
mod tests {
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

    /// a package of no fighter (the game's shared data) kept in its code: no fighter made up for it, it
    /// exports as it came, and a picture drawn from one of its shapes, edited, is what that shape draws.
    /// skips without the corpus (`$SSF2_SSFS_DIR`, else `../ssf2-ssfs`).
    #[test]
    fn shared_data_imports_with_no_fighter_and_exports_an_edited_picture() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        let ssf = corpus.join("misc.ssf");
        if !ssf.is_file() { return; }
        let out = std::env::temp_dir().join(format!("peptide-misc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let mut opts = ssf2_converter::ConvertOptions::new(&ssf);
        opts.output = out.clone();
        let summary = super::convert_new(opts, true, false).unwrap();
        let dir = summary.project_dir.clone();
        let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["content"].as_array().map(Vec::len), Some(0), "no fighter made up: {manifest}");
        assert!(super::fighters_of(&dir).is_empty());
        assert!(summary.characters.is_empty() && summary.warnings.iter().all(|w| !w.contains("no fighter")), "{:?}", summary.warnings);
        let project = summary.fraytools_files[0].clone();
        // (untouched, it exports as it came)
        let built = super::for_ssf2(&project).unwrap();
        assert_eq!(std::fs::read(&built.path).unwrap(), std::fs::read(&ssf).unwrap());
        // (a picture drawn from one of its shapes, edited)
        let marks: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("source").join(super::MEDIA)).unwrap()).unwrap();
        let (rel, mark) = marks["shapes"].as_object().and_then(|m| m.iter().next()).expect("a picture drawn from a shape");
        let shape = mark["id"].as_u64().unwrap() as u16;
        let f = dir.join(rel);
        let mut img = image::open(&f).unwrap().to_rgba8();
        for p in img.pixels_mut() { if p.0[3] > 0 { p.0 = [0, 255, 0, p.0[3]]; } }
        img.save(&f).unwrap();
        let built = super::for_ssf2(&project).unwrap();
        assert!(built.media.iter().any(|m| m.contains(rel.as_str())), "{:?} {:?}", built.media, built.media_not);
        let swf = ssf2_converter::ssf::decompress(&std::fs::read(&built.path).unwrap()).unwrap();
        let buf = ssf2_converter::swf::decompress_swf(&swf[..]).unwrap();
        let parsed = ssf2_converter::swf::parse_swf(&buf).unwrap();
        let drawn = parsed.tags.iter().find_map(|t| match t { ssf2_converter::swf::Tag::DefineShape(s) if s.id == shape => Some(s), _ => None }).expect("the shape is still there");
        assert!(matches!(drawn.styles.fill_styles.first(), Some(ssf2_converter::swf::FillStyle::Bitmap { .. })), "it paints the edited picture");
        let _ = std::fs::remove_dir_all(&out);
    }

    /// a stage opened in the app is made a stage project, kept in its code or not. kept in its code,
    /// it exports as it came, is a stage again for Fraymakers, and an edit to its layout is said, not
    /// written. skips without the corpus (`$SSF2_SSFS_DIR`, else `../ssf2-ssfs`).
    #[test]
    fn a_stage_opened_or_converted_is_a_stage_project() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        let ssf = corpus.join("stages/battlefield.ssf");
        if !ssf.is_file() { return; }
        for native in [true, false] {
            let out = std::env::temp_dir().join(format!("peptide-stage-open-{}-{native}", std::process::id()));
            let _ = std::fs::remove_dir_all(&out);
            let mut opts = ssf2_converter::ConvertOptions::new(&ssf);
            opts.output = out.clone();
            let summary = super::convert_new(opts, native, false).unwrap();
            let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(summary.project_dir.join("library/manifest.json")).unwrap()).unwrap();
            let kinds: Vec<&str> = manifest["content"].as_array().unwrap().iter().filter_map(|c| c["type"].as_str()).collect();
            assert!(kinds.contains(&"stage") && !kinds.contains(&"character"), "native={native}: {kinds:?}");
            let dir = summary.project_dir.clone();
            assert_eq!(super::native_of(&dir), if native { super::Native::Ssf2 } else { super::Native::Fraymakers });
            if native {
                let project = summary.fraytools_files[0].clone();
                // (untouched, it exports as it came)
                let built = super::for_ssf2(&project).unwrap();
                assert_eq!(std::fs::read(&built.path).unwrap(), std::fs::read(&ssf).unwrap(), "{:?} {:?}", built.media, built.media_not);
                // (for Fraymakers, a stage with its translated code)
                let fm = super::for_fraymakers(&project).unwrap();
                let fm_dir = fm.parent().unwrap();
                let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fm_dir.join("library/manifest.json")).unwrap()).unwrap();
                let stage = m["content"].as_array().unwrap().iter().find(|c| c["type"] == "stage").expect("a stage").clone();
                let mut scripts = Vec::new();
                super::files_under(&fm_dir.join("library/scripts"), &mut scripts);
                assert!(scripts.iter().any(|f| f.extension().is_some_and(|x| x == "hx") && !f.starts_with(fm_dir.join("library/scripts/Source"))), "the stage's code translated: {stage}");
                // (its layout edited: the death box, a spawn point and a platform moved in the view
                // are moved in the package, and the package reads back as a stage with them moved)
                let was = ssf2_converter::stage_parser::parse_stage_opts(&ssf, false).unwrap();
                let layout = super::ProjectTag::load(&dir)["stage"]["layout"].clone();
                let named = |n: &str| layout["layers"].get(n).is_some();
                assert!(named("Death Box") && named("Entrance 0"), "{layout}");
                let id = super::ProjectTag::load(&dir)["stage"]["id"].as_str().unwrap().to_string();
                let f = dir.join(format!("library/entities/{id}.entity"));
                let mut e: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
                let sym_of = |e: &serde_json::Value, layer: &str| -> String {
                    let l = e["layers"].as_array().unwrap().iter().find(|l| l["name"] == layer).unwrap();
                    let k = l["keyframes"][0].as_str().unwrap();
                    let k = e["keyframes"].as_array().unwrap().iter().find(|x| x["$id"] == k).unwrap();
                    k["symbol"].as_str().unwrap().to_string()
                };
                let (death, entrance) = (sym_of(&e, "Death Box"), sym_of(&e, "Entrance 0"));
                for sym in e["symbols"].as_array_mut().unwrap() {
                    if sym["$id"] == death.as_str() { sym["x"] = (sym["x"].as_f64().unwrap() + 26.0).into(); }
                    if sym["$id"] == entrance.as_str() { sym["x"] = (sym["x"].as_f64().unwrap() + 13.0).into(); sym["y"] = (sym["y"].as_f64().unwrap() - 6.5).into(); }
                }
                std::fs::write(&f, serde_json::to_string_pretty(&e).unwrap()).unwrap();
                let built = super::for_ssf2(&project).unwrap();
                assert!(built.media.iter().any(|m| m.starts_with("Death Box")) && built.media.iter().any(|m| m.starts_with("Entrance 0")), "{:?} {:?}", built.media, built.media_not);
                let again = ssf2_converter::stage_parser::parse_stage_opts(&built.path, false).unwrap();
                let (a, b) = (was.death_box.unwrap(), again.death_box.unwrap());
                assert!((b.x - a.x - 26.0).abs() < 0.2 && (b.y - a.y).abs() < 0.2 && (b.w - a.w).abs() < 0.2, "{a:?} {b:?}");
                let (a, b) = (was.entrances.iter().find(|s| s.index == 0).unwrap(), again.entrances.iter().find(|s| s.index == 0).unwrap());
                assert!((b.x - a.x - 13.0).abs() < 0.2 && (b.y - a.y + 6.5).abs() < 0.2, "{} {} -> {} {}", a.x, a.y, b.x, b.y);
                assert_eq!(was.camera_box, again.camera_box);
                // (and an edit to art it draws from many shapes: said, not written)
                if let Some(l) = e["layers"].as_array_mut().unwrap().iter_mut().find(|l| l["type"] == "IMAGE") {
                    let name = l["name"].as_str().unwrap().to_string();
                    let k = l["keyframes"][0].as_str().unwrap().to_string();
                    let sym = e["keyframes"].as_array().unwrap().iter().find(|x| x["$id"] == k.as_str()).unwrap()["symbol"].as_str().unwrap().to_string();
                    for s in e["symbols"].as_array_mut().unwrap() { if s["$id"] == sym.as_str() { s["x"] = (s["x"].as_f64().unwrap() + 5.0).into(); } }
                    std::fs::write(&f, serde_json::to_string_pretty(&e).unwrap()).unwrap();
                    let built = super::for_ssf2(&project).unwrap();
                    assert!(built.media_not.iter().any(|m| m.starts_with(&name)), "{:?}", built.media_not);
                }
                // (its content renamed: the game names a stage, so that is said, not written)
                let before = std::fs::read(&super::for_ssf2(&project).unwrap().path).unwrap();
                let m = dir.join("library/manifest.json");
                std::fs::write(&m, std::fs::read_to_string(&m).unwrap().replacen("Battlefield", "Battlefield Two", 1)).unwrap();
                let built = super::for_ssf2(&project).unwrap();
                assert!(built.media_not.iter().any(|n| n.contains("SSF2 ")), "{:?}", built.media_not);
                assert_eq!(std::fs::read(&built.path).unwrap(), before);
            }
            let _ = std::fs::remove_dir_all(&out);
        }
    }

    /// a fighter renamed in a project kept in SSF2 code is renamed in its package: the package reads
    /// back, as an import reads it, with the new name. skips without the corpus.
    #[test]
    fn a_renamed_fighter_is_renamed_in_its_package() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        let ssf = corpus.join("sandbag.ssf");
        if !ssf.is_file() { return; }
        let out = std::env::temp_dir().join(format!("peptide-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let mut opts = ssf2_converter::ConvertOptions::new(&ssf);
        opts.output = out.clone();
        let summary = super::convert_new(opts, true, false).unwrap();
        let (dir, project) = (summary.project_dir.clone(), summary.fraytools_files[0].clone());
        let m = dir.join("library/manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&m).unwrap()).unwrap();
        let fighter = manifest["content"].as_array_mut().unwrap().iter_mut().find(|c| c["type"] == "character").expect("the fighter");
        let was = fighter["name"].as_str().unwrap().to_string();
        fighter["name"] = format!("{was} Two").into();
        std::fs::write(&m, manifest.to_string()).unwrap();
        let built = super::for_ssf2(&project).unwrap();
        assert!(built.written.changed.iter().any(|c| c.ends_with(".name")), "{:?} {:?}", built.written, built.media_not);
        let read = ssf2_converter::model::SourceModel::read(&std::fs::read(&built.path).unwrap()).unwrap();
        let names: Vec<String> = read.fighters().iter().filter_map(|f| f.stats.get("displayName").and_then(|v| v.str()).map(str::to_string)).collect();
        assert_eq!(names, vec![format!("{was} Two")]);
        let _ = std::fs::remove_dir_all(&out);
    }

    /// a project kept in SSF2 code has the fighter's frame labels as its animations, in the
    /// timeline's order; renaming one renames the label in its package, and the frame code shown on
    /// it follows it. skips without the corpus.
    #[test]
    fn its_animations_are_the_labels_and_a_renamed_one_is_renamed_in_its_package() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        let ssf = corpus.join("sandbag.ssf");
        if !ssf.is_file() { return; }
        let out = std::env::temp_dir().join(format!("peptide-labels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let mut opts = ssf2_converter::ConvertOptions::new(&ssf);
        opts.output = out.clone();
        let summary = super::convert_new(opts, true, false).unwrap();
        let (dir, project) = (summary.project_dir.clone(), summary.fraytools_files[0].clone());
        let t = super::ProjectTag::load(&dir);
        let entity = dir.join(t["labels"]["entity"].as_str().expect("the fighter's labels"));
        let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&entity).unwrap()).unwrap();
        // (the labels, read from the package itself)
        let raw = std::fs::read(&ssf).unwrap();
        let swf = ssf2_converter::ssf::decompress(&raw).unwrap();
        let labels_of = |swf: &[u8]| -> Vec<String> {
            let buf = ssf2_converter::swf::decompress_swf(swf).unwrap();
            let parsed = ssf2_converter::swf::parse_swf(&buf).unwrap();
            let clip = t["labels"]["clip"].as_u64().unwrap() as u16;
            parsed.tags.iter().find_map(|tg| match tg { ssf2_converter::swf::Tag::DefineSprite(s) if s.id == clip => Some(s.tags.iter().filter_map(|x| match x {
                ssf2_converter::swf::Tag::FrameLabel(l) => Some(String::from_utf8_lossy(l.label.as_bytes()).into_owned()), _ => None }).collect::<Vec<_>>()), _ => None }).unwrap()
        };
        let mut want = labels_of(&swf);
        want.dedup();
        let names: Vec<String> = json["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, want);
        // (one that shows a clip with frame code, renamed)
        let shown = super::frame_scripts(&dir);
        let was = shown.iter().find(|s| names.contains(&s.anim)).map(|s| s.anim.clone()).expect("an animation with frame code");
        let a = json["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["name"] == was.as_str()).unwrap();
        a["name"] = format!("{was}_two").into();
        std::fs::write(&entity, json.to_string()).unwrap();
        assert!(super::frame_scripts(&dir).iter().any(|s| s.anim == format!("{was}_two")));
        let built = super::for_ssf2(&project).unwrap();
        assert_eq!(built.labels, vec![format!("{was} to {was}_two")]);
        let read = labels_of(&std::fs::read(&built.path).unwrap());
        assert!(read.contains(&format!("{was}_two")) && !read.contains(&was), "{read:?}");
        let _ = std::fs::remove_dir_all(&out);
    }

    /// a package of SSF2 music opened in the app is a music project: its track, and a `music` content
    /// of it. kept in its code, it exports as it came, and a renamed track is renamed in its package.
    /// the track is one of the installed game's; skips without the game.
    #[test]
    fn music_opened_is_a_music_project() {
        let Some(app) = crate::config::Config::load().ssf2_app() else { return };
        let swf = crate::ssf2::ssf2_swf_path(&app);
        let data = swf.parent().map(|p| p.join("data")).unwrap_or_default();
        let Ok(inv) = ssf2_converter::ssf2_manifest::read(&swf, &data) else { return };
        let Some(entry) = inv.music.values().find(|e| data.join(&e.file_pub).is_file()) else { return };
        let root = std::env::temp_dir().join(format!("peptide-music-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let ssf = root.join(&entry.file);
        std::fs::copy(data.join(&entry.file_pub), &ssf).unwrap();
        for native in [false, true] {
            let mut opts = ssf2_converter::ConvertOptions::new(&ssf);
            opts.output = root.join(format!("out-{native}"));
            let summary = super::convert_new(opts, native, false).unwrap();
            let m = summary.project_dir.join("library/manifest.json");
            let mut manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&m).unwrap()).unwrap();
            let content = manifest["content"].as_array().unwrap();
            assert!(content.len() == 1 && content[0]["type"] == "music", "native={native}: {manifest}");
            let audio = content[0]["audioId"].as_str().unwrap();
            assert!(summary.project_dir.join(format!("library/audio/{audio}.ogg")).is_file());
            let project = summary.fraytools_files[0].clone();
            assert!(project.is_file());
            if !native { continue }
            // (untouched, it exports as it came)
            let built = super::for_ssf2(&project).unwrap();
            assert_eq!(std::fs::read(&built.path).unwrap(), std::fs::read(&ssf).unwrap(), "{:?} {:?}", built.media, built.media_not);
            // (renamed: the package's own registration of the song names it anew)
            let title = format!("{} Two", content[0]["name"].as_str().unwrap());
            manifest["content"][0]["name"] = title.clone().into();
            std::fs::write(&m, manifest.to_string()).unwrap();
            let built = super::for_ssf2(&project).unwrap();
            let swf = ssf2_converter::ssf::decompress(&std::fs::read(&built.path).unwrap()).unwrap();
            let (track, music) = ssf2_converter::sound_extractor::music_track_in(&swf, "").unwrap();
            assert!(music && track.title == title, "{} {:?} {:?}", track.title, built.written, built.media_not);
            // (and for Fraymakers, music again)
            let fm = super::for_fraymakers(&project).unwrap();
            let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fm.parent().unwrap().join("library/manifest.json")).unwrap()).unwrap();
            assert_eq!(m["content"][0]["type"], "music", "{m}");
        }
        let _ = std::fs::remove_dir_all(&root);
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
        // a project kept as an SSF2 package: nested clips are the package's own
        std::fs::write(dir.join(super::TAG), r#"{ "native": "ssf2", "source": "source/a.ssf" }"#).unwrap();
        assert!(super::can(&dir)["nestedClips"]);
        assert!(super::require(&dir, "nestedClips").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    #[test]
    fn a_reimport_replaces_the_project_and_a_failed_one_keeps_the_old() {
        let root = std::env::temp_dir().join(format!("peptide-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (made, dest) = (root.join("made"), root.join("dest"));
        std::fs::create_dir_all(&made).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(made.join("new"), "").unwrap();
        std::fs::write(dest.join("old"), "").unwrap();
        swap_in(&made, &dest).unwrap();
        assert!(dest.join("new").exists() && !dest.join("old").exists() && !made.exists());
        assert!(!root.join("dest.old").exists(), "the old project is deleted once the new one is in");
        // (nothing to move in: the rename fails, and the project there stays)
        assert!(swap_in(&made, &dest).is_err());
        assert!(dest.join("new").exists() && !root.join("dest.old").exists());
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
        assert_eq!(for_fraymakers(&dir.join("a.fraytools")).unwrap(), dir.join("a.fraytools"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a fighter whose package states everything outright has stats scripts that keep all of it,
    /// its classes name them, a conversion reads the numbers the import read until a script is
    /// changed, and a class is the script's value again where it is compiled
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
        let main = "package {\n\tpublic class Main {\n\t\tpublic function getHero():Object {\n\t\t\tvar local1 = { classAPI: HeroExt, statsName: \"hero\", weight1: 100, weight1: 90, list: [1, 2] };\n\t\t\tvar local2 = { a: { refreshRate: -1, sound: \"swing\", attackBoxes: { attackBox: { damage: 2, effect_id: \"hit\" }, attackBox2: { damage: 3 } } }, b: { chargetime_max: 40 } };\n\t\t\tvar local3 = { shot: { time_max: 90, attack_idle: { attackBoxes: { attackBox: { damage: 7 } } } }, loose: { time_max: 5 } };\n\t\t\treturn { cData: local1, aData: local2, pData: local3, iData: null };\n\t\t}\n\t}\n}\n";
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
        // (a field stated twice is kept as the last, a text and a list are kept, boxes go by the box they are for)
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
    /// holds. skips without the corpus.
    #[test]
    fn an_imported_fighter_is_laid_out_as_its_conversion_and_its_scripts_are_what_it_publishes() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        let ssf = corpus.join("captainfalcon.ssf");
        if !ssf.is_file() { return; }
        let out = std::env::temp_dir().join(format!("peptide-layout-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let mut opts = ConvertOptions::new(&ssf);
        opts.output = out.clone();
        let summary = convert_new(opts, true, false).unwrap();
        let (dir, project) = (summary.project_dir.clone(), summary.fraytools_files[0].clone());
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
        let translated = for_fraymakers(&project).unwrap();
        let fm = translated.parent().unwrap();
        let theirs = placed(fm, "hx");
        assert!(theirs.len() > 8, "{theirs:?}");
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
        let raw = std::fs::read(&ssf).unwrap();
        let swf = ssf2_converter::ssf::decompress(&raw).unwrap();
        let declared = declared_of(&dir).unwrap();
        assert!(declared.values().any(|d| d.stats.is_some() && !d.attacks.is_empty() && !d.projectiles.is_empty()));
        for (id, d) in &declared {
            assert_eq!(serde_json::to_value(d).unwrap(), serde_json::to_value(ssf2_converter::declared_write::read_from(&swf, id).unwrap()).unwrap(), "{id}");
        }
        // nothing edited: the package as it came
        let built = for_ssf2(&project).unwrap();
        assert!(built.written.changed.is_empty() && built.code.is_empty(), "{:?} {:?}", built.written, built.code);
        assert!(std::fs::read(&built.path).unwrap() == raw, "an unedited project publishes its package byte for byte");
        // a stat, a box and a line of the class, edited in the scripts
        let (id, d) = declared.iter().find(|(_, d)| d.stats.is_some()).unwrap();
        let (stat, was) = d.stats.as_ref().unwrap().values.iter().find(|(_, v)| v.fract() == 0.0 && **v > 1.0).map(|(k, v)| (k.clone(), *v)).unwrap();
        let text = std::fs::read_to_string(&stats_file).unwrap();
        assert!(text.contains(&format!("\t{stat}: {},", was as i64)), "{stat} in {text}");
        std::fs::write(&stats_file, text.replace(&format!("\t{stat}: {},", was as i64), &format!("\t{stat}: {},", was as i64 + 3))).unwrap();
        let line = class.lines().find(|l| l.contains(" var ") && l.trim_end().ends_with("= 100;")).expect("a number the class keeps").to_string();
        let edited = line.replace("= 100;", "= 123;");
        std::fs::write(&class_file, class.replace(&line, &edited)).unwrap();
        let built = for_ssf2(&project).unwrap();
        assert_eq!(built.written.changed.len(), 1, "{:?}", built.written);
        assert!(built.written.not_written.is_empty() && built.code.len() == 1, "{:?} {:?}", built.written, built.code);
        let now = ssf2_converter::ssf::decompress(&std::fs::read(&built.path).unwrap()).unwrap();
        let mut want = serde_json::to_value(d).unwrap();
        want["stats"]["values"][&stat] = json!(was + 3.0);
        assert_eq!(serde_json::to_value(ssf2_converter::declared_write::read_from(&now, id).unwrap()).unwrap(), want);
        let texts = |swf: &[u8]| -> std::collections::BTreeMap<String, String> {
            ssf2_converter::swf_parser::parse(swf).unwrap().abc_blocks.iter().flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap_or_default()).map(|c| (c.name, c.text)).collect()
        };
        let (before, after) = (texts(&swf), texts(&now));
        // (two classes read differently: the fighter's, by that line, and the one that declares the stat)
        let changed: Vec<&String> = before.keys().filter(|k| before.get(*k) != after.get(*k)).collect();
        let lines = |k: &String| before[k].lines().zip(after[k].lines()).filter(|(a, b)| a != b).map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).collect::<Vec<_>>();
        assert_eq!(changed.len(), 2, "{changed:?}");
        let theirs: Vec<Vec<(String, String)>> = changed.iter().map(|k| lines(k)).collect();
        assert!(theirs.contains(&vec![(line.trim().to_string(), edited.trim().to_string())]), "{theirs:?}");
        assert!(theirs.iter().all(|l| l.len() == 1) && theirs.iter().flatten().any(|(a, b)| a.contains(&format!("{}", was as i64)) && b.contains(&format!("{}", was as i64 + 3))), "{theirs:?}");
        assert_eq!(before.len(), after.len());
        let _ = std::fs::remove_dir_all(&out);
    }

    /// a project laid out as an earlier Peptide imported it (its classes in `scripts/Source` as
    /// `.hx`, what it declares in `library/stats`, no script where its manifest names one) is moved
    /// to this layout when it is published, with the class and the stat edited there kept. and a
    /// fighter imported with no costume table near has the one costume its art is drawn in. skips
    /// without the corpus.
    #[test]
    fn a_project_laid_out_the_old_way_is_moved_to_this_one_with_its_edits() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        if !corpus.join("sandbag.ssf").is_file() { return; }
        let out = std::env::temp_dir().join(format!("peptide-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        // (the package by itself, so no costume table is beside it)
        std::fs::create_dir_all(out.join("from")).unwrap();
        let ssf = out.join("from/sandbag.ssf");
        std::fs::copy(corpus.join("sandbag.ssf"), &ssf).unwrap();
        let mut opts = ConvertOptions::new(&ssf);
        opts.output = out.join("made");
        let summary = convert_new(opts, true, false).unwrap();
        let (dir, project) = (summary.project_dir.clone(), summary.fraytools_files[0].clone());
        if crate::config::Config::load().ssf2_app().is_none() && std::env::var_os("PEPTIDE_SSF2_DATA").is_none() {
            let palettes = palettes_of(&dir).unwrap();
            let maps: Vec<&str> = palettes.values().flat_map(|p| p["maps"].as_array().into_iter().flatten()).filter_map(|m| m["name"].as_str()).collect();
            assert_eq!(maps, ["Default"]);
        }
        let scripts = dir.join("library/scripts");
        let listing = || { let mut all = Vec::new(); files_under(&scripts, &mut all); all.sort(); all };
        let laid = listing();
        let tag = ProjectTag::load(&dir);
        let declared = declared_of(&dir).unwrap();
        // (the fighter's class: the one its script holds)
        let script_id = Manifest::of_project(&dir).unwrap().content().iter().find(|c| c["type"] == "character").unwrap()["scriptId"].clone();
        let class_guid = laid.iter().filter(|f| f.extension().is_some_and(|x| x == "meta")).filter_map(|f| serde_json::from_str::<Value>(&std::fs::read_to_string(f).ok()?).ok())
            .find(|m| m["id"] == script_id).and_then(|m| m["guid"].as_str().map(str::to_string)).expect("the fighter's script");
        let class_name = tag["code"][&class_guid].as_str().expect("the class it holds").to_string();
        // the old layout: every class in Source as .hx, the stats as json, nothing else
        let old = scripts.join("Source");
        for (guid, class) in tag["code"].as_object().unwrap() {
            let at = scripts_by_guid(&dir)[guid].clone();
            let was = old.join(format!("{}.hx", class.as_str().unwrap()));
            let meta: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}.meta", at.display())).unwrap()).unwrap();
            std::fs::write(&was, std::fs::read_to_string(&at).unwrap()).unwrap();
            std::fs::write(format!("{}.meta", was.display()), json!({ "export": false, "guid": if at.starts_with(&old) { meta["guid"].clone() } else { json!(format!("old-{guid}")) },
                "id": format!("source_{}", class.as_str().unwrap()), "language": "as3", "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }).to_string()).unwrap();
        }
        for f in &laid { std::fs::remove_file(f).unwrap(); }
        std::fs::create_dir_all(dir.join("library/stats")).unwrap();
        for (fighter, d) in &declared { std::fs::write(dir.join("library/stats").join(format!("{fighter}.json")), serde_json::to_string_pretty(d).unwrap()).unwrap(); }
        let mut t = ProjectTag::load(&dir);
        t.0.as_object_mut().unwrap().remove("declared");
        t.0.as_object_mut().unwrap().remove("code");
        t.save(&dir).unwrap();
        assert!(fighters_of(&dir).is_empty() && crate::project_check::check(&project).iter().any(|p| p.level == "error"));
        // edited there: a line of the fighter's class, and a stat
        let class_file = old.join(format!("{class_name}.hx"));
        let class = std::fs::read_to_string(&class_file).unwrap();
        assert!(class.contains("= false;"), "{}", &class[..class.len().min(400)]);
        let edited = class.replacen("= false;", "= true;", 1);
        std::fs::write(&class_file, &edited).unwrap();
        let (fighter, d) = declared.iter().next().unwrap();
        let (stat, was) = d.stats.as_ref().unwrap().values.iter().find(|(_, v)| v.fract() == 0.0 && **v > 1.0).map(|(k, v)| (k.clone(), *v)).unwrap();
        let stats_json = dir.join("library/stats").join(format!("{fighter}.json"));
        let mut said: Value = serde_json::from_str(&std::fs::read_to_string(&stats_json).unwrap()).unwrap();
        said["stats"]["values"][&stat] = json!(was + 2.0);
        std::fs::write(&stats_json, said.to_string()).unwrap();
        // published: moved first
        let built = for_ssf2(&project).unwrap();
        // (what a fighter borrows from the game depends on what the game offers as it is read, so
        // the move is held to every script the first import made, not to making nothing more)
        let moved = listing();
        assert!(laid.iter().all(|f| moved.contains(f)), "every script where a fresh import puts it: {moved:?}");
        assert!(!moved.iter().any(|f| f.to_string_lossy().contains(".hx")), "{moved:?}");
        assert!(!dir.join("library/stats").exists());
        let now = ProjectTag::load(&dir);
        let (was, is) = (&tag["declared"][fighter], &now["declared"][fighter]);
        assert!(["stats", "attacks", "hitboxes"].iter().all(|k| !was[k].is_null() && was[k] == is[k]), "{is}");
        assert!(was["projectiles"].as_object().unwrap().iter().all(|(k, v)| is["projectiles"][k] == *v), "{is}");
        assert!(tag["code"].as_object().unwrap().iter().all(|(k, v)| now["code"][k] == *v));
        let errors: Vec<String> = crate::project_check::check(&project).into_iter().filter(|p| p.level == "error").map(|p| p.message).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        let at = scripts_by_guid(&dir);
        assert_eq!(std::fs::read_to_string(&at[&class_guid]).unwrap(), edited);
        assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(format!("{}.meta", at[&class_guid].display())).unwrap()).unwrap()["id"], script_id);
        let kept = serde_json::to_value(&declared_of(&dir).unwrap()[fighter]).unwrap();
        assert_eq!((&kept["stats"], &kept["attacks"]), (&said["stats"], &said["attacks"]));
        assert!(said["projectiles"].as_object().unwrap().iter().all(|(k, v)| kept["projectiles"][k] == *v), "{}", kept["projectiles"]);
        assert_eq!(built.written.changed.len(), 1, "{:?}", built.written);
        assert_eq!(built.code.len(), 1, "{:?}", built.code);
        // (and once is enough)
        layout_ensure(&dir).unwrap();
        assert_eq!(listing(), moved);
        let _ = std::fs::remove_dir_all(&out);
    }

    /// colours edited for a fighter the game's costume table has nothing for go into a copy of the
    /// table as that fighter's own entry. skips without the corpus.
    #[test]
    fn the_colours_of_a_fighter_the_games_table_lacks_are_put_in_a_copy_of_it() {
        let corpus = std::env::var("SSF2_SSFS_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ssf2-ssfs"));
        if !corpus.join("misc.ssf").is_file() { return; }
        let dir = std::env::temp_dir().join(format!("peptide-own-colours-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("from")).unwrap();
        std::fs::create_dir_all(dir.join("source")).unwrap();
        std::fs::create_dir_all(dir.join("library")).unwrap();
        std::fs::copy(corpus.join("misc.ssf"), dir.join("from/misc.ssf")).unwrap();
        std::fs::write(dir.join(TAG), json!({ "native": "ssf2", "from": dir.join("from/hero.swf") }).to_string()).unwrap();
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
        let table = |f: &Path| ssf2_converter::swf_parser::parse(&ssf2_converter::ssf::decompress(&std::fs::read(f).unwrap()).unwrap()).unwrap().abc_blocks.iter()
            .filter_map(|b| ssf2_converter::abc_parser::parse(b).ok()).map(|a| ssf2_converter::abc_parser::scan_all_costume_methods(&a)).find(|t| !t.is_empty()).unwrap();
        let (before, mut after) = (table(&corpus.join("misc.ssf")), table(&copy.expect("a copy of the table")));
        let own = after.remove("zzhero").expect("the fighter's own entry");
        assert_eq!(own.len(), 1);
        assert_eq!((own[0].name.as_str(), &own[0].colors, &own[0].replacements), ("Default", &vec![0xFF102030, 0xFF405060, 0xFF708090, 0xFFA0B0C0], &vec![0xFFEE1122, 0xFF405060, 0xFF708090, 0xFFA0B0C0]));
        assert!(after == before, "every other fighter's costumes as they were");
        let _ = std::fs::remove_dir_all(&dir);
    }

}

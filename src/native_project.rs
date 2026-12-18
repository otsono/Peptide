//! which game a project is native to, and what that means for import and publish.
//!
//! a project is always in the one format the editor works on (entities, pictures, sounds, the
//! manifest). what differs is its code: a project native to Fraymakers holds Fraymakers scripts;
//! one native to SSF2 holds the code of the package it was imported from and the stats that
//! package declares, both as the package states them, with the package itself kept beside it. `peptide.json` in the project's folder says which.
//! the code and stats of an SSF2-native project are translated only when it is published for Fraymakers
//! (`for_fraymakers`), into the project's `build` folder, never into the project.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use ssf2_converter::{run_conversion, ConversionSummary, ConvertOptions};
use std::path::{Path, PathBuf};
use crate::library_manifest::Manifest;

const TAG: &str = "peptide.json";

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
/// its stats declare, by that name folded the way the game matches it (case and `_` set aside), and the
/// project's content id for it. none for a project native to Fraymakers.
pub fn content_names(project_dir: &Path) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    if native_of(project_dir) != Native::Ssf2 { return out }
    let manifest = std::fs::read_to_string(project_dir.join("library/manifest.json")).unwrap_or_default();
    let mut stats = Vec::new();
    files_under(&stats_dir(project_dir), &mut stats);
    for f in stats {
        let Ok(d) = serde_json::from_str::<Value>(&std::fs::read_to_string(&f).unwrap_or_default()) else { continue };
        for name in d["projectiles"].as_object().into_iter().flat_map(|m| m.keys()) {
            let id = ssf2_converter::projectile_gen::projectile_content_id(name);
            if manifest.contains(&format!("\"{id}\"")) { out.insert(name.replace('_', "").to_lowercase(), id); }
        }
    }
    out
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
    let shown = { let _frames = ssf2_converter::frame_map::record(); let r = run_conversion(opts); let s = ssf2_converter::frame_map::take(); r.map(|_| s) };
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
/// said. (a project imported before its palettes were kept keeps them as they are now.)
fn costumes_into(dir: &Path, fighters: &[String], out_dir: &Path) -> Result<(Option<PathBuf>, ssf2_converter::costume_write::Written)> {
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
    let from = ProjectTag::load(dir)["from"].as_str().map(PathBuf::from);
    let Some(table) = from.as_ref().and_then(|f| f.parent()).and_then(ssf2_converter::costume_write::table_near) else {
        said.not_written.push(format!("the colours: no costume table of the game's beside {}", from.map(|f| f.display().to_string()).unwrap_or_else(|| "where the package was imported from".into())));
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

/// where an SSF2-native project keeps what its package declares, one file a fighter.
fn stats_dir(project_dir: &Path) -> PathBuf { project_dir.join("library/stats") }

/// where, inside a project native to SSF2, the declared stats of the fighter `id` are kept.
pub fn stats_file(id: &str) -> String {
    let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    format!("library/stats/{name}.json")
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
            None => run_conversion(opts)?,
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
/// taken out again (its manifest entries, and every file those name: its entity, scripts, stats, colours),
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
        } else if f.extension().is_some_and(|x| x == "entity") || f.starts_with(stats_dir(made)) {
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
            // (what is recorded is kept for the whole program: one import records at a time)
            static RECORDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
            let _keep = ssf2_converter::declared::record_into(&declared);
            let _kept = ssf2_converter::kept::keep();
            let _frames = ssf2_converter::frame_map::record();
            let _boxes = ssf2_converter::box_map::record();
            let _images = ssf2_converter::image_map::record();
            let _portrait = ssf2_converter::palette_gen::record_portrait_slots();
            let _pictures = ssf2_converter::image_extractor::record_pictures();
            let _shapes = ssf2_converter::image_extractor::record_shapes();
            let s = { let _part = ssf2_converter::progress::part(0.0, 0.8); run_conversion(opts)? };
            (s, (ssf2_converter::frame_map::take(), (ssf2_converter::box_map::take(), ssf2_converter::palette_gen::take_portrait_slots(), ssf2_converter::image_extractor::take_pictures(), ssf2_converter::image_map::take()), ssf2_converter::image_extractor::take_shapes()), ssf2_converter::kept::order())
        };
        let (shown, (reads, portrait, pictures, (image_reads, painters)), shapes) = shown;
        let made = project_folder(&summary);
        let rel = made.strip_prefix(&staging).map_err(|_| anyhow!("the conversion wrote outside its folder"))?.to_path_buf();
        if rel.as_os_str().is_empty() { bail!("import: this package converts into several projects; import one fighter of it with --name"); }
        let dest = output.join(&rel);
        if replace == Some(false) && dest.exists() { bail!("{PROJECT_EXISTS}{}", rel.display()); }
        if replace.is_none() && dest.exists() && native_of(&dest) != Native::Ssf2 {
            bail!("import: {} already holds a project native to Fraymakers. import under another id (--id), or move that project", dest.display());
        }
        // the stats, as the package states them
        copy_tree(&declared, &stats_dir(&made), &|_| false)?;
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
        // the code: every script translated for Fraymakers goes, and the package's own classes come in its place
        ssf2_converter::progress::step(0.9, "Keeping its own code");
        let scripts = made.join("library/scripts");
        let mut all = Vec::new();
        files_under(&scripts, &mut all);
        for f in all.iter().filter(|f| is_translated(f)) {
            let _ = std::fs::remove_file(f);
            let _ = std::fs::remove_file(format!("{}.meta", f.display()));
        }
        let raw = std::fs::read(&input)?;
        let swf_bytes = ssf2_converter::ssf::decompress(&raw).unwrap_or(raw.clone());
        let swf = ssf2_converter::swf_parser::parse(&swf_bytes)?;
        let source = scripts.join("Source");
        std::fs::create_dir_all(&source)?;
        let mut classes = 0;
        let mut imported = Vec::new();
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
                // (a class with nothing of its own to edit, as a linked picture's or sound's is, stays in the package as it is)
                let others = text.matches("function ").count() - usize::from(text.contains(&format!("function {short}(")));
                let ctor_does = crate::native_frames::method_span(&text, &short).is_some_and(|(_, _, body)| text[body].lines().map(str::trim)
                    .any(|l| !l.is_empty() && !l.starts_with("super(") && !l.starts_with("addFrameScript(")));
                if others == 0 && !ctor_does { continue; }
                let file = source.join(format!("{name}.hx"));
                std::fs::write(&file, &text)?;
                imported.push((name.clone(), text.clone()));
                std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                    "export": false, "guid": ssf2_converter::uuid_gen::det_uuid(&format!("source:{}", class.name)), "id": format!("source_{name}"),
                    "language": "as3", "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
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
            "native": Native::Ssf2.name(), "source": format!("source/{}", file.to_string_lossy()), "from": std::fs::canonicalize(&input).unwrap_or(input.clone()).display().to_string(), "classes": classes, "frameScripts": shown, "fps": PACKAGE_FPS });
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
    let mut stats = Vec::new();
    files_under(&stats_dir(project_dir), &mut stats);
    stats.sort();
    stats.iter().filter(|f| f.extension().is_some_and(|x| x == "json")).filter_map(|f| f.file_stem().and_then(|s| s.to_str()).map(str::to_string)).collect()
}

/// a project native to SSF2, built as an SSF2 package: the package it keeps, with what its stats
/// files change written into it and nothing else touched. kept in `build/ssf2` under the package's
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

/// whether a script is ActionScript: its `.meta` says so (FrayTools keeps every script as `.hx`)
fn is_as3(script: &Path) -> bool {
    std::fs::read_to_string(format!("{}.meta", script.display())).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|m| m["language"] == "as3")
}

/// the project's own ActionScript, to be compiled into its package: every `.as` file, and every
/// script written as ActionScript cut to the members changed since the import wrote it
/// (`source/classes`; an import older than that is compared whole with the package's own class as
/// it reads now). an untouched class costs nothing and leaves the package as it came
fn own_code(dir: &Path, own: &[PathBuf], raw: &[u8]) -> Result<Vec<as3c::Source>> {
    let norm = |t: &str| t.replace("\r\n", "\n").lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_string();
    let written = dir.join("source").join("classes");
    let mut shipped = None;
    let mut out = Vec::new();
    for f in own {
        let mut text = std::fs::read_to_string(f)?;
        if f.extension().is_some_and(|x| x != "as") {
            let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            match std::fs::read_to_string(written.join(format!("{stem}.as"))) {
                // (only the members changed since it was written: the rest stay as the package has them)
                // (the same text is no change, and is told without parsing either)
                Ok(was) if was == text => continue,
                Ok(was) => match as3c::changed_members(&was, &text) {
                    as3c::Narrowed::Unchanged => continue,
                    as3c::Narrowed::Members(cut) => text = cut,
                    as3c::Narrowed::Unread => {}
                },
                Err(_) => {
                    if shipped.is_none() {
                        let swf = ssf2_converter::swf_parser::parse(&ssf2_converter::ssf::decompress(raw)?)?;
                        shipped = Some(swf.abc_blocks.iter()
                            .flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap_or_default())
                            .map(|c| norm(&c.text)).collect::<std::collections::HashSet<_>>());
                    }
                    if shipped.as_ref().is_some_and(|s| s.contains(&norm(&text))) { continue; }
                }
            }
        }
        out.push(as3c::Source { path: f.strip_prefix(dir).unwrap_or(f).display().to_string(), text });
    }
    Ok(out)
}

pub fn for_ssf2(project: &Path) -> Result<Ssf2Package> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    if native_of(dir) != Native::Ssf2 { bail!("{} is not a project native to SSF2: it publishes for Fraymakers", project.display()); }
    let source = ProjectTag::load(dir).source(dir)?;
    let name = source.file_name().ok_or_else(|| anyhow!("the source package has no name"))?;
    let out_dir = dir.join("build/ssf2");
    let out = out_dir.join(name);
    let mut stats = Vec::new();
    files_under(&stats_dir(dir), &mut stats);
    stats.retain(|f| f.extension().is_some_and(|x| x == "json"));
    let fighters: Vec<String> = stats.iter().filter_map(|f| f.file_stem().and_then(|s| s.to_str()).map(str::to_string)).collect();
    let mut inputs = stats.clone();
    inputs.push(source.clone());
    // (and how its clips are set to play)
    inputs.push(dir.join(TAG));
    // (and its content, an edit of which is said)
    inputs.push(dir.join("library/manifest.json"));
    // (and what the plugins it uses read: its scripts and entities)
    for (folder, ext) in [("library/scripts", "hx"), ("library/entities", "entity")] { crate::trail_view::walk(&dir.join(folder), ext, &mut inputs); }
    // (and its colours)
    crate::trail_view::walk(&dir.join("library"), "palettes", &mut inputs);
    // (and its pictures and sounds)
    for ext in ["png", "wav", "ogg", "mp3"] { crate::trail_view::walk(&dir.join("library"), ext, &mut inputs); }
    // (and its own ActionScript: `.as` files, and the scripts its `.meta` says are ActionScript)
    let mut own = Vec::new();
    crate::trail_view::walk(&dir.join("library/scripts"), "as", &mut own);
    let mut scripts = Vec::new();
    crate::trail_view::walk(&dir.join("library/scripts"), "hx", &mut scripts);
    own.extend(scripts.into_iter().filter(|f| is_as3(f)));
    inputs.extend(own.iter().cloned());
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
    for (file, fighter) in stats.iter().zip(&fighters) {
        let want: ssf2_converter::declared::Declared = serde_json::from_str(&std::fs::read_to_string(file)?).with_context(|| format!("reading {}", file.display()))?;
        let (next, w) = ssf2_converter::declared_write::write_into(&swf, fighter, &want)?;
        if !w.changed.is_empty() { swf = next; }
        changed_of.push(w.changed.clone());
        written.changed.extend(w.changed);
        written.not_written.extend(w.not_written);
    }
    // (what was written is read back the way an import reads it: a value that did not take is an error, not a quiet miss)
    if !written.changed.is_empty() {
        for ((file, fighter), changed) in stats.iter().zip(&fighters).zip(&changed_of) {
            if changed.is_empty() { continue; }
            let want: ssf2_converter::declared::Declared = serde_json::from_str(&std::fs::read_to_string(file)?)?;
            let got = ssf2_converter::declared_write::read_from(&swf, fighter)?;
            let (want, got) = (serde_json::to_value(&want)?, serde_json::to_value(&got)?);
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
    let (costumes, colours) = costumes_into(dir, &fighters, &out_dir)?;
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
            let summary = run_conversion(opts).context("converting the project for Fraymakers")?;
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
}

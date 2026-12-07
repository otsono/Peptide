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

const TAG: &str = "peptide.json";

fn tag(project_dir: &Path) -> Value {
    std::fs::read_to_string(project_dir.join(TAG)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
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
    if matches!(tag(project_dir)["native"].as_str(), Some("ssf2")) { Native::Ssf2 } else { Native::Fraymakers }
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
    Ok(project_dir.join(tag(project_dir)["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?))
}

/// what the frame scripts of a project native to SSF2 show: the clip and frames of each animation
/// (`ssf2_converter::frame_map`). none for a project native to Fraymakers.
pub fn frame_scripts(project_dir: &Path) -> Vec<ssf2_converter::frame_map::Shown> {
    serde_json::from_value(tag(project_dir)["frameScripts"].clone()).unwrap_or_default()
}

/// a project native to SSF2 imported before its animations carried their clips' frame code: the
/// package read again for which clip each animation shows, and that code put on its frames. once.
pub fn frame_scripts_ensure(project_dir: &Path) -> Result<()> {
    if native_of(project_dir) != Native::Ssf2 || !tag(project_dir)["frameScripts"].is_null() { return Ok(()) }
    let t = tag(project_dir);
    let source = project_dir.join(t["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?);
    let staging = std::env::temp_dir().join(format!("peptide-frames-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let mut opts = ConvertOptions::new(&source);
    opts.output = staging.clone();
    let shown = { let _frames = ssf2_converter::frame_map::record(); let r = run_conversion(opts); let s = ssf2_converter::frame_map::take(); r.map(|_| s) };
    let _ = std::fs::remove_dir_all(&staging);
    let raw = std::fs::read(&source)?;
    let shown = crate::native_frames::put(project_dir, &shown?, &ssf2_converter::ssf::decompress(&raw).unwrap_or(raw.clone()))?;
    let mut t = t;
    t["frameScripts"] = serde_json::to_value(shown)?;
    std::fs::write(project_dir.join(TAG), serde_json::to_string_pretty(&t)?)?;
    Ok(())
}

/// an error unless the project in this folder may have `feature` built (`can`).
pub fn require(project_dir: &Path, feature: &str) -> Result<()> {
    if can(project_dir).get(feature).copied().unwrap_or(false) { return Ok(()); }
    bail!("a {} project cannot have {feature}: {} files do not carry it", format_of(project_dir), format_of(project_dir))
}

/// a project converted for Fraymakers is marked as native to it, with where it came from.
pub fn mark_fraymakers(project_dir: &Path, input: &Path) {
    let _ = std::fs::write(project_dir.join(TAG), serde_json::to_string_pretty(&json!({ "native": Native::Fraymakers.name(), "from": input.display().to_string() })).unwrap_or_default());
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

/// import an SSF2 package as a project native to SSF2: the structure in the editor's format, the
/// package's own code in place of scripts, the package kept in `source/`. the options are a
/// conversion's. a Fraymakers-native project already at the destination is left alone.
pub fn import(mut opts: ConvertOptions) -> Result<ConversionSummary> {
    let (input, output) = (opts.input.clone(), opts.output.clone());
    let staging = output.join(format!(".import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    opts.output = staging.clone();
    let done = (|| -> Result<ConversionSummary> {
        // (what the package declares is written out as the conversion reads it)
        let declared = staging.join(".declared");
        let (mut summary, shown) = {
            let _keep = ssf2_converter::declared::record_into(&declared);
            let _frames = ssf2_converter::frame_map::record();
            let s = run_conversion(opts)?;
            (s, ssf2_converter::frame_map::take())
        };
        let made = project_folder(&summary);
        let rel = made.strip_prefix(&staging).map_err(|_| anyhow!("the conversion wrote outside its folder"))?.to_path_buf();
        if rel.as_os_str().is_empty() { bail!("import: this package converts into several projects; import one fighter of it with --name"); }
        let dest = output.join(&rel);
        if dest.exists() && native_of(&dest) != Native::Ssf2 {
            bail!("import: {} already holds a project native to Fraymakers. import under another id (--id), or move that project", dest.display());
        }
        // the stats, as the package states them
        copy_tree(&declared, &stats_dir(&made), &|_| false)?;
        // the code: every script translated for Fraymakers goes, and the package's own classes come in its place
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
        for block in &swf.abc_blocks {
            let Ok(found) = ssf2_converter::as3_source::classes(block) else { continue };
            for class in found {
                let name: String = class.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
                if name.is_empty() { continue; }
                let file = source.join(format!("{name}.hx"));
                std::fs::write(&file, &class.text)?;
                std::fs::write(format!("{}.meta", file.display()), serde_json::to_string_pretty(&json!({
                    "export": false, "guid": ssf2_converter::uuid_gen::det_uuid(&format!("source:{}", class.name)), "id": format!("source_{name}"),
                    "language": "as3", "pluginMetadata": {}, "plugins": [], "tags": ["ssf2"], "version": 1 }))?)?;
                classes += 1;
            }
        }
        // the frame code of the clips the animations show, on their frames, in the package's own language
        let shown = crate::native_frames::put(&made, &shown, &swf_bytes)?;
        // the package itself, which is where its code is read from when the project is published
        let kept = made.join("source");
        std::fs::create_dir_all(&kept)?;
        let file = input.file_name().ok_or_else(|| anyhow!("the input has no file name"))?;
        std::fs::write(kept.join(file), &raw)?;
        std::fs::write(made.join(TAG), serde_json::to_string_pretty(&json!({
            "native": Native::Ssf2.name(), "source": format!("source/{}", file.to_string_lossy()), "from": std::fs::canonicalize(&input).unwrap_or(input.clone()).display().to_string(), "classes": classes, "frameScripts": shown }))?)?;
        let _ = std::fs::remove_dir_all(made.join("build"));
        if dest.exists() { std::fs::remove_dir_all(&dest)?; }
        if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::rename(&made, &dest)?;
        summary.fraytools_files = summary.fraytools_files.iter().map(|f| f.strip_prefix(&staging).map(|r| output.join(r)).unwrap_or_else(|_| f.clone())).collect();
        summary.project_dir = dest;
        Ok(summary)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// the project to pack for Fraymakers. one native to Fraymakers is itself. one native to SSF2 is
/// built in its `build/fraymakers` folder: everything of the project as it stands (its entities,
/// pictures, sounds, colours, manifest), with its code and its stats translated: the code from the
/// package kept in it, the stats from the project's own files. the translation is kept in
/// `build/translated` and done again only when the package or those files change.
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
    /// false when the one from before was still current
    pub made: bool,
}

/// the package a project native to SSF2 was imported from, kept in the project.
pub fn source_package(dir: &Path) -> Result<PathBuf> {
    if native_of(dir) != Native::Ssf2 { bail!("{} is not a project native to SSF2", dir.display()); }
    Ok(dir.join(tag(dir)["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?))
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
    serde_json::from_value(tag(dir)["clips"].clone()).unwrap_or_default()
}

/// keep how the clip in `folder` is drawn.
pub fn set_clip_def(dir: &Path, folder: &str, def: &ssf2_converter::clip_frames::ClipDef) -> Result<()> {
    let mut t = tag(dir);
    if !t.is_object() { bail!("{TAG} did not read"); }
    t["clips"][folder] = serde_json::to_value(def)?;
    std::fs::write(dir.join(TAG), serde_json::to_string_pretty(&t)?)?;
    Ok(())
}

pub fn for_ssf2(project: &Path) -> Result<Ssf2Package> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    if native_of(dir) != Native::Ssf2 { bail!("{} is not a project native to SSF2: it publishes for Fraymakers", project.display()); }
    let source = dir.join(tag(dir)["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?);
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
    // (and what the plugins it uses read: its scripts and entities)
    for (folder, ext) in [("library/scripts", "hx"), ("library/entities", "entity")] { crate::trail_view::walk(&dir.join(folder), ext, &mut inputs); }
    // (and its own ActionScript)
    let mut own = Vec::new();
    crate::trail_view::walk(&dir.join("library/scripts"), "as", &mut own);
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
        return Ok(Ssf2Package { path: out, written, played, code, plugins, made: false });
    }
    let raw = std::fs::read(&source)?;
    let mut swf = ssf2_converter::ssf::decompress(&raw)?;
    let mut written = ssf2_converter::declared_write::Written::default();
    for (file, fighter) in stats.iter().zip(&fighters) {
        let want: ssf2_converter::declared::Declared = serde_json::from_str(&std::fs::read_to_string(file)?).with_context(|| format!("reading {}", file.display()))?;
        let (next, w) = ssf2_converter::declared_write::write_into(&swf, fighter, &want)?;
        if !w.changed.is_empty() { swf = next; }
        written.changed.extend(w.changed);
        written.not_written.extend(w.not_written);
    }
    // (what was written is read back the way an import reads it: a value that did not take is an error, not a quiet miss)
    if !written.changed.is_empty() {
        for (file, fighter) in stats.iter().zip(&fighters) {
            let want: ssf2_converter::declared::Declared = serde_json::from_str(&std::fs::read_to_string(file)?)?;
            let got = ssf2_converter::declared_write::read_from(&swf, fighter)?;
            let (want, got) = (serde_json::to_value(&want)?, serde_json::to_value(&got)?);
            for path in written.changed.iter() {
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
    // its clips, played as the project sets them
    let defs: Vec<ssf2_converter::clip_frames::ClipDef> = clip_defs(dir).into_values().collect();
    let (swf, played) = ssf2_converter::clip_write::write_plays(&swf, &defs).context("setting how the package's clips play")?;
    // the project's own ActionScript compiled in: a class the package has takes the members a file states,
    // a class it has not is added (before the plugins, which start from the fighters' own code as it then is)
    let mut code = Vec::new();
    let mut sources = own.iter().map(|f| Ok(as3c::Source { path: f.strip_prefix(dir).unwrap_or(f).display().to_string(), text: std::fs::read_to_string(f)? }))
        .collect::<Result<Vec<_>>>()?;
    // (and what its frame scripts change in the clips the animations show)
    sources.extend(crate::native_frames::sources(dir, &frame_scripts(dir))?);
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
    let bytes = if written.changed.is_empty() && played.is_empty() && code.is_empty() && trail.is_none() { raw } else { ssf2_converter::ssf::rewrap(&raw, &swf) };
    std::fs::create_dir_all(&out_dir)?;
    std::fs::write(&out, bytes)?;
    let mut said = serde_json::to_value(&written)?;
    said["played"] = json!(played);
    said["code"] = json!(code);
    said["plugins"] = json!(plugins);
    std::fs::write(&report, serde_json::to_string_pretty(&said)?)?;
    std::fs::write(out_dir.join("stamp"), &stamp)?;
    Ok(Ssf2Package { path: out, written, played, code, plugins, made: true })
}

/// a project native to SSF2 exported: its package, built as `for_ssf2` builds it, put in the
/// project's `export` folder under the package's own name.
pub fn export_ssf(project: &Path) -> Result<(PathBuf, Ssf2Package)> {
    let built = for_ssf2(project)?;
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?.join("export");
    std::fs::create_dir_all(&dir)?;
    let at = dir.join(built.path.file_name().ok_or_else(|| anyhow!("the package has no name"))?);
    std::fs::copy(&built.path, &at)?;
    Ok((at, built))
}

pub fn for_fraymakers(project: &Path) -> Result<PathBuf> {
    let dir = project.parent().ok_or_else(|| anyhow!("the project has no folder"))?;
    if native_of(dir) != Native::Ssf2 { return Ok(project.to_path_buf()); }
    let t = tag(dir);
    let source = dir.join(t["source"].as_str().ok_or_else(|| anyhow!("{TAG} names no source package"))?);
    let stem = project.file_stem().and_then(|s| s.to_str()).ok_or_else(|| anyhow!("the project has no name"))?.to_string();
    let translated = dir.join("build/translated");
    // (the translation is of the package's code and of the stats the project holds: it is done again when either changes)
    let mut inputs = vec![source.clone()];
    files_under(&stats_dir(dir), &mut inputs);
    let stamp = stamp_of(&inputs);
    if std::fs::read_to_string(translated.join("stamp")).ok().as_deref() != Some(stamp.as_str()) {
        let _ = std::fs::remove_dir_all(&translated);
        let mut opts = ConvertOptions::new(&source);
        opts.output = translated.clone();
        // (its costumes and what it borrows from the game are looked for where the package was imported from)
        let from = t["from"].as_str().map(PathBuf::from);
        opts.misc_ssf = from.as_ref().and_then(|f| f.parent()).map(|p| p.join("misc.ssf")).filter(|p| p.exists());
        opts.game = crate::config::Config::load().ssf2_app();
        { let _from = ssf2_converter::declared::read_from(&stats_dir(dir)); run_conversion(opts).context("translating the project's code and stats for Fraymakers")?; }
        std::fs::write(translated.join("stamp"), &stamp)?;
    }
    // (the conversion files the project under the id it works out, the same one the import did)
    let made = std::fs::read_dir(&translated)?.flatten().map(|e| e.path()).find(|p| p.join("library").is_dir())
        .or_else(|| translated.join("library").is_dir().then(|| translated.clone())).ok_or_else(|| anyhow!("the translation made no project"))?;
    let out = dir.join("build/fraymakers");
    // the project as it stands, less the package's own code, which Fraymakers cannot run
    copy_tree(&dir.join("library"), &out.join("library"), &|p| p.ends_with("scripts/Source") || p.ends_with("library/stats"))?;
    // and the translated code: every script the project does not hold itself
    let mut code = Vec::new();
    files_under(&made.join("library/scripts"), &mut code);
    for f in code {
        let rel = f.strip_prefix(made.join("library"))?;
        if dir.join("library").join(rel).exists() { continue; }
        let to = out.join("library").join(rel);
        if let Some(parent) = to.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::copy(&f, &to)?;
    }
    let built = out.join(format!("{stem}.fraytools"));
    if !built.exists() {
        let from = std::fs::read_dir(&made)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "fraytools")).ok_or_else(|| anyhow!("the translation made no project file"))?;
        std::fs::copy(from, &built)?;
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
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

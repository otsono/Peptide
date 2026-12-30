//! `peptide pack --project <.fraytools>`: build the package the engine loads straight from
//! the project's library, in-process, and drop it into every publish folder the project
//! names.
//!
//! This reads the library off disk (the `.meta` beside each file carries its id, guid,
//! language and export flag); `fra_pack` builds the package from it.

use anyhow::{anyhow, bail, Context, Result};
use fra_pack::{Audio, Library, Script};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use crate::arg_val;
use crate::places::Standing;

/// what a package is made of, a mark of each part's content: what differs between two packages of a project says how
/// much of a running game has to start over to show the new one (`trail_engine::Need`)
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Parts {
    pub id: String,
    /// the manifest, the sounds and the colours, and each library file's own settings
    pub held: u64,
    /// scripts a match runs from its start
    pub scripts: u64,
    /// scripts read afresh by whatever uses them next: the stats of anything, and what a projectile or an effect runs
    pub stats: u64,
    pub entities: u64,
    pub pictures: u64,
}

impl Parts {
    fn of(id: &str, lib: &Library) -> Parts {
        use std::hash::{Hash, Hasher};
        fn mark(what: impl FnOnce(&mut std::hash::DefaultHasher)) -> u64 { let mut h = std::hash::DefaultHasher::new(); what(&mut h); h.finish() }
        // (which script is what is stated by the content that names it, in the manifest)
        let mut afresh: BTreeSet<&str> = BTreeSet::new();
        for c in lib.manifest["content"].as_array().into_iter().flatten() {
            for (k, v) in c.as_object().into_iter().flatten() {
                let made_in_play = matches!(c["type"].as_str(), Some("projectile" | "customGameObject"));
                if k.ends_with("StatsId") || (k == "scriptId" && made_in_play) { afresh.extend(v.as_str()); }
            }
        }
        let scripts = |of: bool| mark(|h| for s in lib.scripts.iter().filter(|s| s.meta["id"].as_str().is_some_and(|id| afresh.contains(id)) == of) { s.text.hash(h); });
        let mut images: Vec<_> = lib.images.iter().collect();
        images.sort();
        Parts {
            id: id.to_string(),
            held: mark(|h| {
                (lib.manifest.to_string(), lib.manifest_meta.to_string()).hash(h);
                for s in &lib.scripts { s.meta.to_string().hash(h); }
                for (p, m) in &lib.palettes { (p.to_string(), m.to_string()).hash(h); }
                for a in &lib.audio { (a.meta.to_string(), &a.bytes).hash(h); }
            }),
            scripts: scripts(false),
            stats: scripts(true),
            entities: mark(|h| for e in &lib.entities { e.to_string().hash(h); }),
            pictures: mark(|h| images.hash(h)),
        }
    }
}

fn game_of(args: &[String]) -> Option<PathBuf> {
    // (one named is that one or none, never the installed game in its place)
    match arg_val(args, "--fraymakers-root") { Some(root) => Some(PathBuf::from(root)).filter(|p| p.is_dir()), None => crate::config::Config::load().fraymakers_installed() }
}

/// the publish folders a project lists that the user has yet to allow, each as it ends up on this computer
pub fn to_ask(project: &Path) -> Vec<String> {
    let Some(dir) = project.parent() else { return Vec::new() };
    // (one kept for SSF2 exports to the folders that say its form, and any other to the rest)
    let ssf2 = crate::native_project::native_of(dir) == crate::native_project::Native::Ssf2;
    let Some(v) = std::fs::read_to_string(project).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return Vec::new() };
    let game = game_of(&[]);
    let mut out: Vec<String> = crate::native_project::publish_folders(&v).filter(|(form, _)| form.is_some() == ssf2)
        .map(|(_, p)| crate::places::standing(dir, &dir.join(p).join("a.fra"), game.as_deref())).filter(|(_, how)| *how == Standing::Ask)
        // (one that is nowhere on this computer is skipped as it is; a server is asked about without a look at it)
        .filter(|(to, _)| crate::places::unread(to, dir) || to.is_dir() || to.parent().is_some_and(Path::is_dir))
        .map(|(to, _)| to.display().to_string()).collect();
    out.sort(); out.dedup();
    out
}

/// whether a file goes in a publish folder the project lists, or why not (and whether that is for the user to allow)
pub fn may_write(project_dir: &Path, file: &Path, game: Option<&Path>, everywhere: bool) -> std::result::Result<(), (bool, String)> {
    let dir = file.parent().unwrap_or(file);
    let (to, how) = crate::places::standing(project_dir, file, game);
    if !crate::places::unread(&to, project_dir) && !dir.is_dir() && !dir.parent().is_some_and(Path::is_dir) { return Err((false, format!("publish folder not found, skipped: {}", dir.display()))); }
    if how == Standing::Fine || everywhere { return Ok(()); }
    Err((true, format!("publish folder {}, skipped: {}", if how == Standing::Ask { "not allowed yet" } else { "not allowed" }, to.display())))
}

/// the warnings the packer gave (what it packed anyway), once the package is written
pub fn pack(args: &[String]) -> Result<Vec<String>> { pack_parts(args).map(|(warnings, _)| warnings) }

/// the same, with what the package is made of
pub fn pack_parts(args: &[String]) -> Result<(Vec<String>, Parts)> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("peptide pack --project <abs.fraytools> [--out <dir>]... [--everywhere] [--test-root <dir>]\n\n\
build the engine package from the project's library, in-process, and write it to every\n\
publish folder the project names (or only to the --out dirs when given, or only to\n\
<test-root>/<id>/ for a build to test with). a folder outside the\n\
project and the game is skipped until it is allowed in the app; --everywhere writes to\n\
it anyway, this once. prints the path of each package written.");
        return Ok(Default::default());
    }
    let project = arg_val(args, "--project").ok_or_else(|| anyhow!("pack: --project <.fraytools> is required"))?;
    // absolute, so the project's publish folders (relative to it) resolve against it and not
    // against wherever this was run from
    let project = crate::places::project(Path::new(&project)).context("pack")?;
    // (a project native to SSF2 is packed as its Fraymakers build: its code translated, the rest as it stands)
    let (project, translated) = crate::native_project::for_fraymakers(&project)?;
    let project_dir = project.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let lib = project_dir.join("library");
    crate::trail_textures::refresh(&project_dir).map_err(|e| anyhow!("cutting a trail texture: {e}"))?;
    if !lib.is_dir() { bail!("pack: no library beside the project at {}", lib.display()); }
    let problems = crate::project_check::check(&project);
    let said = |p: &crate::project_check::Problem| format!("{}{}: {}", p.file, p.line.map(|l| format!(":{l}")).unwrap_or_default(), p.message);
    let errors: Vec<String> = problems.iter().filter(|p| p.level == "error").map(said).collect();
    if !errors.is_empty() { bail!("the game cannot load this project as it is:\n{}", errors.join("\n")); }

    // a build to test with goes in its own folder under `--test-root`, named for the package, and
    // nowhere else: a test never writes over what was published
    let test_root = arg_val(args, "--test-root").map(PathBuf::from);
    let (mut not_ours, mut no_game) = (Vec::new(), false);
    let outs: Vec<PathBuf> = if test_root.is_some() { Vec::new() } else {
        let given: Vec<PathBuf> = args.windows(2).filter(|w| w[0] == "--out").map(|w| PathBuf::from(&w[1])).collect();
        if !given.is_empty() { given } else {
            // the game's own custom folder for this project is a publish folder whether or
            // not the project lists it yet, unless it was taken off the list (`publish.game`)
            let taken_off = crate::native_project::ProjectTag::load(&project_dir)["publish"]["game"] == false;
            let stem = project.file_name().and_then(|s| s.to_str()).unwrap_or("").trim_end_matches(".fraytools").to_string();
            let root = game_of(args).filter(|_| !taken_off);
            no_game = root.is_none() && !taken_off;
            if let Some(root) = root {
                let custom = root.join("custom").join(&stem);
                ensure_publish_folder(&project, &project_dir, &custom);
            }
            let proj: Value = serde_json::from_str(&std::fs::read_to_string(&project)?)?;
            // (one whose id asks for a file of SSF2's gets nothing: neither game loads a Fraymakers project as one)
            for (form, p) in crate::native_project::publish_folders(&proj) { if let Some(form) = form { not_ours.push(format!("a Fraymakers project has no {} to publish, skipped: {p}", form.to_uppercase())); } }
            crate::native_project::publish_folders(&proj).filter(|(form, _)| form.is_none()).map(|(_, p)| project_dir.join(p)).collect()
        }
    };
    if outs.is_empty() && test_root.is_none() {
        bail!("pack: the project has no publish folder: add one in Project Settings, or set the Fraymakers folder in Settings");
    }

    let library = read_library(&lib)?;
    let built = fra_pack::build(&library)?;
    if built.name.is_empty() || !crate::places::goes_down(Path::new(&built.name)) || built.name.contains('/') || built.name.contains('\\') || built.name.contains("..") {
        bail!("pack: invalid resourceId {:?}", built.name);
    }
    // (the project's own publish folders, as against a folder asked for by --out or a test build's)
    let listed = test_root.is_none() && !args.iter().any(|a| a == "--out");
    let outs = match &test_root { Some(root) => vec![root.join(&built.name)], None => outs };
    let mut warnings = translated;
    warnings.extend(not_ours);
    warnings.extend(built.warnings.iter().cloned());
    warnings.extend(problems.iter().filter(|p| p.level != "error").map(said));
    let (mut wrote, mut held, mut failed) = (0, 0, None);
    let game = game_of(args);
    for dir in outs {
        let path = dir.join(format!("{}.fra", built.name));
        // a publish folder the project lists is resolved beside it: one that points nowhere on this machine (the
        // project was moved, or made on another one) is skipped, never built up folder by folder wherever it lands,
        // and one outside the project and the game is written to only once the user has said so
        if listed {
            if let Err((turned_down, why)) = may_write(&project_dir, &path, game.as_deref(), args.iter().any(|a| a == "--everywhere")) {
                warnings.push(why);
                if turned_down { held += 1; }
                continue;
            }
        }
        let put = std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))
            .and_then(|_| crate::platform::write_atomic(&path, &built.bytes).with_context(|| format!("writing {}", path.display())));
        match put {
            Ok(()) => { wrote += 1; println!("{}", path.display()); }
            // (a folder that cannot be written to leaves the others written)
            Err(e) => { warnings.push(format!("{e:#}")); failed = Some(e); }
        }
    }
    if wrote == 0 {
        return Err(failed.unwrap_or_else(|| anyhow!(if held > 0 { "pack: none of the project's publish folders is allowed on this computer: add one in Project Settings, name one with --out, or write to them all with --everywhere" } else { "pack: none of the project's publish folders exists on this computer: add one in Project Settings, or set the Fraymakers folder in Settings" })));
    }
    if no_game { warnings.push("Fraymakers wasn't found, so the package isn't in the game. Set the Fraymakers folder in Settings".into()); }
    for w in &warnings { eprintln!("pack: warning: {w}"); }
    eprintln!("pack: {} entities, {} scripts, {} audio, {} sheet(s), {} bytes",
        built.entities, built.scripts, built.audio, built.sheets, built.bytes.len());
    Ok((warnings, Parts::of(&built.name, &library)))
}

fn read_json(p: &Path) -> Result<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?)
        .with_context(|| format!("parsing {}", p.display()))
}

/// the `.meta` beside a library file
fn meta_of(p: &Path) -> Result<Value> { read_json(&meta_path(p)) }
fn has_meta(p: &Path) -> bool { meta_path(p).is_file() }
fn meta_path(p: &Path) -> PathBuf {
    let mut m = p.as_os_str().to_owned();
    m.push(".meta");
    PathBuf::from(m)
}

fn ext_of(p: &Path) -> String { p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }

/// every file under `dir` whose name ends in one of `exts` (in any case), a folder's own in name order; hidden files and folders are not the library's
fn walk(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() { walk(&p, exts, out); }
        else if exts.contains(&ext_of(&p).as_str()) { out.push(p); }
    }
}

/// the library off disk: every file the package takes, whichever folder it is in, in path order, and the
/// bytes of the pictures an entity draws. a script or a sound with no `.meta` has no id to be found by, so
/// it stays out (the project check says so)
pub fn read_library(lib: &Path) -> Result<Library> {
    let mut entity_files = Vec::new();
    walk(lib, &["entity"], &mut entity_files);
    let entities: Vec<Value> = entity_files.par_iter().map(|p| read_json(p)).collect::<Result<_>>()?;
    let drawn: BTreeSet<&str> = entities.iter()
        .flat_map(|e| e["symbols"].as_array().into_iter().flatten())
        .filter(|s| s["type"] == "IMAGE").filter_map(|s| s["imageAsset"].as_str()).collect();

    let mut sprite_files = Vec::new();
    walk(lib, &["png", "jpg", "jpeg"], &mut sprite_files);
    let images = sprite_files.par_iter().filter_map(|p| {
        let guid = meta_of(p).ok()?.get("guid").and_then(Value::as_str)?.to_string();
        drawn.contains(guid.as_str()).then(|| Ok((guid, std::fs::read(p).with_context(|| format!("reading {}", p.display()))?)))
    }).collect::<Result<_>>()?;

    let mut hx = Vec::new();
    walk(lib, &["hx"], &mut hx);
    hx.retain(|p| has_meta(p));
    let scripts = hx.par_iter().map(|p| Ok(Script { meta: meta_of(p)?, text: std::fs::read_to_string(p)? }))
        .collect::<Result<_>>()?;

    let manifest = lib.join("manifest.json");
    let mut pal_files = Vec::new();
    walk(lib, &["palettes"], &mut pal_files);
    let palettes = pal_files.iter().map(|p| Ok((read_json(p)?, meta_of(p).unwrap_or_else(|_| json!({})))))
        .collect::<Result<_>>()?;

    let mut audio_files = Vec::new();
    walk(lib, &["wav", "ogg", "mp3"], &mut audio_files);
    audio_files.retain(|p| has_meta(p));
    audio_files.sort();
    let audio = audio_files.par_iter().map(|p| Ok(Audio {
        meta: meta_of(p)?,
        format: ext_of(p),
        bytes: std::fs::read(p)?,
    })).collect::<Result<_>>()?;

    Ok(Library {
        images, entities, scripts,
        manifest: read_json(&manifest)?, manifest_meta: meta_of(&manifest)?,
        palettes, audio,
    })
}

/// Ensure the project's `publishFolders` includes `folder` (e.g. the Fraymakers
/// custom/<char> dir), stored RELATIVE to the project dir. a project's publishFolders[].path
/// resolves relative to the project dir, so an absolute path would re-resolve into a bogus
/// nested location. The converter rewrites publishFolders to just ./build, so this runs on
/// every pack.
fn ensure_publish_folder(project_file: &Path, project_dir: &Path, folder: &Path) {
    let mut proj: Value = match std::fs::read_to_string(project_file).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
    {
        Some(v) => v,
        None => { eprintln!("WARN: could not read project to set publishFolders"); return; }
    };
    let _ = std::fs::create_dir_all(folder);
    let target = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let rel = pathdiff_relative(project_dir, folder);

    let arr = proj.get_mut("publishFolders").and_then(|v| v.as_array_mut());
    let mut folders = match arr {
        Some(a) => a.clone(),
        None => Vec::new(),
    };
    // existing entry pointing at the same resolved dir?
    for f in folders.iter_mut() {
        if let Some(p) = f.get("path").and_then(|v| v.as_str()) {
            if crate::places::same(project_dir, &project_dir.join(p), &target) {
                if p == rel { return; } // already correct
                f["path"] = json!(rel); // self-heal a stale absolute/wrong entry
                proj["publishFolders"] = Value::Array(folders);
                if let Ok(s) = serde_json::to_string_pretty(&proj) {
                    let _ = crate::platform::write_atomic(project_file, s);
                }
                eprintln!("normalized Fraymakers publish folder to relative: {rel}");
                return;
            }
        }
    }
    folders.push(json!({ "id": "fraymakers0", "path": rel }));
    proj["publishFolders"] = Value::Array(folders);
    if let Ok(s) = serde_json::to_string_pretty(&proj) {
        let _ = crate::platform::write_atomic(project_file, s);
    }
    eprintln!("added Fraymakers publish folder: {rel}");
}

/// Path of `to` relative to `from` (both treated as dirs), using `..` as needed. Falls back
/// to the absolute path string if they share no common base.
fn pathdiff_relative(from: &Path, to: &Path) -> String {
    let from = std::fs::canonicalize(from).unwrap_or_else(|_| from.to_path_buf());
    let to = std::fs::canonicalize(to).unwrap_or_else(|_| to.to_path_buf());
    let fc: Vec<_> = from.components().collect();
    let tc: Vec<_> = to.components().collect();
    let mut i = 0;
    while i < fc.len() && i < tc.len() && fc[i] == tc[i] { i += 1; }
    if i == 0 {
        return to.to_string_lossy().replace('\\', "/");
    }
    let mut rel = PathBuf::new();
    for _ in i..fc.len() { rel.push(".."); }
    for c in &tc[i..] { rel.push(c.as_os_str()); }
    let s = rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() { ".".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn picture(p: &Path, rgba: [u8; 4]) {
        image::RgbaImage::from_pixel(4, 4, image::Rgba(rgba)).save(p).unwrap();
    }

    fn entity(x: f64) -> String {
        format!(r#"{{"id":"e","guid":"g","animations":[{{"name":"idle","layers":["l"]}}],
            "layers":[{{"$id":"l","type":"IMAGE","name":"art","keyframes":["k"]}}],
            "keyframes":[{{"$id":"k","length":1,"symbol":"s"}}],
            "symbols":[{{"$id":"s","type":"IMAGE","imageAsset":"img","x":{x},"y":4.0}}]}}"#)
    }

    /// the package's header, and its first sheet's top-left pixel
    fn read_package(p: &Path) -> (Value, [u8; 4]) {
        let b = std::fs::read(p).unwrap();
        let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let head: Value = serde_json::from_slice(&b[4..4 + n]).unwrap();
        let sheet = &head["spritesheets"][0];
        let at = 4 + n + sheet["bytesOffset"].as_u64().unwrap() as usize;
        let png = &b[at..at + sheet["bytesLength"].as_u64().unwrap() as usize];
        let px = image::load_from_memory(png).unwrap().to_rgba8().get_pixel(0, 0).0;
        (head, px)
    }

    /// What the app's Publish button does when it is pressed twice with the project edited in
    /// between: both publishes run in the one process, and the second packs what is on disk now.
    #[test]
    fn a_second_publish_in_one_process_packs_the_edits() {
        let dir = std::env::temp_dir().join(format!("peptide-repack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = dir.join("library");
        write(&dir.join("test.fraytools"), r#"{"publishFolders":[]}"#);
        write(&lib.join("manifest.json"), r#"{"resourceId":"test","content":[]}"#);
        write(&lib.join("manifest.json.meta"), r#"{"guid":"m","id":"manifest"}"#);
        write(&lib.join("scripts/Script.hx.meta"), r#"{"guid":"sg","id":"script"}"#);
        write(&lib.join("scripts/Script.hx"), "// first");
        write(&lib.join("sprites/a.png.meta"), r#"{"guid":"img"}"#);
        picture(&lib.join("sprites/a.png"), [0, 0, 255, 255]);
        write(&lib.join("entities/e.entity"), &entity(3.0));

        let out = dir.join("out");
        let args: Vec<String> = ["--project", dir.join("test.fraytools").to_str().unwrap(), "--out", out.to_str().unwrap()]
            .iter().map(|s| s.to_string()).collect();
        pack(&args).unwrap();
        let (first, first_px) = read_package(&out.join("test.fra"));

        write(&lib.join("scripts/Script.hx"), "// edited");
        write(&lib.join("entities/e.entity"), &entity(30.0));
        picture(&lib.join("sprites/a.png"), [255, 0, 0, 255]);
        pack(&args).unwrap();
        let (second, second_px) = read_package(&out.join("test.fra"));
        let _ = std::fs::remove_dir_all(&dir);

        let script = |h: &Value| h["scripts"].as_array().unwrap().iter()
            .find(|s| s["id"] == "script").unwrap()["value"].as_str().unwrap().to_string();
        let x = |h: &Value| h["entities"][0]["animations"][0]["layers"][0]["keyframes"][0]["symbol"]["data"][0].as_f64().unwrap();
        assert_eq!((script(&first), x(&first), first_px), ("// first".to_string(), 3.0, [0, 0, 255, 255]));
        assert_eq!((script(&second), x(&second), second_px), ("// edited".to_string(), 30.0, [255, 0, 0, 255]));
    }

    /// a file is packed from whichever folder of the library it is in and however its extension is written; a hidden
    /// folder is not the library's, nor is a script or a sound with no `.meta`. one laid out as usual packs in the order it did
    #[test]
    fn files_are_packed_from_any_folder_of_the_library() {
        let dir = std::env::temp_dir().join(format!("peptide-anywhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = dir.join("library");
        write(&lib.join("manifest.json"), r#"{"resourceId":"test","content":[]}"#);
        write(&lib.join("manifest.json.meta"), r#"{"guid":"m","id":"manifest"}"#);
        for (at, id) in [("scripts/b.hx", "b"), ("scripts/Sub/a.hx", "a"), ("extra/Foo.hx", "foo"), (".old/gone.hx", "gone"),
            ("audio/b.ogg", "sb"), ("audio/a.wav", "sa"), ("extra/HIT.WAV", "hit")] {
            write(&lib.join(at), id);
            write(&lib.join(format!("{at}.meta")), &format!(r#"{{"guid":"{id}","id":"{id}","export":true}}"#));
        }
        write(&lib.join("extra/loose.hx"), "");
        write(&lib.join("extra/fx.entity"), &entity(3.0));
        let shown = |file: &str| {
            let at = lib.join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            image::RgbImage::from_pixel(8, 8, image::Rgb([0, 0, 255])).save(&at).unwrap();
            write(&lib.join(format!("{file}.meta")), r#"{"guid":"img"}"#);
            let read = read_library(&lib).unwrap();
            let built = fra_pack::build(&read).unwrap();
            assert!(built.warnings.is_empty(), "{file}: {:?}", built.warnings);
            std::fs::write(dir.join("test.fra"), &built.bytes).unwrap();
            let px = read_package(&dir.join("test.fra")).1;
            std::fs::remove_file(&at).unwrap();
            assert!(px[0] < 16 && px[1] < 16 && px[2] > 239, "{file} is drawn as {px:?}");
            read
        };
        let read = shown("art/a.jpg");
        shown("sprites/Slash.PNG");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read.scripts.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["foo", "a", "b"]);
        assert_eq!(read.audio.iter().map(|a| (a.meta["id"].as_str().unwrap(), a.format.as_str())).collect::<Vec<_>>(), [("sa", "wav"), ("sb", "ogg"), ("hit", "wav")]);
        assert_eq!(read.entities.len(), 1);
    }

    /// a project moved, or made on another machine, still lists the publish folders it had there: pack writes
    /// where it can, skips one that points nowhere (making none of its folders), and fails only with nowhere left
    #[test]
    fn a_publish_folder_that_points_nowhere_is_skipped() {
        let dir = std::env::temp_dir().join(format!("peptide-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let proj = dir.join("proj");
        let lib = proj.join("library");
        write(&proj.join("test.fraytools"), r#"{"publishFolders":[{"id":"a","path":"build"},{"id":"b","path":"../gone/deep/custom/test"}]}"#);
        write(&lib.join("manifest.json"), r#"{"resourceId":"test","content":[]}"#);
        write(&lib.join("manifest.json.meta"), r#"{"guid":"m","id":"manifest"}"#);
        let args = |project: &Path| -> Vec<String> { ["--project", project.to_str().unwrap(), "--fraymakers-root", dir.join("no-game").to_str().unwrap()]
            .iter().map(|s| s.to_string()).collect() };

        let warned = pack(&args(&proj.join("test.fraytools"))).unwrap();
        assert!(proj.join("build/test.fra").is_file());
        assert!(!dir.join("gone").exists());
        assert!(warned.iter().any(|w| w.starts_with("publish folder not found, skipped:")));

        write(&proj.join("test.fraytools"), r#"{"publishFolders":[{"id":"b","path":"../gone/deep/custom/test"}]}"#);
        assert!(pack(&args(&proj.join("test.fraytools"))).is_err());

        // the game's own folder joins the list by itself, and stays off it once taken off
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let args: Vec<String> = ["--project", proj.join("test.fraytools").to_str().unwrap(), "--fraymakers-root", game.to_str().unwrap()].iter().map(|s| s.to_string()).collect();
        write(&proj.join("test.fraytools"), r#"{"publishFolders":[{"id":"a","path":"build"}],"pluginMetadata":{"com.peptide.Peptide":{"publish":{"game":false}}}}"#);
        pack(&args).unwrap();
        assert!(!game.join("custom").exists());
        write(&proj.join("test.fraytools"), r#"{"publishFolders":[{"id":"a","path":"build"}]}"#);
        pack(&args).unwrap();
        let there = game.join("custom/test/test.fra").is_file();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(there);
    }

    /// a folder outside the project and the game is skipped, and asked about, until the user allows it
    #[test]
    fn a_publish_folder_elsewhere_waits_for_an_answer() {
        let dir = std::env::temp_dir().join(format!("peptide-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (proj, away) = (dir.join("proj"), dir.join("away"));
        std::fs::create_dir_all(&away).unwrap();
        write(&proj.join("test.fraytools"), r#"{"publishFolders":[{"id":"a","path":"./build"},{"id":"b","path":"../away"}]}"#);
        write(&proj.join("library/manifest.json"), r#"{"resourceId":"test","content":[]}"#);
        write(&proj.join("library/manifest.json.meta"), r#"{"guid":"m","id":"manifest"}"#);
        let project = proj.join("test.fraytools");
        let run = || pack(&["--project".into(), project.display().to_string(), "--fraymakers-root".into(), dir.join("no-game").display().to_string()]).unwrap();
        assert!(run().iter().any(|w| w.starts_with("publish folder not allowed yet, skipped:")));
        assert!(proj.join("build/test.fra").is_file() && !away.join("test.fra").exists());
        let ask = to_ask(&project);
        assert_eq!(ask.len(), 1);
        crate::places::answered(&proj, &ask, true).unwrap();
        assert!(run().iter().all(|w| w.starts_with("Fraymakers wasn't found")) && away.join("test.fra").is_file() && to_ask(&project).is_empty());
        crate::places::answered(&proj, &["../away".into()], false).unwrap();
        std::fs::remove_file(away.join("test.fra")).unwrap();
        pack(&["--project".into(), project.display().to_string(), "--everywhere".into(), "--fraymakers-root".into(), dir.join("no-game").display().to_string()]).unwrap();
        assert!(away.join("test.fra").is_file(), "a quick export goes to every folder");
        std::fs::remove_file(away.join("test.fra")).unwrap();
        run();
        let there = away.join("test.fra").exists();
        assert!(!there && to_ask(&project).is_empty(), "turned down once, not asked again");
        // (a folder for a file of SSF2's gets nothing, and it is said, whatever is allowed)
        write(&project, r#"{"publishFolders":[{"id":"a","path":"./build"},{"id":"dat0","path":"./dat"},{"id":"swf1","path":"../away"}]}"#);
        let said = pack(&["--project".into(), project.display().to_string(), "--everywhere".into(), "--fraymakers-root".into(), dir.join("no-game").display().to_string()]).unwrap();
        assert!(said.iter().filter(|w| w.contains("no DAT to publish") || w.contains("no SWF to publish")).count() == 2, "{said:?}");
        assert!(!proj.join("dat").exists() && !away.join("test.fra").exists() && to_ask(&project).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pathdiff_relative_handles_normal_and_disjoint_roots() {
        assert_eq!(pathdiff_relative(Path::new("/a/b/proj"), Path::new("/a/b/proj/build")), "build");
        assert_eq!(pathdiff_relative(Path::new("/a/b/c"), Path::new("/a/x/y")), "../../x/y");
        // No common prefix (e.g. disjoint drives on Windows or disjoint uncanonicalized roots)
        assert_eq!(pathdiff_relative(Path::new("no_such_a/proj"), Path::new("no_such_b/custom/mario")), "no_such_b/custom/mario");
    }
}

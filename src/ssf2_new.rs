//! a new project kept in SSF2's code. it starts from the official Fraymakers template of its kind
//! (`new_project`), written as an SSF2 package: the template's pictures, sounds and boxes as the
//! template has them, its code ported by hand to ActionScript (`templates/ssf2/<kind>/`). the
//! package is then imported as any SSF2 package is, so what comes out is the same kind of project
//! opening an SSF2 file makes.
//!
//! every package carries its own copy of the api layer it is built on. none of it is in Peptide:
//! it is read out of the installed game's own packages as the project is made, the classes two of
//! them declare alike.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use ssf2_converter::package_build::{self, Parts};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// the kinds of project an SSF2 template is ported for (SSF2 has no assists)
pub const KINDS: [&str; 3] = ["character", "stage", "music"];

/// a new project kept in SSF2's code, made in `parent` from the latest `kind` template given
/// `name`: the template written as an SSF2 package, and that package opened as a project. gives its
/// `.fraytools` file.
pub fn create(kind: &str, name: &str, parent: &Path) -> Result<PathBuf, String> {
    if !KINDS.contains(&kind) { return Err(format!("SSF2 has no {kind}s")); }
    let scratch = parent.join(format!(".new-ssf2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let made = (|| -> Result<PathBuf, String> {
        // (first: nothing is downloaded for a project that can't be made)
        let api = api_layer().map_err(|e| format!("{e:#}"))?;
        let template = crate::new_project::create(kind, name, &scratch)?;
        let template = template.parent().ok_or("the template has no folder")?;
        let out = scratch.join(".package");
        let package = match kind { "music" => music(template, &out, &api), "stage" => music_ids().and_then(|ids| stage(template, &out, &api, &ids)), _ => character(template, &out, &api) }.map_err(|e| format!("{e:#}"))?;
        let mut opts = ssf2_converter::ConvertOptions::new(&package);
        opts.output = parent.to_path_buf();
        if !name.trim().is_empty() { opts.display_name = Some(name.trim().to_string()); }
        let summary = crate::native_project::convert_new(opts, true, false).map_err(|e| format!("{e:#}"))?;
        let dir = crate::native_project::project_folder(&summary);
        if kind == "character" { costumes_of(template, &dir).map_err(|e| format!("{e:#}"))?; }
        summary.fraytools_files.into_iter().find(|f| f.starts_with(&dir)).ok_or_else(|| "the package opened as no project".to_string())
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    made
}

/// the template's costumes, put in the project's palettes: a package keeps none, the game's table has them
fn costumes_of(template: &Path, dir: &Path) -> Result<()> {
    let at = dir.join("library/costumes.palettes");
    let palettes = |f: &Path| -> Result<Value> { serde_json::from_str(&std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))?).with_context(|| format!("reading {}", f.display())) };
    let (from, mut to) = (palettes(&template.join("library/costumes.palettes"))?, palettes(&at)?);
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let colors = list(&to["colors"]);
    for mut map in list(&from["maps"]) {
        if map["pluginMetadata"].as_object().into_iter().flatten().any(|(_, m)| m["isBase"] == true) { continue }
        // (each colour of the art, by the one of the template's it was drawn in)
        let targets = list(&map["colors"]);
        let swaps: Vec<Value> = colors.iter().map(|c| {
            let id = list(&from["colors"]).into_iter().find(|t| t["color"] == c["color"]).map(|t| t["$id"].clone());
            let target = targets.iter().find(|t| Some(&t["paletteColorId"]) == id.as_ref()).map_or(&c["color"], |t| &t["targetColor"]);
            serde_json::json!({ "paletteColorId": c["$id"], "targetColor": target })
        }).collect();
        map["colors"] = Value::from(swaps);
        to["maps"].as_array_mut().ok_or_else(|| anyhow!("the project has no costumes"))?.push(map);
    }
    std::fs::write(&at, serde_json::to_string_pretty(&to)?)?;
    Ok(())
}

/// what every package's code is built on
pub struct ApiLayer {
    /// the game's own compiled classes, as code blocks
    pub blocks: Vec<Vec<u8>>,
    pub classes: Vec<String>,
    /// the SWF version the game's packages are written in
    pub version: u8,
}

/// what the installed game lists, and the folder its packages are in
fn installed() -> Result<(ssf2_converter::ssf2_manifest::Inventory, PathBuf)> {
    let app = crate::config::Config::load().ssf2_needed().map_err(|e| anyhow!(e))?;
    let swf = crate::ssf2::ssf2_swf_path(&app);
    let data = swf.parent().map(|p| p.join("data")).unwrap_or_default();
    Ok((ssf2_converter::ssf2_manifest::read(&swf, &data)?, data))
}

/// the music a new stage plays: the first of the installed game's
fn music_ids() -> Result<Vec<String>> { Ok(installed()?.0.music.into_keys().take(3).collect()) }

/// the api layer, taken from the installed game's packages as they compiled it
pub fn api_layer() -> Result<ApiLayer> {
    let (inv, data) = installed()?;
    let file = |e: &ssf2_converter::ssf2_manifest::Entry| data.join(if e.file_pub.is_empty() { &e.file } else { &e.file_pub });
    // (two packages of different kinds: what they declare alike is what every package is built on)
    let a = inv.character.values().map(file).find(|f| f.is_file()).ok_or_else(|| anyhow!("the game has no fighter's package to read"))?;
    let b = inv.music.values().chain(inv.stage.values()).map(file).find(|f| f.is_file()).ok_or_else(|| anyhow!("the game has no package of another kind to read"))?;
    layer_of(&std::fs::read(a)?, &std::fs::read(b)?)
}

/// the classes two packages declare alike, as the second has them, in the version the first is written in
fn layer_of(a: &[u8], b: &[u8]) -> Result<ApiLayer> {
    let read = |f: &[u8]| -> Result<(BTreeMap<String, String>, Vec<Vec<u8>>, u8)> {
        let swf = ssf2_converter::ssf::decompress(f)?;
        let version = swf.get(3).copied().unwrap_or(10);
        let parsed = ssf2_converter::swf_parser::parse(&swf)?;
        let mut out = BTreeMap::new();
        for block in &parsed.abc_blocks {
            for c in ssf2_converter::as3_source::classes(block)? { out.insert(c.name, c.text); }
        }
        Ok((out, parsed.abc_blocks, version))
    };
    let ((one, _, version), (two, from, _)) = (read(a)?, read(b)?);
    let classes: Vec<String> = one.into_iter().filter(|(n, t)| two.get(n) == Some(t)).map(|(n, _)| n).collect();
    if classes.is_empty() { bail!("the game's packages declare nothing alike") }
    // (as the game compiled them: a class written back out as source is a reading of it, not the same code)
    let blocks = from.iter().map(|b| ssf2_converter::package_code::only_classes(b, &classes)).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect();
    Ok(ApiLayer { blocks, classes, version })
}

/// a template's ActionScript with its blanks filled: `{{key}}` by the value, text as a string holds it
fn fill(text: &str, values: &BTreeMap<&str, String>) -> String {
    let mut out = text.to_string();
    for (k, v) in values { out = out.replace(&format!("{{{{{k}}}}}"), v); }
    out
}

/// text as an ActionScript string holds it, quotes and all left to the template
fn quoted(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n") }

fn manifest(project: &Path) -> Result<Value> {
    let path = project.join("library/manifest.json");
    serde_json::from_str(&std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?).with_context(|| format!("reading {}", path.display()))
}

/// the audio file a project's manifest names by id (its `.meta` says the id)
fn audio_file(project: &Path, id: &str) -> Option<PathBuf> {
    let mut files = Vec::new();
    crate::trail_view::walk(&project.join("library"), "meta", &mut files);
    files.into_iter().find(|m| std::fs::read_to_string(m).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v["id"] == id))
        .map(|m| m.with_extension("")).filter(|f| f.is_file())
}

/// the music template as an SSF2 package of music: its track, where it loops, and its song's details
pub fn music(template: &Path, out: &Path, api: &ApiLayer) -> Result<PathBuf> {
    let m = manifest(template)?;
    let id = m["resourceId"].as_str().ok_or_else(|| anyhow!("the template's manifest names no resourceId"))?.to_string();
    let track = m["content"].as_array().into_iter().flatten().find(|c| c["type"] == "music").ok_or_else(|| anyhow!("the template has no music"))?;
    let audio = track["audioId"].as_str().and_then(|a| audio_file(template, a)).ok_or_else(|| anyhow!("the template's track has no audio file"))?;
    let mut sources = vec![];
    let class = format!("{id}_track");
    let title = track["title"].as_str().or(track["name"].as_str()).unwrap_or(&id).to_string();
    let values = BTreeMap::from([
        ("id", id.clone()), ("guid", ssf2_converter::uuid_gen::det_uuid(&format!("ssf2-new::{id}"))), ("class", class.clone()),
        ("loop", track["loopPoint"].as_f64().unwrap_or(0.0).to_string()), ("title", quoted(&title)), ("artist", quoted(track["artist"].as_str().unwrap_or_default())),
    ]);
    sources.push(as3c::Source { path: "Main.as".into(), text: fill(include_str!("../templates/ssf2/music/Main.as"), &values) });
    sources.push(as3c::Source { path: format!("{class}.as"), text: fill(include_str!("../templates/ssf2/music/Track.as"), &values) });
    let code = as3c::compile_beside(&api.classes, &sources).map_err(|e| anyhow!("the music's code does not compile: {}", e.join("; ")))?;
    let mut parts = Parts { code, base: api.blocks.clone(), ..Default::default() };
    parts.sounds.insert(class, ssf2_converter::sound_extractor::decode_file(&audio)?);
    write(out, &id, &package_build::swf(&parts, api.version, 30.0)?)
}

/// the stage template as an SSF2 stage: its pictures and collision where `templates/ssf2/stage/port.jsonc`
/// puts them, its script and moving platform as `templates/ssf2/stage/*.as` port them, playing `music`
pub fn stage(template: &Path, out: &Path, api: &ApiLayer, music: &[String]) -> Result<PathBuf> {
    use package_build::{Clip, Place, What};
    let m = manifest(template)?;
    let id = m["content"].as_array().into_iter().flatten().find(|c| c["type"] == "stage").and_then(|c| c["id"].as_str())
        .ok_or_else(|| anyhow!("the template has no stage"))?.to_string();
    let port = ssf2_converter::mappings::strip_jsonc(include_str!("../templates/ssf2/stage/port.jsonc")).replace("{{id}}", &id);
    let port: Value = serde_json::from_str(&port)?;
    // (the template's pixels and frames, as SSF2's)
    let s = 1.0 / ssf2_converter::mappings::character_stats().scaling.size_multiplier;
    let per_frame = ssf2_converter::entity_gen::FRAME_RATIO as f64;
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let at = |x: f64, y: f64| [1.0, 0.0, 0.0, 1.0, x * s, y * s];
    let mut parts = Parts::default();
    let picture = |v: &Value, parts: &mut Parts| -> Result<Place> {
        let path = v["picture"].as_str().ok_or_else(|| anyhow!("a piece of the port names no picture"))?;
        let img = image::open(template.join("library").join(path)).with_context(|| format!("reading the template's {path}"))?.to_rgba8();
        parts.pictures.insert(path.to_string(), img);
        Ok(Place { depth: 1, what: What::Picture(path.into()), matrix: [s, 0.0, 0.0, s, n(&v["x"]) * s, n(&v["y"]) * s], name: None, alpha: 1.0 })
    };
    let mut classes: Vec<(String, String)> = Vec::new();
    let clip = |parts: &mut Parts, class: Option<String>, frame: Vec<Place>| -> usize {
        parts.clips.push(Clip { class, frames: vec![frame], labels: BTreeMap::new() });
        parts.clips.len() - 1
    };
    let marker = |classes: &mut Vec<(String, String)>, class: &str, body: &str| classes.push((class.to_string(), body.to_string()));
    let solid = [120, 120, 120, 128];
    let place = |depth: u16, c: usize, matrix: [f64; 6], name: Option<&str>| Place { depth, what: What::Clip(c), matrix, name: name.map(Into::into), alpha: 1.0 };

    // the terrain: solid pieces, platforms, ledges, where players start and return, the light, and
    // the blast and camera boxes
    let mut terrain = Vec::new();
    let mut depth = 1u16;
    let mut put = |terrain: &mut Vec<Place>, c: usize, matrix: [f64; 6], name: Option<&str>| { terrain.push(place(depth, c, matrix, name)); depth += 1; };
    for (i, r) in port["terrain"].as_array().into_iter().flatten().enumerate() {
        let class = format!("{id}_terrain{i}");
        let c = clip(&mut parts, Some(class.clone()), vec![Place { depth: 1, what: What::Rect([n(&r[0]) * s, n(&r[1]) * s, n(&r[2]) * s, n(&r[3]) * s], solid), matrix: at(0.0, 0.0), name: None, alpha: 1.0 }]);
        marker(&mut classes, &class, "type = \"terrain\";\n\t\t\tthis.visible = false;");
        put(&mut terrain, c, at(0.0, 0.0), None);
    }
    for (i, p) in port["platforms"].as_array().into_iter().flatten().enumerate() {
        let class = format!("{id}_platform{i}");
        let c = clip(&mut parts, Some(class.clone()), vec![Place { depth: 1, what: What::Rect([n(&p[0]) * s, n(&p[1]) * s, n(&p[2]) * s, n(&p[1]) * s + 8.0], solid), matrix: at(0.0, 0.0), name: None, alpha: 1.0 }]);
        marker(&mut classes, &class, "type = \"platform\";\n\t\t\tthis.visible = false;");
        put(&mut terrain, c, at(0.0, 0.0), None);
    }
    let dot = What::Rect([-4.0, -4.0, 4.0, 4.0], [255, 0, 0, 255]);
    // (named the way the game's own stages name them: what a beacon is, then a number)
    let mut beacon = |parts: &mut Parts, classes: &mut Vec<(String, String)>, terrain: &mut Vec<Place>, label: &str, kind: &str, x: &Value, y: &Value| {
        let class = format!("{id}_{label}_{}", parts.clips.len());
        let c = clip(parts, Some(class.clone()), vec![Place { depth: 1, what: dot.clone(), matrix: at(0.0, 0.0), name: None, alpha: 1.0 }]);
        marker(classes, &class, &format!("type = \"{kind}\";\n\t\t\tthis.visible = false;"));
        put(terrain, c, at(n(x), n(y)), None);
    };
    for (side, kind) in [("left", "l_ledge"), ("right", "r_ledge")] {
        let l = &port["ledges"][side];
        beacon(&mut parts, &mut classes, &mut terrain, &format!("ledge_mc_{side}_"), kind, &l[0], &l[1]);
    }
    for (list, label) in [("starts", "Start"), ("spawns", "Spawn")] {
        for (i, p) in port[list].as_array().into_iter().flatten().enumerate() {
            beacon(&mut parts, &mut classes, &mut terrain, &format!("p{}_{label}", i + 1), &format!("p{}_{}", i + 1, label.to_lowercase()), &p[0], &p[1]);
        }
    }
    beacon(&mut parts, &mut classes, &mut terrain, "light_source_mc", "light_source", &port["light"][0], &port["light"][1]);
    let boundary_class = format!("{id}_boundary");
    let boundary = clip(&mut parts, Some(boundary_class.clone()), vec![Place { depth: 1, what: What::Rect([0.0, 0.0, 100.0, 100.0], [255, 0, 255, 64]), matrix: at(0.0, 0.0), name: None, alpha: 1.0 }]);
    marker(&mut classes, &boundary_class, "this.visible = false;");
    let boxed = |b: &Value| [n(&b[2]) * s / 100.0, 0.0, 0.0, n(&b[3]) * s / 100.0, n(&b[0]) * s, n(&b[1]) * s];
    put(&mut terrain, boundary, boxed(&port["death"]), Some("deathBoundary"));
    put(&mut terrain, boundary, boxed(&port["camera"]), Some("camBoundary"));
    let terrain = clip(&mut parts, None, terrain);

    // the art either side of the fighters, and the stage itself
    let art = |parts: &mut Parts, key: &str| -> Result<usize> {
        let mut frame = Vec::new();
        for (i, v) in port[key].as_array().into_iter().flatten().enumerate() { let mut p = picture(v, parts)?; p.depth = i as u16 + 1; frame.push(p); }
        Ok(clip(parts, None, frame))
    };
    let (back, front) = (art(&mut parts, "background")?, art(&mut parts, "foreground")?);
    let stage_class = format!("stage_{id}");
    let stage_clip = clip(&mut parts, Some(stage_class.clone()), vec![
        place(1, back, at(0.0, 0.0), Some("background")), place(2, terrain, at(0.0, 0.0), Some("terrain")), place(3, front, at(0.0, 0.0), Some("foreground")),
    ]);

    // the camera's background: the sky, and the clouds each in a clip of its own the stage moves
    let mut bg = vec![{ let mut p = picture(&port["sky"], &mut parts)?; p.depth = 1; p }];
    let mut cloud_x = Vec::new();
    for (i, v) in port["clouds"].as_array().into_iter().flatten().enumerate() {
        let mut p = picture(v, &mut parts)?;
        let x = p.matrix[4];
        p.matrix[4] = 0.0;
        let c = clip(&mut parts, None, vec![p]);
        bg.push(place(i as u16 + 2, c, at(n(&v["x"]), 0.0), Some(&format!("clouds{}", i + 1))));
        cloud_x.push((x, n(&v["speed"])));
    }
    let bg_class = format!("{id}_bg");
    let bg_clip = clip(&mut parts, Some(bg_class.clone()), bg);

    // the platform that rides beneath the stage with hazards on
    let pf = &port["platform"];
    let ground_class = format!("{id}_platformGround");
    let g = &pf["ground"];
    let ground = clip(&mut parts, Some(ground_class.clone()), vec![Place { depth: 1, what: What::Rect([n(&g[0]) * s, n(&g[1]) * s, n(&g[2]) * s, n(&g[1]) * s + 8.0], solid), matrix: at(0.0, 0.0), name: None, alpha: 1.0 }]);
    marker(&mut classes, &ground_class, "this.visible = false;");
    let moving_class = format!("{id}_movingPlatform");
    let pic = picture(pf, &mut parts)?;
    clip(&mut parts, Some(moving_class.clone()), vec![pic, place(2, ground, at(0.0, 0.0), Some("ground"))]);
    marker(&mut classes, &moving_class, &format!("type = \"platform\";\n\t\t\tclassAPI = {id}MovingPlatform;"));

    // (the package's own timeline shows the background and the stage, the stage at the middle of its view)
    let (cx, cy) = (275.0, 200.0);
    parts.root = vec![
        Place { depth: 1, what: What::Clip(bg_clip), matrix: [1.0, 0.0, 0.0, 1.0, cx, cy], name: None, alpha: 1.0 },
        Place { depth: 3, what: What::Clip(stage_clip), matrix: [1.0, 0.0, 0.0, 1.0, cx, cy], name: Some("stageMC".into()), alpha: 1.0 },
    ];

    let mut sources = vec![];
    // (the template's own music is Fraymakers', so the stage plays the game's)
    let music = music.iter().map(|k| format!("{{ id: \"{}\" }}", quoted(k))).collect::<Vec<_>>().join(", ");
    let pc = &port["cameraStart"];
    let (death, camera) = (&port["death"], &port["camera"]);
    let fmt = |v: f64| format!("{v:.3}");
    let values = BTreeMap::from([
        ("id", id.clone()), ("guid", ssf2_converter::uuid_gen::det_uuid(&format!("ssf2-new::{id}"))), ("music", music),
        ("camera_x", fmt(cx + n(&pc[0]) * s)), ("camera_y", fmt(cy + n(&pc[1]) * s)),
        ("hazard_death_height", fmt(n(&death[4]) * s)), ("hazard_camera_height", fmt(n(&camera[4]) * s)),
        ("cloud_width", fmt(n(&port["cloudWidth"]) * s)),
        ("clouds1_x", fmt(cloud_x.first().map_or(0.0, |c| c.0))), ("clouds2_x", fmt(cloud_x.get(1).map_or(0.0, |c| c.0))),
        ("cloud1_speed", fmt(cloud_x.first().map_or(0.0, |c| c.1) * s * per_frame)), ("cloud2_speed", fmt(cloud_x.get(1).map_or(0.0, |c| c.1) * s * per_frame)),
        ("move_distance", fmt(n(&pf["distance"]) * s)), ("move_speed", fmt(n(&pf["speed"]) * s * per_frame)),
        ("start_x", fmt(n(&pf["start"][0]) * s)), ("start_y", fmt(n(&pf["start"][1]) * s)),
    ]);
    sources.push(as3c::Source { path: "Main.as".into(), text: fill(include_str!("../templates/ssf2/stage/Main.as"), &values) });
    sources.push(as3c::Source { path: format!("{id}Stage.as"), text: fill(include_str!("../templates/ssf2/stage/Stage.as"), &values) });
    sources.push(as3c::Source { path: format!("{id}MovingPlatform.as"), text: fill(include_str!("../templates/ssf2/stage/MovingPlatform.as"), &values) });
    for class in [&stage_class, &bg_class] {
        sources.push(as3c::Source { path: format!("{class}.as"), text: fill(include_str!("../templates/ssf2/stage/Clip.as"), &BTreeMap::from([("class", class.clone())])) });
    }
    for (class, body) in &classes {
        sources.push(as3c::Source { path: format!("{class}.as"), text: fill(include_str!("../templates/ssf2/stage/Marker.as"), &BTreeMap::from([("class", class.clone()), ("body", body.clone())])) });
    }
    parts.code = as3c::compile_beside(&api.classes, &sources).map_err(|e| anyhow!("the stage's code does not compile: {}", e.join("; ")))?;
    parts.base = api.blocks.clone();
    write(out, &id, &package_build::swf(&parts, api.version, 30.0)?)
}

/// the character template as an SSF2 fighter: each of `templates/ssf2/character/port.jsonc`'s
/// frames a clip of the template's animations one after another (a frame of SSF2's every two of
/// the template's), with its pictures and boxes at SSF2's size and its frame scripts as the port
/// writes them, on a timeline labelled the way a fighter's is; its stats, attacks and projectile
/// as the port states them, in a `Main` and the fighter's own class
pub fn character(template: &Path, out: &Path, api: &ApiLayer) -> Result<PathBuf> {
    use package_build::{Clip, Place, What};
    let m = manifest(template)?;
    let fighter = m["content"].as_array().into_iter().flatten().find(|c| c["type"] == "character").ok_or_else(|| anyhow!("the template has no character"))?;
    let id = fighter["id"].as_str().ok_or_else(|| anyhow!("the template's character has no id"))?.to_string();
    let display = fighter["name"].as_str().unwrap_or(&id).to_string();
    let port = ssf2_converter::mappings::strip_jsonc(include_str!("../templates/ssf2/character/port.jsonc")).replace("{{id}}", &id);
    let port: Value = serde_json::from_str(&port)?;
    // (SSF2 draws a fighter 1.3 times smaller, and plays half as many frames a second)
    let s = 1.0 / ssf2_converter::mappings::character_stats().scaling.size_multiplier;
    let step = ssf2_converter::entity_gen::FRAME_RATIO as usize;
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);

    // the template's entities, and its pictures by the asset id each `.meta` gives
    let mut files = Vec::new();
    crate::trail_view::walk(&template.join("library/entities"), "entity", &mut files);
    let entities: Vec<Value> = files.iter().filter_map(|f| serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()).collect();
    let body = entities.iter().find(|e| e["id"] == id.as_str()).ok_or_else(|| anyhow!("the template has no entity {id}"))?;
    let mut metas = Vec::new();
    crate::trail_view::walk(&template.join("library"), "meta", &mut metas);
    let assets: BTreeMap<String, PathBuf> = metas.iter().filter_map(|f| {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()?;
        let file = f.with_extension("");
        if file.extension().is_some_and(|x| x == "png") { Some((v["guid"].as_str()?.to_string(), file)) } else { None }
    }).collect();

    let mut parts = package_build::Parts::default();
    // (a box is a square 100 pixels across, scaled to the box, and filled with no colour: the game draws what is there)
    let square = [0.0, 0.0, 100.0, 100.0];
    let box_clip = {
        parts.clips.push(Clip { class: None, frames: vec![vec![Place { depth: 1, what: What::Rect(square, [255, 0, 0, 0]), matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], name: None, alpha: 1.0 }]], labels: BTreeMap::new() });
        parts.clips.len() - 1
    };
    // an animation of an entity, frame by frame as SSF2 plays it: what each frame places
    let frames_of = |e: &Value, anim: &str, boxes: &Value, parts: &mut package_build::Parts| -> Result<Vec<Vec<Place>>> {
        let by = |k: &str| -> BTreeMap<&str, &Value> { e[k].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?, x))).collect() };
        let (layers, kfs, syms) = (by("layers"), by("keyframes"), by("symbols"));
        let a = e["animations"].as_array().into_iter().flatten().find(|a| a["name"] == anim).ok_or_else(|| anyhow!("the template has no animation {anim}"))?;
        let ids: Vec<&str> = a["layers"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        // (each layer's symbol on each of the template's frames)
        let lines: Vec<(&Value, Vec<Option<&Value>>)> = ids.iter().filter_map(|l| layers.get(l)).map(|l| {
            let mut line = Vec::new();
            for k in l["keyframes"].as_array().into_iter().flatten().filter_map(|k| kfs.get(k.as_str()?)) {
                let sym = k["symbol"].as_str().and_then(|s| syms.get(s)).copied();
                for _ in 0..k["length"].as_u64().unwrap_or(1) { line.push(sym); }
            }
            (*l, line)
        }).collect();
        let len = lines.iter().map(|(_, l)| l.len()).max().unwrap_or(0);
        let mut out = Vec::new();
        for f in (0..len).step_by(step) {
            let mut frame = Vec::new();
            // (the first layer is drawn on top)
            for (i, (l, line)) in lines.iter().enumerate().rev() {
                let on = |f: usize| line.get(f).copied().flatten();
                let sym = match l["type"].as_str() {
                    // (a box on only between two frames played goes on the first)
                    Some("COLLISION_BOX") => on(f).or_else(|| on(f + 1).filter(|_| on(f + step).is_none())),
                    // (the game puts a held foe where the frame before said)
                    Some("POINT") => on(f + step).or_else(|| on(f)),
                    _ => on(f),
                };
                let Some(sym) = sym else { continue };
                let depth = ((lines.len() - i) * 2) as u16;
                match l["type"].as_str() {
                    Some("IMAGE") => {
                        let Some(file) = sym["imageAsset"].as_str().and_then(|a| assets.get(a)) else { continue };
                        let key = file.strip_prefix(template).unwrap_or(file).to_string_lossy().replace('\\', "/");
                        if !parts.pictures.contains_key(&key) {
                            parts.pictures.insert(key.clone(), image::open(file).with_context(|| format!("reading the template's {key}"))?.to_rgba8());
                        }
                        let (sin, cos) = n(&sym["rotation"]).to_radians().sin_cos();
                        let (sx, sy) = (n(&sym["scaleX"]), n(&sym["scaleY"]));
                        let alpha = sym["alpha"].as_f64().unwrap_or(1.0);
                        frame.push(Place { depth, what: What::Picture(key), matrix: [cos * sx * s, sin * sx * s, -sin * sy * s, cos * sy * s, n(&sym["x"]) * s, n(&sym["y"]) * s], name: None, alpha });
                    }
                    Some("COLLISION_BOX") => {
                        let Some(name) = l["name"].as_str().and_then(|b| boxes[b].as_str()) else { continue };
                        frame.push(Place { depth, what: What::Clip(box_clip), matrix: [n(&sym["scaleX"]) * s / 100.0, 0.0, 0.0, n(&sym["scaleY"]) * s / 100.0, n(&sym["x"]) * s, n(&sym["y"]) * s], name: Some(name.to_string()), alpha: 1.0 });
                    }
                    // (SSF2 holds a foe by the middle of a small box)
                    Some("POINT") => {
                        let Some(name) = l["name"].as_str().and_then(|b| boxes[b].as_str()) else { continue };
                        frame.push(Place { depth, what: What::Clip(box_clip), matrix: [0.04, 0.0, 0.0, 0.04, n(&sym["x"]) * s - 2.0, n(&sym["y"]) * s - 2.0], name: Some(name.to_string()), alpha: 1.0 });
                    }
                    _ => {}
                }
            }
            out.push(frame);
        }
        Ok(out)
    };
    // a clip with frame code: its class, and the code on each frame (from 0)
    let mut sources: Vec<as3c::Source> = Vec::new();
    let timeline = |class: &str, code: &BTreeMap<usize, Vec<String>>, sources: &mut Vec<as3c::Source>| {
        let frames = code.keys().map(|f| format!("{f}, frame{}", f + 1)).collect::<Vec<_>>().join(", ");
        let functions = code.iter().map(|(f, lines)| format!("\n\t\tinternal function frame{}():* {{\n\t\t\t{}\n\t\t}}\n", f + 1, lines.join("\n\t\t\t"))).collect::<String>();
        sources.push(as3c::Source { path: format!("{class}.as"), text: fill(include_str!("../templates/ssf2/character/Timeline.as"), &BTreeMap::from([("class", class.to_string()), ("frames", frames), ("functions", functions)])) });
    };
    let attacks = &port["attacks"];
    // the attack box stats an animation's boxes have, by the box's name in SSF2
    let stats_of = |anim: &str| -> serde_json::Map<String, Value> {
        attacks[anim].as_object().into_iter().flatten().filter_map(|(b, v)| Some((port["boxes"][b].as_str()?.to_string(), v.clone()))).collect()
    };
    let numbered = |name: &str| -> usize { name.trim_start_matches(|c: char| c.is_alphabetic()).parse().unwrap_or(1) };

    // each of the fighter's frames: a clip of its animations, and what its attack is
    let mut root = Clip { class: Some(format!("{id}_fighter")), frames: Vec::new(), labels: BTreeMap::new() };
    let mut root_code: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut adata = serde_json::Map::new();
    let voices: Vec<Value> = port["voices"].as_array().cloned().unwrap_or_default();
    for (i, x) in port["frames"].as_array().into_iter().flatten().enumerate() {
        let xframe = x["xframe"].as_str().ok_or_else(|| anyhow!("a frame of the port has no xframe"))?;
        let charge = x["charge"].as_str();
        let mut clip = Clip { class: Some(format!("{id}_{xframe}")), frames: Vec::new(), labels: BTreeMap::new() };
        let mut code: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        code.entry(0).or_default().push("self = SSF2API.getCharacter(this);".into());
        let mut stats = serde_json::Map::new();
        for part in x["parts"].as_array().map_or_else(|| vec![x], |p| p.iter().collect()) {
            let anims: Vec<&str> = part["anims"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let (looped, held, end) = (part["loop"].as_str(), part["while"].as_str(), part["end"].as_str());
            let (attacks, given) = (part["attack"] != false, part["attack"] != false && part["stats"] != false);
            let start = clip.frames.len();
            for (k, anim) in anims.iter().enumerate() {
                let at = clip.frames.len();
                let mut frames = frames_of(body, anim, &port["boxes"], &mut parts)?;
                if !attacks { for f in &mut frames { f.retain(|p| !p.name.as_deref().is_some_and(|n| n.starts_with("attackBox"))); } }
                let len = frames.len().max(1);
                clip.frames.extend(frames);
                if clip.frames.len() == at { clip.frames.push(Vec::new()); }
                let label = if Some(*anim) == charge { "charging" } else if k > 0 && Some(anims[k - 1]) == charge { "attack" } else if k == 0 { part["as"].as_str().unwrap_or(anim) } else { anim };
                if !clip.labels.values().any(|l| l == label) { clip.labels.insert(at, label.to_string()); }
                // (the attack's boxes as its first animation with any has them; a later one with others sets its own)
                let mine = if given { stats_of(anim) } else { serde_json::Map::new() };
                if !mine.is_empty() {
                    if stats.is_empty() { stats = mine; } else if mine != stats {
                        for (b, v) in &mine { code.entry(at).or_default().push(format!("self.updateAttackBoxStats({}, {});", numbered(b), v)); }
                        code.entry(at).or_default().push("self.refreshAttackID();".into());
                    }
                }
                for (f, line) in port["scripts"][*anim].as_object().into_iter().flatten() {
                    let f: usize = f.parse().unwrap_or(0);
                    if let Some(line) = line.as_str() { code.entry(at + (f / step).min(len - 1)).or_default().push(line.to_string()); }
                }
                if Some(*anim) == charge {
                    code.entry(at).or_default().insert(0, "xframe = \"charging\";".into());
                    // (one frame more, so that the last one is seen before it goes back)
                    clip.frames.push(clip.frames[at + len - 1].clone());
                    code.entry(at + len).or_default().push("self.stancePlayFrame(\"charging\");".into());
                    if anims.get(k + 1).is_some() { code.entry(at + len + 1).or_default().insert(0, "xframe = \"attack\";".into()); }
                }
                if let (Some(l), Some(w)) = (looped, held) {
                    if l == *anim || l == label { code.entry(at + len - 1).or_default().push(format!("if ({w}) self.stancePlayFrame(\"{l}\");")); }
                }
            }
            let last = clip.frames.len() - 1;
            for (f, line) in part["scripts"].as_object().into_iter().flatten() {
                let f: usize = f.parse().unwrap_or(0);
                let f = (start + f / step).min(last);
                // (the clip's first line finds its fighter)
                if let Some(line) = line.as_str() { code.entry(f).or_default().insert((f == 0) as usize, line.to_string()); }
            }
            // (what comes after the last frame is on one of its own, so that the last one is seen)
            clip.frames.push(clip.frames[last].clone());
            code.entry(last + 1).or_default().push(match (looped, held) {
                _ if part["hold"] == true => format!("self.stancePlayFrame({});", last + 1),
                (Some(l), None) => format!("self.stancePlayFrame(\"{l}\");"),
                _ => end.unwrap_or("self.endAttack();").to_string(),
            });
        }
        if !stats.is_empty() || x["settings"].is_object() {
            let mut a = x["settings"].as_object().cloned().unwrap_or_default();
            if charge.is_some() { a.insert("chargetime_max".into(), port["chargeFrames"].clone()); }
            for (v, voice) in voices.iter().enumerate() { a.insert(format!("attackVoice{}_id", v + 1), voice.clone()); }
            a.insert("attackBoxes".into(), Value::Object(stats));
            adata.insert(xframe.to_string(), Value::Object(a));
        }
        // (the game also plays a clip with no fighter behind it, as it reads the package: a frame acts only on one that is there)
        for (f, lines) in code.iter_mut() {
            let acts = lines.split_off((*f == 0) as usize);
            if acts.is_empty() { continue; }
            lines.push("if (self && SSF2API.isReady()) {".into());
            lines.extend(acts.into_iter().map(|l| format!("\t{l}")));
            lines.push("}".into());
        }
        timeline(&format!("{id}_{xframe}"), &code, &mut sources);
        parts.clips.push(clip);
        let c = parts.clips.len() - 1;
        root.frames.push(vec![Place { depth: 3, what: What::Clip(c), matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], name: Some("stance".into()), alpha: 1.0 }]);
        root.labels.insert(i, xframe.to_string());
        root_code.insert(i, vec![format!("this.xframe = \"{xframe}\";"), "stop();".into()]);
    }
    timeline(&format!("{id}_fighter"), &root_code, &mut sources);
    parts.clips.push(root);

    // its projectile: a clip of the template projectile's animation, attacking while it flies
    let pr = &port["projectile"];
    let proj_class = format!("{id}_projectile");
    let proj_entity = entities.iter().find(|e| e["animations"].as_array().into_iter().flatten().any(|a| a["name"] == pr["anim"]))
        .ok_or_else(|| anyhow!("the template has no projectile"))?;
    // (and a clip of its end, which takes itself away after it is played)
    let effect = format!("{id}_projectile_break");
    let mut frames = frames_of(proj_entity, pr["break"].as_str().unwrap_or_default(), &pr["boxes"], &mut parts)?;
    frames.push(Vec::new());
    timeline(&effect, &BTreeMap::from([(frames.len() - 1, vec!["stop();".into(), "if (parent) parent.removeChild(this);".into()])]), &mut sources);
    parts.clips.push(Clip { class: Some(effect.clone()), frames, labels: BTreeMap::new() });
    let frames = frames_of(proj_entity, pr["anim"].as_str().unwrap_or_default(), &pr["boxes"], &mut parts)?;
    parts.clips.push(Clip { class: None, frames, labels: BTreeMap::new() });
    let pc = parts.clips.len() - 1;
    parts.clips.push(Clip { class: Some(proj_class.clone()), frames: vec![vec![Place { depth: 1, what: What::Clip(pc), matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], name: Some("stance".into()), alpha: 1.0 }]],
        labels: BTreeMap::from([(0, "attack_idle".to_string())]) });
    sources.push(as3c::Source { path: format!("{proj_class}.as"), text: fill(include_str!("../templates/ssf2/stage/Clip.as"), &BTreeMap::from([("class", proj_class.clone())])) });

    // its menu pictures: the clips the game looks up as `<id>_<what>`
    let mut clips = vec![format!("{id}_fighter"), proj_class.clone(), effect.clone()];
    for (what, p) in port["menu"].as_object().into_iter().flatten() {
        let anim = p["anim"].as_str().unwrap_or_default();
        let menus = entities.iter().find(|e| e["animations"].as_array().into_iter().flatten().any(|a| a["name"] == anim))
            .ok_or_else(|| anyhow!("the template has no {anim} picture"))?;
        let mut frames = frames_of(menus, anim, &Value::Null, &mut parts)?;
        frames.truncate(1);
        let by = n(&p["scale"]);
        for place in frames.iter_mut().flatten() { place.matrix = place.matrix.map(|v| v * by); place.matrix[4] += n(&p["x"]); place.matrix[5] += n(&p["y"]); }
        let class = format!("{id}_{what}");
        parts.clips.push(Clip { class: Some(class.clone()), frames, labels: BTreeMap::new() });
        sources.push(as3c::Source { path: format!("{class}.as"), text: fill(include_str!("../templates/ssf2/stage/Clip.as"), &BTreeMap::from([("class", class.clone())])) });
        clips.push(class);
    }

    // its sounds: every one of the template's, linked as `<id>_<file>`
    let mut sounds = Vec::new();
    let mut audio = Vec::new();
    for ext in ["wav", "ogg", "mp3"] { crate::trail_view::walk(&template.join("library"), ext, &mut audio); }
    audio.sort();
    for f in audio {
        let Some(stem) = f.file_stem().and_then(|x| x.to_str()) else { continue };
        let class = format!("{id}_{stem}");
        parts.sounds.insert(class.clone(), ssf2_converter::sound_extractor::decode_file(&f)?);
        sources.push(as3c::Source { path: format!("{class}.as"), text: fill(include_str!("../templates/ssf2/music/Track.as"), &BTreeMap::from([("class", class.clone())])) });
        sounds.push(class);
    }

    // its stats, attacks and projectile, as the package states them
    let ext = format!("{id}Ext");
    let literal = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let mut cdata = port["stats"].as_object().cloned().unwrap_or_default();
    for (k, v) in [("statsName", Value::from(id.as_str())), ("displayName", Value::from(display.as_str())), ("linkage_id", Value::from(format!("{id}_fighter"))), ("normalStats_id", Value::from(id.as_str())), ("thumbnail", Value::from(format!("{id}_head")))] { cdata.insert(k.into(), v); }
    cdata.insert("sounds".into(), port["sounds"].clone());
    let cdata = format!("{{ classAPI: {ext}, {}", literal(&Value::Object(cdata)).trim_start_matches('{'));
    let mut p = pr["stats"].as_object().cloned().unwrap_or_default();
    p.insert("linkage_id".into(), Value::from(proj_class.as_str()));
    p.insert("attack_idle".into(), serde_json::json!({ "attackBoxes": pr["attack"] }));
    let pdata = format!("{{ {}: {{ classAPI: {proj_class}Ext, {} }}", Value::from(proj_class.as_str()), literal(&Value::Object(p)).trim_start_matches('{'));
    let adata = literal(&Value::Object(adata));
    let quoted_list = |v: &[String]| v.iter().map(|x| Value::from(x.as_str()).to_string()).collect::<Vec<_>>().join(", ");
    let values = BTreeMap::from([
        ("id", id.clone()), ("guid", ssf2_converter::uuid_gen::det_uuid(&format!("ssf2-new::{id}"))), ("getter", format!("get{id}")),
        ("movieclips", quoted_list(&clips)), ("sounds", quoted_list(&sounds)),
        ("cdata", cdata.clone()), ("adata", adata.clone()), ("pdata", pdata.clone()), ("class", ext.clone()),
    ]);
    sources.push(as3c::Source { path: "Main.as".into(), text: fill(include_str!("../templates/ssf2/character/Main.as"), &values) });
    sources.push(as3c::Source { path: format!("{ext}.as"), text: fill(include_str!("../templates/ssf2/character/Ext.as"), &values) });
    sources.push(as3c::Source { path: format!("{proj_class}Ext.as"), text: fill(include_str!("../templates/ssf2/character/Projectile.as"), &BTreeMap::from([("class", format!("{proj_class}Ext")), ("effect", effect)])) });
    parts.code = as3c::compile_beside(&api.classes, &sources).map_err(|e| anyhow!("the fighter's code does not compile: {}", e.join("; ")))?;
    parts.base = api.blocks.clone();
    write(out, &id, &package_build::swf(&parts, api.version, 30.0)?)
}


fn write(out: &Path, id: &str, swf: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(out)?;
    let path = out.join(format!("{id}.ssf"));
    std::fs::write(&path, package_build::container(swf))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use ssf2_converter::sound_extractor::write_wav;
    use std::path::{Path, PathBuf};
    use test_content::{flat, tone, Fighter};

    /// what two packages of different kinds are built on: the tests' own layer
    fn layer() -> super::ApiLayer { super::layer_of(&Fighter::rival().package(), &test_content::music()).unwrap() }

    /// a template of one content, in an empty folder of its own
    fn template(name: &str, content: Value) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("peptide-ssf2-new-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["entities", "audio", "sprites/Stage", "sprites/Parallax", "sprites/Platforms"] { std::fs::create_dir_all(root.join("template/library").join(d)).unwrap(); }
        std::fs::write(root.join("template/library/manifest.json"), json!({ "resourceId": content["id"], "content": [content] }).to_string()).unwrap();
        (root.clone(), root.join("template"))
    }
    fn write(at: &Path, v: Value) { std::fs::write(at, v.to_string()).unwrap(); }
    fn swf_of(package: &Path) -> Vec<u8> { ssf2_converter::ssf::decompress(&std::fs::read(package).unwrap()).unwrap() }
    fn port(text: &str) -> Value { serde_json::from_str(&ssf2_converter::mappings::strip_jsonc(text)).unwrap() }

    /// the classes two packages both have, as they are compiled there, and none of either's own
    #[test]
    fn the_api_layer_is_what_two_packages_declare_alike() {
        let layer = layer();
        let mut want = test_content::api().classes.clone();
        want.sort();
        assert_eq!((layer.classes, layer.version), (want.clone(), 10));
        let mut held: Vec<String> = layer.blocks.iter().flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap()).map(|c| c.name).collect();
        held.sort();
        assert_eq!(held, want);
        // (a package beside itself shares everything, one of nothing alike is no layer)
        let bare = test_content::Parts { code: as3c::compile_bytes(&[test_content::source("Main", "package {\n\tpublic class Main {\n\t}\n}\n")]).unwrap(), ..Default::default() };
        let bare = ssf2_converter::package_build::container(&ssf2_converter::package_build::swf(&bare, 10, 30.0).unwrap());
        assert!(super::layer_of(&test_content::music(), &bare).is_err_and(|e| e.to_string().contains("nothing alike")));
    }

    /// a music template made a package of SSF2 music: it reads back as music with the template's song,
    /// where it loops and all of its track
    #[test]
    fn the_music_template_is_a_package_of_music() {
        let (root, dir) = template("music", json!({ "type": "music", "id": "tune", "audioId": "tune_audio", "title": "A Tune, Twice", "artist": "Nobody", "loopPoint": 1364 }));
        write_wav(&tone(330.0, 2.0), &dir.join("library/audio/song.wav")).unwrap();
        write(&dir.join("library/audio/song.wav.meta"), json!({ "id": "tune_audio", "guid": "g" }));
        // (a shorter sound beside it, under another id, is not the track)
        write_wav(&tone(330.0, 0.5), &dir.join("library/audio/another.wav")).unwrap();
        write(&dir.join("library/audio/another.wav.meta"), json!({ "id": "another", "guid": "h" }));
        let path = super::music(&dir, &root.join("out"), &layer()).unwrap();
        assert_eq!(path, root.join("out/tune.ssf"));
        let (track, music) = ssf2_converter::sound_extractor::music_track_in(&swf_of(&path), "").unwrap();
        assert!(music, "its code says it is music");
        assert_eq!((track.title.as_str(), track.artist.as_str(), track.loop_ms), ("A Tune, Twice", "Nobody", 1364.0));
        assert!((track.sound.duration_secs() - 2.0).abs() < 0.05, "{}", track.sound.duration_secs());
        assert_eq!((track.sound.sample_rate, track.sound.stereo), (22050, true));
        // (a title with quotes and a backslash is one the package's code still holds whole)
        let quoted = r#"The "Best" \ Tune"#;
        write(&dir.join("library/manifest.json"), json!({ "resourceId": "tune", "content": [{ "type": "music", "id": "tune", "audioId": "tune_audio", "title": quoted }] }));
        let path = super::music(&dir, &root.join("out"), &layer()).unwrap();
        assert_eq!(ssf2_converter::sound_extractor::music_track_in(&swf_of(&path), "").unwrap().0.title, quoted);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// a character template (an animation for each the port names), made an SSF2 fighter and opened as
    /// a project: one animation for each frame of the port, named as the fighter's frame labels, with
    /// the template's pictures and boxes where they were, and its stats read back as the port states them
    #[test]
    fn the_character_template_is_an_ssf2_fighter() {
        let (root, dir) = template("character", json!({ "type": "character", "id": "charactertemplate", "name": "Newcomer" }));
        let port = port(include_str!("../templates/ssf2/character/port.jsonc"));
        let lib = dir.join("library");
        for (name, rgb) in [("body", [40, 90, 160]), ("shot", [220, 90, 20])] {
            flat(8, 8, rgb).save(lib.join(format!("sprites/{name}.png"))).unwrap();
            write(&lib.join(format!("sprites/{name}.png.meta")), json!({ "guid": format!("g-{name}") }));
        }
        for name in ["jump1", "attack1"] { write_wav(&tone(500.0, 0.05), &lib.join(format!("audio/{name}.wav"))).unwrap(); }
        // (each animation four of the template's frames, the attack's box on the last two; one six frames long)
        let entity = |id: &str, picture: &str, anims: &[&str]| {
            let (mut animations, mut layers, mut keyframes) = (vec![], vec![], vec![]);
            for a in anims {
                let len = if *a == "jab2" { 6 } else { 4 };
                let all = [("Image", "IMAGE", vec![(json!("picture"), len)]), ("hurtbox0", "COLLISION_BOX", vec![(json!("hurt"), len)]), ("hitbox0", "COLLISION_BOX", vec![(Value::Null, 2), (json!("hit"), len - 2)])];
                for (name, kind, kfs) in all {
                    let l = format!("{a}-{name}");
                    let ids: Vec<String> = (0..kfs.len()).map(|i| format!("{l}-{i}")).collect();
                    for (id, (symbol, length)) in ids.iter().zip(&kfs) { keyframes.push(json!({ "$id": id, "type": kind, "length": length, "symbol": symbol })); }
                    layers.push(json!({ "$id": l, "name": name, "type": kind, "keyframes": ids }));
                }
                animations.push(json!({ "$id": a, "name": a, "layers": [format!("{a}-hitbox0"), format!("{a}-hurtbox0"), format!("{a}-Image")] }));
            }
            json!({ "id": id, "guid": id, "animations": animations, "layers": layers, "keyframes": keyframes, "symbols": [
                { "$id": "picture", "type": "IMAGE", "imageAsset": picture, "x": -26, "y": -65, "scaleX": 6.5, "scaleY": 8.125, "rotation": 0, "alpha": 1 },
                { "$id": "hurt", "type": "COLLISION_BOX", "x": -13, "y": -65, "scaleX": 26, "scaleY": 65 },
                { "$id": "hit", "type": "COLLISION_BOX", "x": 13, "y": -39, "scaleX": 39, "scaleY": 13 }] })
        };
        let frames = port["frames"].as_array().unwrap();
        let anims: std::collections::BTreeSet<&str> = frames.iter().flat_map(|f| f["parts"].as_array().cloned().unwrap_or_else(|| vec![f.clone()]))
            .flat_map(|p| p["anims"].as_array().unwrap().clone()).map(|a| a.as_str().unwrap().to_string()).map(|a| &*a.leak()).collect();
        write(&lib.join("entities/character.entity"), entity("charactertemplate", "g-body", &anims.into_iter().collect::<Vec<_>>()));
        write(&lib.join("entities/shot.entity"), entity("charactertemplateShot", "g-shot", &["projectileIdle", "projectileDestroy"]));
        write(&lib.join("entities/menu.entity"), entity("charactertemplateMenu", "g-body", &port["menu"].as_object().unwrap().values().map(|m| m["anim"].as_str().unwrap()).collect::<Vec<_>>()));
        let color = |id: &str, c: &str| json!({ "$id": id, "name": id, "color": c });
        let target = |id: &str, c: &str| json!({ "paletteColorId": id, "targetColor": c });
        write(&lib.join("costumes.palettes"), json!({ "colors": [color("skin", "0xFF285AA0"), color("unused", "0xFF010203")], "maps": [
            { "$id": "base", "name": "Base", "colors": [target("skin", "0xFF285AA0")], "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "isBase": true } } },
            { "$id": "green", "name": "Green", "colors": [target("skin", "0xFF22AA33")], "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "isBase": false } } }] }));

        let path = super::character(&dir, &root.join("package"), &layer()).unwrap();
        // (in the package, at SSF2's size)
        let buf = ssf2_converter::swf::decompress_swf(&swf_of(&path)[..]).unwrap();
        let parsed = ssf2_converter::swf::parse_swf(&buf).unwrap();
        let hit = parsed.tags.iter().filter_map(|t| match t { ssf2_converter::swf::Tag::DefineSprite(s) => Some(&s.tags), _ => None }).flatten().find_map(|t| match t {
            ssf2_converter::swf::Tag::PlaceObject(p) if p.name.is_some_and(|n| n == "attackBox") => p.matrix, _ => None }).expect("a placed attack box");
        let near = |a: f64, b: f64| (a - b).abs() < 0.06;
        assert!(near(hit.tx.to_pixels(), 10.0) && near(hit.ty.to_pixels(), -30.0) && near(hit.a.to_f64() * 100.0, 30.0) && near(hit.d.to_f64() * 100.0, 10.0), "{hit:?}");

        let mut opts = ssf2_converter::ConvertOptions::new(&path);
        opts.output = root.join("made");
        let summary = crate::native_project::convert_new(opts, true, false).unwrap();
        let made = crate::native_project::project_folder(&summary);
        let mut files = Vec::new();
        crate::trail_view::walk(&made.join("library/entities"), "entity", &mut files);
        let labels: Vec<&str> = frames.iter().map(|f| f["xframe"].as_str().unwrap()).collect();
        let fighter = files.iter().map(|f| serde_json::from_str::<Value>(&std::fs::read_to_string(f).unwrap()).unwrap())
            .find(|e| e["animations"].as_array().is_some_and(|a| a.len() == labels.len())).expect("an entity with an animation for each label");
        let names: Vec<&str> = fighter["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
        assert_eq!(names, labels);
        // (the template's own costumes, on the colours its art is drawn in; one that art does not use is left out)
        super::costumes_of(&dir, &made).unwrap();
        let palettes: Value = serde_json::from_str(&std::fs::read_to_string(made.join("library/costumes.palettes")).unwrap()).unwrap();
        let green = palettes["maps"].as_array().unwrap().iter().find(|m| m["name"] == "Green").unwrap();
        let skin = palettes["colors"].as_array().unwrap().iter().find(|c| c["color"] == "0xFF285AA0").unwrap();
        assert_eq!(green["colors"].as_array().unwrap().len(), palettes["colors"].as_array().unwrap().len());
        assert!(green["colors"].as_array().unwrap().iter().any(|t| t["paletteColorId"] == skin["$id"] && t["targetColor"] == "0xFF22AA33"));
        // (played a frame to each of the package's)
        assert_eq!(crate::native_project::fps_of(&made), crate::native_project::PACKAGE_FPS);
        // (its jab: the port's three animations one after another, two, three and two frames and each's last held one more, the box on the last of each)
        let by = |list: &str, id: &Value| fighter[list].as_array().unwrap().iter().find(|x| x["$id"] == *id).unwrap_or(&Value::Null);
        let jab = fighter["animations"].as_array().unwrap().iter().find(|a| a["name"] == "a").unwrap();
        // (what each layer of it shows on each frame)
        let lines: Vec<(&str, Vec<&Value>)> = jab["layers"].as_array().unwrap().iter().map(|l| by("layers", l)).map(|l| (l["type"].as_str().unwrap(),
            l["keyframes"].as_array().unwrap().iter().map(|k| by("keyframes", k)).flat_map(|k| vec![by("symbols", &k["symbol"]); k["length"].as_u64().unwrap() as usize]).collect())).collect();
        let at = |v: &Value| (!v.is_null()).then(|| ["x", "y", "scaleX", "scaleY"].map(|k| (v[k].as_f64().unwrap() * 100.0).round() / 100.0));
        let shown = |kind: &str| -> Vec<Vec<Option<[f64; 4]>>> { lines.iter().filter(|(k, _)| *k == kind).map(|(_, l)| l.iter().map(|v| at(v)).collect()).collect() };
        // (the template's sizes over the 1.3 Fraymakers is larger by)
        assert_eq!(shown("IMAGE"), [vec![Some([-20.0, -50.0, 5.0, 6.25]); 10]]);
        let (hit, hurt) = (Some([10.0, -30.0, 30.0, 10.0]), Some([-10.0, -50.0, 20.0, 50.0]));
        let mut boxes = shown("COLLISION_BOX");
        boxes.sort_by_key(|b| b[0].is_some());
        assert_eq!(boxes, [vec![None, hit, hit, None, hit, hit, hit, None, hit, hit], vec![hurt; 10]]);
        let declared = crate::native_project::declared_of(&made).unwrap();
        // (under the id the package registers, which is the one the game asks for it by)
        assert_eq!(declared.keys().map(String::as_str).collect::<Vec<_>>(), ["charactertemplate"]);
        let d = &declared["charactertemplate"];
        let stats = d.stats.as_ref().unwrap();
        assert_eq!((stats.values["weight1"], stats.values["width"], stats.values["gravity"], stats.names["displayName"].as_str()), (100.0, 22.31, 2.46, "Newcomer"));
        let box_of = |b: &std::collections::BTreeMap<String, f64>| ["damage", "direction", "power", "kbConstant"].map(|k| b[k]);
        let attack = |name: &str| { let a = d.attacks.values().find(|a| a.source == name).unwrap_or_else(|| panic!("no {name}")); a.hitboxes.iter().map(box_of).collect::<Vec<_>>() };
        assert_eq!(attack("a"), [[2.0, 80.0, 23.8, 6.0]]);
        assert_eq!(attack("a_air_backward")[0], [8.0, 361.0, 65.5, 65.5]);
        assert_eq!(attack("a_air_backward")[1][0], 14.0);
        assert_eq!(d.projectiles.iter().map(|(k, p)| (k.as_str(), p.hitboxes.iter().map(box_of).collect())).collect::<Vec<(&str, Vec<[f64; 4]>)>>(), [("charactertemplate_projectile", vec![[6.0, 80.0, 77.4, 35.7]])]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// a stage template made an SSF2 stage: it reads back as a stage with the port's ground, platforms,
    /// starts and boxes, in the template's own units, playing the music it is given
    #[test]
    fn the_stage_template_is_an_ssf2_stage() {
        let (root, dir) = template("stage", json!({ "type": "stage", "id": "stagetemplate" }));
        for (at, w, h) in [("Stage/stagetemplate_main", 64, 40), ("Stage/stagetemplate_foreground", 64, 20), ("Parallax/stagetemplate_parallax0", 64, 48),
            ("Parallax/stagetemplate_parralax1", 80, 20), ("Parallax/stagetemplate_parralax2", 72, 20), ("Platforms/platform", 40, 10)] {
            flat(w, h, [w as u8, h as u8, 90]).save(dir.join(format!("library/sprites/{at}.png"))).unwrap();
        }
        let path = super::stage(&dir, &root.join("out"), &layer(), &["bgm_one".into(), "bgm_two".into()]).unwrap();
        let model = ssf2_converter::stage_parser::parse_stage_opts(&path, false).unwrap();
        let near = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.6);
        let rect = |b: &ssf2_converter::stage_parser::Rect| [b.x, b.y, b.w, b.h];
        assert_eq!(model.id, "stagetemplate");
        let ground: Vec<(bool, [f64; 4])> = model.platforms.iter().map(|p| (p.drop_through, rect(&p.rect))).collect();
        let want = [(false, [-275.0, 123.0, 513.0, 227.0]), (true, [-212.0, -26.0, 143.0, 10.4]), (true, [33.0, -26.0, 143.0, 10.4])];
        assert!(ground.len() == 3 && ground.iter().zip(&want).all(|(a, b)| a.0 == b.0 && near(&a.1, &b.1)), "{ground:?}");
        assert!(near(&rect(model.death_box.as_ref().unwrap()), &[-988.0, -589.0, 1950.0, 1250.0]) && near(&rect(model.camera_box.as_ref().unwrap()), &[-839.0, -439.0, 1650.0, 950.0]), "{:?} {:?}", model.death_box, model.camera_box);
        let places = |list: &[ssf2_converter::stage_parser::SpawnPoint]| list.iter().flat_map(|s| [s.x, s.y]).collect::<Vec<_>>();
        assert!(near(&places(&model.entrances), &[-239.0, 60.0, 211.0, 60.0, -98.0, 60.0, 61.0, 60.0]) && near(&places(&model.respawns), &[-18.5, 70.0, -18.5, 70.0, -18.5, 70.0, -18.5, 70.0]), "{:?} {:?}", model.entrances, model.respawns);
        assert!(model.ledges.is_some_and(|(l, r)| near(&[l, r], &[-275.0, 238.0])), "{:?}", model.ledges);
        assert_eq!((&model.ssf2_music[..], &model.cam_backgrounds[..], model.warnings.len()), (&["bgm_one".to_string(), "bgm_two".to_string()][..], &["stagetemplate_bg".to_string()][..], 0), "{:?}", model.warnings);
        let _ = std::fs::remove_dir_all(&root);
    }
}

//! the plugins Peptide ships with: each a folder under `plugins/` holding a Fraymakers half (files a
//! project's library takes as they are) and an SSF2 half (ActionScript, compiled into a package as
//! it is published). the two halves do the same thing and are kept in step by hand.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/plugins.rs"));

/// every built-in file under `prefix` (a path inside `plugins/`), by its path there
pub fn files_under(prefix: &str) -> impl Iterator<Item = (&'static str, &'static [u8])> + '_ {
    FILES.iter().copied().filter(move |(p, _)| p.starts_with(prefix))
}

/// a short text that changes whenever any built-in plugin file does
pub fn digest() -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for (p, b) in FILES { h.update(p.as_bytes()); h.update(b); }
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn file(path: &str) -> Option<&'static [u8]> { FILES.iter().find(|(p, _)| *p == path).map(|(_, b)| *b) }

/// the trail kit put into a project's library, for the first trail made there: its files where the library
/// has none of that name, its two manifest entries, and an empty list with the call that starts it at the top of
/// the fighter's own `initialize`. what is there already is left as it is. an SSF2 project gets the empty list alone:
/// its package is given the rest as it is published
pub fn trail_into_library(project_dir: &Path) -> Result<()> {
    if crate::native_project::require(project_dir, "trailInPackage").is_ok() { return trail_list_into(project_dir); }
    crate::native_project::require(project_dir, "trailKit").map_err(|e| anyhow!(e))?;
    let lib = project_dir.join("library");
    let manifest_at = lib.join("manifest.json");
    let mut manifest: Value = serde_json::from_str(&std::fs::read_to_string(&manifest_at).context("reading the manifest")?).context("the manifest does not read")?;
    // the fighter's script: the one its manifest entry names
    let ids: Vec<String> = manifest["content"].as_array().into_iter().flatten().filter_map(|c| c["scriptId"].as_str().map(str::to_string)).collect();
    let mut scripts = Vec::new();
    crate::trail_view::walk(&lib, "hx", &mut scripts);
    let (_, _, lister) = crate::trail_view::trail_scripts(&lib);
    if lister.is_none() {
        let own = scripts.iter().find(|p| std::fs::read_to_string(format!("{}.meta", p.display())).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .is_some_and(|m| m["id"].as_str().is_some_and(|i| ids.iter().any(|x| x == i)) && m["pluginMetadata"].as_object().is_some_and(|o| o.values().any(|v| v["objectType"] == "CHARACTER"))))
            .ok_or_else(|| anyhow!("the project has no fighter script to list trails in"))?;
        let text = std::fs::read_to_string(own)?;
        let at = text.find("function initialize(").and_then(|i| text[i..].find('{').map(|j| i + j + 1))
            .ok_or_else(|| anyhow!("the fighter's script has no initialize to start the trail from"))?;
        let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let with = format!("{}{nl}\tself.exports.trails = [{nl}\t];{nl}\tmatch.createCustomApiObject(self.getResource().getContent(\"trail\"), self);{}", &text[..at], &text[at..]);
        crate::platform::write_atomic(own, with.as_bytes())?;
    }
    for (p, bytes) in files_under("trail/fraymakers/") {
        let to = lib.join(p.trim_start_matches("trail/fraymakers/"));
        if to.exists() { continue }
        if let Some(up) = to.parent() { std::fs::create_dir_all(up)?; }
        std::fs::write(&to, bytes)?;
    }
    let content = manifest["content"].as_array_mut().ok_or_else(|| anyhow!("the manifest lists no content"))?;
    for (id, script) in [("trail", "trailControllerScript"), ("trailDrawer", "trailScript")] {
        if !content.iter().any(|c| c["id"] == id) { content.push(serde_json::json!({ "id": id, "scriptId": script, "type": "customApiObject" })); }
    }
    crate::platform::write_atomic(&manifest_at, serde_json::to_string_pretty(&manifest)?.as_bytes())?;
    Ok(())
}

/// an empty list of trails for a project whose package is given the trail, beside its fighter's scripts
fn trail_list_into(project_dir: &Path) -> Result<()> {
    let lib = project_dir.join("library");
    if crate::trail_view::trail_scripts(&lib).2.is_some() { return Ok(()); }
    // (publishing needs to know where each animation's frames are in the package: said now, not once trails are drawn)
    crate::native_project::imported_ensure(project_dir)?;
    let stats: Value = std::fs::read_to_string(crate::places::at(project_dir, "conversion_stats.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if !stats["clip_frames"].is_object() { bail!("where each animation's frames are in the package isn't kept in this project: import it again to give it trails"); }
    let fighter = crate::trail_view::fighter_folder(&lib).unwrap_or_else(|| lib.join("scripts"));
    let at = std::iter::once("Trails.hx".to_string()).chain((2..).map(|n| format!("Trails{n}.hx"))).map(|n| fighter.join(n)).find(|p| !p.exists()).unwrap_or_else(|| fighter.join("Trails.hx"));
    std::fs::create_dir_all(&fighter)?;
    crate::platform::write_atomic(&at, b"// the trails Peptide puts in this package as it publishes it\nself.exports.trails = [\n];\n")?;
    let meta = serde_json::to_vec_pretty(&crate::trail_view::library::new_meta(&lib, &at))?;
    crate::platform::write_atomic(Path::new(&format!("{}.meta", at.display())), &meta)?;
    Ok(())
}

/// what the trail put into a package: the classes it starts from, and the moves it draws on
/// (and the listed moves it can't: `missing`)
pub struct TrailIn { pub hooked: Vec<String>, pub moves: usize, pub missing: Vec<String> }

/// the package with the trail plugin in it, when the project lists trails: its code compiled, its
/// pictures linked, the project's list, boxes and animations as tables, and a call to start it from
/// each fighter's own `initialize`. `None` when the project lists no trails. `renames` is the fighter's labels
/// the project gave another name (as imported, to its name now), and `new` the ones it added.
pub fn trail_into_ssf2(project_dir: &Path, swf: &[u8], renames: &BTreeMap<String, String>, new: &[&str]) -> Result<Option<(Vec<u8>, TrailIn)>> {
    let lib = project_dir.join("library");
    let (_, _, lister) = crate::trail_view::trail_scripts(&lib);
    let Some((_, code)) = lister else { return Ok(None) };
    let entries = crate::trail_view::list_after(&code, "exports.trails").unwrap_or_default();
    if entries.is_empty() { return Ok(None); }
    let defaults = crate::trail_view::object_after(&code, "exports.trailDefaults");
    let looks = crate::trail_view::list_after(&code, "exports.trailLooks").unwrap_or_default();

    // the boxes each listed move places, per frame
    let parsed: Vec<_> = crate::trail_view::entities_read(&lib).into_iter().filter_map(|(k, _, read)| Some((k, read.ok()?.0))).collect();
    let mut boxes = String::new();
    let mut moves: Vec<String> = Vec::new();
    for e in &entries {
        let Some(m) = field(e, "move") else { continue };
        if moves.contains(&m) { continue; }
        moves.push(m.clone());
        let Some((data, _, _)) = crate::trail_view::move_data(&parsed, &m) else { continue };
        let mut lanes = String::new();
        for (kind, lane) in data["raw"].as_object().into_iter().flatten() {
            if !kind.starts_with("CUSTOM") { continue; }
            let per: Vec<String> = lane.as_array().into_iter().flatten().map(|b| if b.is_null() { "null".into() } else {
                format!("{{x: {}, y: {}, width: {}, height: {}, rotation: {}, pivotX: {}, pivotY: {}}}",
                    b["x"], b["y"], b["width"], b["height"], b["rotation"], b["pivotX"], b["pivotY"])
            }).collect();
            lanes.push_str(&format!("{}: [{}], ", json_str(kind), per.join(", ")));
        }
        boxes.push_str(&format!("{}: {{{}}}, ", json_str(&m), lanes.trim_end_matches(", ")));
    }

    // where in the package's animations each move the trails are on plays (only those: two of the project's
    // animations can be the same frames, as a ladder pose borrowed from standing)
    let stats: Value = serde_json::from_str(&std::fs::read_to_string(crate::places::at(project_dir, "conversion_stats.json"))
        .context("the trail needs the import's record of the package's animations (conversion_stats.json)")?)?;
    let ranges = stats["clip_frames"].as_object().ok_or_else(|| anyhow!("this project was imported before Peptide kept where each animation's frames are in the package: import it again"))?;
    let mut animations = String::new();
    // (the record has the names the package came with: each by its name now, which its label has too)
    let now = |name: &str| renames.get(name).cloned().unwrap_or_else(|| name.to_string());
    let mut missing = moves.clone();
    for (name, r) in ranges.iter().map(|(name, r)| (now(name), r)).filter(|(name, _)| moves.contains(name)) {
        // (a part played backwards or with frames added from the clip's start is not where the frame the clip shows says)
        if r["head"].as_u64().unwrap_or(0) > 0 { continue; }
        let Some(clip) = r["clip"].as_str().map(now) else { continue };
        animations.push_str(&format!("{}: [{}, {}, {}], ", json_str(&name), json_str(&clip), r["from"].as_u64().unwrap_or(0), r["to"].as_i64().unwrap_or(-1)));
        missing.retain(|m| *m != name);
    }
    // (one the project added is a label of its own, playing the whole of its clip)
    for name in new.iter().filter(|n| moves.iter().any(|m| m == *n)) {
        animations.push_str(&format!("{0}: [{0}, 0, -1], ", json_str(name)));
        missing.retain(|m| m != name);
    }

    // the pictures the trail draws with
    let (mut pieces, mut pictures) = trail_pieces()?;
    let written = entries.iter().chain(&looks).chain(&defaults).cloned().collect::<Vec<_>>().join("\n");
    let mut textures = crate::trail_textures::asked(&written);
    if !textures.iter().any(|t| t == crate::trail_textures::FIRE) { textures.push(crate::trail_textures::FIRE.into()); }
    // (and the picture a mode in the list is drawn with)
    let kit = file("trail/ssf2/peptide/trail/TrailController.as").map(|b| crate::trail_view::TrailKit::read(&String::from_utf8_lossy(b))).ok_or_else(|| anyhow!("the trail has no settings script"))?;
    for (_, row) in kit.modes.iter().filter(|(m, _)| written.contains(&format!("\"{m}\"")) || written.contains(&format!("'{m}'"))) {
        for t in row.iter().filter(|(k, _)| k == "texture").map(|(_, v)| v.trim_matches(['"', '\'']).to_string()) { if !t.is_empty() && !textures.contains(&t) { textures.push(t); } }
    }
    for name in &textures {
        let png = crate::trail_textures::bytes(project_dir, name).ok_or_else(|| anyhow!("a trail's texture is \"{name}\", and there is no {}/{name}.png", crate::trail_textures::FOLDER))?;
        let img = crate::trail_textures::read(&png).map_err(|e| anyhow!("{name}.png: {e}"))?;
        let class = format!("TrailPiece{}", pictures.len());
        pieces.push_str(&format!("\t\t\tp.add(\"textures\", {}, [{{picture: new {class}(0, 0), x: 0, y: 0, length: 1}}]);\n", json_str(name)));
        pictures.push(ssf2_converter::package_code::Picture { class: format!("peptide.trail.{class}"), width: img.width(), height: img.height(), rgba: img.into_raw() });
    }
    let mut sources: Vec<as3c::Source> = files_under("trail/ssf2/").filter(|(p, _)| p.ends_with(".as"))
        .map(|(p, b)| as3c::Source { path: p.to_string(), text: String::from_utf8_lossy(b).into_owned() }).collect();
    for p in &pictures {
        sources.push(as3c::Source { path: format!("{}.as", p.class), text: format!(
            "package peptide.trail {{ import flash.display.BitmapData; public class {0} extends BitmapData {{ public function {0}(width:int = 0, height:int = 0) {{ super(width, height); }} }} }}\n",
            p.class.rsplit('.').next().unwrap_or(&p.class)) });
    }
    let data = format!(
        "// the project's trails, as it was published: written by Peptide\npackage peptide.trail {{\n\tpublic class TrailData {{\n\
         \t\tpublic static function trails():Array {{ return [{}]; }}\n\
         \t\tpublic static function defaults():* {{ return {}; }}\n\
         \t\tpublic static function looks():Array {{ return [{}]; }}\n\
         \t\tpublic static function animations():Object {{ return {{{}}}; }}\n\
         \t\tpublic static function boxes():Object {{ return {{{}}}; }}\n\
         \t\tpublic static function step():int {{ return {}; }}\n\
         \t\tpublic static function pieces(p:TrailPieces):void {{\n{}\t\t}}\n\t}}\n}}\n",
        entries.iter().map(|e| as3_value(e)).collect::<Vec<_>>().join(", "),
        defaults.as_deref().map(as3_value).unwrap_or_else(|| "null".into()), looks.iter().map(|l| as3_value(l)).collect::<Vec<_>>().join(", "),
        animations.trim_end_matches(", "), boxes.trim_end_matches(", "), (crate::native_project::fps_of(project_dir) / 30).max(1), pieces);
    sources.push(as3c::Source { path: "TrailData.as".into(), text: data });
    let abc = as3c::compile_bytes(&sources).map_err(|e| anyhow!("compiling the trail for SSF2:\n{}", e.join("\n")))?;

    let with_code = ssf2_converter::package_code::add_code(swf, "peptide.trail", &abc, &pictures)?;
    let (out, hooked) = ssf2_converter::package_code::call_from(&with_code, "SSF2Character", "initialize", ("peptide.trail", "Ssf2Trail", "attach"))?;
    if hooked.is_empty() { bail!("the package has no fighter whose start the trail can be put in (a class extending SSF2Character with an initialize of its own)"); }
    Ok(Some((out, TrailIn { hooked, moves: moves.len() - missing.len(), missing })))
}

/// the trails of a project kept in SSF2's code put in `made`, the Fraymakers project converted from its package: the kit,
/// its textures and its list, each move by the animations the conversion made of it. `renames` and `new` as for
/// `trail_into_ssf2`. what could not be put there
pub fn trails_converted(project_dir: &Path, made: &Path, renames: &BTreeMap<String, String>, new: &[&str]) -> Result<Vec<String>> {
    let Some((_, code)) = crate::trail_view::trail_scripts(&project_dir.join("library")).2 else { return Ok(Vec::new()) };
    let entries = crate::trail_view::list_after(&code, "exports.trails").unwrap_or_default();
    if entries.is_empty() { return Ok(Vec::new()) }
    let ranges = |dir: &Path| -> Result<serde_json::Map<String, Value>> {
        let stats: Value = serde_json::from_str(&std::fs::read_to_string(crate::places::at(dir, "conversion_stats.json")).context("reading conversion_stats.json")?)?;
        Ok(stats["clip_frames"].as_object().cloned().unwrap_or_default())
    };
    // (each animation's part of its label, from its first frame to the one after its last)
    let part = |r: &Value| (r["from"].as_u64().unwrap_or(0), r["to"].as_u64().unwrap_or(u64::MAX));
    let now = |name: &str| renames.get(name).cloned().unwrap_or_else(|| name.to_string());
    let mut mine: BTreeMap<String, (String, (u64, u64))> = ranges(project_dir)?.iter().filter_map(|(n, r)| Some((now(n), (now(r["clip"].as_str()?), part(r))))).collect();
    // (one of its own is a label of its own)
    for n in new { mine.entry(n.to_string()).or_insert_with(|| (n.to_string(), (0, u64::MAX))); }
    let theirs = ranges(made)?;
    let entities: Vec<_> = crate::trail_view::entities_read(&made.join("library")).into_iter().filter_map(|(k, _, read)| Some((k, read.ok()?.0))).collect();
    // (whether one of its animations has a box of the kinds an entry names)
    let boxed = |anim: &str, kinds: &[String]| crate::trail_view::move_data(&entities, anim).is_some_and(|(d, _, _)| kinds.iter().any(|k| d["raw"][k].is_array()));
    let step = (crate::native_project::fps_of(project_dir) as u64 / 30).max(1);
    let (mut lines, mut not) = (Vec::new(), Vec::new());
    for e in &entries {
        let mut fields = crate::trail_view::fields(e);
        let of = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        let Some(name) = of("move").map(|v| v.trim_matches(['"', '\'']).to_string()) else { not.push(format!("{e}: a trail with no move, not in the Fraymakers project")); continue };
        let frames: Option<(u64, u64)> = of("frames").and_then(|v| serde_json::from_str(&v).ok());
        if frames.is_none() && of("frames").is_some_and(|v| v != "null") { not.push(format!("{name}: its trail's frames did not read, so it is on the whole move in the Fraymakers project")); }
        fields.retain(|(k, _)| k != "move" && k != "frames");
        let kinds: Vec<String> = fields.iter().filter(|(k, _)| k == "frontBox" || k == "backBox").map(|(_, v)| as3_value(v).trim_matches('"').to_string()).collect();
        let (mut on_boxes, mut bare) = (Vec::new(), Vec::new());
        if let Some((label, (from, to))) = mine.get(&name) {
            // (the label's frames it is on)
            let (a, b) = frames.map_or((*from, *to), |(first, last)| (from + first.max(1).div_ceil(step) - 1, (*to).min(from + last.div_ceil(step))));
            for (anim, r) in theirs.iter().filter(|(_, r)| r["clip"] == label.as_str()) {
                let (f, t) = part(r);
                let (first, last) = (a.max(f), b.min(t));
                if first >= last { continue }
                // (two frames of Fraymakers' to each of SSF2's, counted from 1)
                let on = if first == f && last == t { String::new() } else { format!(", frames: [{}, {}]", (first - f) * 2 + 1, (last - f) * 2) };
                if boxed(anim, &kinds) { &mut on_boxes } else { &mut bare }.push(format!("{{ move: {}{}{on} }}", json_str(anim), fields.iter().map(|(k, v)| format!(", {k}: {v}")).collect::<String>()));
            }
        }
        // (a converted fighter holds items by a custom box a of its own)
        if kinds.iter().any(|k| k == "CUSTOMA") { not.push(format!("{name}: its trail is drawn from custom box A, which a converted fighter holds items by. another box is better in Fraymakers")); }
        // (a part of the move with no box for it draws nothing, unless none has)
        let of = if on_boxes.is_empty() { bare } else { on_boxes };
        if of.is_empty() { not.push(format!("{name}: its trail is not in the Fraymakers project, which has no animation of it")); }
        for l in of { if !lines.contains(&l) { lines.push(l); } }
    }
    if lines.is_empty() { return Ok(not) }
    trail_into_library(made)?;
    let looks = crate::trail_view::list_after(&code, "exports.trailLooks").unwrap_or_default();
    let defaults = crate::trail_view::object_after(&code, "exports.trailDefaults");
    let (at, _) = crate::trail_view::trail_scripts(&made.join("library")).2.ok_or_else(|| anyhow!("the converted fighter has no list of trails"))?;
    let text = std::fs::read_to_string(&at)?;
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let list = |name: &str, of: &[String]| format!("self.exports.{name} = [{nl}\t\t{}{nl}\t];", of.join(&format!(",{nl}\t\t")));
    let mut put = String::new();
    if let Some(d) = &defaults { put.push_str(&format!("self.exports.trailDefaults = {d};{nl}\t")); }
    if !looks.is_empty() { put.push_str(&format!("{}{nl}\t", list("trailLooks", &looks))); }
    put.push_str(&list("trails", &lines));
    let empty = format!("self.exports.trails = [{nl}\t];");
    if !text.contains(&empty) { bail!("the converted fighter's list of trails is not where it was put") }
    crate::platform::write_atomic(&at, text.replacen(&empty, &put, 1).as_bytes())?;
    let written = entries.iter().chain(&looks).chain(&defaults).cloned().collect::<Vec<_>>().join("\n");
    crate::trail_textures::carry(project_dir, made, &crate::trail_textures::asked(&written)).map_err(|e| anyhow!(e))?;
    Ok(not)
}

/// the trail's pictures: `TrailData.pieces`' body, adding each animation of the pieces entity, and
/// the pictures it names
fn trail_pieces() -> Result<(String, Vec<ssf2_converter::package_code::Picture>)> {
    let entity: Value = serde_json::from_slice(file("trail/fraymakers/entities/trail_pieces.entity").ok_or_else(|| anyhow!("the trail's pieces are not built in"))?)?;
    // each picture's file, by the id its .meta gives it
    let mut by_guid: BTreeMap<String, &'static [u8]> = BTreeMap::new();
    for (p, b) in files_under("trail/fraymakers/sprites/") {
        let Some(png) = p.strip_suffix(".meta") else { continue };
        let meta: Value = serde_json::from_slice(b)?;
        if let (Some(g), Some(bytes)) = (meta["guid"].as_str(), file(png)) { by_guid.insert(g.to_string(), bytes); }
    }
    let by_id = |key: &str| -> BTreeMap<String, Value> {
        entity[key].as_array().into_iter().flatten().filter_map(|v| v["$id"].as_str().map(|id| (id.to_string(), v.clone()))).collect()
    };
    let (layers, keyframes, symbols) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
    let mut pictures = Vec::new();
    let mut made: BTreeMap<String, String> = BTreeMap::new();
    let mut body = String::new();
    for anim in entity["animations"].as_array().into_iter().flatten() {
        let name = anim["name"].as_str().unwrap_or("");
        let mut frames = Vec::new();
        for lid in anim["layers"].as_array().into_iter().flatten() {
            let Some(layer) = lid.as_str().and_then(|l| layers.get(l)) else { continue };
            if layer["type"].as_str() != Some("IMAGE") { continue; }
            for kid in layer["keyframes"].as_array().into_iter().flatten() {
                let Some(kf) = kid.as_str().and_then(|k| keyframes.get(k)) else { continue };
                let Some(sym) = kf["symbol"].as_str().and_then(|s| symbols.get(s)) else { continue };
                let guid = sym["imageAsset"].as_str().unwrap_or("");
                let class = match made.get(guid) {
                    Some(c) => c.clone(),
                    None => {
                        let png = by_guid.get(guid).ok_or_else(|| anyhow!("trail piece {name} names a picture that is not built in"))?;
                        let img = image::load_from_memory(png)?.to_rgba8();
                        let class = format!("peptide.trail.TrailPiece{}", pictures.len());
                        pictures.push(ssf2_converter::package_code::Picture { class: class.clone(), width: img.width(), height: img.height(), rgba: img.into_raw() });
                        made.insert(guid.to_string(), class.clone());
                        class
                    }
                };
                frames.push(format!("{{picture: new {}(0, 0), x: {}, y: {}, length: {}}}",
                    class.rsplit('.').next().unwrap_or(&class), sym["x"].as_f64().unwrap_or(0.0), sym["y"].as_f64().unwrap_or(0.0), kf["length"].as_u64().unwrap_or(1)));
            }
            break;
        }
        body.push_str(&format!("\t\t\tp.add(Trail.PIECES, {}, [{}]);\n", json_str(name), frames.join(", ")));
    }
    Ok((body, pictures))
}

fn json_str(s: &str) -> String { serde_json::to_string(s).unwrap_or_default() }

/// a setting's value as the list writes it (`move: "jab1"` gives `jab1`)
fn field(entry: &str, key: &str) -> Option<String> {
    let at = entry.find(&format!("{key}:"))?;
    let rest = entry[at + key.len() + 1..].trim_start();
    let q = rest.chars().next()?;
    if q != '"' && q != '\'' { return None; }
    rest[1..].find(q).map(|e| rest[1..1 + e].to_string())
}

/// a value written in the Fraymakers script, as ActionScript: the same literals, and a box type
/// (`CollisionBoxType.CUSTOMB`) as the name the trail's tables key boxes by
fn as3_value(hx: &str) -> String {
    const TYPE: &str = "CollisionBoxType.";
    let mut out = String::with_capacity(hx.len());
    let mut rest = hx;
    while let Some(i) = rest.find(TYPE) {
        out.push_str(&rest[..i]);
        let after = &rest[i + TYPE.len()..];
        let end = after.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(after.len());
        out.push_str(&json_str(&after[..end].to_uppercase().replace("BOX", "").replace('_', "")));
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_type_is_written_as_the_name_boxes_are_kept_by() {
        assert_eq!(as3_value("{ move: \"jab1\", backBox: CollisionBoxType.CUSTOMC }"), "{ move: \"jab1\", backBox: \"CUSTOMC\" }");
    }

    #[test]
    fn the_trail_compiles_for_ssf2() {
        let sources: Vec<as3c::Source> = files_under("trail/ssf2/").filter(|(p, _)| p.ends_with(".as"))
            .map(|(p, b)| as3c::Source { path: p.to_string(), text: String::from_utf8_lossy(b).into_owned() })
            .chain(std::iter::once(as3c::Source { path: "TrailData.as".into(), text: "package peptide.trail { public class TrailData {\n\
                public static function trails():Array { return []; } public static function defaults():* { return null; } public static function looks():Array { return []; }\n\
                public static function animations():Object { return {}; } public static function boxes():Object { return {}; }\n\
                public static function pieces(p:TrailPieces):void { } } }".into() }))
            .collect();
        if let Err(e) = as3c::compile_bytes(&sources) { panic!("{}", e.join("\n")); }
        let (_, pictures) = trail_pieces().unwrap();
        assert!(!pictures.is_empty());
    }

    #[test]
    fn the_kit_goes_into_a_library_once() {
        let dir = std::env::temp_dir().join(format!("peptide-kit-{}", std::process::id()));
        let scripts = dir.join("library/scripts/Hero");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","scriptId":"heroScript","type":"character"}]}"#).unwrap();
        std::fs::write(scripts.join("Script.hx"), "function initialize() {\n\tvar a = 1;\n}\n").unwrap();
        std::fs::write(scripts.join("Script.hx.meta"), r#"{"id":"heroScript","pluginMetadata":{"p":{"objectType":"CHARACTER"}}}"#).unwrap();
        super::trail_into_library(&dir).unwrap();
        let (text, manifest) = (std::fs::read_to_string(scripts.join("Script.hx")).unwrap(), std::fs::read_to_string(dir.join("library/manifest.json")).unwrap());
        super::trail_into_library(&dir).unwrap();
        // a second time changes nothing
        assert_eq!(text, std::fs::read_to_string(scripts.join("Script.hx")).unwrap());
        assert_eq!(manifest, std::fs::read_to_string(dir.join("library/manifest.json")).unwrap());
        let (_, controller, lister) = crate::trail_view::trail_scripts(&dir.join("library"));
        assert!(controller.is_some() && lister.is_some_and(|(p, _)| p.ends_with("Hero/Script.hx")));
        assert!(text.starts_with("function initialize() {\n\tself.exports.trails = [\n\t];\n\tmatch.createCustomApiObject(self.getResource().getContent(\"trail\"), self);\n\tvar a = 1;"));
        assert_eq!(manifest.matches("\"trailControllerScript\"").count() + manifest.matches("\"trailScript\"").count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_package_projects_first_trail_is_an_empty_list_beside_its_fighter() {
        let dir = std::env::temp_dir().join(format!("peptide-first-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
        std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","scriptId":"heroScript","type":"character"}]}"#).unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Script.as"), "").unwrap();
        std::fs::write(dir.join("library/scripts/Hero/Script.as.meta"), r#"{"id":"heroScript"}"#).unwrap();
        std::fs::write(dir.join("peptide.json"), r#"{ "native": "ssf2" }"#).unwrap();
        // one that could not be published is not given a list
        assert!(super::trail_into_library(&dir).is_err());
        std::fs::write(dir.join("conversion_stats.json"), r#"{ "clip_frames": {} }"#).unwrap();
        for _ in 0..2 { super::trail_into_library(&dir).unwrap(); }
        let (_, controller, lister) = crate::trail_view::trail_scripts(&dir.join("library"));
        let (at, code) = lister.unwrap();
        assert!(controller.is_none() && at.ends_with("Hero/Trails.hx") && dir.join("library/scripts/Hero/Trails.hx.meta").is_file(), "{}", at.display());
        assert!(crate::trail_view::list_after(&code, "exports.trails").unwrap().is_empty());
        assert!(!dir.join("library/scripts/Hero/Trails2.hx").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

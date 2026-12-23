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
/// the fighter's own `initialize`. what is there already is left as it is
pub fn trail_into_library(project_dir: &Path) -> Result<()> {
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

/// what the trail put into a package: the classes it starts from, and the moves it draws on
pub struct TrailIn { pub hooked: Vec<String>, pub moves: usize }

/// the package with the trail plugin in it, when the project lists trails: its code compiled, its
/// pictures linked, the project's list, boxes and animations as tables, and a call to start it from
/// each fighter's own `initialize`. `None` when the project lists no trails.
pub fn trail_into_ssf2(project_dir: &Path, swf: &[u8]) -> Result<Option<(Vec<u8>, TrailIn)>> {
    let lib = project_dir.join("library");
    let (_, _, lister) = crate::trail_view::trail_scripts(&lib);
    let Some((_, code)) = lister else { return Ok(None) };
    let entries = crate::trail_view::list_after(&code, "exports.trails").unwrap_or_default();
    if entries.is_empty() { return Ok(None); }
    let defaults = crate::trail_view::object_after(&code, "exports.trailDefaults");

    // the boxes each listed move places, per frame
    let parsed: Vec<(String, Value)> = crate::trail_view::library_entities(&lib).into_iter()
        .filter_map(|(k, p)| std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).map(|v| (k, v))).collect();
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
    let stats: Value = serde_json::from_str(&std::fs::read_to_string(project_dir.join("conversion_stats.json"))
        .context("the trail needs the import's record of the package's animations (conversion_stats.json)")?)?;
    let ranges = stats["clip_frames"].as_object().ok_or_else(|| anyhow!("this project was imported before Peptide kept where each animation's frames are in the package: import it again"))?;
    let mut animations = String::new();
    for (name, r) in ranges.iter().filter(|(name, _)| moves.contains(name)) {
        // (a part played backwards or with frames added from the clip's start is not where the frame the clip shows says)
        if r["head"].as_u64().unwrap_or(0) > 0 { continue; }
        let Some(clip) = r["clip"].as_str() else { continue };
        animations.push_str(&format!("{}: [{}, {}, {}], ", json_str(name), json_str(clip), r["from"].as_u64().unwrap_or(0), r["to"].as_i64().unwrap_or(-1)));
    }

    // the pictures the trail draws with
    let (pieces, pictures) = trail_pieces()?;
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
         \t\tpublic static function animations():Object {{ return {{{}}}; }}\n\
         \t\tpublic static function boxes():Object {{ return {{{}}}; }}\n\
         \t\tpublic static function pieces(p:TrailPieces):void {{\n{}\t\t}}\n\t}}\n}}\n",
        entries.iter().map(|e| as3_value(e)).collect::<Vec<_>>().join(", "),
        defaults.as_deref().map(as3_value).unwrap_or_else(|| "null".into()),
        animations.trim_end_matches(", "), boxes.trim_end_matches(", "), pieces);
    sources.push(as3c::Source { path: "TrailData.as".into(), text: data });
    let abc = as3c::compile_bytes(&sources).map_err(|e| anyhow!("compiling the trail for SSF2:\n{}", e.join("\n")))?;

    let with_code = ssf2_converter::package_code::add_code(swf, "peptide.trail", &abc, &pictures)?;
    let (out, hooked) = ssf2_converter::package_code::call_from(&with_code, "SSF2Character", "initialize", ("peptide.trail", "Ssf2Trail", "attach"))?;
    if hooked.is_empty() { bail!("the package has no fighter whose start the trail can be put in (a class extending SSF2Character with an initialize of its own)"); }
    Ok(Some((out, TrailIn { hooked, moves: moves.len() })))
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
                public static function trails():Array { return []; } public static function defaults():* { return null; }\n\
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
}

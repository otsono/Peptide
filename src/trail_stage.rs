//! the stage the editor's Live plays a move on: a Fraymakers stage project with one long floor, the
//! editor's grid as its backdrop, no shadows and an empty script, the two fighters coming in side
//! by side and the camera kept close on them. it is written out as a project (and packed like any
//! other) instead of shipped built, so it is always in the form the installed game reads.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// the stage's content id, and its project's folder and file name.
pub const ID: &str = "peptide_live";


/// the editor's stage grid as a picture, for the stage to stand in front of: a line every 20
/// units, a stronger one every 100, the floor's line and the line fighters stand either side of.
/// `(picture, the unit its left edge is at, the unit its top edge is at)`.
fn grid() -> (image::RgbaImage, f64, f64) {
    let (w, h, left, top) = (2048u32, 1024u32, -1024i32, -768i32);
    let px = |r: u8, g: u8, b: u8| image::Rgba([r, g, b, 255]);
    let mut img = image::RgbaImage::from_pixel(w, h, px(0x1F, 0x1E, 0x1C));
    for y in 0..h {
        for x in 0..w {
            let (ux, uy) = (x as i32 + left, y as i32 + top);
            let line = |u: i32, every: i32| u.rem_euclid(every) == 0;
            let c = if uy == 0 { Some(px(0x8A, 0x86, 0x7C)) } else if ux == 0 { Some(px(0xA8, 0x62, 0x4A)) }
                else if line(ux, 100) || line(uy, 100) { Some(px(0x3A, 0x39, 0x35)) } else if line(ux, 20) || line(uy, 20) { Some(px(0x2A, 0x29, 0x27)) } else { None };
            if let Some(c) = c { img.put_pixel(x, y, c); }
        }
    }
    (img, left as f64, top as f64)
}

/// Optional custom music project to embed into `peptide_live` so stage music plays it live.
pub struct MusicOverlay<'a> {
    pub project_dir: &'a Path,
    pub preferred_track_id: Option<&'a str>,
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    if !src.is_dir() { return Ok(()); }
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// writes the stage's project under `root` and returns its `.fraytools` path.
pub fn write(root: &Path) -> std::io::Result<PathBuf> {
    write_with_music(root, None)
}

/// writes `peptide_live` under `root`, optionally embedding a Music project's audio & manifest
/// entries so Fraymakers' stage-music system loads and plays the custom track directly.
pub fn write_with_music(root: &Path, music: Option<MusicOverlay<'_>>) -> std::io::Result<PathBuf> {
    let id = ID;
    let guid = |name: &str| guid_of(id, name);
    let dir = root.join(id);
    let lib = dir.join("library");
    for d in ["entities", "scripts/stage", "sprites"] { std::fs::create_dir_all(lib.join(d))?; }
    let audio_dir = lib.join("audio");
    let _ = std::fs::remove_dir_all(&audio_dir);
    std::fs::create_dir_all(&audio_dir)?;
    let put = |rel: &str, text: String| std::fs::write(lib.join(rel), text);
    let meta = |id: &str, language: &str, stage: bool| {
        let plugin = if stage { json!({ "com.fraymakers.FraymakersMetadata": { "objectType": "STAGE", "version": "0.4.0" } }) } else { json!({}) };
        json!({ "export": true, "guid": guid(&format!("meta:{id}")), "id": id, "language": language, "pluginMetadata": plugin,
            "plugins": if stage { json!(["com.fraymakers.FraymakersMetadata"]) } else { json!([]) }, "tags": [], "version": 1 }).to_string()
    };
    let mut stage_entry = json!({
        "id": id, "name": "Peptide Live", "description": "the stage the editor's Live plays a move on", "type": "stage",
        "objectStatsId": format!("{id}StageStats"), "scriptId": format!("{id}Script"),
        "metadata": { "ui": { "entityId": id, "render": { "animation": "stage" } } },
    });
    let mut content = Vec::new();
    let mut extra_music = Vec::new();
    let mut stage_script = "// an empty stage: nothing happens on it\nfunction initialize() { }\nfunction update() { }\nfunction onTeardown() { }\n".to_string();
    if let Some(overlay) = music {
        let m_path = overlay.project_dir.join("library/manifest.json");
        if let Ok(text) = std::fs::read_to_string(&m_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                let tracks: Vec<Value> = v["content"].as_array().into_iter().flatten()
                    .filter(|c| c["type"] == "music" && c["id"].as_str().is_some_and(|s| !s.is_empty()))
                    .cloned().collect();
                let picked = overlay.preferred_track_id.and_then(|want| {
                    tracks.iter().find(|t| {
                        t["id"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(want))
                            || t["audioId"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(want))
                    })
                }).or_else(|| tracks.first());
                if let Some(entry) = picked {
                    if let Some(track) = entry["id"].as_str() {
                        let audio_id = entry["audioId"].as_str().filter(|s| !s.is_empty()).unwrap_or(track);
                        let loop_sec = entry["loopPoint"].as_f64().unwrap_or(0.0) / 1000.0;
                        copy_dir_all(&overlay.project_dir.join("library/audio"), &audio_dir)?;
                        stage_entry["music"] = json!([{ "namespace": "local", "resourceId": id, "contentId": track }]);
                        extra_music = tracks.clone();
                        stage_script = format!(
                            "var _bgm = null;\n\
                             function initialize() {{\n\
                             \t_bgm = AudioClip.play(\"private::{id}.{audio_id}\", {{ loop: true, loopStart: {loop_sec}, category: \"music\", channel: \"music\" }});\n\
                             }}\n\
                             function update() {{ }}\n\
                             function onTeardown() {{\n\
                             \tif (_bgm != null) {{ _bgm.stop(); _bgm = null; }}\n\
                             }}\n"
                        );
                    }
                }
            }
        }
    }
    content.push(stage_entry);
    content.extend(extra_music);
    put("manifest.json", json!({ "resourceId": id, "content": content }).to_string())?;
    put("manifest.json.meta", meta("manifest", "json", false))?;
    put(&format!("entities/{id}.entity"), entity(id).to_string())?;
    put(&format!("scripts/stage/{id}StageStats.hx"), format!("{{\n\tspriteContent: self.getResource().getContent(\"{id}\"),\n\tanimationId: \"stage\",\n\tshadowLayers: [],\n\tcamera: {{\n\t\tstartX: 0,\n\t\tstartY: 0,\n\t\tzoomX: 0,\n\t\tzoomY: 0,\n\t\tcamEaseRate: 1 / 11,\n\t\tcamZoomRate: 1 / 15,\n\t\tminZoomHeight: 170,\n\t\tinitialHeight: 170,\n\t\tinitialWidth: 302,\n\t\tbackgrounds: []\n\t}}\n}}\n"))?;
    put(&format!("scripts/stage/{id}StageStats.hx.meta"), meta(&format!("{id}StageStats"), "hscript", false))?;
    put(&format!("scripts/stage/{id}Script.hx"), stage_script)?;
    put(&format!("scripts/stage/{id}Script.hx.meta"), meta(&format!("{id}Script"), "", true))?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(grid().0).write_to(&mut png, image::ImageFormat::Png).map_err(std::io::Error::other)?;
    std::fs::write(lib.join("sprites/grid.png"), png.into_inner())?;
    put("sprites/grid.png.meta", json!({ "export": false, "guid": guid("grid"), "id": "", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 1 }).to_string())?;
    let project = dir.join(format!("{id}.fraytools"));
    std::fs::write(&project, json!({ "frame_rate": 60, "paletteShaderMode": "RG_MAP", "pluginMetadata": {},
        "plugins": ["com.fraymakers.ContentExporter", "com.fraymakers.FraymakersTypes", "com.fraymakers.FraymakersMetadata"],
        "publishFolders": [{ "id": "build0", "path": "./build" }], "snapToPixel": true, "version": 12 }).to_string())?;
    Ok(project)
}

/// a name's own id in the stage: the same every time, so a rewritten project is the same project.
fn guid_of(id: &str, name: &str) -> String {
    let mut h: [u64; 2] = [0xcbf29ce484222325, 0x84222325cbf29ce4];
    for (i, b) in name.bytes().chain(id.bytes()).enumerate() { let k = i % 2; h[k] = (h[k] ^ b as u64).wrapping_mul(0x100000001b3); h[1 - k] = h[1 - k].rotate_left(7) ^ h[k]; }
    let hex = format!("{:016x}{:016x}", h[0], h[1]);
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// the stage's one animation: the grid, the layers every stage has, a floor, the edges of play and
/// of the camera, and where fighters come in.
fn entity(id: &str) -> Value {
    let guid = |name: &str| guid_of(id, name);
    let (mut layers, mut keyframes, mut symbols): (Vec<Value>, Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new(), Vec::new());
    let mut order: Vec<String> = Vec::new();
    let mut add = |name: &str, kind: &str, plugin: Value, symbol: Option<Value>, extra: Value| {
        let (lid, kid, sid) = (guid(&format!("layer:{name}")), guid(&format!("keyframe:{name}")), guid(&format!("symbol:{name}")));
        let mut kf = json!({ "$id": kid, "length": 1, "pluginMetadata": {}, "type": kind });
        if let Some(mut s) = symbol {
            s["$id"] = json!(sid); s["type"] = json!(kind); if s.get("pluginMetadata").is_none() { s["pluginMetadata"] = json!({}); }
            kf["symbol"] = json!(sid); kf["tweenType"] = json!("LINEAR"); kf["tweened"] = json!(false);
            symbols.push(s);
        }
        let mut layer = json!({ "$id": lid, "hidden": false, "keyframes": [kid], "locked": false, "name": name, "type": kind,
            "pluginMetadata": { "com.fraymakers.FraymakersMetadata": plugin } });
        for (k, v) in extra.as_object().into_iter().flatten() { layer[k] = v.clone(); }
        order.push(lid); layers.push(layer); keyframes.push(kf);
    };
    // the grid, behind everything
    let (_, left, top) = grid();
    add("Grid", "IMAGE", json!({}), Some(json!({ "alpha": 1.0, "imageAsset": guid("grid"), "pivotX": 0, "pivotY": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "x": left, "y": top })), json!({}));
    for (name, kind) in [("Background Behind", "BACKGROUND_BEHIND"), ("Background Structures", "BACKGROUND_STRUCTURES"), ("Background Shadows", "BACKGROUND_SHADOWS"),
        ("Background Effects", "BACKGROUND_EFFECTS"), ("Characters Back", "CHARACTERS_BACK"), ("Characters", "CHARACTERS"), ("Characters Front", "CHARACTERS_FRONT"),
        ("Foreground Structures", "FOREGROUND_STRUCTURES"), ("Foreground Shadows", "FOREGROUND_SHADOWS"), ("Foreground Effects", "FOREGROUND_EFFECTS"),
        ("Foreground Front", "FOREGROUND_FRONT")] {
        add(name, "CONTAINER", json!({ "containerType": format!("{kind}_CONTAINER") }), None, json!({}));
    }
    let area = |x: f64, y: f64, w: f64, h: f64| json!({ "alpha": null, "color": null, "pivotX": w / 2.0, "pivotY": 0, "rotation": 0, "scaleX": w, "scaleY": h, "x": x, "y": y });
    let shown = json!({ "defaultAlpha": 0.5, "defaultColor": "0xd1d1d1" });
    add("Death Box", "COLLISION_BOX", json!({ "collisionBoxType": "DEATH_BOX" }), Some(area(-4000.0, -4000.0, 8000.0, 6000.0)), shown.clone());
    add("Camera Box", "COLLISION_BOX", json!({ "collisionBoxType": "CAMERA_BOX" }), Some(area(-2400.0, -1600.0, 4800.0, 2400.0)), shown);
    add("Floor", "LINE_SEGMENT", json!({ "lineSegmentType": "LINE_SEGMENT_STRUCTURE" }), Some(json!({ "alpha": 0.5, "color": "0xeeeeee", "points": [-2000.0, 0.0, 2000.0, 0.0],
        "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "dropThrough": false, "leftLedge": false, "rightLedge": false, "structureType": "FLOOR" } } })), json!({}));
    add("Shadow Light 0", "POINT", json!({ "index": 0, "pointType": "SHADOW_LIGHT_POINT", "shadowFadeEndRadius": 1400.0, "shadowFadeStartRadius": 1200.0, "shadowLayerIds": [] }),
        Some(json!({ "alpha": 1, "color": "0xff0000", "rotation": 0, "x": 0.0, "y": -600.0 })), json!({}));
    for (kind, label) in [("ENTRANCE_POINT", "Entrance"), ("RESPAWN_POINT", "Respawn")] {
        for i in 0..4 {
            add(&format!("{label} {i}"), "POINT", json!({ "index": i, "pointType": kind }),
                Some(json!({ "alpha": 1, "color": "0xff0000", "rotation": 90, "x": -30.0 + 60.0 * i as f64, "y": 0.0 })), json!({}));
        }
    }
    json!({ "animations": [{ "$id": guid("animation:stage"), "layers": order, "name": "stage", "pluginMetadata": {} }], "export": true, "guid": guid("entity"), "id": id,
        "keyframes": keyframes, "layers": layers, "paletteMap": { "paletteCollection": null, "paletteMap": null },
        "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "objectType": "STAGE", "version": "0.4.0" } },
        "plugins": ["com.fraymakers.FraymakersMetadata"], "symbols": symbols, "tags": [], "terrains": [], "tilesets": [], "version": 14 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stage_is_a_whole_project_with_the_grid_behind_it() {
        let root = std::env::temp_dir().join(format!("peptide_live_stage_{}", std::process::id()));
        let project = write(&root).unwrap();
        let lib = project.parent().unwrap().join("library");
        let entity: Value = serde_json::from_str(&std::fs::read_to_string(lib.join(format!("entities/{ID}.entity"))).unwrap()).unwrap();
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(lib.join("manifest.json")).unwrap()).unwrap();
        let stats = std::fs::read_to_string(lib.join(format!("scripts/stage/{ID}StageStats.hx"))).unwrap();
        let grid_there = lib.join("sprites/grid.png").is_file();
        std::fs::remove_dir_all(&root).ok();
        let layers = entity["layers"].as_array().unwrap();
        assert!(grid_there && entity["id"] == ID && layers[0]["name"] == "Grid" && stats.contains("minZoomHeight: 170"));
        assert_eq!(layers.iter().filter(|l| l["type"] == "IMAGE").count(), 1, "one picture, the grid");
        assert_eq!(layers.iter().filter(|l| l["type"] == "LINE_SEGMENT").count(), 1, "one floor to stand on");
        assert_eq!(entity["animations"][0]["layers"].as_array().unwrap().len(), layers.len());
        // every keyframe a layer names exists, and every symbol a keyframe names
        let has = |list: &str, id: &Value| entity[list].as_array().unwrap().iter().any(|v| &v["$id"] == id);
        assert!(layers.iter().all(|l| has("keyframes", &l["keyframes"][0])));
        assert!(entity["keyframes"].as_array().unwrap().iter().all(|k| k["symbol"].is_null() || has("symbols", &k["symbol"])));
        assert_eq!(manifest["content"][0]["scriptId"], format!("{ID}Script"));
        assert_eq!(guid_of(ID, "a"), guid_of(ID, "a"));
        assert_ne!(guid_of(ID, "a"), guid_of(ID, "b"));
    }

    #[test]
    fn write_with_music_embeds_audio_and_clears_when_reset() {
        let pid = std::process::id();
        let root = std::env::temp_dir().join(format!("peptide_live_music_{pid}"));
        let src = std::env::temp_dir().join(format!("peptide_src_music_{pid}"));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&src);
        std::fs::create_dir_all(src.join("library/audio")).unwrap();
        std::fs::write(src.join("library/manifest.json"), json!({
            "resourceId": "neon_pulse",
            "content": [
                { "id": "neon_pulse_theme", "type": "music", "audioId": "neon_pulse_theme", "loopPoint": 2500 },
                { "id": "neon_pulse_menu", "type": "music", "audioId": "neon_pulse_menu", "loopPoint": 500 }
            ]
        }).to_string()).unwrap();
        std::fs::write(src.join("library/audio/neon_pulse_menu.ogg"), b"OggS").unwrap();
        std::fs::write(src.join("library/audio/neon_pulse_menu.ogg.meta"), r#"{"id":"neon_pulse_menu","export":true}"#).unwrap();

        let proj = write_with_music(&root, Some(MusicOverlay { project_dir: &src, preferred_track_id: Some("neon_pulse_menu") })).unwrap();
        let lib = proj.parent().unwrap().join("library");
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(lib.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["content"][0]["music"][0]["contentId"], "neon_pulse_menu");
        assert_eq!(manifest["content"][0]["music"][0]["namespace"], "local");
        assert_eq!(manifest["content"][0]["music"][0]["resourceId"], ID);
        assert_eq!(manifest["content"].as_array().unwrap().len(), 3);
        assert!(lib.join("audio/neon_pulse_menu.ogg").is_file());
        assert!(lib.join("audio/neon_pulse_menu.ogg.meta").is_file());
        let script = std::fs::read_to_string(lib.join(format!("scripts/stage/{ID}Script.hx"))).unwrap();
        assert!(script.contains(&format!("AudioClip.play(\"private::{ID}.neon_pulse_menu\"")), "expected AudioClip.play in {script}");
        assert!(script.contains("loopStart: 0.5"));

        // Calling `write` (no overlay) clears stale audio & removes stage music entries.
        write(&root).unwrap();
        let plain: Value = serde_json::from_str(&std::fs::read_to_string(lib.join("manifest.json")).unwrap()).unwrap();
        assert!(plain["content"][0].get("music").is_none());
        assert_eq!(plain["content"].as_array().unwrap().len(), 1);
        assert!(!lib.join("audio/neon_pulse_menu.ogg").exists());
        let plain_script = std::fs::read_to_string(lib.join(format!("scripts/stage/{ID}Script.hx"))).unwrap();
        assert!(!plain_script.contains("AudioClip.play"));

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&src);
    }
}

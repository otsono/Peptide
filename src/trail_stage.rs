//! the stage the editor's Live plays a move on: a Fraymakers stage project with one long floor, the
//! editor's grid as its backdrop, no shadows and an empty script, the two fighters coming in side
//! by side and the camera kept close on them. it is written out as a project (and packed like any
//! other) instead of shipped built, so it is always in the form the installed game reads.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// the stage's content id, and its project's folder and file name.
pub const ID: &str = "peptide_live";


/// the grid's colours, the same whichever game draws it: what is behind the lines, a line, a stronger one, the floor's and
/// the one the fighters stand either side of
pub const PAPER: u32 = 0x1F1E1C;
const LINE: u32 = 0x2A2927;
const STRONG: u32 = 0x3A3935;
const FLOOR: u32 = 0x8A867C;
const MIDDLE: u32 = 0xA8624A;

/// where the grid is, in the game's units from the middle of the floor: its left and top edge, how wide and how tall. the
/// camera stops at its edges, and a fighter past them is out, in both games.
const EDGES: (i32, i32, i32, i32) = (-1024, -768, 2048, 1024);

/// of what SSF2 lays over a match, only the damage counters left
const BARE_SSF2: &str = "var b = p0.HealthBox.parent; i = 0; while (i < b.parent.numChildren) { var o = b.parent.getChildAt(i); if (o != b && o.width > 0) o.visible = false; i = i + 1; } ";
pub fn bare_ssf2() -> String { format!("var i = 0; {BARE_SSF2}1") }

/// the same grid for SSF2, drawn by the game itself as its match begins, in place of the art of the stage it plays on: what
/// lies behind and before the fighters is hidden, not touched, and the floor's line runs as far as that stage's floor does.
/// the two fighters are put either side of the middle, as Fraymakers' come in, and of what the game lays over a match only
/// the damage counters are left.
pub fn grid_ssf2() -> String {
    let (left, top, w, h) = EDGES;
    let bar = |c: &str, x: &str, y: &str, w: &str, h: &str| format!("d.beginFill({c}); d.drawRect({x}, {y}, {w}, {h}); d.endFill(); ");
    let shade = format!("u % 100 == 0 ? {STRONG} : {LINE}");
    let (l, t, wide, tall) = (left.to_string(), top.to_string(), w.to_string(), h.to_string());
    let first = |edge: i32| edge.div_euclid(20) * 20 + 20;
    format!("p0.X = -23; p1.X = 23; p0.faceRight(); p1.faceLeft(); var f = p0.MC.parent; var s = f.parent; var r = s.parent; var i = 0; \
        while (i < s.numChildren) {{ var k = s.getChildAt(i); if (k != f && k.width > 0) k.visible = false; i = i + 1; }} \
        i = 0; while (i < r.getChildIndex(s)) {{ r.getChildAt(i).visible = false; i = i + 1; }} \
        {BARE_SSF2}\
        for (e in [match.getCamBounds(), match.getDeathBounds()]) {{ e.x = {l}; e.y = p0.Y + {t}; e.width = {wide}; e.height = {tall}; }} \
        var g = new flash.display.Shape(); var d = g.graphics; {}var u = {}; while (u < {}) {{ {}u = u + 20; }} u = {}; while (u < {}) {{ {}u = u + 20; }} {}{}\
        g.x = f.x; g.y = f.y + p0.Y; s.addChildAt(g, 0); 1",
        bar(&PAPER.to_string(), &l, &t, &wide, &tall), first(left), left + w, bar(&shade, "u - 0.5", &t, "1", &tall),
        first(top), top + h, bar(&shade, &l, "u - 0.5", &wide, "1"),
        bar(&MIDDLE.to_string(), "-0.5", &t, "1", &tall), bar(&FLOOR.to_string(), "-215", "-0.5", "430", "1"))
}

/// the editor's stage grid as a picture, for the stage to stand in front of: a line every 20
/// units, a stronger one every 100, the floor's line and the line fighters stand either side of.
/// `(picture, the unit its left edge is at, the unit its top edge is at)`.
fn grid() -> (image::RgbaImage, f64, f64) {
    let (left, top, w, h) = EDGES;
    let (w, h) = (w as u32, h as u32);
    let px = |c: u32| image::Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
    let mut img = image::RgbaImage::from_pixel(w, h, px(PAPER));
    for y in 0..h {
        for x in 0..w {
            let (ux, uy) = (x as i32 + left, y as i32 + top);
            let line = |u: i32, every: i32| u.rem_euclid(every) == 0;
            let c = if uy == 0 { Some(px(FLOOR)) } else if ux == 0 { Some(px(MIDDLE)) }
                else if line(ux, 100) || line(uy, 100) { Some(px(STRONG)) } else if line(ux, 20) || line(uy, 20) { Some(px(LINE)) } else { None };
            if let Some(c) = c { img.put_pixel(x, y, c); }
        }
    }
    (img, left as f64, top as f64)
}

/// where Live's grid shows in a picture of the game (RGBA rows, top first): the middle line's x, the floor's y, and how many
/// pixels one unit takes. `None` where it does not show all three (a stage of its own, or a view that has left them behind).
pub fn grid_seen(w: usize, h: usize, px: &[u8]) -> Option<(f64, f64, f64)> {
    if w == 0 || h == 0 || px.len() < w * h * 4 { return None; }
    let is = |x: usize, y: usize, c: u32| { let i = (y * w + x) * 4; (0..3).all(|k| px[i + k].abs_diff((c >> (16 - 8 * k)) as u8) <= 8) };
    // (the middle of each run of columns, or rows, that are this colour most of the way along)
    let runs = |n: usize, on: &dyn Fn(usize) -> bool| -> Vec<f64> {
        let (mut out, mut from) = (Vec::new(), None);
        for i in 0..=n {
            match (i < n && on(i), from) { (true, None) => from = Some(i), (false, Some(f)) => { out.push((f + i) as f64 / 2.0); from = None; } _ => {} }
        }
        out
    };
    // (a line runs the whole picture: half of it showing is enough, whatever banner, counter or fighter covers the rest)
    let (rows, cols): (Vec<usize>, Vec<usize>) = ((0..h).step_by(5).collect(), (0..w).step_by(5).collect());
    let column = |c: u32| runs(w, &|x| rows.iter().filter(|&&y| is(x, y, c)).count() * 2 >= rows.len());
    let floor = runs(h, &|y| cols.iter().filter(|&&x| is(x, y, FLOOR)).count() * 10 >= cols.len() * 4);
    let (middle, strong) = (column(MIDDLE), column(STRONG));
    let (&[x], &[y]) = (&middle[..], &floor[..]) else { return None };
    let next = strong.iter().map(|s| (s - x).abs()).filter(|d| *d > 4.0).min_by(f64::total_cmp)?;
    Some((x, y, next / 100.0))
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
/// of the camera (all three end where the grid does), and where fighters come in.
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
    let (picture, left, top) = grid();
    let (wide, tall) = (picture.width() as f64, picture.height() as f64);
    add("Grid", "IMAGE", json!({}), Some(json!({ "alpha": 1.0, "imageAsset": guid("grid"), "pivotX": 0, "pivotY": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "x": left, "y": top })), json!({}));
    for (name, kind) in [("Background Behind", "BACKGROUND_BEHIND"), ("Background Structures", "BACKGROUND_STRUCTURES"), ("Background Shadows", "BACKGROUND_SHADOWS"),
        ("Background Effects", "BACKGROUND_EFFECTS"), ("Characters Back", "CHARACTERS_BACK"), ("Characters", "CHARACTERS"), ("Characters Front", "CHARACTERS_FRONT"),
        ("Foreground Structures", "FOREGROUND_STRUCTURES"), ("Foreground Shadows", "FOREGROUND_SHADOWS"), ("Foreground Effects", "FOREGROUND_EFFECTS"),
        ("Foreground Front", "FOREGROUND_FRONT")] {
        add(name, "CONTAINER", json!({ "containerType": format!("{kind}_CONTAINER") }), None, json!({}));
    }
    let area = |x: f64, y: f64, w: f64, h: f64| json!({ "alpha": null, "color": null, "pivotX": w / 2.0, "pivotY": 0, "rotation": 0, "scaleX": w, "scaleY": h, "x": x, "y": y });
    let shown = json!({ "defaultAlpha": 0.5, "defaultColor": "0xd1d1d1" });
    add("Death Box", "COLLISION_BOX", json!({ "collisionBoxType": "DEATH_BOX" }), Some(area(left, top, wide, tall)), shown.clone());
    add("Camera Box", "COLLISION_BOX", json!({ "collisionBoxType": "CAMERA_BOX" }), Some(area(left, top, wide, tall)), shown);
    add("Floor", "LINE_SEGMENT", json!({ "lineSegmentType": "LINE_SEGMENT_STRUCTURE" }), Some(json!({ "alpha": 0.5, "color": "0xeeeeee", "points": [left, 0.0, left + wide, 0.0],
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
        // the camera, the edges of play and the floor all end where the picture does
        let (picture, left, top) = grid();
        let of = |name: &str| {
            let layer = layers.iter().find(|l| l["name"] == name).unwrap();
            let key = entity["keyframes"].as_array().unwrap().iter().find(|k| k["$id"] == layer["keyframes"][0]).unwrap();
            entity["symbols"].as_array().unwrap().iter().find(|s| s["$id"] == key["symbol"]).unwrap()
        };
        for name in ["Death Box", "Camera Box"] {
            let b = of(name);
            assert_eq!([&b["x"], &b["y"], &b["scaleX"], &b["scaleY"]].map(|v| v.as_f64().unwrap()), [left, top, picture.width() as f64, picture.height() as f64], "{name}");
        }
        assert_eq!(of("Floor")["points"], json!([left, 0.0, left + picture.width() as f64, 0.0]));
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

    /// the grid is found in a picture of it at any size and place, with something stood on it, and not in one without it
    #[test]
    fn the_grid_is_found_in_the_games_picture() {
        let (img, left, top) = grid();
        for (unit, mx, fy) in [(2.73, 600.0, 520.0), (1.6, 500.0, 300.0), (4.0, 700.0, 640.0)] {
            let (w, h) = (1280usize, 720usize);
            let mut px = Vec::with_capacity(w * h * 4);
            for y in 0..h { for x in 0..w {
                let (u, v) = (((x as f64 + 0.5 - mx) / unit - left).floor() as u32, ((y as f64 + 0.5 - fy) / unit - top).floor() as u32);
                let fighter = (x as f64 - mx).abs() < 60.0 && (y as f64) < fy && y as f64 > fy - 180.0;
                let banner = y > 20 && y < 160 && (x as f64 - mx).abs() < 300.0;
                px.extend(if fighter || banner { [240, 240, 255, 255] } else { img.get_pixel_checked(u, v).map_or([31, 30, 28, 255], |p| p.0) });
            } }
            let (x, y, u) = grid_seen(w, h, &px).expect("found");
            assert!((x - mx - unit / 2.0).abs() < 1.5 && (y - fy - unit / 2.0).abs() < 1.5 && (u - unit).abs() < 0.03, "{x} {y} {u} for {mx} {fy} {unit}");
        }
        assert_eq!(grid_seen(64, 64, &[90; 64 * 64 * 4]), None);
        assert_eq!(grid_seen(0, 0, &[]), None);
    }

    /// the grid SSF2 draws is the one Fraymakers has as a picture: the same colours, and every loop in it steps on
    #[test]
    fn ssf2_draws_the_same_grid() {
        let script = grid_ssf2();
        for c in [PAPER, LINE, STRONG, FLOOR, MIDDLE] { assert!(script.contains(&c.to_string()), "{c:#x} is not drawn"); }
        assert_eq!(script.matches("while (").count(), script.matches("i = i + 1; }").count() + script.matches("u = u + 20; }").count());
        assert_eq!(script.matches('{').count(), script.matches('}').count());
        assert!(!script.contains('\n') && script.ends_with("; 1"));
        assert!(script.contains("[match.getCamBounds(), match.getDeathBounds()]) { e.x = -1024; e.y = p0.Y + -768; e.width = 2048; e.height = 1024; }"), "{script}");
    }
}

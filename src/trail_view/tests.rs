use super::*;
use super::library::*;
use super::save::*;


#[test]
fn a_gif_comes_in_as_its_frames_each_with_how_long_it_shows() {
    use image::{Delay, Frame, RgbaImage};
    let dir = std::env::temp_dir().join(format!("peptide-gif-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("library")).unwrap();
    std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
    // three frames of 4 by 2: shown 100 ms, 50 ms and 200 ms
    let gif = dir.join("spark.gif");
    {
        let mut enc = image::codecs::gif::GifEncoder::new(std::fs::File::create(&gif).unwrap());
        for (i, ms) in [100u32, 50, 200].iter().enumerate() {
            let img = RgbaImage::from_pixel(4, 2, image::Rgba([i as u8 * 80, 0, 0, 255]));
            enc.encode_frame(Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(*ms, 1))).unwrap();
        }
    }
    let said = library_op(&dir.join("p.fraytools"), &json!({ "op": "import", "into": "library", "files": [gif.display().to_string()] })).unwrap();
    assert!(said.contains('3'), "{said}");
    let rel: Vec<String> = (0..3).map(|i| format!("library/sprites/spark/spark_{i:02}.png")).collect();
    for r in &rel { assert!(dir.join(r).is_file(), "{r}"); }
    let placed: Value = serde_json::from_str(&place_json(&dir.join("p.fraytools"), &rel).unwrap()).unwrap();
    let frames: Vec<u64> = placed.as_array().unwrap().iter().map(|p| p["frames"].as_u64().unwrap()).collect();
    // 100 ms is 6 of the game's frames, 50 is 3, 200 is 12; each has a guid of its own
    assert_eq!(frames, vec![6, 3, 12]);
    let guids: std::collections::HashSet<&str> = placed.as_array().unwrap().iter().map(|p| p["guid"].as_str().unwrap()).collect();
    assert_eq!(guids.len(), 3);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_aseprite_file_comes_in_the_way_a_gif_does() {
    use super::aseprite::tests::{cel, file, layer};
    let dir = std::env::temp_dir().join(format!("peptide-ase-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("library")).unwrap();
    std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
    let bytes = file(1, &[(100, vec![layer(1, 0, 0, 255), cel(0, 0, 0, [255, 0, 0, 255])]), (50, vec![cel(0, 1, 0, [0, 0, 255, 255])])]);
    for name in ["spark.aseprite", "Hop.ASE"] {
        std::fs::write(dir.join(name), &bytes).unwrap();
        library_op(&dir.join("p.fraytools"), &json!({ "op": "import", "into": "library", "files": [dir.join(name).display().to_string()] })).unwrap();
        let stem = name.split('.').next().unwrap();
        let rel: Vec<String> = (0..2).map(|i| format!("library/sprites/{stem}/{stem}_{i:02}.png")).collect();
        let placed: Value = serde_json::from_str(&place_json(&dir.join("p.fraytools"), &rel).unwrap()).unwrap();
        assert_eq!(placed.as_array().unwrap().iter().map(|p| p["frames"].as_u64().unwrap()).collect::<Vec<_>>(), vec![6, 3]);
        let second = image::open(dir.join(&rel[1])).unwrap().to_rgba8();
        assert_eq!((second.dimensions(), second.get_pixel(0, 0).0[3], second.get_pixel(1, 0).0), ((2, 1), 0, [0, 0, 255, 255]));
    }
    std::fs::write(dir.join("bad.aseprite"), b"nope").unwrap();
    assert!(library_op(&dir.join("p.fraytools"), &json!({ "op": "import", "into": "library", "files": [dir.join("bad.aseprite").display().to_string()] })).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn files_brought_into_the_library_go_by_kind_with_ids_of_their_own() {
    let dir = std::env::temp_dir().join(format!("peptide-import-{}", std::process::id()));
    let out = dir.join("outside");
    std::fs::create_dir_all(dir.join("library").join("audio").join("zelda")).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
    // a sound already there, with the id "jump"
    std::fs::write(dir.join("library/audio/zelda/jump.wav"), b"RIFF").unwrap();
    std::fs::write(dir.join("library/audio/zelda/jump.wav.meta"), r#"{"id":"jump","guid":"g1"}"#).unwrap();
    std::fs::write(out.join("jump.wav"), b"RIFF").unwrap();
    std::fs::write(out.join("spark.png"), b"PNG").unwrap();
    let files = json!([out.join("jump.wav").display().to_string(), out.join("spark.png").display().to_string()]);
    library_op(&dir.join("p.fraytools"), &json!({ "op": "import", "into": "library", "files": files })).unwrap();
    let id = |p: &str| -> String { serde_json::from_str::<Value>(&std::fs::read_to_string(dir.join(format!("{p}.meta"))).unwrap()).unwrap()["id"].as_str().unwrap().to_string() };
    // each went to the folder of its kind, and the second jump has an id of its own
    assert_eq!(id("library/audio/jump.wav"), "audio_jump");
    // (a picture is known by its guid, as the editor has it: its id stays blank)
    assert_eq!(id("library/sprites/spark.png"), "");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_put_in_the_library_by_hand_can_be_given_its_meta() {
    let dir = std::env::temp_dir().join(format!("peptide-meta-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("library/audio")).unwrap();
    std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
    std::fs::write(dir.join("library/audio/jump.wav"), b"RIFF").unwrap();
    std::fs::write(dir.join("library/audio/jump.wav.meta"), r#"{"id":"jump","guid":"g1","export":true}"#).unwrap();
    std::fs::write(dir.join("library/audio/hop.wav"), b"RIFF").unwrap();
    let project = dir.join("p.fraytools");
    assert!(crate::project_check::check(&project).iter().any(|p| p.file == "library/audio/hop.wav" && p.fix.is_some()));
    library_op(&project, &json!({ "op": "meta", "path": "library/audio/hop.wav" })).unwrap();
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/audio/hop.wav.meta")).unwrap()).unwrap();
    // shaped like its neighbour's, with an id and a guid of its own
    assert_eq!((meta["id"].as_str(), meta["export"].as_bool()), (Some("hop"), Some(true)));
    assert!(meta["guid"].as_str().is_some_and(|g| g != "g1"));
    assert!(library_op(&project, &json!({ "op": "meta", "path": "library/audio/hop.wav" })).is_err());
    // one whose .meta gives it no id and keeps it out of the package is set right, and keeps its guid
    std::fs::write(dir.join("library/audio/hop.wav.meta"), r#"{"id":"","guid":"g2","export":false,"tags":["mine"]}"#).unwrap();
    let fix = crate::project_check::check(&project).into_iter().find(|p| p.file == "library/audio/hop.wav").unwrap().fix.unwrap();
    library_op(&project, &fix).unwrap();
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/audio/hop.wav.meta")).unwrap()).unwrap();
    assert_eq!(meta, json!({ "id": "hop", "guid": "g2", "export": true, "tags": ["mine"] }));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_first_sound_or_script_of_its_kind_can_be_used_and_what_stays_out_is_said() {
    let (root, project) = scratch_project("first");
    let _ = std::fs::remove_dir_all(root.join("library/audio"));
    let from = root.join("from");
    std::fs::create_dir_all(from.join("frames")).unwrap();
    for f in ["jump.wav", "chime.ogg", "song.flac"] { std::fs::write(from.join(f), b"x").unwrap(); }
    let import = |names: &[&str]| library_op(&project, &json!({ "op": "import", "into": "library", "files": names.iter().map(|n| from.join(n).display().to_string()).collect::<Vec<_>>() }));
    let meta = |rel: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(root.join(format!("{rel}.meta"))).unwrap()).unwrap() };
    // no sound to go by: it still has an id and is exported
    assert_eq!(import(&["jump.wav"]).unwrap(), "brought in 1 file");
    assert_eq!((meta("library/audio/jump.wav")["id"].as_str(), meta("library/audio/jump.wav")["export"].as_bool()), (Some("jump"), Some(true)));
    // sounds are one kind: an .ogg is written as the .wav beside it is
    let mut near = meta("library/audio/jump.wav");
    near["tags"] = json!(["loud"]);
    near["export"] = json!(false);
    std::fs::write(root.join("library/audio/jump.wav.meta"), near.to_string()).unwrap();
    assert_eq!(import(&["chime.ogg", "frames", "song.flac"]).unwrap(), "brought in 1 file; not brought in: frames (a folder), song.flac (not a kind of file a project uses)");
    let chime = meta("library/audio/chime.ogg");
    assert_eq!((chime["id"].as_str(), chime["export"].as_bool(), &chime["tags"]), (Some("chime"), Some(true), &json!(["loud"])));
    assert!(import(&["song.flac"]).unwrap_err().contains("song.flac") && !root.join("library/song.flac").exists());
    // (nor is there a script to go by)
    library_op(&project, &json!({ "op": "new", "path": "library/scripts/Script.hx" })).unwrap();
    assert_eq!((meta("library/scripts/Script.hx")["id"].as_str(), meta("library/scripts/Script.hx")["export"].as_bool()), (Some("Script"), Some(true)));
    std::fs::remove_dir_all(&root).ok();
}

/// a file is used where a frame's code or a script asks for it by its id, and a folder where any file in it is
#[test]
fn what_uses_a_sound_or_a_folder_is_counted() {
    let (root, project) = scratch_project("used");
    let put = |rel: &str, text: &str| { let p = root.join(rel); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, text).unwrap(); };
    for (file, id, guid) in [("audio/hit.wav", "hit", "g-hit"), ("audio/hop.wav", "hop", "g-hop"), ("sprites/spark/a.png", "", "g-a"), ("sprites/spark/b.png", "", "g-b")] {
        put(&format!("library/{file}"), "x");
        put(&format!("library/{file}.meta"), &json!({ "id": id, "guid": guid }).to_string());
    }
    put("library/entities/fx.entity", &json!({ "id": "fx", "guid": "g-fx", "animations": [], "layers": [], "symbols": [{ "$id": "s", "type": "IMAGE", "imageAsset": "g-a" }, { "$id": "t", "type": "IMAGE", "imageAsset": "g-b" }],
        "keyframes": [{ "$id": "k", "code": "AudioClip.play(self.getResource().getContent(\"hit\"));\nself.playSound('hit');" }] }).to_string());
    put("library/scripts/Own.hx", "AudioClip.play(self.getResource().getContent('hit'));");
    let used = |rel: &str| file_references(&project, rel).unwrap();
    assert_eq!((used("library/audio/hit.wav"), used("library/audio/hop.wav")), (3, 0));
    assert_eq!((used("library/sprites/spark/a.png"), used("library/sprites/spark"), used("library/audio")), (1, 2, 3));
    // (what the page reads every script from: the files, and the ones on frames with where they are)
    put("library/entities/fx.entity", &json!({ "id": "fx", "animations": [{ "name": "pop", "layers": ["l", "m"] }], "symbols": [],
        "layers": [{ "$id": "l", "type": "FRAME_SCRIPT", "keyframes": ["j", "k"] }, { "$id": "m", "type": "FRAME_SCRIPT", "language": "as3", "keyframes": ["k"] }],
        "keyframes": [{ "$id": "j", "length": 4, "code": "" }, { "$id": "k", "length": 1, "code": "a();" }] }).to_string());
    let all: Value = serde_json::from_str(&scripts_json(&project).unwrap()).unwrap();
    let scripts = all["scripts"].as_array().unwrap();
    assert!(scripts.iter().any(|s| s["file"] == "library/scripts/Own.hx" && s["at"].is_null()));
    assert_eq!(scripts.iter().filter(|s| s["file"] == "library/entities/fx.entity").collect::<Vec<_>>(), [&json!({ "file": "library/entities/fx.entity", "at": "pop, frame 5", "code": "a();" })]);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_sound_in_the_library_comes_with_its_shape_and_length() {
    // a project holding a half-second 1 kHz tone at 22050 Hz, mono
    let dir = std::env::temp_dir().join(format!("peptide-sound-{}", std::process::id()));
    let audio = dir.join("library").join("audio");
    std::fs::create_dir_all(&audio).unwrap();
    std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
    let rate = 22050u32;
    let samples: Vec<i16> = (0..rate / 2).map(|i| ((i as f32 * 2.0 * std::f32::consts::PI * 1000.0 / rate as f32).sin() * 16000.0) as i16).collect();
    let data = samples.len() * 2;
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF"); w.extend_from_slice(&((36 + data) as u32).to_le_bytes()); w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes()); w.extend_from_slice(&(rate * 2).to_le_bytes()); w.extend_from_slice(&2u16.to_le_bytes()); w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data"); w.extend_from_slice(&(data as u32).to_le_bytes());
    for s in &samples { w.extend_from_slice(&s.to_le_bytes()); }
    std::fs::write(audio.join("tone.wav"), &w).unwrap();
    let out: Value = serde_json::from_str(&file_json(&dir.join("p.fraytools"), "library/audio/tone.wav").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let sound = &out["sound"];
    assert!((sound["seconds"].as_f64().unwrap() - 0.5).abs() < 0.01, "{sound}");
    assert_eq!(sound["rate"], 22050);
    assert_eq!(sound["channels"], 1);
    let peaks = sound["peaks"].as_array().unwrap();
    assert_eq!(peaks.len(), SOUND_PEAKS * 2);
    // a steady tone at about half of full scale: that is its loudest and quietest, and no column is flat
    let v: Vec<f64> = peaks.iter().map(|p| p.as_f64().unwrap()).collect();
    let (lo, hi) = (v.iter().cloned().fold(1.0, f64::min), v.iter().cloned().fold(-1.0, f64::max));
    assert!((hi - 0.488).abs() < 0.02 && (lo + 0.488).abs() < 0.02, "{lo} {hi}");
    assert!(v.chunks(2).all(|p| p[1] - p[0] > 0.1));
    // a WAV plays as it is: no plain copy is made of it
    assert!(out["play"].is_null() && out["url"].as_str().unwrap().starts_with("data:audio/wav"));
}

#[test]
fn a_tween_is_worked_out_as_the_packer_writes_it() {
    let entity = json!({
        "animations": [{ "name": "a", "layers": ["L"] }],
        "layers": [{ "$id": "L", "name": "hitbox0", "type": "COLLISION_BOX", "keyframes": ["k1", "k2"], "pluginMetadata": { "x": { "collisionBoxType": "HIT_BOX" } } }],
        "keyframes": [
            { "$id": "k1", "length": 4, "symbol": "s1", "tweened": true, "tweenType": "LINEAR", "pluginMetadata": { fra_pack::PEPTIDE_META: { "tweenStep": 2 } } },
            { "$id": "k2", "length": 1, "symbol": "s2", "tweened": false, "tweenType": "LINEAR" },
        ],
        "symbols": [{ "$id": "s1", "x": 0.0, "y": 0.0, "scaleX": 10.0, "scaleY": 10.0, "rotation": 0.0 }, { "$id": "s2", "x": 8.0, "y": 0.0, "scaleX": 10.0, "scaleY": 10.0, "rotation": 0.0 }],
    });
    let (data, _) = animation_data(&entity, &entity["animations"][0]).unwrap();
    let x: Vec<f64> = data["raw"]["HIT"].as_array().unwrap().iter().map(|r| r["x"].as_f64().unwrap()).collect();
    assert_eq!(x, vec![0.0, 0.0, 4.0, 4.0, 8.0], "moved on every second frame, then the keyframe it reaches");
    assert!(settable("keyframes", "tweened", &json!(true)) && settable("keyframes", "tweenType", &json!("EASE_OUT_QUINT")) && settable("keyframes", "pluginMetadata", &json!({})));
    assert!(settable("keyframes", "name", &json!("loop")));
    assert!(settable("layers", "pluginMetadata", &json!({ "com.peptide.PeptideMetadata": { "mask": true } })) && !settable("layers", "pluginMetadata", &json!(true)));
    assert!(!settable("keyframes", "tweenType", &json!("BOUNCE")));
    assert!(BODY_FIELDS.iter().all(|f| settable("symbols", f, &json!(12.5))) && !settable("symbols", "head", &json!("tall")));
    assert!(settable("symbols", "points", &json!([-50.0, 0.0, 50, 0])) && settable("symbols", "pluginMetadata", &json!({})));
    assert!(settable("symbols", "head", &json!(86)) && settable("symbols", "hipWidth", &json!(40)) && settable("symbols", "foot", &json!(0)));
    assert!(!settable("symbols", "points", &json!([1, 2, 3])) && !settable("symbols", "points", &json!([1, 2])));
}

#[test]
fn a_new_entity_gets_the_content_and_scripts_of_the_one_it_is_like() {
    let dir = std::env::temp_dir().join(format!("peptide-newentity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library/scripts/Shot")).unwrap();
    std::fs::create_dir_all(dir.join("library/entities")).unwrap();
    for (file, id, text) in [("Stats", "heroShotStats", "{ spriteContent: self.getResource().getContent(\"shotSprite\"), gravity: 1 }"), ("HitboxStats", "heroShotHitboxStats", "{ fly: { hitbox0: { damage: 4 } } }"), ("Script", "heroShotScript", "var a = 1;")] {
        std::fs::write(dir.join(format!("library/scripts/Shot/{file}.hx")), text).unwrap();
        std::fs::write(dir.join(format!("library/scripts/Shot/{file}.hx.meta")), format!(r#"{{"guid":"g-{file}","id":"{id}","language":"hscript"}}"#)).unwrap();
    }
    std::fs::write(dir.join("library/manifest.json"), r#"{"resourceId":"hero","content":[{"id":"heroShot","type":"projectile","name":"Shot","scriptId":"heroShotScript","objectStatsId":"heroShotStats","hitboxStatsId":"heroShotHitboxStats","costumesId":"heroCostumes","aiId":"x"}]}"#).unwrap();
    std::fs::write(dir.join("library/entities/Shot.entity"), r#"{"id":"shotSprite","animations":[{"$id":"a","name":"fly","layers":[]}],"layers":[],"keyframes":[],"symbols":[],"pluginMetadata":{"p":{"objectType":"PROJECTILE"}}}"#).unwrap();
    std::fs::write(dir.join("library/entities/Art.entity"), r#"{"id":"art","animations":[],"layers":[],"keyframes":[],"symbols":[]}"#).unwrap();
    let project = dir.join("hero.fraytools");
    std::fs::write(&project, "{}").unwrap();
    let said = library_op(&project, &json!({ "op": "entity", "path": "library/entities/Bolt.entity", "like": "Shot" })).unwrap();
    assert!(said.contains("3 scripts"), "{said}");
    let made: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/entities/Bolt.entity")).unwrap()).unwrap();
    assert!(made["id"] == "Bolt" && made["animations"] == json!([]) && made["pluginMetadata"]["p"]["objectType"] == "PROJECTILE");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["content"][1], json!({ "id": "Bolt", "type": "projectile", "scriptId": "BoltScript", "objectStatsId": "BoltStats", "hitboxStatsId": "BoltHitboxStats", "costumesId": "heroCostumes" }));
    assert_eq!(std::fs::read_to_string(dir.join("library/scripts/Bolt/Stats.hx")).unwrap(), "{ spriteContent: self.getResource().getContent(\"Bolt\"), gravity: 1 }");
    assert_eq!((std::fs::read_to_string(dir.join("library/scripts/Bolt/HitboxStats.hx")).unwrap().as_str(), std::fs::read_to_string(dir.join("library/scripts/Bolt/Script.hx")).unwrap().as_str()), ("{\n}\n", ""));
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/scripts/Bolt/Stats.hx.meta")).unwrap()).unwrap();
    assert!(meta["id"] == "BoltStats" && meta["guid"] != "g-Stats" && meta["language"] == "hscript");
    // the reader now knows whose hit boxes the new stats are
    let data: Value = serde_json::from_str(&view(&project, false, &[]).unwrap()).unwrap();
    assert_eq!(data["hitboxStats"]["Bolt"], "library/scripts/Bolt/HitboxStats.hx");
    // one like art that belongs to no content is only the entity
    let plain = library_op(&project, &json!({ "op": "entity", "path": "library/entities/Glow.entity", "like": "Art" })).unwrap();
    assert!(!plain.contains("script") && !dir.join("library/scripts/Glow").exists());
    // and one made in a project kept in SSF2's code brings no content or scripts, which its package has no place for
    std::fs::write(&project, json!({ "pluginMetadata": { crate::native_project::NOTES: { "native": "ssf2" } } }).to_string()).unwrap();
    let ssf2 = library_op(&project, &json!({ "op": "entity", "path": "library/entities/Spark.entity", "like": "Shot" })).unwrap();
    assert!(!ssf2.contains("script") && !dir.join("library/scripts/Spark").exists(), "{ssf2}");
    std::fs::write(&project, "{}").unwrap();
    // and an animation renamed takes its stats with it
    library_op(&project, &json!({ "op": "animation", "entity": "Shot", "do": "rename", "name": "fly", "to": "soar" })).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("library/scripts/Shot/HitboxStats.hx")).unwrap(), "{ soar: { hitbox0: { damage: 4 } } }");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_is_kept_by_an_animations_name_follows_it() {
    let stats = "// stats\n{\n\t// a jab {\n\tjab1: {\n\t\thitbox0: { damage: 2, limb: \"a,b}\" }\n\t},\n\tjab2: { hitbox0: { damage: 3 } },\n\t\"dash\": { }\n}\n";
    assert_eq!(keyed_field(stats, "rename", "jab1", "poke").unwrap(), stats.replace("jab1:", "poke:"));
    assert_eq!(keyed_field(stats, "rename", "dash", "run").unwrap(), stats.replace("\"dash\"", "\"run\""));
    assert!(keyed_field(stats, "rename", "hitbox0", "x").is_none() && keyed_field(stats, "rename", "damage", "x").is_none());
    let copied = keyed_field(stats, "duplicate", "jab2", "jab3").unwrap();
    assert!(copied.contains("\tjab2: { hitbox0: { damage: 3 } },\n\tjab3: { hitbox0: { damage: 3 } },\n\t\"dash\""));
    let last = keyed_field(stats, "duplicate", "dash", "roll").unwrap();
    assert!(last.contains("\t\"dash\": { },\n\t\"roll\": { }\n}"));
    // a comment after the last one is not its own: a copy leaves it, and so does a delete
    let noted = "{\n\tjab: { a: 1 } // last\n\t/* unused: { a: 2 } */\n}\n";
    assert_eq!(keyed_field(noted, "duplicate", "jab", "poke").unwrap(), "{\n\tjab: { a: 1 },\n\tpoke: { a: 1 } // last\n\t/* unused: { a: 2 } */\n}\n");
    assert!(keyed_field(noted, "delete", "jab", "").unwrap().contains("unused: { a: 2 }"));
    assert_eq!(field_added("{ fly: { a: 1 } }", "jab", ": { a: 3 }").unwrap().replace(char::is_whitespace, ""), "{fly:{a:1},jab:{a:3}}");
    assert_eq!(field_added("// none yet\n{\n\t// here\n}\n", "up tilt", ": { a: 3 }").unwrap(), "// none yet\n{\n\t\"up tilt\": { a: 3 }\n\t// here\n}\n");
    assert!(field_added("var light = { a: 1 };\n{\n}\n", "jab", ": { a: 3 }").is_none() && field_added("// nothing", "jab", ": {}").is_none());
    assert_eq!(keyed_field(stats, "delete", "jab2", "").unwrap(), stats.replace("\n\tjab2: { hitbox0: { damage: 3 } },", ""));
    assert_eq!(keyed_field(stats, "delete", "dash", "").unwrap(), stats.replace(",\n\t\"dash\": { }", ""));
    let list = "exports.trails = [ { move: \"jab1\", mode: A }, { move:'jab1' }, { move: \"jab12\" }, { remove: \"jab1\" } ];";
    assert_eq!(trail_moves_renamed(list, "jab1", "poke"), "exports.trails = [ { move: \"poke\", mode: A }, { move:'poke' }, { move: \"jab12\" }, { remove: \"jab1\" } ];");
}

/// a fighter and a projectile, each with stats scripts, and an effect that has none
fn two_with_stats(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("peptide-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library/entities")).unwrap();
    std::fs::create_dir_all(dir.join("library/scripts")).unwrap();
    let write = |rel: &str, text: &str| std::fs::write(dir.join("library").join(rel), text).unwrap();
    let mut content = Vec::new();
    for (id, hit, anim) in [("hero", "{\n\tjab: {\n\t\thitbox0: { damage: 4 } // a poke\n\t},\n\t\"up tilt\": { hitbox0: { damage: 6 } }\n}\n", "{\n\tjab: { endType: 1 },\n\tidle: { endType: 2 }\n}\n"), ("shot", "{\n}\n", "{\n\tidle: { endType: 3 } // last\n}\n")] {
        for (role, text) in [("Stats", format!("{{ spriteContent: self.getResource().getContent(\"{id}\") }}")), ("HitboxStats", hit.to_string()), ("AnimationStats", anim.to_string())] {
            write(&format!("scripts/{id}{role}.hx"), &text);
            write(&format!("scripts/{id}{role}.hx.meta"), &format!(r#"{{"guid":"{id}{role}","id":"{id}{role}","language":"hscript"}}"#));
        }
        content.push(json!({ "id": id, "type": "projectile", "objectStatsId": format!("{id}Stats"), "hitboxStatsId": format!("{id}HitboxStats"), "animationStatsId": format!("{id}AnimationStats") }));
    }
    write("manifest.json", &json!({ "resourceId": "hero", "content": content }).to_string());
    let image = |id: &str, keys: &[&str]| json!({ "$id": id, "keyframes": keys, "name": "Image", "type": "IMAGE" });
    let key = |id: &str, symbol: &str| json!({ "$id": id, "length": 2, "symbol": symbol, "type": "IMAGE" });
    let anim = |id: &str, name: &str, layers: &[&str]| json!({ "$id": id, "name": name, "layers": layers, "pluginMetadata": {} });
    let palette = json!({ "paletteCollection": "colors", "paletteMap": "base" });
    let hero = json!({ "id": "hero", "guid": "hero-guid", "export": true, "paletteMap": palette, "tags": [], "pluginMetadata": { "p": { "objectType": "CHARACTER" } },
        "animations": [anim("a1", "idle", &["l1"]), anim("a2", "jab", &["l2", "l3"]), anim("a3", "up tilt", &["l4"])],
        "layers": [image("l1", &["k1"]), image("l2", &["k2", "k3"]), json!({ "$id": "l3", "keyframes": ["k4"], "name": "Scripts", "type": "FRAME_SCRIPT" }), image("l4", &["k5"])],
        "keyframes": [key("k1", "s1"), key("k2", "s2"), key("k3", "s2"), json!({ "$id": "k4", "length": 4, "code": "self.pause();", "type": "FRAME_SCRIPT" }), key("k5", "s1")],
        "symbols": [{ "$id": "s1", "imageAsset": "pic1", "x": 1 }, { "$id": "s2", "imageAsset": "pic2", "x": 2 }] });
    let shot = json!({ "id": "shot", "guid": "shot-guid", "export": true, "paletteMap": palette, "tags": [], "pluginMetadata": { "p": { "objectType": "PROJECTILE" } },
        "animations": [anim("b1", "idle", &[])], "layers": [], "keyframes": [], "symbols": [] });
    let art = json!({ "id": "art", "guid": "art-guid", "export": true, "paletteMap": { "paletteCollection": null, "paletteMap": null }, "tags": [], "pluginMetadata": { "p": { "objectType": "VFX" } }, "animations": [], "layers": [], "keyframes": [], "symbols": [] });
    for (file, e) in [("Hero", hero), ("Shot", shot), ("Art", art)] { write(&format!("entities/{file}.entity"), &serde_json::to_string_pretty(&e).unwrap()); }
    let project = dir.join("hero.fraytools");
    std::fs::write(&project, "{}").unwrap();
    (dir, project)
}

/// what an animation shows, with no ids: each layer's name and kind, and its keyframes with the symbol each shows
fn shown_by(entity: &Value, name: &str) -> Value {
    let one = |list: &str, id: &Value| entity[list].as_array().unwrap().iter().find(|x| x["$id"] == *id).cloned().unwrap_or(Value::Null);
    let anim = entity["animations"].as_array().unwrap().iter().find(|a| a["name"] == name).unwrap_or_else(|| panic!("no {name}"));
    anim["layers"].as_array().unwrap().iter().map(|l| {
        let l = one("layers", l);
        assert!(l.is_object(), "{name} names a layer the entity has");
        json!([l["name"], l["type"], l["keyframes"].as_array().unwrap().iter().map(|k| {
            let k = one("keyframes", k);
            let mut s = if k["symbol"].is_string() { one("symbols", &k["symbol"]) } else { Value::Null };
            if let Some(o) = s.as_object_mut() { o.remove("$id"); }
            json!([k["length"], k["code"], s])
        }).collect::<Vec<_>>()])
    }).collect()
}

#[test]
fn animations_go_from_one_entity_to_another() {
    let (dir, project) = two_with_stats("across");
    let entity = |file: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(dir.join(format!("library/entities/{file}.entity"))).unwrap()).unwrap() };
    let script = |file: &str| std::fs::read_to_string(dir.join(format!("library/scripts/{file}.hx"))).unwrap();
    let files = || { let mut all = Vec::new(); every_file(&dir.join("library"), &mut all); all.into_iter().map(|p| (p.clone(), std::fs::read(p).unwrap())).collect::<BTreeMap<_, _>>() };
    let names = |e: &Value| e["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let count = |e: &Value| ["layers", "keyframes", "symbols"].map(|l| e[l].as_array().unwrap().len());
    let (hero, before) = (entity("Hero"), files());

    // copied: the first entity is not touched, and one whose name is taken gets another
    let said = library_op(&project, &json!({ "op": "animations", "entity": "Hero", "names": ["idle", "jab"], "into": "Shot" })).unwrap();
    assert!(said.contains("copied 2 animations to Shot") && said.contains("idle as idle_copy") && !said.contains("palette") && !said.contains("stayed"), "{said}");
    let shot = entity("Shot");
    assert_eq!((entity("Hero"), names(&shot)), (hero.clone(), vec!["idle".to_string(), "idle_copy".into(), "jab".into()]));
    assert_eq!((shown_by(&shot, "idle_copy"), shown_by(&shot, "jab")), (shown_by(&hero, "idle"), shown_by(&hero, "jab")));
    // (two frames of the jab show one symbol, and so do its copy's)
    assert_eq!(count(&shot), [3, 4, 2]);
    let theirs = serde_json::to_string(&hero).unwrap();
    for list in ["animations", "layers", "keyframes", "symbols"] { for x in shot[list].as_array().unwrap() { assert!(!theirs.contains(&format!("{}", x["$id"])), "an id of the first entity's in the second: {x}"); } }
    // its stats came too, under the names the copies have there
    assert_eq!(script("shotHitboxStats"), "{\n\tjab: {\n\t\thitbox0: { damage: 4 } // a poke\n\t}\n}\n");
    assert_eq!(script("shotAnimationStats"), "{\n\tidle: { endType: 3 },\n\tidle_copy: { endType: 2 },\n\tjab: { endType: 1 } // last\n}\n");
    assert_eq!(script("heroHitboxStats").as_bytes(), before[&dir.join("library/scripts/heroHitboxStats.hx")]);

    // one undo takes all of it back
    let trash = super::staged::trash_list(&dir);
    library_op(&project, &json!({ "op": "undo", "stamp": trash[0]["stamp"] })).unwrap();
    assert_eq!(files(), before);

    // moved: gone from the first with what only it used, and its stats with it (the picture idle shares stays)
    let said = library_op(&project, &json!({ "op": "animations", "entity": "Hero", "names": ["jab", "up tilt"], "into": "Shot", "move": true })).unwrap();
    assert!(said.contains("moved 2 animations to Shot"), "{said}");
    let (left, shot) = (entity("Hero"), entity("Shot"));
    assert_eq!((names(&left), count(&left), shown_by(&left, "idle")), (vec!["idle".to_string()], [1, 1, 1], shown_by(&hero, "idle")));
    assert_eq!((shown_by(&shot, "jab"), shown_by(&shot, "up tilt")), (shown_by(&hero, "jab"), shown_by(&hero, "up tilt")));
    assert_eq!((script("heroHitboxStats").replace(char::is_whitespace, ""), script("heroAnimationStats")), ("{}".to_string(), "{\n\tidle: { endType: 2 }\n}\n".to_string()));
    assert_eq!(script("shotHitboxStats"), "{\n\tjab: {\n\t\thitbox0: { damage: 4 } // a poke\n\t},\n\t\"up tilt\": { hitbox0: { damage: 6 } }\n}\n");
    library_op(&project, &json!({ "op": "undo", "stamp": super::staged::trash_list(&dir)[0]["stamp"] })).unwrap();
    assert_eq!(files(), before);

    // to a new entity: art alone, in the first one's colors. it has no stats, so the ones there are stay where they are
    let said = library_op(&project, &json!({ "op": "animations", "entity": "Hero", "names": ["jab"], "make": "library/entities/fx/Slash.entity", "move": true })).unwrap();
    assert!(said.contains("moved jab to Slash") && said.contains("hitbox stats and animation stats stayed with Hero"), "{said}");
    let made = entity("fx/Slash");
    assert!(made["id"] == "Slash" && made["guid"] != hero["guid"] && made["paletteMap"] == hero["paletteMap"] && made["pluginMetadata"]["p"]["objectType"] == "VFX", "{made}");
    assert_eq!((names(&made), shown_by(&made, "jab"), names(&entity("Hero"))), (vec!["jab".to_string()], shown_by(&hero, "jab"), vec!["idle".to_string(), "up tilt".into()]));
    assert_eq!((script("heroHitboxStats").as_bytes(), std::fs::read(dir.join("library/manifest.json")).unwrap()), (&before[&dir.join("library/scripts/heroHitboxStats.hx")][..], before[&dir.join("library/manifest.json")].clone()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn animations_pasted_where_they_are_or_cannot_go() {
    let (dir, project) = two_with_stats("across-refused");
    let op = |more: Value| { let mut o = json!({ "op": "animations", "entity": "Hero", "names": ["jab"] }); for (k, v) in more.as_object().unwrap() { o[k] = v.clone(); } library_op(&project, &o) };
    // into its own entity a copy is one more, under a name of its own, stats and all; there is nowhere to move it
    op(json!({ "into": "Hero" })).unwrap();
    op(json!({ "into": "Hero" })).unwrap();
    let hero: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/entities/Hero.entity")).unwrap()).unwrap();
    assert_eq!(hero["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect::<Vec<_>>(), ["idle", "jab", "up tilt", "jab_copy", "jab_copy2"]);
    assert_eq!((shown_by(&hero, "jab_copy2"), std::fs::read_to_string(dir.join("library/scripts/heroHitboxStats.hx")).unwrap().matches("damage: 4").count()), (shown_by(&hero, "jab"), 3));
    // another palette is said
    assert!(op(json!({ "into": "Art" })).unwrap().contains("Art uses another palette"));
    let was = std::fs::read(dir.join("library/entities/Hero.entity")).unwrap();
    for (more, why) in [(json!({ "into": "Hero", "move": true }), "already"), (json!({ "into": "Nobody" }), "no entity"), (json!({ "into": "Shot", "names": ["jab", "nope"], "move": true }), "nope"), (json!({ "into": "Shot", "names": [] }), "picked"),
        (json!({ "make": "library/entities/Shot.entity" }), "already there"), (json!({ "make": "library/entities/Shot.hx" }), ".entity"), (json!({ "make": "../Out.entity" }), "")] {
        let said = op(more.clone()).unwrap_err();
        assert!(said.contains(why), "{more}: {said}");
    }
    assert_eq!(std::fs::read(dir.join("library/entities/Hero.entity")).unwrap(), was);
    // a script two entities read keeps what a move would take from it
    let manifest = std::fs::read_to_string(dir.join("library/manifest.json")).unwrap();
    std::fs::write(dir.join("library/manifest.json"), manifest.replace("shotHitboxStats", "heroHitboxStats")).unwrap();
    let hits = std::fs::read(dir.join("library/scripts/heroHitboxStats.hx")).unwrap();
    op(json!({ "into": "Shot", "move": true })).unwrap();
    assert_eq!(std::fs::read(dir.join("library/scripts/heroHitboxStats.hx")).unwrap(), hits);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stats_already_under_a_name_are_kept() {
    let (dir, project) = two_with_stats("kept-stats");
    let script = |file: &str| std::fs::read_to_string(dir.join(format!("library/scripts/{file}.hx"))).unwrap();
    let put = |file: &str, text: &str| std::fs::write(dir.join(format!("library/scripts/{file}.hx")), text).unwrap();
    let op = |entity: &str, what: &str, name: &str, to: &str| library_op(&project, &json!({ "op": "animation", "entity": entity, "do": what, "name": name, "to": to })).unwrap();
    // an entry of the new name stays as it is, and so does the one it would have come from
    let hits = "{\n\tjab: { hitbox0: { damage: 4 } },\n\tpoke: { hitbox0: { damage: 9 } }\n}\n";
    put("heroHitboxStats", hits);
    for what in ["duplicate", "rename"] {
        let said = op("Hero", what, "jab", "poke");
        assert!(said.contains("heroHitboxStats.hx already has poke, which was kept"), "{said}");
        assert_eq!(script("heroHitboxStats"), hits);
        library_op(&project, &json!({ "op": "undo", "stamp": super::staged::trash_list(&dir)[0]["stamp"] })).unwrap();
    }
    put("shotHitboxStats", "{\n\tjab: { hitbox0: { damage: 1 } }\n}\n");
    let said = library_op(&project, &json!({ "op": "animations", "entity": "Hero", "names": ["jab"], "into": "Shot" })).unwrap();
    assert!(said.contains("Shot kept its own stats for jab") && !said.contains("stayed with"), "{said}");
    assert_eq!(script("shotHitboxStats"), "{\n\tjab: { hitbox0: { damage: 1 } }\n}\n");
    // a name that is no plain word is quoted, in an entry that was not
    op("Hero", "duplicate", "idle", "idle two");
    assert!(script("heroAnimationStats").contains("\"idle two\": { endType: 2 }"), "{}", script("heroAnimationStats"));
    // a new animation has an entry in the animation stats, and none in the hit boxes'
    op("Hero", "new", "pose", "");
    assert!(script("heroAnimationStats").contains("pose: {}") && !script("heroHitboxStats").contains("pose"));
    // in a script another entity reads, a renamed one's entry is kept for that one, and a deleted one's stays
    let manifest = std::fs::read_to_string(dir.join("library/manifest.json")).unwrap();
    std::fs::write(dir.join("library/manifest.json"), manifest.replace("shotAnimationStats", "heroAnimationStats")).unwrap();
    op("Hero", "rename", "idle", "rest");
    op("Hero", "delete", "pose", "");
    assert!(["idle: {", "rest: {", "pose: {"].iter().all(|k| script("heroAnimationStats").contains(k)), "{}", script("heroAnimationStats"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn animations_are_made_copied_renamed_and_deleted() {
    let mut e = json!({ "animations": [{ "$id": "a", "name": "idle", "layers": ["l"], "pluginMetadata": {} }], "layers": [{ "$id": "l", "keyframes": ["k"], "name": "Image", "type": "IMAGE" }],
        "keyframes": [{ "$id": "k", "length": 4, "symbol": "s" }], "symbols": [{ "$id": "s", "x": 3 }] });
    animation_op(&mut e, &json!({ "do": "duplicate", "name": "idle", "to": "walk" }), None).unwrap();
    assert_eq!((e["animations"].as_array().unwrap().len(), e["layers"].as_array().unwrap().len(), e["keyframes"].as_array().unwrap().len(), e["symbols"].as_array().unwrap().len()), (2, 2, 2, 2));
    let copy = &e["animations"][1];
    assert!(copy["name"] == "walk" && copy["$id"] != "a" && copy["layers"][0] != "l");
    // the copy names layers, keyframes and symbols of its own
    let layer = e["layers"].as_array().unwrap().iter().find(|l| l["$id"] == copy["layers"][0]).unwrap();
    let key = e["keyframes"].as_array().unwrap().iter().find(|k| k["$id"] == layer["keyframes"][0]).unwrap();
    assert!(key["$id"] != "k" && key["symbol"] != "s" && key["length"] == 4);
    assert_eq!(e["symbols"].as_array().unwrap().iter().find(|s| s["$id"] == key["symbol"]).unwrap()["x"], 3);
    // (and what its layers say of each other is said of the copies)
    let mut masked = json!({ "animations": [{ "$id": "a", "name": "idle", "layers": ["l", "m"] }], "keyframes": [], "symbols": [],
        "layers": [{ "$id": "l", "keyframes": [], "pluginMetadata": { "p": { "maskedBy": "m", "shadowLayerIds": ["m", "elsewhere"] } } }, { "$id": "m", "keyframes": [] }] });
    animation_op(&mut masked, &json!({ "do": "duplicate", "name": "idle", "to": "walk" }), None).unwrap();
    let ids = masked["animations"][1]["layers"].clone();
    let copy = masked["layers"].as_array().unwrap().iter().find(|l| l["$id"] == ids[0]).unwrap();
    assert_eq!(copy["pluginMetadata"]["p"], json!({ "maskedBy": ids[1], "shadowLayerIds": [ids[1], "elsewhere"] }));
    assert!(masked["layers"].as_array().unwrap().iter().any(|l| l["$id"] == ids[1]) && masked["layers"][0]["pluginMetadata"]["p"]["maskedBy"] == "m");
    assert!(animation_op(&mut e, &json!({ "do": "rename", "name": "walk", "to": "idle" }), None).is_err());
    animation_op(&mut e, &json!({ "do": "rename", "name": "walk", "to": "run" }), None).unwrap();
    animation_op(&mut e, &json!({ "do": "new", "name": "jump" }), None).unwrap();
    assert!(e["animations"][2]["name"] == "jump" && e["animations"][2]["layers"] == json!([]));
    animation_op(&mut e, &json!({ "do": "delete", "name": "run" }), None).unwrap();
    // the first one's own layer, keyframe and symbol are all that is left
    assert_eq!((e["layers"].clone(), e["keyframes"][0]["$id"].clone(), e["symbols"][0]["$id"].clone(), e["symbols"].as_array().unwrap().len()), (json!([{ "$id": "l", "keyframes": ["k"], "name": "Image", "type": "IMAGE" }]), json!("k"), json!("s"), 1));
    assert!(animation_op(&mut e, &json!({ "do": "delete", "name": "run" }), None).is_err());
}

#[test]
fn a_project_that_lists_no_trails_still_opens() {
    let dir = std::env::temp_dir().join(format!("peptide-notrails-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
    std::fs::create_dir_all(dir.join("library/entities")).unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Script.hx"), "var a = 1;").unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Script.hx.meta"), r#"{"guid":"g-script","id":"heroScript"}"#).unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Stats.hx"), "{ spriteContent: self.getResource().getContent(\"heroSprite\") }").unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Stats.hx.meta"), r#"{"guid":"g-stats","id":"heroStats"}"#).unwrap();
    std::fs::write(dir.join("library/scripts/Hero/HitboxStats.hx"), "{}").unwrap();
    std::fs::write(dir.join("library/scripts/Hero/HitboxStats.hx.meta"), r#"{"guid":"g-hit","id":"heroHitboxStats"}"#).unwrap();
    std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","type":"character","scriptId":"heroScript","objectStatsId":"heroStats","hitboxStatsId":"heroHitboxStats"}]}"#).unwrap();
    std::fs::write(dir.join("library/entities/Hero.entity"), r#"{"id":"heroSprite","animations":[{"$id":"a","name":"idle","layers":[]}],"layers":[],"keyframes":[],"symbols":[],"paletteMap":{}}"#).unwrap();
    let project = dir.join("hero.fraytools");
    std::fs::write(&project, "{}").unwrap();
    let data: Value = serde_json::from_str(&view(&project, false, &["idle".to_string()]).unwrap()).unwrap();
    assert!(data["script"].is_null() && data["entries"].as_array().unwrap().is_empty() && data["problems"].as_array().unwrap().is_empty());
    assert_eq!(data["entities"][0]["animations"], json!(["idle"]));
    assert!(data["moves"]["idle"].is_object());
    // the hit boxes' stats are found by the entity the content's stats name as their sprite
    assert_eq!(data["hitboxStats"]["heroSprite"], "library/scripts/Hero/HitboxStats.hx");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fraymakers_project_is_refused_what_its_files_cannot_carry() {
    let dir = std::env::temp_dir().join(format!("peptide-nest-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("library")).unwrap();
    let project = dir.join("p.fraytools");
    std::fs::write(&project, "{}").unwrap();
    for op in [json!({ "op": "clip", "from": "library/sprites/clips/a", "sub": [[1, 2]], "label": "b" }),
               json!({ "op": "clip", "folder": "library/sprites/clips/a", "play": { "key": "1:2", "mode": "loop" } })] {
        let said = library_op(&project, &op).unwrap_err();
        assert!(said.contains("nestedClips") || said.contains("not a clip"), "{said}");
    }
    let said = library_op(&project, &json!({ "op": "clip", "from": "library/sprites/clips/a", "sub": [[1, 2]] })).unwrap_err();
    assert!(said.contains("can't have nestedClips"), "{said}");
    assert!(clip_nested(&project, "library/sprites/clips/a", &[]).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_script_written_as_actionscript_is_a_script_of_the_project_like_any_other() {
    let dir = std::env::temp_dir().join(format!("peptide-ssf2native-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
    std::fs::create_dir_all(dir.join("library/entities")).unwrap();
    std::fs::write(dir.join("peptide.json"), r#"{"native":"ssf2"}"#).unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Script.as"), "package { public class Hero {} }").unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Script.as.meta"), r#"{"guid":"g-src","id":"heroScript"}"#).unwrap();
    std::fs::write(dir.join("library/scripts/Hero/HitboxStats.as"), "{ idle: { hitbox0: { damage: 3 } } }").unwrap();
    std::fs::write(dir.join("library/scripts/Hero/HitboxStats.as.meta"), r#"{"guid":"g-hit","id":"heroHitboxStats","language":"as3"}"#).unwrap();
    std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","type":"character","scriptId":"heroScript","hitboxStatsId":"heroHitboxStats"}]}"#).unwrap();
    std::fs::write(dir.join("library/entities/Hero.entity"), r#"{"id":"hero","animations":[{"$id":"a","name":"idle","layers":[]}],"layers":[],"keyframes":[],"symbols":[],"paletteMap":{}}"#).unwrap();
    let project = dir.join("hero.fraytools");
    std::fs::write(&project, "{}").unwrap();
    // (whichever game the project is kept for: a script is told by its file, not by the project)
    for native in [true, false] {
        // (opening the project took its notes into the project file)
        if !native {
            assert!(!dir.join("peptide.json").exists());
            assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(&project).unwrap()).unwrap()["pluginMetadata"][crate::native_project::NOTES]["native"], "ssf2");
            std::fs::write(&project, "{}").unwrap();
        }
        let data: Value = serde_json::from_str(&view(&project, false, &["idle".to_string()]).unwrap()).unwrap();
        assert_eq!(data["native"], if native { "ssf2" } else { "fraymakers" });
        assert_eq!(data["hitboxStats"]["hero"], "library/scripts/Hero/HitboxStats.as");
        assert_eq!(data["contentScripts"]["hero"], "library/scripts/Hero/Script.as");
        assert_eq!(data["scriptRoles"]["library/scripts/Hero/HitboxStats.as"]["role"], "hitboxStats");
        // (its language is its `.meta`'s, else the one its name ends in)
        let files = data["files"].as_array().unwrap();
        for path in ["library/scripts/Hero/Script.as", "library/scripts/Hero/HitboxStats.as"] {
            let f = files.iter().find(|f| f["path"] == path).unwrap();
            assert_eq!((f["kind"].as_str(), f["language"].as_str()), (Some("script"), Some("as3")), "{path}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_librarys_files_are_made_renamed_brought_in_and_trashed() {
    let dir = std::env::temp_dir().join(format!("peptide-libop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library/scripts/Hero")).unwrap();
    std::fs::create_dir_all(dir.join("library/sprites")).unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Script.hx"), "var a = 1;").unwrap();
    std::fs::write(dir.join("library/scripts/Hero/Script.hx.meta"), r#"{"export":true,"guid":"g-script","id":"heroScript","language":"hscript","pluginMetadata":{"com.peptide.Peptide":{"class":"HeroExt"},"p":{"objectType":"CHARACTER","version":"0.3.0"}},"plugins":["p"],"tags":[],"version":1}"#).unwrap();
    std::fs::write(dir.join("library/manifest.json"), r#"{"content":[{"id":"hero","scriptId":"heroScript"}]}"#).unwrap();
    let project = dir.join("hero.fraytools");
    std::fs::write(&project, "{}").unwrap();
    // a new script is written as the one beside it is, with a guid and an id of its own and no kind yet
    library_op(&project, &json!({ "op": "new", "path": "library/scripts/Hero/Helper.hx" })).unwrap();
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/scripts/Hero/Helper.hx.meta")).unwrap()).unwrap();
    assert_eq!((meta["id"].as_str(), meta["language"].as_str()), (Some("Helper"), Some("hscript")));
    assert!(meta["guid"].as_str().unwrap() != "g-script" && meta["guid"].as_str().unwrap().len() == 36);
    assert!(meta["pluginMetadata"].get(crate::native_project::NOTES).is_none(), "which class a script holds is that script's alone: {meta}");
    assert!(meta["pluginMetadata"]["p"].get("objectType").is_none() && meta["pluginMetadata"]["p"]["version"] == "0.3.0");
    // (one named as ActionScript is a script too, and its bookkeeping says the language)
    library_op(&project, &json!({ "op": "new", "path": "library/scripts/Hero/Own.as" })).unwrap();
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/scripts/Hero/Own.as.meta")).unwrap()).unwrap();
    assert_eq!((meta["id"].as_str(), meta["language"].as_str()), (Some("Own"), Some("as3")));
    library_op(&project, &json!({ "op": "delete", "path": "library/scripts/Hero/Own.as" })).unwrap();
    assert!(library_op(&project, &json!({ "op": "new", "path": "library/scripts/Hero/Helper.hx" })).is_err());
    assert!(library_op(&project, &json!({ "op": "new", "path": "library/../outside.hx" })).is_err());
    // a rename takes the bookkeeping along; the manifest names the script by id, so nothing else changes
    library_op(&project, &json!({ "op": "rename", "from": "library/scripts/Hero/Script.hx", "to": "library/scripts/Hero/Main.hx" })).unwrap();
    assert!(dir.join("library/scripts/Hero/Main.hx.meta").exists() && !dir.join("library/scripts/Hero/Script.hx").exists());
    assert_eq!(file_references(&project, "library/scripts/Hero/Main.hx").unwrap(), 1);
    // a file from outside comes in with bookkeeping made for it
    let outside = dir.join("pic.png");
    std::fs::write(&outside, [0u8; 4]).unwrap();
    library_op(&project, &json!({ "op": "import", "into": "library/sprites", "files": [outside.display().to_string()] })).unwrap();
    assert!(dir.join("library/sprites/pic.png").exists() && dir.join("library/sprites/pic.png.meta").exists());
    // a delete moves it out of the library, where it can be had back
    library_op(&project, &json!({ "op": "delete", "path": "library/scripts/Hero/Helper.hx" })).unwrap();
    assert!(!dir.join("library/scripts/Hero/Helper.hx").exists() && !dir.join("library/scripts/Hero/Helper.hx.meta").exists());
    let mut trashed = Vec::new();
    every_file(&dir.join(".peptide-trash"), &mut trashed);
    assert_eq!(trashed.iter().filter(|p| p.to_string_lossy().contains("Helper.hx") && !p.to_string_lossy().contains("/before/")).count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_animations_shape_is_written_into_the_entity() {
    let entity = json!({
        "animations": [{ "$id": "a1", "layers": ["l1", "l2"], "name": "jab", "pluginMetadata": {} }],
        "keyframes": [
            { "$id": "k1", "length": 4, "pluginMetadata": {}, "symbol": "s1", "tweenType": "LINEAR", "tweened": false, "type": "COLLISION_BOX" },
            { "$id": "k2", "length": 4, "pluginMetadata": {}, "symbol": null, "tweenType": "LINEAR", "tweened": false, "type": "IMAGE" }
        ],
        "layers": [
            { "$id": "l1", "defaultColor": "0xff0000", "hidden": false, "keyframes": ["k1"], "locked": false, "name": "hitbox0",
              "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "collisionBoxType": "HIT_BOX", "index": 0 } }, "type": "COLLISION_BOX" },
            { "$id": "l2", "hidden": false, "keyframes": ["k2"], "locked": false, "name": "Image 0", "pluginMetadata": {}, "type": "IMAGE" }
        ],
        "symbols": [{ "$id": "s1", "alpha": 0.5, "color": "0xff0000", "pluginMetadata": {}, "scaleX": 10.5, "scaleY": 20.0, "type": "COLLISION_BOX", "x": 1.25, "y": -3.0 }],
        "version": 14
    });
    let mut text = serde_json::to_string_pretty(&entity).unwrap();
    let before = text.clone();
    // the hitbox's keyframe is split in two (the second half a box of its own), a second hitbox layer is added, the picture layer goes
    let shape = json!({ "animation": "jab", "layers": [
        { "id": "l1", "name": "hitbox0", "type": "COLLISION_BOX", "kind": "HIT_BOX", "hidden": false, "locked": false, "keyframes": [
            { "id": "k1", "length": 1, "symbol": { "$id": "s1" } },
            { "id": "k3", "length": 3, "tweened": false, "symbol": { "$id": "s2", "alpha": 0.5, "color": "0xff0000", "pluginMetadata": {}, "scaleX": 4.0, "scaleY": 4.0, "type": "COLLISION_BOX", "x": 9.0, "y": 9.0 } }] },
        { "id": "l3", "name": "hitbox1", "type": "COLLISION_BOX", "kind": "HIT_BOX", "hidden": false, "locked": false, "keyframes": [{ "id": "k4", "length": 4, "symbol": null }] }
    ] });
    sync_shape(&mut text, &shape).unwrap();
    let after: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(after["animations"][0]["layers"], json!(["l1", "l3"]));
    let by = |list: &str, id: &str| after[list].as_array().unwrap().iter().find(|v| v["$id"] == id).cloned();
    assert!(by("layers", "l2").is_none() && by("keyframes", "k2").is_none());
    assert_eq!(by("layers", "l1").unwrap()["keyframes"], json!(["k1", "k3"]));
    assert_eq!(by("keyframes", "k1").unwrap()["length"], 1);
    assert_eq!(by("keyframes", "k3").unwrap(), json!({ "$id": "k3", "length": 3, "pluginMetadata": {}, "symbol": "s2", "tweenType": "LINEAR", "tweened": false, "type": "COLLISION_BOX" }));
    assert_eq!(by("symbols", "s2").unwrap()["x"], 9.0);
    let made = by("layers", "l3").unwrap();
    assert_eq!(made["pluginMetadata"]["com.fraymakers.FraymakersMetadata"], json!({ "collisionBoxType": "HIT_BOX", "index": 1 }));
    assert_eq!((made["defaultColor"].as_str(), made["name"].as_str()), (Some("0xff0000"), Some("hitbox1")));      // (written as the hitbox layer already there is)
    assert_eq!(by("keyframes", "k4").unwrap()["symbol"], Value::Null);
    // and the shape as it was puts the file's own text back, but for what it never had
    let back = json!({ "animation": "jab", "layers": [
        { "id": "l1", "name": "hitbox0", "type": "COLLISION_BOX", "kind": "HIT_BOX", "keyframes": [{ "id": "k1", "length": 4, "symbol": { "$id": "s1" } }] }] });
    sync_shape(&mut text, &back).unwrap();
    let again: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(again["symbols"], entity["symbols"]);
    assert_eq!(again["keyframes"].as_array().unwrap().len(), 1);
    assert!(before.contains("\"x\": 1.25") && text.contains("\"x\": 1.25"));
}

#[test]
fn a_symbol_two_animations_show_is_given_one_of_them_as_its_own_copy() {
    // one placement written once, shown by a keyframe of "ground" and one of "air"
    let entity = json!({
        "animations": [{ "$id": "a1", "layers": ["l1"], "name": "ground", "pluginMetadata": {} }, { "$id": "a2", "layers": ["l2"], "name": "air", "pluginMetadata": {} }],
        "keyframes": [
            { "$id": "k1", "length": 2, "pluginMetadata": {}, "symbol": "s1", "tweenType": "LINEAR", "tweened": false, "type": "IMAGE" },
            { "$id": "k2", "length": 2, "pluginMetadata": {}, "symbol": "s1", "tweenType": "LINEAR", "tweened": false, "type": "IMAGE" }
        ],
        "layers": [
            { "$id": "l1", "hidden": false, "keyframes": ["k1"], "locked": false, "name": "Image 0", "pluginMetadata": {}, "type": "IMAGE" },
            { "$id": "l2", "hidden": false, "keyframes": ["k2"], "locked": false, "name": "Image 0", "pluginMetadata": {}, "type": "IMAGE" }
        ],
        "symbols": [{ "$id": "s1", "alpha": 1.0, "imageAsset": "g", "pluginMetadata": {}, "pivotX": 0.0, "pivotY": 0.0, "rotation": 0.0, "scaleX": 1.0, "scaleY": 1.0, "type": "IMAGE", "x": 4.0, "y": 0.0 }],
        "version": 14
    });
    // what the editor reads: how many keyframes show each symbol it shows that others do too
    let (data, _) = animation_data(&entity, &entity["animations"][0]).unwrap();
    assert_eq!(data["symbolUses"], json!({ "s1": 2 }));
    // the edit, made to "ground"'s own copy
    let mut text = serde_json::to_string_pretty(&entity).unwrap();
    let mut own = entity["symbols"][0].clone();
    own["$id"] = json!("s2"); own["x"] = json!(10.0);
    sync_shape(&mut text, &json!({ "animation": "ground", "layers": [
        { "id": "l1", "name": "Image 0", "type": "IMAGE", "keyframes": [{ "id": "k1", "length": 2, "symbol": own }] }] })).unwrap();
    let after: Value = serde_json::from_str(&text).unwrap();
    let by = |list: &str, id: &str| after[list].as_array().unwrap().iter().find(|v| v["$id"] == id).cloned().unwrap();
    assert_eq!((by("keyframes", "k1")["symbol"].as_str(), by("keyframes", "k2")["symbol"].as_str()), (Some("s2"), Some("s1")));
    assert_eq!((by("symbols", "s1")["x"].as_f64(), by("symbols", "s2")["x"].as_f64()), (Some(4.0), Some(10.0)));
}

#[test]
fn a_new_line_segment_is_written_as_a_structure_with_its_points() {
    let entity = json!({
        "animations": [{ "$id": "a1", "layers": [], "name": "main", "pluginMetadata": {} }],
        "keyframes": [], "layers": [], "symbols": [], "version": 14
    });
    let mut text = serde_json::to_string_pretty(&entity).unwrap();
    let line = json!({ "$id": "s1", "alpha": 0.5, "color": "0xeeeeee", "points": [-60.0, -40.0, 60.0, -41.0], "type": "LINE_SEGMENT",
        "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "dropThrough": true, "leftLedge": false, "rightLedge": false, "structureType": "FLOOR" } } });
    let shape = json!({ "animation": "main", "layers": [
        { "id": "l1", "name": "Line 0", "type": "LINE_SEGMENT", "hidden": false, "locked": false, "keyframes": [{ "id": "k1", "length": 1, "symbol": line }] }] });
    sync_shape(&mut text, &shape).unwrap();
    let after: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(after["layers"][0]["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["lineSegmentType"], "LINE_SEGMENT_STRUCTURE");
    assert_eq!(after["symbols"][0]["points"], json!([-60.0, -40.0, 60.0, -41.0]));
    assert_eq!(after["symbols"][0]["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["structureType"], "FLOOR");
}

#[test]
fn what_a_shape_adds_keeps_its_own_tween_code_kind_and_number() {
    const FM: &str = "com.fraymakers.FraymakersMetadata";
    let step = |n: u64| json!({ (ssf2_converter::image_map::META): { "tweenStep": n } });
    let layer = |id: &str, ty: &str, key: &str, meta: Value| json!({ "$id": id, "hidden": false, "keyframes": [key], "locked": false, "name": id, "pluginMetadata": meta, "type": ty });
    let entity = json!({
        "animations": [{ "$id": "a1", "layers": ["code", "said", "pics", "light", "in0", "in1", "hit0"], "name": "main", "pluginMetadata": {} }],
        "keyframes": [
            { "$id": "kc", "code": "a();\n", "length": 6, "pluginMetadata": {}, "type": "FRAME_SCRIPT" },
            { "$id": "kn", "length": 6, "name": "was", "pluginMetadata": {}, "type": "LABEL" },
            { "$id": "kp", "length": 6, "pluginMetadata": step(3), "symbol": null, "tweenType": "EASE_IN_QUAD", "tweened": true, "type": "IMAGE" },
            { "$id": "kl", "length": 6, "pluginMetadata": {}, "symbol": null, "tweenType": "LINEAR", "tweened": false, "type": "POINT" },
            { "$id": "k0", "length": 6, "pluginMetadata": {}, "symbol": null, "tweenType": "LINEAR", "tweened": false, "type": "POINT" },
            { "$id": "k1", "length": 6, "pluginMetadata": {}, "symbol": null, "tweenType": "LINEAR", "tweened": false, "type": "POINT" },
            { "$id": "kh", "length": 6, "pluginMetadata": {}, "symbol": null, "tweenType": "LINEAR", "tweened": false, "type": "COLLISION_BOX" }
        ],
        "layers": [
            layer("code", "FRAME_SCRIPT", "kc", json!({})), layer("said", "LABEL", "kn", json!({})), layer("pics", "IMAGE", "kp", json!({})),
            layer("light", "POINT", "kl", json!({ FM: { "index": 0, "pointType": "SHADOW_LIGHT_POINT", "shadowFadeEndRadius": 9.0, "shadowFadeStartRadius": 8.0, "shadowLayerIds": [] } })),
            layer("in0", "POINT", "k0", json!({ FM: { "index": 0, "pointType": "ENTRANCE_POINT" } })),
            layer("in1", "POINT", "k1", json!({ FM: { "index": 1, "pointType": "ENTRANCE_POINT" } })),
            layer("hit0", "COLLISION_BOX", "kh", json!({ FM: { "collisionBoxType": "HIT_BOX", "index": 0 } }))
        ],
        "symbols": [], "version": 14
    });
    let mut text = serde_json::to_string_pretty(&entity).unwrap();
    let one = |id: &str, ty: &str, kind: Value, index: Value| json!({ "id": id, "name": id, "type": ty, "kind": kind, "index": index, "keyframes": [{ "id": format!("k-{id}"), "length": 6, "symbol": null }] });
    let kept = |id: &str, ty: &str, key: &str| json!({ "id": id, "name": id, "type": ty, "keyframes": [{ "id": key, "length": 6, "symbol": null }] });
    sync_shape(&mut text, &json!({ "animation": "main", "layers": [
        { "id": "code", "type": "FRAME_SCRIPT", "keyframes": [{ "id": "kc", "length": 6, "symbol": null, "code": "a();\nb(\"x\");\n" }] },
        { "id": "said", "type": "LABEL", "keyframes": [{ "id": "kn", "length": 6, "symbol": null, "name": "now" }] },
        { "id": "pics", "type": "IMAGE", "keyframes": [
            { "id": "kp", "length": 2, "symbol": null },
            { "id": "eased", "length": 2, "symbol": null, "tweened": true, "tweenType": "EASE_OUT_CUBIC", "pluginMetadata": step(2) },
            { "id": "plain", "length": 2, "symbol": null, "tweened": false }] },
        kept("light", "POINT", "kl"), kept("in0", "POINT", "k0"), kept("in1", "POINT", "k1"),
        one("in2", "POINT", json!("ENTRANCE_POINT"), Value::Null),
        // (one that asks for a number another has gets a free one)
        one("in3", "POINT", json!("ENTRANCE_POINT"), json!(1)),
        one("back", "POINT", json!("RESPAWN_POINT"), Value::Null),
        one("hold", "POINT", json!("GRAB_HOLD_POINT"), Value::Null),
        one("pull", "POINT", json!("AUTOLINK_POINT"), Value::Null),
        one("mark0", "POINT", json!("CUSTOM_BOX_B"), Value::Null), one("mark1", "POINT", json!("CUSTOM_BOX_B"), Value::Null),
        one("bare", "POINT", Value::Null, Value::Null),
        kept("hit0", "COLLISION_BOX", "kh"),
        // (a number the page gave one is its own, wherever it is in the order: stats are kept by it)
        one("hit2", "COLLISION_BOX", json!("HIT_BOX"), json!(2)), one("hitnew", "COLLISION_BOX", json!("HIT_BOX"), Value::Null), one("hit1", "COLLISION_BOX", json!("HIT_BOX"), json!(1))
    ] })).unwrap();
    let after: Value = serde_json::from_str(&text).unwrap();
    let by = |list: &str, id: &str| after[list].as_array().unwrap().iter().find(|v| v["$id"] == id).cloned().unwrap();
    assert_eq!((by("keyframes", "kc")["code"].as_str(), by("keyframes", "kn")["name"].as_str()), (Some("a();\nb(\"x\");\n"), Some("now")));
    let tween = |id: &str| { let k = by("keyframes", id); (k["tweenType"].as_str().unwrap().to_string(), k["tweened"].as_bool().unwrap(), k["pluginMetadata"].clone()) };
    assert_eq!(tween("kp"), ("EASE_IN_QUAD".into(), true, step(3)));
    assert_eq!(tween("eased"), ("EASE_OUT_CUBIC".into(), true, step(2)));
    assert_eq!(tween("plain"), ("LINEAR".into(), false, json!({})));
    let says = |id: &str| by("layers", id)["pluginMetadata"][FM].clone();
    assert_eq!(says("in2"), json!({ "index": 2, "pointType": "ENTRANCE_POINT" }));
    assert_eq!(says("in3"), json!({ "index": 3, "pointType": "ENTRANCE_POINT" }));
    assert_eq!(says("back"), json!({ "index": 0, "pointType": "RESPAWN_POINT" }));
    assert_eq!(says("hold"), json!({ "pointType": "GRAB_HOLD_POINT" }));
    assert_eq!(says("pull"), json!({ "pointType": "AUTOLINK_POINT" }));
    assert_eq!(["mark0", "mark1"].map(says), [0, 1].map(|i| json!({ "index": i, "pointType": "CUSTOM_BOX_B" })));
    assert_eq!(by("layers", "bare")["pluginMetadata"], json!({}));
    assert_eq!(["hit0", "hit1", "hit2", "hitnew"].map(|id| says(id)["index"].as_i64().unwrap()), [0, 1, 2, 3]);
}

const CONTROLLER: &str = r#"
// self.exports.trails = [ { move: "in_a_comment" } ];
function settingsFor(asked, mode) {
return {
    frontBox: asked.frontBox,    // in front
    backBox: asked.backBox,
    length: pick(asked.length, mode.length, 12),
    ahead: pick(asked.ahead, mode.ahead, pick(asked.length, mode.length, 0)),
};
}
function modeChanges(mode) {
switch (mode) {
    case "PLAIN": return {};
    case "SWING": return { shape: "sword", length: 3,
        fade: [[0, 1], [1, 0]] };
}
return null;
}
"#;
const SCRIPT: &str = r#"
    function initialize() {
    self.exports.trailDefaults = { backBox: CollisionBoxType.CUSTOMA, length: 7 };
    self.exports.trails = [
        { move: "swing", mode: "SWING", frontBox: CollisionBoxType.CUSTOMB, backBox: CollisionBoxType.CUSTOMC, length: 5, colors: [0xFF, 0x00] },   // a note, with a comma
        { move: "missing", mode: "NOPE" }
    ];
    }
    "#;

#[test]
fn reads_modes_and_fallbacks_from_the_settings_script() {
    let code = strip_comments(CONTROLLER);
    let modes = parse_modes(&code);
    assert_eq!(modes.keys().collect::<Vec<_>>(), ["PLAIN", "SWING"]);
    assert_eq!(fields(&modes["SWING"]), [("shape".into(), "\"sword\"".into()), ("length".into(), "3".into()), ("fade".into(), "[[0, 1], [1, 0]]".into())]);
    let fallbacks = parse_fallbacks(&code);
    assert!(!fallbacks.contains_key("frontBox"), "a trail's boxes have no fallback: every move names its own");
    assert_eq!(fallbacks["length"], "12");
    assert_eq!(fallbacks["ahead"], "pick(asked.length, mode.length, 0)");
}

#[test]
fn reads_what_the_built_in_settings_can_be() {
    let half = |p: &str| strip_comments(&String::from_utf8_lossy(crate::plugins::file(p).unwrap()));
    let (fm, ss) = (half("trail/fraymakers/scripts/TrailController.hx"), half("trail/ssf2/peptide/trail/TrailController.as"));
    let settings = parse_settings(&fm);
    assert_eq!(settings, parse_settings(&ss));
    assert_eq!(settings["length"], json!({ "at": 3, "start": "1", "least": 0.6, "most": 1.6, "color": false, "whole": false }));
    assert_eq!(settings["color"], json!({ "at": 0, "start": "0xFFFFFF", "least": 0.0, "most": 16777215.0, "color": true, "whole": false }));
    // (few enough to know by heart: what else a look is made of is its mode's recipe)
    let mut names: Vec<_> = settings.iter().map(|(k, s)| (s["at"].as_u64(), k.as_str())).collect();
    names.sort_unstable();
    assert_eq!(names.iter().map(|n| n.1).collect::<Vec<_>>(), ["color", "accent", "size", "length", "opacity", "sparkles", "roundness"]);
    // every mode starts inside what its settings can be, and both games have the same modes
    for (mode, row) in parse_modes(&ss) {
        for (key, value) in fields(&row) {
            let Some((s, v)) = settings.get(&key).zip(hex_or_number(&value)) else { continue };
            assert!(s["least"].as_f64().is_none_or(|n| v >= n) && s["most"].as_f64().is_none_or(|n| v <= n), "{mode} starts {key} at {value}");
        }
    }
    assert!(parse_modes(&ss).keys().eq(parse_modes(&fm).keys()));
}

#[test]
fn reads_the_list_and_ignores_comments() {
    assert!(list_after(&strip_comments(CONTROLLER), "exports.trails").is_none());
    let list = list_after(&strip_comments(SCRIPT), "exports.trails").unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(fields(&list[0])[5], ("colors".to_string(), "[0xFF, 0x00]".to_string()));
}

#[test]
fn an_ssf2_projects_trails_are_drawn_by_the_built_in_kit() {
    let (mut images, mut stamps) = (serde_json::Map::new(), serde_json::Map::new());
    let kit = built_in_kit(&HashMap::new(), true, &[], &mut images, &mut stamps);
    let (start, drawer) = (kit["start"].as_str().unwrap(), "trailDrawer");
    assert!(kit["objects"][start].as_str().unwrap().contains(&format!("getContent(\"{drawer}\")")));
    assert!(!kit["objects"][drawer].as_str().unwrap().is_empty());
    // every picture its pieces show comes with it, once: a page that has them is sent none again
    let pieces: Vec<&Value> = kit["sprites"].as_object().unwrap().values().flat_map(|a| a.as_object().unwrap().values()).collect();
    assert!(!pieces.is_empty());
    for s in pieces.iter().flat_map(|a| a["syms"].as_array().unwrap()) { assert!(images.contains_key(s["img"].as_str().unwrap()), "{s}"); }
    let have = stamps.iter().map(|(g, s)| (g.clone(), s.as_str().unwrap().to_string())).collect();
    let mut again = serde_json::Map::new();
    built_in_kit(&have, true, &[], &mut again, &mut stamps);
    assert!(again.is_empty());
}

#[test]
fn box_types_match_across_the_two_spellings() {
    assert_eq!(box_key("CollisionBoxType.CUSTOMB"), box_key("CUSTOM_BOX_B"));
    assert_ne!(box_key("CollisionBoxType.CUSTOMA"), box_key("CUSTOM_BOX_B"));
}

#[test]
fn a_project_reads_end_to_end() {
    let root = std::env::temp_dir().join(format!("peptide_trail_view_{}", std::process::id()));
    let lib = root.join("library");
    for d in ["scripts/Trail", "scripts/Hero", "entities", "sprites"] { std::fs::create_dir_all(lib.join(d)).unwrap(); }
    std::fs::write(lib.join("scripts/Trail/TrailController.hx"), CONTROLLER).unwrap();
    std::fs::write(lib.join("scripts/Hero/Script.hx"), SCRIPT).unwrap();
    // the manifest ties a scripted object to the settings script, and the fighter to its stats
    std::fs::write(lib.join("scripts/Trail/TrailController.hx.meta"), json!({ "id": "settingsScript" }).to_string()).unwrap();
    std::fs::write(lib.join("scripts/Hero/Script.hx.meta"), json!({ "id": "heroScript" }).to_string()).unwrap();
    std::fs::write(lib.join("scripts/Hero/Stats.hx"), "{\n\tbaseScaleX: 1.5,   // drawn bigger\n\tname: \"hero\",\n}").unwrap();
    std::fs::write(lib.join("scripts/Hero/Stats.hx.meta"), json!({ "id": "heroStats" }).to_string()).unwrap();
    std::fs::write(lib.join("manifest.json"), json!({ "content": [
        { "id": "hero", "type": "character", "scriptId": "heroScript", "objectStatsId": "heroStats" },
        { "id": "trail", "type": "customApiObject", "scriptId": "settingsScript" },
    ] }).to_string()).unwrap();
    let meta = |t: &str| json!({ "com.fraymakers.FraymakersMetadata": { "collisionBoxType": t, "index": 0 } });
    let entity = json!({
        "animations": [{ "name": "swing", "layers": ["art", "front", "back", "misnamed"] }],
        "layers": [
            { "$id": "art", "type": "IMAGE", "keyframes": ["a1"] },
            { "$id": "front", "name": "customboxb0", "type": "COLLISION_BOX", "pluginMetadata": meta("CUSTOM_BOX_B"), "keyframes": ["gap", "b1"] },
            { "$id": "back", "name": "customboxc0", "type": "COLLISION_BOX", "pluginMetadata": meta("CUSTOM_BOX_C"), "keyframes": ["c1"] },
            // (named as the game will not read it: its boxes reach no trail)
            { "$id": "misnamed", "name": "trail box", "type": "COLLISION_BOX", "pluginMetadata": meta("CUSTOM_BOX_D"), "keyframes": ["c1"] },
        ],
        "keyframes": [
            { "$id": "a1", "length": 3, "symbol": "pic" }, { "$id": "gap", "length": 1, "symbol": null },
            { "$id": "b1", "length": 2, "symbol": "box" }, { "$id": "c1", "length": 3, "symbol": "box" },
        ],
        "symbols": [
            { "$id": "pic", "imageAsset": "guid-1", "x": -4, "y": -8, "scaleX": 1, "scaleY": 1, "rotation": 0 },
            { "$id": "box", "x": 10, "y": 0, "scaleX": 20, "scaleY": 4, "pivotX": 10, "pivotY": 2, "rotation": 90 },
        ],
    });
    std::fs::write(lib.join("entities/Hero.entity"), entity.to_string()).unwrap();
    std::fs::write(lib.join("sprites/hero.png"), b"png").unwrap();
    std::fs::write(lib.join("sprites/hero.png.meta"), json!({ "guid": "guid-1" }).to_string()).unwrap();

    let view: Value = serde_json::from_str(&view_json(&root.join("hero.fraytools")).unwrap()).unwrap();
    // an edited entry is written where the listing script has it; a script is replaced whole;
    // a file that is not one of the project's scripts is refused
    let project = root.join("hero.fraytools");
    let entry = view["entries"][0]["text"].as_str().unwrap();
    assert_eq!(save(&project, &json!({ "old": entry, "new": entry.replace("length: 5", "length: 9") })).unwrap(), "library/scripts/Hero/Script.hx");
    save(&project, &json!({ "file": "library/scripts/Trail/TrailController.hx", "text": CONTROLLER.replace("length: 3", "length: 4") })).unwrap();
    assert!(save(&project, &json!({ "file": "library/entities/Hero.entity", "text": "x" })).is_err());
    assert!(save(&project, &json!({ "old": "not there", "new": "x" })).is_err());
    // an entity's own fields: a layer hidden, a box moved; anything else is refused and the file keeps its shape
    save(&project, &json!({ "batch": [{ "entity": "Hero", "list": "layers", "id": "front", "set": { "hidden": true } },
        { "entity": "Hero", "list": "symbols", "id": "box", "set": { "x": 12.5 } }] })).unwrap();
    assert!(save(&project, &json!({ "entity": "Hero", "list": "symbols", "id": "box", "set": { "type": "x" } })).is_err());
    let hero: Value = serde_json::from_str(&std::fs::read_to_string(lib.join("entities/Hero.entity")).unwrap()).unwrap();
    assert_eq!(hero["layers"][1]["hidden"], true);
    assert_eq!(hero["symbols"][1]["x"], 12.5);
    assert_eq!(hero["symbols"][1]["scaleX"], 20);
    // set in place: a field swapped where it stands, a missing one added at the end, the rest untouched
    assert_eq!(with_field("{\n  \"$id\": \"a\",\n  \"x\": 1.50,\n  \"y\": [1, {\"x\": 9}]\n}", "x", "2"), "{\n  \"$id\": \"a\",\n  \"x\": 2,\n  \"y\": [1, {\"x\": 9}]\n}");
    assert_eq!(with_field("{\n  \"$id\": \"a\"\n}", "hidden", "true"), "{\n  \"$id\": \"a\",\n  \"hidden\": true\n}");
    assert_eq!(with_field("{\"$id\":\"a\",\"x\":1}", "x", "-3.25"), "{\"$id\":\"a\",\"x\":-3.25}");
    // a new entry goes at the end of the list, after the last one, past the comment on its line
    save(&project, &json!({ "batch": [{ "add": "{ move: \"swing\", mode: \"PLAIN\" }" }] })).unwrap();
    let written = std::fs::read_to_string(lib.join("scripts/Hero/Script.hx")).unwrap();
    assert!(written.contains("{ move: \"missing\", mode: \"NOPE\" },\n        { move: \"swing\", mode: \"PLAIN\" }\n    ];"), "{written}");
    assert!(written.contains("// a note, with a comma"), "the script's own comments stay");
    // a listed entry taken out goes with its comma and its line; the last one takes the comma before it
    assert_eq!(with_entry_removed("[\n  { a },\n  { b },\n  { c }\n]", "{ b }").unwrap(), "[\n  { a },\n  { c }\n]");
    assert_eq!(with_entry_removed("[\n  { a },\n  { c }\n]", "{ c }").unwrap(), "[\n  { a }\n]");
    assert_eq!(with_entry_removed("[{ a }, { b }]", "{ a }").unwrap(), "[ { b }]");
    assert!(with_entry_removed("[{ a }, { a }]", "{ a }").is_none());
    let again: Value = serde_json::from_str(&super::view(&project, true, &["missing".to_string()]).unwrap()).unwrap();
    // one file for the editor to show: a script as text, and nothing from outside the library
    let script: Value = serde_json::from_str(&file_json(&project, "library/scripts/Hero/Script.hx").unwrap()).unwrap();
    assert!(script["text"].as_str().unwrap().contains("exports.trails"));
    assert!(file_json(&project, "hero.fraytools").is_err() && file_json(&project, "library/../../x").is_err());
    std::fs::remove_dir_all(&root).ok();
    let length = again["entries"][0]["settings"].as_array().unwrap().iter().find(|s| s["key"] == "length").unwrap();
    assert_eq!(length["value"], "9");
    assert_eq!(again["entries"].as_array().unwrap().len(), 3);
    assert_eq!(again["entries"][2]["mode"], "PLAIN");
    assert!(again["entries"][0]["modeText"].as_str().unwrap().contains("length: 4"));
    assert_eq!(again["run"]["paths"]["trail"], "library/scripts/Trail/TrailController.hx");
    // what the page lists: every animation of the move's entity, each setting's fallback and note, each mode as written
    assert_eq!(again["animations"], json!(["swing"]));
    assert_eq!(again["entities"][0]["file"], "Hero");
    let kinds: Vec<(String, String)> = again["files"].as_array().unwrap().iter().map(|f| (f["path"].as_str().unwrap().to_string(), f["kind"].as_str().unwrap().to_string())).collect();
    assert!(kinds.contains(&("library/entities/Hero.entity".into(), "entity".into())) && kinds.contains(&("library/sprites/hero.png".into(), "picture".into())), "{kinds:?}");
    assert!(kinds.iter().all(|(p, _)| !p.ends_with(".meta")));
    assert_eq!(again["moves"]["swing"]["name"], "swing");
    let layers = again["moves"]["swing"]["layers"].as_array().unwrap();
    assert_eq!(layers.iter().map(|l| l["name"].clone()).collect::<Vec<_>>().len(), 4);
    assert_eq!((layers[1]["kind"].as_str(), layers[1]["hidden"].as_bool()), (Some("CUSTOM_BOX_B"), Some(true)));
    assert_eq!((layers[1]["keyframes"][1]["start"].as_u64(), layers[1]["keyframes"][1]["symbol"]["x"].as_f64()), (Some(1), Some(12.5)));
    assert_eq!(again["fallbacks"]["length"], "12");
    assert_eq!(again["notes"]["frontBox"], "in front");
    assert!(again["modeTexts"]["SWING"].as_str().unwrap().contains("shape: \"sword\""));
    assert!(again["problems"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().contains("named missing")), "an animation asked for that is not there is said");
    assert_eq!(view["entries"].as_array().unwrap().len(), 2);
    let swing = &view["entries"][0];
    assert_eq!(swing["front"], "CUSTOMB");
    assert_eq!(swing["back"], "CUSTOMC", "a trail's boxes are its entry's own");
    let missing = &view["entries"][1];
    assert!(missing["front"].is_null() && missing["back"].is_null(), "boxes in trailDefaults are not read: {missing}");
    assert!(missing["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("names no frontBox")));
    let length = swing["settings"].as_array().unwrap().iter().find(|s| s["key"] == "length").unwrap();
    assert_eq!((length["value"].as_str(), length["from"].as_str()), (Some("5"), Some("entry")));
    let data = &view["moves"]["swing"];
    assert_eq!(data["total"], 3);
    assert!(data["boxes"]["CUSTOMB"][0].is_null());
    // a 20 by 4 box turned a quarter turn stands upright from where it is drawn, its pivot turning with it
    assert_eq!(data["boxes"]["CUSTOMB"][1], json!([[10.0, 0.0], [10.0, 20.0], [6.0, 20.0], [6.0, 0.0]]));
    assert!(view["images"]["guid-1"].as_str().unwrap().starts_with("data:image/png;base64,"));
    // what the page runs: the settings script as written, under the id the manifest gives it,
    // the box as the entity states it, and the fighter's own numbers
    assert_eq!(view["run"]["start"], "trail");
    assert!(view["run"]["objects"]["trail"].as_str().unwrap().contains("in_a_comment"), "the script is handed over whole");
    assert_eq!(view["run"]["stats"], json!({ "baseScaleX": 1.5 }));
    assert!(data["raw"]["CUSTOMD"].is_null() && !data["boxes"]["CUSTOMD"].is_null(), "a layer the game will not read is drawn but feeds no trail");
    assert_eq!(data["raw"]["CUSTOMB"][1], json!({ "x": 10.0, "y": 0.0, "width": 20.0, "height": 4.0, "pivotX": 10.0, "pivotY": 2.0, "rotation": 90.0 }));
    assert!(view["problems"].as_array().unwrap().is_empty());
    let missing = &view["entries"][1];
    assert_eq!(missing["notes"].as_array().unwrap().len(), 3, "an unknown mode, a move no entity has and no frontBox are all said");
}

#[test]
fn a_save_asks_before_it_goes_over_a_file_that_is_not_as_it_was_read() {
    let (root, project) = scratch_project("read-as");
    let script = root.join("library/scripts/Script.hx");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "old").unwrap();
    std::fs::write(root.join("library/a.entity"), tiny_entity("a", "idle")).unwrap();
    let stamps = || serde_json::from_str::<Value>(&view_json(&project).unwrap()).unwrap()["stamps"].clone();
    let (rel, read) = ("library/scripts/Script.hx", stamps());
    let file: Value = serde_json::from_str(&file_json(&project, rel).unwrap()).unwrap();
    assert_eq!(file["stamp"], read[rel], "a file asked for has the stamp the project came with");
    // changed since, and given the date it had before: its content is what counts
    let date = std::fs::metadata(&script).unwrap().modified().unwrap();
    std::fs::write(&script, "theirs").unwrap();
    std::fs::File::options().write(true).open(&script).unwrap().set_modified(date).unwrap();
    let edit = |read: &Value, force: bool| json!({ "batch": [{ "file": rel, "text": "mine" }], "read": { rel: read[rel] }, "force": force });
    assert_eq!(save(&project, &edit(&read, false)).unwrap_err(), format!("{CHANGED_ON_DISK}{rel}"));
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "theirs");
    // read again, or told to write over it, it is written; and written by Peptide it is as the next read has it
    save(&project, &edit(&stamps(), false)).unwrap();
    save(&project, &edit(&read, true)).unwrap();
    save(&project, &edit(&stamps(), false)).unwrap();
    // an entity has a stamp like any other file
    let ent = "library/a.entity";
    let change = json!({ "entity": "a", "top": { "paletteMap": { "paletteCollection": "c", "paletteMap": "m" } }, "read": { ent: read[ent] } });
    save(&project, &change).unwrap();
    assert_eq!(save(&project, &change).unwrap_err(), format!("{CHANGED_ON_DISK}{ent}"));
    // Peptide's notes are in the project file, and the two are told apart: saving one leaves the other as it was read
    let read = stamps();
    save(&project, &json!({ "file": "peptide.json", "text": "{\"test\":{\"stage\":\"s\"}}", "read": { "peptide.json": read["peptide.json"] } })).unwrap();
    let now = stamps();
    assert_eq!(now["p.fraytools"], read["p.fraytools"]);
    assert_ne!(now["peptide.json"], read["peptide.json"]);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn notes_are_not_saved_over_a_project_file_that_does_not_read() {
    let (root, project) = scratch_project("notes-unread");
    let notes = json!({ "file": "peptide.json", "text": "{\"test\":{\"stage\":\"s\"}}" });
    for broken in ["{ \"version\": 16, <<<<<<< }", "[]"] {
        std::fs::write(&project, broken).unwrap();
        assert!(save(&project, &notes).unwrap_err().contains("p.fraytools"));
        assert_eq!(std::fs::read_to_string(&project).unwrap(), broken);
    }
    // the same save putting the project file right takes both, whichever is named first
    save(&project, &json!({ "batch": [notes, { "file": "p.fraytools", "text": "{\"version\":16}" }] })).unwrap();
    let now: Value = serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    assert_eq!((&now["version"], &now["pluginMetadata"][crate::native_project::NOTES]["test"]["stage"]), (&json!(16), &json!("s")));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn scripts_in_either_language_and_data_files_are_saved_with_the_rest() {
    let (root, project) = scratch_project("as-save");
    std::fs::create_dir_all(root.join("library/scripts/Hero")).unwrap();
    for f in ["scripts/Hero/Script.as", "scripts/Hero/HitboxStats.as", "extra.json"] { std::fs::write(root.join("library").join(f), "{}").unwrap(); }
    std::fs::write(root.join("library/a.entity"), tiny_entity("a", "idle")).unwrap();
    save(&project, &json!({ "batch": [{ "file": "library/scripts/Hero/Script.as", "text": "one" }, { "file": "library/scripts/Hero/HitboxStats.as", "text": "two" },
        { "file": "library/extra.json", "text": "{\"a\":1}" }, { "entity": "a", "top": { "paletteMap": {} } }] })).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("library/scripts/Hero/Script.as")).unwrap(), "one");
    assert_eq!(std::fs::read_to_string(root.join("library/scripts/Hero/HitboxStats.as")).unwrap(), "two");
    for (file, text) in [("library/extra.json", "not json"), ("library/a.entity", "x"), ("library/scripts/None.as", "x"), ("library/../p.as", "x")] {
        assert!(save(&project, &json!({ "file": file, "text": text })).is_err(), "{file}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_script_keeps_the_line_endings_it_has() {
    let (root, project) = scratch_project("endings");
    let script = root.join("library/Script.hx");
    let read = || std::fs::read_to_string(&script).unwrap();
    let list = "\u{feff}exports.trails = [\r\n\t{ move: \"a\",\r\n\t\tlength: 1\r\n\t}\r\n];\r\n";
    std::fs::write(&script, list).unwrap();
    // the page is given plain ones, in the script and in its trails
    let page: Value = serde_json::from_str(&super::file_json(&project, "library/Script.hx").unwrap()).unwrap();
    assert_eq!(page["text"], json!(list.replace("\r\n", "\n")));
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    let entry = view["entries"][0]["text"].as_str().unwrap();
    assert_eq!(entry, "{ move: \"a\",\n\t\tlength: 1\n\t}");
    // a trail changed, one added and the script replaced each leave every line ending as the file had it
    save(&project, &json!({ "batch": [{ "old": entry, "new": entry.replace('1', "2") }, { "add": "{ move: \"b\" }" }] })).unwrap();
    assert_eq!(read(), "\u{feff}exports.trails = [\r\n\t{ move: \"a\",\r\n\t\tlength: 2\r\n\t},\r\n\t{ move: \"b\" }\r\n];\r\n");
    save(&project, &json!({ "file": "library/Script.hx", "text": "one\ntwo\n" })).unwrap();
    assert_eq!(read(), "one\r\ntwo\r\n");
    // plain ones stay plain, and a file with both has the ones most of its lines have
    for (was, now) in [("a\nb\n", "one\ntwo\n"), ("a\r\nb\nc\n", "one\ntwo\n"), ("a\r\nb\r\nc\n", "one\r\ntwo\r\n"), ("a", "one\ntwo\n"), ("", "one\ntwo\n")] {
        std::fs::write(&script, was).unwrap();
        save(&project, &json!({ "file": "library/Script.hx", "text": "one\ntwo\n" })).unwrap();
        assert_eq!(read(), now, "{was:?}");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_trail_changed_before_its_script_was_edited_is_in_the_script_that_is_saved() {
    let (root, project) = scratch_project("trail-then-script");
    let script = root.join("library/Script.hx");
    std::fs::write(&script, "exports.trails = [\n\t{ move: \"a\", length: 1 }\n];\n").unwrap();
    save(&project, &json!({ "batch": [{ "old": "{ move: \"a\", length: 1 }", "new": "{ move: \"a\", length: 2 }" }, { "add": "{ move: \"b\" }" },
        { "file": "library/Script.hx", "text": "// mine\nexports.trails = [\n\t{ move: \"a\", length: 1 }\n];\n" }] })).unwrap();
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "// mine\nexports.trails = [\n\t{ move: \"a\", length: 2 },\n\t{ move: \"b\" }\n];\n");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_look_is_saved_with_the_trails_and_worn_by_the_moves_that_name_it() {
    let (root, project) = scratch_project("looks");
    let script = root.join("library/Script.hx");
    std::fs::write(&script, "function initialize() {\n\tself.exports.trails = [\n\t\t{ move: \"a\", length: 1 }\n\t];\n}\n").unwrap();
    save(&project, &json!({ "batch": [{ "looks": "[\n\t{ name: \"RED\", mode: \"BOLD\", size: 2, length: 9 }\n]" }, { "old": "{ move: \"a\", length: 1 }", "new": "{ move: \"a\", mode: \"RED\", length: 1 }" }] })).unwrap();
    let text = std::fs::read_to_string(&script).unwrap();
    assert_eq!(text, "function initialize() {\n\tself.exports.trailLooks = [\n\t\t{ name: \"RED\", mode: \"BOLD\", size: 2, length: 9 }\n\t];\n\tself.exports.trails = [\n\t\t{ move: \"a\", mode: \"RED\", length: 1 }\n\t];\n}\n");
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    assert!(view["looks"].as_str().unwrap().contains("RED"));
    let of = |k: &str| view["entries"][0]["settings"].as_array().unwrap().iter().find(|s| s["key"] == k).map(|s| (s["value"].clone(), s["from"].clone()));
    assert_eq!(of("size"), Some((json!("2"), json!("look"))));
    assert_eq!(of("length").unwrap().0, "1", "what the move says itself wins");
    // the list there already is written over in place, and what is not a list is not written
    save(&project, &json!({ "batch": [{ "looks": "[]" }] })).unwrap();
    assert!(std::fs::read_to_string(&script).unwrap().contains("\tself.exports.trailLooks = [];\n\tself.exports.trails"));
    assert!(save(&project, &json!({ "batch": [{ "looks": "[] + x" }] })).is_err());
    // a comment in the list is no part of it, and a look typed in the script and not saved yet is kept
    let was = "[\n\t// don't use these on a jab\n\t{ name: \"RED\", mode: \"BOLD\" },\n\t{ name: \"OLD\", mode: \"BOLD\" }\n]";
    let typed = was.replace("\n]", ",\n\t{ name: \"BLUE\", mode: \"BOLD\" }\n]");
    let page = "[\n\t// don't use these on a jab\n\t{ name: \"RED\", mode: \"BOLD\", size: 2 },\n\t{ name: \"GREEN\", mode: \"BOLD\" }\n]";
    save(&project, &json!({ "batch": [{ "looks": page, "was": was }, { "file": "library/Script.hx", "text": format!("exports.trailLooks = OTHERS;\nexports.trailLooks = {typed};\nexports.trails = [];\n") }] })).unwrap();
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "exports.trailLooks = OTHERS;\nexports.trailLooks = [\n\t// don't use these on a jab\n\t{ name: \"RED\", mode: \"BOLD\", size: 2 },\n\t{ name: \"BLUE\", mode: \"BOLD\" },\n\t{ name: \"GREEN\", mode: \"BOLD\" }\n];\nexports.trails = [];\n");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_settings_every_trail_starts_from_are_saved_with_the_trails() {
    let (root, project) = scratch_project("defaults");
    let script = root.join("library/Script.hx");
    let read = || std::fs::read_to_string(&script).unwrap();
    std::fs::write(&script, "function initialize() {\n\tself.exports.trails = [\n\t\t{ move: \"a\", mode: \"BOLD\" }\n\t];\n}\n").unwrap();
    save(&project, &json!({ "batch": [{ "defaults": "{ mode: \"BOLD\", length: 3 }" }, { "old": "{ move: \"a\", mode: \"BOLD\" }", "new": "{ move: \"a\" }" }] })).unwrap();
    assert_eq!(read(), "function initialize() {\n\tself.exports.trailDefaults = { mode: \"BOLD\", length: 3 };\n\tself.exports.trails = [\n\t\t{ move: \"a\" }\n\t];\n}\n");
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    assert_eq!((view["defaultsText"].as_str(), view["defaultsCan"].as_bool()), (Some("{ mode: \"BOLD\", length: 3 }"), Some(true)));
    let of = |v: &Value, k: &str| v["entries"][0]["settings"].as_array().unwrap().iter().find(|s| s["key"] == k).map(|s| (s["value"].clone(), s["from"].clone()));
    assert_eq!(of(&view, "length"), Some((json!("3"), json!("defaults"))));
    // written over in place, and not over what the script was changed to since it was read
    save(&project, &json!({ "batch": [{ "defaults": "{ mode: \"RED\", length: 4 }", "was": "{ mode: \"BOLD\", length: 3 }" }, { "looks": "[{ name: \"RED\", mode: \"BOLD\", length: 9 }]" }] })).unwrap();
    assert!(read().contains("\tself.exports.trailDefaults = { mode: \"RED\", length: 4 };\n"));
    assert!(save(&project, &json!({ "batch": [{ "defaults": "{ length: 5 }", "was": "{ mode: \"BOLD\", length: 3 }" }] })).is_err());
    assert!(save(&project, &json!({ "batch": [{ "defaults": "{ } + x" }] })).is_err());
    // the defaults' settings are over the look they name, and a look a move names itself is over theirs. (in a script from before
    // moves took a recipe from there, any look is)
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    assert_eq!(of(&view, "length"), Some((json!("9"), json!("look"))));
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/plugins/trail/fraymakers/scripts/TrailController.hx"), root.join("library/TrailController.hx")).unwrap();
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    assert_eq!(of(&view, "length"), Some((json!("4"), json!("defaults"))));
    save(&project, &json!({ "batch": [{ "old": "{ move: \"a\" }", "new": "{ move: \"a\", mode: \"RED\" }" }] })).unwrap();
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    assert_eq!(of(&view, "length"), Some((json!("9"), json!("look"))));
    // made some other way than as an object, they are left to the script
    std::fs::write(&script, "exports.trailDefaults = made();\nexports.trails = [];\n").unwrap();
    let view: Value = serde_json::from_str(&super::view(&project, true, &[]).unwrap()).unwrap();
    assert_eq!(view["defaultsCan"], json!(false));
    assert!(save(&project, &json!({ "batch": [{ "defaults": "{ }" }] })).is_err());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_settings_for_every_trail_go_where_the_list_is_set() {
    let put = |t: &str| super::save::with_named(t, "trailDefaults", None, "{ size: 1 }").unwrap();
    assert_eq!(put("function initialize() { self.exports.trails = [ ]; }"), "function initialize() { self.exports.trailDefaults = { size: 1 }; self.exports.trails = [ ]; }");
    assert_eq!(put("\tif (on) // here\n\t\tself.exports.trails = [ ];\n"), "\tif (on) // here\n\t\tself.exports.trails = [ ];\n\t\tself.exports.trailDefaults = { size: 1 };\n");
    // an entry is read as it is written, so one with a comment in it can be saved
    let text = "exports.trails = [ { move: \"a\", /* } */ size: 1 }, // { b }\n\t{ move: \"b\" } ];";
    assert_eq!(super::save::items(text, "exports.trails"), ["{ move: \"a\", /* } */ size: 1 }", "{ move: \"b\" }"]);
    assert_eq!(super::fields("{mode:\"CUSTOM\", recipe: { size: 1 }}")[1].1, "{ size: 1 }");
}

#[test]
fn an_image_is_added_as_a_texture_the_page_can_draw() {
    let (root, project) = scratch_project("texture");
    let from = root.join("My Slash.png");
    image::RgbaImage::from_fn(64, 32, |x, _| image::Rgba([200, 40, 90, if x < 8 { 0 } else { 255 }])).save(&from).unwrap();
    let t = texture_added(&project, &from).unwrap();
    let name = t["name"].as_str().unwrap();
    assert!(t["textures"][name]["picture"].is_string() && root.join(format!("library/sprites/trails/{name}.png")).is_file());
    // every slice its entity shows comes with it
    let syms = t["sprite"]["slices"]["syms"].as_array().unwrap();
    assert!(!syms.is_empty() && syms.iter().all(|s| t["images"][s["img"].as_str().unwrap()].is_string()));
    // the same image again is one of its own
    assert_ne!(texture_added(&project, &from).unwrap()["name"], t["name"]);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_library_change_that_cannot_be_noted_is_not_made() {
    let (root, _) = scratch_project("no-note");
    let (a, trash) = (root.join("library/a.hx"), root.join(staged::TRASH));
    std::fs::write(&a, "old").unwrap();
    // (a file moved to where the note goes leaves the note no place)
    let mut plan = staged::Plan::default();
    plan.write(&a, "new");
    plan.trash(root.join("journal.json/x"));
    std::fs::create_dir_all(root.join("journal.json")).unwrap();
    std::fs::write(root.join("journal.json/x"), "x").unwrap();
    assert!(plan.commit(&root, "Change").is_err());
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "old");
    assert!(root.join("journal.json/x").is_file());
    assert_eq!(staged::trash_list(&root), json!([]));
    // a change cut off before it was noted is not listed as a deletion, and its copies are not put back as one
    std::fs::create_dir_all(trash.join("5.000/before/library")).unwrap();
    std::fs::write(trash.join("5.000/before/library/a.hx"), "older").unwrap();
    assert_eq!(staged::trash_list(&root), json!([]));
    assert!(staged::undo(&root, "5.000").is_err());
    assert!(trash.join("5.000/before/library/a.hx").is_file() && !root.join("before").exists());
    std::fs::remove_dir_all(&root).ok();
}

fn scratch_project(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("peptide-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library")).unwrap();
    std::fs::write(dir.join("p.fraytools"), "{}").unwrap();
    (dir.clone(), dir.join("p.fraytools"))
}

fn tiny_entity(id: &str, anim: &str) -> String {
    serde_json::to_string_pretty(&json!({ "animations": [{ "$id": format!("a-{id}"), "layers": [], "name": anim, "pluginMetadata": {} }],
        "id": id, "keyframes": [], "layers": [], "symbols": [], "paletteMap": {} })).unwrap()
}

#[test]
fn entities_are_found_anywhere_in_the_library_and_same_names_are_told_apart() {
    let (dir, project) = scratch_project("walk");
    for (rel, id) in [("library/characters/hero/Main.entity", "hero"), ("library/effects/deep/er/Main.entity", "fx"), ("library/Lone.entity", "lone")] {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, tiny_entity(id, &format!("{id}_idle"))).unwrap();
    }
    // a hidden folder is not the project's
    std::fs::create_dir_all(dir.join("library/.cache")).unwrap();
    std::fs::write(dir.join("library/.cache/Ghost.entity"), "{}").unwrap();
    let keys: Vec<String> = library_entities(&dir.join("library")).into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, vec!["Lone", "characters/hero/Main", "effects/deep/er/Main"]);
    assert_eq!(find_entity(&dir.join("library"), "effects/deep/er/Main").unwrap(), dir.join("library/effects/deep/er/Main.entity"));
    // the page is handed the same keys, and each opens its own animation
    let v: Value = serde_json::from_str(&view_with_also(&project, &["effects/deep/er/Main::fx_idle".into()])).unwrap();
    let files: Vec<&str> = v["entities"].as_array().unwrap().iter().map(|e| e["file"].as_str().unwrap()).collect();
    assert_eq!(files, vec!["Lone", "characters/hero/Main", "effects/deep/er/Main"]);
    assert_eq!(v["moves"]["effects/deep/er/Main::fx_idle"]["entityId"], "fx");
    let one: Value = serde_json::from_str(&anim_json(&project, "characters/hero/Main::hero_idle", &Default::default()).unwrap()).unwrap();
    assert_eq!(one["move"]["entity"], "characters/hero/Main");
    // a library change finds the file the loader did
    library_op(&project, &json!({ "op": "animation", "entity": "effects/deep/er/Main", "do": "new", "name": "spin" })).unwrap();
    let fx: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/effects/deep/er/Main.entity")).unwrap()).unwrap();
    let hero: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("library/characters/hero/Main.entity")).unwrap()).unwrap();
    assert_eq!(fx["animations"].as_array().unwrap().len(), 2);
    assert_eq!(hero["animations"].as_array().unwrap().len(), 1);
    // one that does not read is listed as broken, with why
    std::fs::write(dir.join("library/Bad.entity"), "{ not json").unwrap();
    let v: Value = serde_json::from_str(&view_with_also(&project, &[])).unwrap();
    let bad = v["entities"].as_array().unwrap().iter().find(|e| e["file"] == "Bad").unwrap();
    assert!(bad["broken"].as_str().is_some_and(|e| !e.is_empty()));
    assert!(v["problems"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().contains("Bad.entity")));
    let _ = std::fs::remove_dir_all(&dir);
}

fn view_with_also(project: &Path, also: &[String]) -> String { view(project, true, also).unwrap() }

#[test]
fn a_library_change_is_written_whole_and_can_be_undone() {
    let (dir, project) = scratch_project("staged");
    let a = dir.join("library/a.hx");
    std::fs::write(&a, "old").unwrap();
    // a plan that fails part way leaves every file as it was
    let mut plan = super::staged::Plan::default();
    plan.write(&a, "new");
    plan.write(dir.join("library/b.hx"), "made");
    plan.rename(dir.join("library/missing.hx"), dir.join("library/c.hx"));
    assert!(plan.commit(&dir, "Broken").is_err());
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "old");
    assert!(!dir.join("library/b.hx").exists());
    // one that works writes it all, notes it, and goes back on undo
    let mut plan = super::staged::Plan::default();
    plan.write(&a, "new");
    plan.write(dir.join("library/sub/b.hx"), "made");
    plan.commit(&dir, "Edit").unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "new");
    let list = trash_list(&dir);
    assert_eq!(list[0]["label"], "Edit");
    let stamp = list[0]["stamp"].as_str().unwrap().to_string();
    library_op(&project, &json!({ "op": "undo", "stamp": stamp })).unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "old");
    assert!(!dir.join("library/sub/b.hx").exists());
    assert!(library_op(&project, &json!({ "op": "undo", "stamp": stamp })).is_err());
    // a delete restored from the trash; refused once the file it wrote has changed since
    library_op(&project, &json!({ "op": "delete", "path": "library/a.hx" })).unwrap();
    assert!(!a.exists());
    let stamp = trash_list(&dir)[0]["stamp"].as_str().unwrap().to_string();
    library_op(&project, &json!({ "op": "undo", "stamp": stamp })).unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "old");
    let mut plan = super::staged::Plan::default();
    plan.write(&a, "again");
    plan.commit(&dir, "Again").unwrap();
    std::fs::write(&a, "by hand").unwrap();
    let stamp = trash_list(&dir)[0]["stamp"].as_str().unwrap().to_string();
    assert!(library_op(&project, &json!({ "op": "undo", "stamp": stamp })).is_err());
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "by hand");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_animation_change_keeps_the_rest_of_the_entity_text() {
    let text = "{\n  \"animations\": [\n    {\n      \"$id\": \"a1\",\n      \"layers\": [],\n      \"name\": \"jab\",\n      \"pluginMetadata\": {}\n    }\n  ],\n  \"id\": \"hero\",\n  \"keyframes\": [],\n  \"layers\": [],\n  \"odd\": 1.50,\n  \"symbols\": []\n}";
    let before: Value = serde_json::from_str(text).unwrap();
    let mut after = before.clone();
    animation_op(&mut after, &json!({ "do": "rename", "name": "jab", "to": "poke" }), None).unwrap();
    let out = save::entity_text_changed(text, &before, &after).unwrap();
    assert!(out.contains("\"odd\": 1.50") && out.contains("\"poke\""));
    let mut dup = after.clone();
    animation_op(&mut dup, &json!({ "do": "duplicate", "name": "poke", "to": "poke2" }), None).unwrap();
    let out2 = save::entity_text_changed(&out, &after, &dup).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&out2).unwrap(), dup);
    assert!(out2.contains("\"odd\": 1.50"));
}

/// a box only SSF2 has is saved as the type Fraymakers has nearest it and as what it is, in a project kept in SSF2 alone;
/// a project of the other format that has one (its animation copied there) shows its Fraymakers type
#[test]
fn a_box_only_ssf2_has_is_saved_in_its_own_projects() {
    const META: &str = ssf2_converter::image_map::META;
    let dir = std::env::temp_dir().join(format!("peptide-own-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("library/entities")).unwrap();
    let (project, at) = (dir.join("a.fraytools"), dir.join("library/entities/Hero.entity"));
    std::fs::write(&at, serde_json::to_string_pretty(&json!({ "id": "hero", "animations": [{ "$id": "a", "name": "jab", "layers": ["n"] }], "keyframes": [{ "$id": "k", "type": "COLLISION_BOX", "length": 1, "symbol": null }],
        "layers": [{ "$id": "n", "name": "none0", "type": "COLLISION_BOX", "hidden": false, "locked": false, "keyframes": ["k"], "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "collisionBoxType": "NONE", "index": 0 } } }], "symbols": [] })).unwrap()).unwrap();
    let layer = |id: &str, kind: &str| json!({ "id": id, "name": id, "type": "COLLISION_BOX", "kind": kind, "keyframes": [{ "id": format!("{id}-k"), "length": 1, "symbol": null }] });
    let shape = json!({ "shape": { "animation": "jab", "layers": [{ "id": "n", "name": "none0", "type": "COLLISION_BOX", "kind": "NONE", "keyframes": [{ "id": "k", "length": 1, "symbol": null }] },
        layer("item", "ITEM_BOX"), layer("item2", "ITEM_BOX"), layer("hat", "HAT_BOX"), layer("lock", "PLOCK_BOX")] } });
    assert!(super::save::prepare_entity(&project, "Hero", &[&shape]).unwrap_err().contains("ownBoxes"));
    std::fs::write(dir.join("peptide.json"), r#"{ "native": "ssf2" }"#).unwrap();
    let (_, _, text) = super::save::prepare_entity(&project, "Hero", &[&shape]).unwrap();
    let after: Value = serde_json::from_str(&text).unwrap();
    let says: Vec<Value> = after["layers"].as_array().unwrap()[1..].iter().map(|l| { let m = &l["pluginMetadata"]; let f = &m["com.fraymakers.FraymakersMetadata"]; json!([f["collisionBoxType"], m[META]["box"], f["index"]]) }).collect();
    assert_eq!(json!(says), json!([["NONE", "ITEM_BOX", 0], ["NONE", "ITEM_BOX", 1], ["CUSTOM_BOX_A", "HAT_BOX", 0], ["NONE", "PLOCK_BOX", 0]]));
    std::fs::write(&at, text).unwrap();
    let kinds = || -> Vec<String> { (["\"kind\":\"ITEM_BOX\"", "\"kind\":\"HAT_BOX\"", "\"kind\":\"CUSTOM_BOX_A\""]).iter().filter(|k| super::anim_json(&project, "Hero::jab", &HashMap::new()).unwrap().replace(' ', "").contains(**k)).map(|k| k[8..k.len() - 1].to_string()).collect() };
    assert_eq!(kinds(), ["ITEM_BOX", "HAT_BOX"]);
    std::fs::remove_file(dir.join("peptide.json")).unwrap();
    assert_eq!(kinds(), ["CUSTOM_BOX_A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// a custom box's point takes its kind as a box does, so no trail is given it
#[test]
fn a_custom_point_takes_its_kind() {
    let layer = |id: &str, ty: &str, says: Value| json!({ "$id": id, "type": ty, "pluginMetadata": { "com.fraymakers.FraymakersMetadata": says } });
    let entity = json!({ "animations": [{ "name": "a", "layers": ["p", "b", "n"] }],
        "layers": [layer("p", "POINT", json!({ "pointType": "CUSTOM_BOX_A" })), layer("b", "COLLISION_BOX", json!({ "collisionBoxType": "CUSTOM_BOX_C" })), layer("n", "POINT", json!({ "pointType": "AUTOLINK_POINT" }))] });
    assert_eq!(super::custom_kinds(&entity), json!({ "a": ["CUSTOM_BOX_A", "CUSTOM_BOX_C"] }));
}

/// the format table reads, every place is under a place it lists, and a text found elsewhere in
/// the file is found at a place the table has
#[test]
fn the_format_table_names_places_it_has() {
    let table: serde_json::Value = serde_json::from_str(&ssf2_converter::mappings::strip_jsonc(include_str!("../fraytools_format.jsonc"))).unwrap();
    let kinds = table.as_object().unwrap();
    assert!(["entity", "manifest", "meta", "fraytools", "palettes"].iter().all(|k| kinds.contains_key(*k)));
    for (kind, places) in kinds {
        let places = places.as_object().unwrap();
        for (place, takes) in places {
            if let Some((above, _)) = place.rsplit_once('/') { assert!(places.contains_key(above), "{kind}: {place} is under a place not listed"); }
            match takes {
                serde_json::Value::Array(texts) => assert!(texts.iter().all(|t| t.is_string()), "{kind}: {place}"),
                serde_json::Value::String(t) if t.starts_with('=') => assert!(places.contains_key(&t[1..]), "{kind}: {place} finds its texts at {t}"),
                serde_json::Value::String(t) => assert!(t == "@id" || t.split('|').all(|x| ["object", "array", "string", "number", "boolean", "null"].contains(&x)), "{kind}: {place} takes {t}"),
                _ => panic!("{kind}: {place}"),
            }
        }
    }
}

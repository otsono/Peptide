//! a movie with nothing in it, not even code, converted under a given name: the project it becomes
//! is whole, and what is missing is reported

use crate::common::Project;

/// one empty frame, converted as `id`
fn convert(id: &str) -> Project {
    let size = swf::Rectangle { x_min: swf::Twips::ZERO, x_max: swf::Twips::from_pixels(400.0), y_min: swf::Twips::ZERO, y_max: swf::Twips::from_pixels(400.0) };
    let header = swf::Header { compression: swf::Compression::None, version: 10, stage_size: size, frame_rate: swf::Fixed8::from_f32(30.0), num_frames: 1 };
    let mut movie = Vec::new();
    swf::write_swf(&header, &[swf::Tag::ShowFrame], &mut movie).unwrap();
    Project::convert(&[(id, &movie)], |o| o.name = Some(id.into()))
}

/// every file a project of one fighter has. `Script.hx` is made of the fighter's own code, of
/// which there is none: only its notes are written, and the log says so
#[test]
fn an_empty_movie_becomes_a_whole_project() {
    let p = convert("nobody");
    for f in ["nobody.fraytools", "library/manifest.json", "library/manifest.json.meta", "library/entities/Nobody.entity", "library/costumes.palettes", "library/costumes.palettes.meta"] {
        assert!(p.has(&format!("nobody/{f}")), "{f}");
    }
    let scripts: Vec<_> = p.listed("nobody/library/scripts/Nobody").into_iter().collect();
    assert_eq!(scripts, ["AiScript.hx", "AiScript.hx.meta", "AnimationStats.hx", "AnimationStats.hx.meta", "CharacterStats.hx", "CharacterStats.hx.meta", "HitboxStats.hx", "HitboxStats.hx.meta", "Script.hx.meta"]);

    let log = p.json("nobody/conversion_log.json");
    assert_eq!(log["character"], "nobody");
    assert_eq!((&log["ssf2_only"], &log["unknown"]), (&serde_json::json!([]), &serde_json::json!([])));
    let warned: Vec<&str> = log["validation_warnings"].as_array().unwrap().iter().filter_map(|w| w.as_str()).collect();
    assert_eq!(warned, ["attacks map is empty — extractor produced no attack data", "no fighter script: the package declares no fighter"]);
}

/// every name the engine looks up as it loads the fighter is one a file of the project goes by
#[test]
fn the_manifest_names_files_that_exist() {
    let p = convert("nobody");
    let m = p.json("nobody/library/manifest.json");
    let c = m["content"].as_array().unwrap().iter().find(|c| c["type"] == "character").expect("the fighter");
    assert_eq!(c["id"], "nobody");
    let meta = |f: &str| p.json(&format!("nobody/library/{f}.meta"))["id"].clone();
    for (field, file) in [("objectStatsId", "scripts/Nobody/CharacterStats.hx"), ("animationStatsId", "scripts/Nobody/AnimationStats.hx"), ("hitboxStatsId", "scripts/Nobody/HitboxStats.hx"), ("scriptId", "scripts/Nobody/Script.hx"), ("costumesId", "costumes.palettes")] {
        assert!(c[field].is_string());
        assert_eq!(c[field], meta(file), "{field}");
    }
    let ai = m["content"].as_array().unwrap().iter().find(|x| x["id"] == c["aiId"]).expect("its ai");
    assert_eq!(ai["scriptId"], meta("scripts/Nobody/AiScript.hx"));
    assert_eq!(p.json("nobody/library/entities/Nobody.entity")["id"], "nobody");
}

/// an id's underscores are left out of its files' names, the entity's and the folder's alike
#[test]
fn an_ids_files_go_by_one_name() {
    let p = convert("two_words");
    assert!(p.has("two_words/library/entities/Twowords.entity"));
    assert!(p.has("two_words/library/scripts/Twowords/CharacterStats.hx"));
    assert_eq!(p.listed("two_words/library/scripts").len(), 1);
}

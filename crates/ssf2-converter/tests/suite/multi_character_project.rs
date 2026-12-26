//! a package of several fighters becomes one project holding them all, each under its own names

use crate::common::{self, Project};
use std::collections::BTreeSet;

const WHO: [(&str, &str); 3] = [("zed", "Zed"), ("alpha_two", "AlphaTwo"), ("giant_morph", "GiantMorph")];

#[test]
fn several_fighters_make_one_project() {
    let p = common::trio();
    assert!(p.summary.multi_char);
    assert_eq!(p.summary.characters, ["zed", "alpha_two", "giant_morph"], "in the order the package lists them");
    let outside: Vec<_> = p.files.keys().filter(|k| !k.starts_with("zed/")).collect();
    assert!(outside.is_empty(), "written outside the one project: {outside:?}");
    let projects: Vec<_> = p.files.keys().filter(|k| k.ends_with(".fraytools")).collect();
    assert_eq!(projects, ["zed/zed.fraytools"]);
    for (_, name) in WHO {
        assert!(p.has(&format!("zed/library/entities/{name}.entity")), "{name}.entity");
        for f in ["CharacterStats.hx", "AnimationStats.hx", "HitboxStats.hx", "Script.hx", "AiScript.hx"] {
            assert!(p.has(&format!("zed/library/scripts/{name}/{f}")), "{name}/{f}");
        }
    }
    // (only the first states a picture)
    let menus: BTreeSet<_> = p.listed("zed/library/entities").into_iter().filter(|n| n.contains("Menu")).collect();
    assert_eq!(menus, BTreeSet::from(["Zed_Menu.entity"]));
}

/// files a project has one of per fighter: the first's name is plain, the next ones' numbered
/// before the extension; a palette's picture is named by its fighter
#[test]
fn each_fighters_costumes_have_their_own_file() {
    let p = common::trio();
    let costumes: BTreeSet<_> = p.listed("zed/library").into_iter().filter(|n| n.contains("palettes")).collect();
    assert_eq!(costumes, BTreeSet::from(["costumes.palettes", "costumes.palettes.meta", "costumes2.palettes", "costumes2.palettes.meta", "costumes3.palettes", "costumes3.palettes.meta"]));
    let previews: BTreeSet<_> = p.listed("zed/library/sprites").into_iter().filter(|n| n.contains("palette_preview") && n.ends_with(".png")).collect();
    assert_eq!(previews, BTreeSet::from(["zed_palette_preview.png", "alpha_two_palette_preview.png", "giant_morph_palette_preview.png"]));
    // each file is the fighter's it is numbered for: the manifest's id for its costumes is that file's
    let meta = |n: &str| p.json(&format!("zed/library/{n}.palettes.meta"))["id"].clone();
    assert_eq!([meta("costumes"), meta("costumes2"), meta("costumes3")], ["zedCostumes", "alpha_twoCostumes", "giant_morphCostumes"]);
}

#[test]
fn the_manifest_and_the_log_list_every_fighter() {
    let p = common::trio();
    let m = p.json("zed/library/manifest.json");
    assert_eq!(m["resourceId"], "zed");
    let content = m["content"].as_array().unwrap();
    let chars: Vec<_> = content.iter().filter(|c| c["type"] == "character").collect();
    assert_eq!(chars.len(), 3);
    for (c, (id, _)) in chars.iter().zip(WHO) {
        assert_eq!(c["id"], id);
        assert_eq!(c["metadata"]["ui"]["entityId"], format!("{id}_menu"));
        for (field, suffix) in [("objectStatsId", "CharacterStats"), ("animationStatsId", "AnimationStats"), ("hitboxStatsId", "HitboxStats"), ("scriptId", "Script"), ("aiId", "Ai"), ("costumesId", "Costumes")] {
            assert_eq!(c[field], format!("{id}{suffix}"), "{id} {field}");
        }
    }
    let ids: Vec<&str> = content.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), ids.iter().collect::<BTreeSet<_>>().len(), "an id is listed twice: {ids:?}");
    // the shots, without the name of the fighter that throws them
    let shots: BTreeSet<_> = content.iter().filter(|c| c["type"] == "projectile").map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(shots, BTreeSet::from(["puffProjectile", "gustProjectile", "gustblueProjectile"]));

    let log = p.json("zed/conversion_log.json");
    assert_eq!(log["project"], "zed");
    assert_eq!(log["characters"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), ["zed", "alpha_two", "giant_morph"]);
}

/// several fighters' sounds are in a folder each; one fighter's lie in the one folder
#[test]
fn sounds_are_in_a_folder_per_fighter() {
    let p = common::trio();
    assert_eq!(p.listed("zed/library/audio"), BTreeSet::from(["zed", "alpha_two", "giant_morph"]));
    for (id, _) in WHO {
        let own = p.listed(&format!("zed/library/audio/{id}"));
        assert!(own.contains(&*format!("{id}_hit.wav")) && own.contains(&*format!("{id}_hit.wav.meta")), "{id}: {own:?}");
    }
    let one = common::hero().listed("hero/library/audio");
    assert_eq!(one, BTreeSet::from(["_ssf2_placeholder.wav", "_ssf2_placeholder.wav.meta", "hero_swing.wav", "hero_swing.wav.meta"]));
}

/// `--per-character-projects`: a project for each
#[test]
fn a_project_each_when_asked() {
    let p = Project::convert(&[("zed", common::trio_package())], |o| o.per_character_projects = true);
    assert!(!p.summary.multi_char);
    for (id, name) in WHO {
        for f in [format!("{id}.fraytools"), "library/manifest.json".into(), "conversion_log.json".into(), format!("library/entities/{name}.entity"), format!("library/scripts/{name}/Script.hx"), format!("library/audio/{id}_hit.wav")] {
            assert!(p.has(&format!("{id}/{f}")), "{id}/{f}");
        }
        let m = p.json(&format!("{id}/library/manifest.json"));
        assert_eq!(m["content"].as_array().unwrap().iter().filter(|c| c["type"] == "character").map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), [id]);
        assert_eq!(p.json(&format!("{id}/conversion_log.json"))["character"], id);
    }
}

/// whatever order they come in, a shot is written for the fighter that throws it: in its colours,
/// with its damage
#[test]
fn a_shot_is_its_own_fighters_in_any_order() {
    let [zed, two, morph] = common::trio_fighters();
    let turned = Project::convert(&[("zed", &test_content::fighters(&[morph, two, zed]))], |_| {});
    for p in [common::trio(), &turned] {
        let who: Vec<&str> = p.summary.characters.iter().map(String::as_str).collect();
        for (shot, file, by, damage) in [("puff", "Puff", "zed", 6), ("gust", "Gust", "giant_morph", 13), ("gustblue", "GustBlue", "giant_morph", 14)] {
            let at = who.iter().position(|w| *w == by).unwrap();
            let costumes = p.json(&format!("{}/library/costumes{}.palettes", who[0], if at == 0 { String::new() } else { (at + 1).to_string() }));
            assert_eq!(costumes["id"], format!("{by}Costumes"));
            let entity = p.json(&format!("{}/library/entities/{shot}Projectile.entity", who[0]));
            assert_eq!(entity["paletteMap"]["paletteCollection"], costumes["guid"], "{shot}, in {who:?}");
            let hits = p.text(&format!("{}/library/scripts/Projectile/{file}HitboxStats.hx", who[0]));
            assert!(hits.contains(&format!("damage: {damage},")), "{shot}, in {who:?}:\n{hits}");
        }
    }
}

//! a fighter that says it is another form of one in its package (its `normalStats_id`) is
//! converted beside it, marked as a form of it, with its own shots

use crate::common;

#[test]
fn a_form_is_converted_beside_its_fighter() {
    let p = common::trio();
    // (its getter is `getGiant_Morph`: the id keeps the underscore, the files do not)
    for f in ["CharacterStats.hx", "AnimationStats.hx", "HitboxStats.hx", "Script.hx", "AiScript.hx"] {
        assert!(p.has(&format!("zed/library/scripts/GiantMorph/{f}")), "{f}");
        assert!(p.has(&format!("zed/library/scripts/GiantMorph/{f}.meta")), "{f}.meta");
    }
    assert!(p.has("zed/library/entities/GiantMorph.entity"));
    assert!(p.files.keys().all(|k| k.starts_with("zed/")), "one project for all of them");
    let stats = p.text("zed/library/scripts/GiantMorph/CharacterStats.hx");
    let banner: String = stats.lines().take_while(|l| l.starts_with("//")).collect::<Vec<_>>().join("\n");
    assert!(banner.contains("TRANSFORMATION FORM") && banner.contains("form of\n// `zed` (SSF2 source: Main::getGiant_Morph)"), "{banner}");
    assert!(!p.text("zed/library/scripts/Zed/CharacterStats.hx").contains("TRANSFORMATION FORM"), "the fighter itself is no form");
    let log = p.json("zed/conversion_log.json");
    let source = &log["characters"][2]["ssf2_source"];
    assert_eq!(source["parent_normal_stats_id"], "zed");
    assert_eq!(source["source_method"], "Main::getGiant_Morph");
    assert!(source["note"].is_string());
    assert!(log["characters"][0]["ssf2_source"].get("parent_normal_stats_id").is_none());
}

/// each fighter's shots carry the damage that fighter states for them
#[test]
fn a_forms_shots_are_its_own() {
    let p = common::trio();
    for (name, damage) in [("Puff", 6), ("Gust", 13), ("GustBlue", 14)] {
        let hits = p.text(&format!("zed/library/scripts/Projectile/{name}HitboxStats.hx"));
        assert_eq!(hits.matches(&format!("damage: {damage}, angle: 45,")).count(), 3, "{name}:\n{hits}");
        assert_eq!(hits.matches("damage: ").count(), 3, "{name}:\n{hits}");
    }
    let jab = |who: &str| p.text(&format!("zed/library/scripts/{who}/HitboxStats.hx")).lines().find(|l| l.contains("hitbox0")).unwrap().to_string();
    assert!(jab("GiantMorph").contains("damage: 17,") && jab("Zed").contains("damage: 4,"), "{}\n{}", jab("GiantMorph"), jab("Zed"));
}

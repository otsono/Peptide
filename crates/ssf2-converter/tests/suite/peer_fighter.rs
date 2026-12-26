//! a second fighter in a package that has no class of its own, only what the package's getter
//! states: it converts whole, as itself, with nothing of the first one's

use crate::common;

const AT: &str = "zed/library/scripts/AlphaTwo";

#[test]
fn a_fighter_without_a_class_converts_whole() {
    let p = common::trio();
    let stats = p.text(&format!("{AT}/CharacterStats.hx"));
    assert!(stats.contains("getContent(\"alpha_two\")") && stats.contains("weight: 120,"), "{stats}");
    // (the damage its own getter states; the first fighter's is 4)
    let hits = p.text(&format!("{AT}/HitboxStats.hx"));
    let jab = hits.lines().skip_while(|l| !l.contains("jab1: {")).nth(1).unwrap_or_default();
    assert!(jab.contains("damage: 23, angle: 70,"), "{jab}");
    let anims = p.text(&format!("{AT}/AnimationStats.hx"));
    for a in ["stand", "jab1", "special_up"] { assert!(anims.contains(&format!("{a}: {{")), "no {a} in\n{anims}"); }
    // its clips' code, on its own sound
    let entity = p.text("zed/library/entities/AlphaTwo.entity");
    assert!(entity.contains("getContent(\\\"alpha_two_hit\\\")") && !entity.contains("zed_hit"), "its jab plays its own sound");
    assert!(p.has(&format!("{AT}/AiScript.hx")));
}

/// the first fighter's names are nowhere in its scripts, and it is no form of it
#[test]
fn a_peer_is_no_form_of_the_first() {
    let p = common::trio();
    for (path, text) in p.texts() {
        if path.starts_with(AT) { assert!(!text.contains("zed"), "{path} speaks of the other fighter:\n{text}"); }
    }
    assert!(!p.text(&format!("{AT}/CharacterStats.hx")).contains("TRANSFORMATION FORM"));
    let log = p.json("zed/conversion_log.json");
    assert_eq!(log["characters"][1]["id"], "alpha_two");
    let source = &log["characters"][1]["ssf2_source"];
    assert_eq!(source["source_method"], "Main::getAlpha_Two");
    assert_eq!(source["package_id"], "zed");
    assert!(source.get("parent_normal_stats_id").is_none(), "{source}");
}

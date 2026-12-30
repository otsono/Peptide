//! A projectile is written as plain Fraymakers code: a charge read off its owner, listeners for what
//! it meets, jumps by label, a sound, its end. One of several states hits in each as that state states.

use crate::crafty::crafty;

#[test]
fn a_dart_is_plain_fraymakers_code() {
    let p = crafty();
    assert_eq!(p.json("crafty/port_report.json")["projectile_gaps"], serde_json::json!({ "crafty_bomb": [], "crafty_dart": [] }));
    let script = p.text("crafty/library/scripts/Projectile/CraftyDartScript.hx");
    for runtime in ["PeptideRuntime", "AS3.", "DATA."] { assert!(!script.contains(runtime), "the dart's script names {runtime}, which nothing defines"); }
    let body = |name: &str| {
        let lines: Vec<&str> = script.lines().skip_while(|l| !l.starts_with(&format!("function {name}("))).take_while(|l| *l != "}").collect();
        assert!(!lines.is_empty(), "no {name} in\n{script}");
        lines[1..].iter().map(|l| l.trim()).collect::<Vec<_>>()
    };
    // what its owner held, over the most the move holds, is how much harder it hits
    let first = body("frame1");
    assert_eq!(first[0], "var v1 = self.getOwner();");
    assert_eq!(first[1], "var v2 = v1 == null || v1.isDisposed() || v1.exports.held == null ? null : v1.exports.held.get();");
    assert_eq!(first[2], "dmg.set(dmg.get() + 10 * (v2 / (v1 == null || v1.getAnimationStatsMetadata() == null ? null : v1.getAnimationStatsMetadata().chargetime_max)));");
    assert_eq!(first[3], "writeBox(0, 0, { damage: dmg.get() });");
    // each thing it meets, listened for once; hits it lands as it is made are heard too
    let listens = |event: &str, f: &str| format!("self.addEventListener({event}, {f}, {{ persistent: true }});");
    assert_eq!(first[4..], [
        listens("GameObjectEvent.HIT_DEALT", "toVanish"), "heardEarly(GameObjectEvent.HIT_DEALT, toVanish);".into(),
        listens("GameObjectEvent.SHIELD_HIT_DEALT", "toVanish"), "heardEarly(GameObjectEvent.SHIELD_HIT_DEALT, toVanish);".into(),
        listens("EntityEvent.COLLIDE_WALL", "toVanish"), listens("EntityEvent.COLLIDE_FLOOR", "toStick"), "toStickListening.set(true);".into(),
    ]);
    assert_eq!(body("toVanish"), ["playStart(\"vanish\");"]);
    assert_eq!(body("toStick"), ["self.removeEventListener(EntityEvent.COLLIDE_FLOOR, toStick);", "toStickListening.set(false);", "self.setXSpeed(0);", "playStart(\"stuck\");"]);
    // round again until its twentieth turn, a sound as it goes, and its end
    let round = body("frame4");
    assert_eq!((round[0], round[1], round[3], round[4]), ("turns.inc();", "if (turns.get() < 20) {", "} else {", "playStart(\"vanish\");"));
    assert!(round[2].contains("self.playFrameLabel(\"fly\");"), "{round:?}");
    assert_eq!(body("frame7"), ["AudioClip.play(self.getResource().getContent(\"crafty_ping\"));"]);
    assert_eq!(body("frame9"), ["self.kill();"]);
    // it flies as its declaration says, 11 a frame at 0.65, for its 90 frames at two to one
    assert!(body("initialize").contains(&"self.setXSpeed(7.15);"));
    assert!(script.contains("var life = self.makeInt(180);"));
}

/// the bomb is stated to hit for 5 as it lies and for 12 and 2 as it is thrown
#[test]
fn each_state_of_a_projectile_hits_as_it_states() {
    let script = test_content::script::Script::new();
    let text = crafty().text("crafty/library/scripts/Projectile/CraftyBombHitboxStats.hx");
    script.module("stats", &text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let damages: Vec<(String, Vec<f64>)> = ["projectileIdle", "projectileActive"].iter().map(|a| {
        let at = text.lines().skip_while(|l| l.trim() != format!("{a}: {{")).nth(1).unwrap_or_else(|| panic!("no {a} in\n{text}"));
        (a.to_string(), regex::Regex::new(r"hitbox\d: \{ [^{}]*?\bdamage: ([\d.]+)").unwrap().captures_iter(at).map(|c| c[1].parse().unwrap()).collect())
    }).collect();
    assert_eq!(damages, [("projectileIdle".to_string(), vec![5.0]), ("projectileActive".to_string(), vec![12.0, 2.0])]);
}

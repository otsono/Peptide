//! A fighter is written as plain Fraymakers code: its own class runs as the fighter, its clips'
//! frame scripts are its functions, and the rules the source's engine plays every fighter by are
//! `runtime/native/fighter_rules.hx`. Nothing a fighter does here is left out.

use crate::common::{self, Project};
use crate::crafty;
use test_content::Fighter;

/// what the port says it left out, of the fighter and of what it fires
pub fn gaps(p: &Project, id: &str) -> Vec<String> {
    let report = p.json(&format!("{id}/port_report.json"));
    let own = report["gaps"].as_array().unwrap_or_else(|| panic!("{id}: no gaps in {report}"));
    own.iter().chain(report["projectile_gaps"].as_object().unwrap().values().flat_map(|v| v.as_array().unwrap())).map(|v| v.as_str().unwrap().to_string()).collect()
}

/// the code on the frames of an animation, by the engine frame (from 0) each starts on
pub fn frames(p: &Project, entity: &str, anim: &str) -> Vec<(u64, String)> {
    let e = p.json(entity);
    let of = |list: &str, id: &str| e[list].as_array().unwrap().iter().find(|x| x["$id"] == id).unwrap_or_else(|| panic!("no {id} in {list}")).clone();
    let a = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap_or_else(|| panic!("no {anim}"));
    let layers = a["layers"].as_array().unwrap().iter().map(|l| of("layers", l.as_str().unwrap()));
    let mut out = vec![];
    for l in layers.filter(|l| l["type"] == "FRAME_SCRIPT") {
        let mut at = 0;
        for k in l["keyframes"].as_array().unwrap() {
            let k = of("keyframes", k.as_str().unwrap());
            if let Some(c) = k["code"].as_str().filter(|c| !c.is_empty()) { out.push((at, c.to_string())); }
            at += k["length"].as_u64().unwrap();
        }
    }
    out
}

/// what every converted fighter's script holds to, whatever the fighter does
#[track_caller]
pub fn plain(p: &Project, id: &str, name: &str) -> String {
    assert_eq!(gaps(p, id), Vec::<String>::new(), "{id} leaves something out");
    script(p, id, name)
}

#[track_caller]
pub fn script(p: &Project, id: &str, name: &str) -> String {
    let text = p.text(&format!("{id}/library/scripts/{name}/Script.hx"));
    for runtime in ["PeptideRuntime", "AS3.", "DATA.", "Fighters.", "Attacks."] { assert!(!text.contains(runtime), "{id}'s script names {runtime}, which nothing defines"); }
    // everything it listens with from its start is there to be told
    let start: Vec<&str> = text.lines().skip_while(|l| *l != "function initialize() {").take_while(|l| *l != "}").collect();
    assert!(!start.is_empty(), "{id} has no initialize");
    for l in start.iter().filter(|l| l.trim_start().starts_with("self.addEventListener(")) {
        let told = l.split(", ").nth(1).unwrap_or("").trim_end_matches(");");
        assert!(told.starts_with("function(") || text.contains(&format!("function {told}(")), "{id} listens with `{told}`, which it does not have");
    }
    text
}

/// the lines, in this order, one right under the other
#[track_caller]
fn has(text: &str, lines: &str) { assert!(text.contains(lines), "no\n{lines}\nin\n{text}"); }

#[test]
fn small_fighters_leave_nothing_out() {
    let hero = plain(common::hero(), "hero", "Hero");
    // its field and its update, every other frame
    has(&hero, "\tif (frames.get() % 2 == 1) {\n\t\tif (fuel.get() < 100 && self.isOnFloor()) {\n\t\t\tfuel.set(fuel.get() + 0.5);\n\t\t}\n\t}\n}\n");
    assert_eq!(gaps(common::trio(), "zed"), Vec::<String>::new());
}

#[test]
fn a_fighters_class_is_its_script() {
    let text = plain(crafty::crafty(), "crafty", "Crafty");
    // the source's own say over a hit: a throw's box and the foe held, told as a box connects
    has(&text, "\tself.addEventListener(GameObjectEvent.HITBOX_CONNECTED, throwBoxConnected, { persistent: true });\n");
    has(&text, "stats.metadata.bypassGrabbed == true) || (!held && stats.metadata.bypassNonGrabbed == true)) stats.disabled = true;");
    // its start: the helper it makes, its listeners, what it keeps by name
    has(&text, "\tcounts_new(MOST);\n\tself.addEventListener(GameObjectEvent.HIT_DEALT, onHit, { persistent: true });\n\tself.addEventListener(GameObjectEvent.HIT_RECEIVED, onHurt, { persistent: true });\n\tself.addEventListener(EntityEvent.STATE_CHANGE, onState, { persistent: true });\n\theld2.set(0);\n");
    // the helper's class, under the field that keeps it, asked once where it answers
    has(&text, "function counts_new(?arg0) {\n\tcounts_most.set(arg0);\n}");
    has(&text, "\thits.inc();\n\tif (counts_add(1)) {\n");
    has(&text, "function counts_add(?arg0) {\n\tcounts_now.set(counts_now.get() + arg0);\n\tif (counts_now.get() >= counts_most.get()) {\n\t\tcounts_now.set(0);\n\t\treturn true;\n\t} else {\n\t\treturn false;\n\t}\n}");
    // a map walked by its keys, and a switch with two values to a case
    has(&text, "\t\tif (v3 != null) for (k4 in v3.keys()) {\n\t\t\tvar v2 = k4;\n\t\t\tv1 = Std.int(v1 + tally.get().get(Std.string(v2)));\n\t\t}\n");
    has(&text, "\t\tif (v4 == 5 || v4 == 6) {\n\t\t\tself.updateAnimationStats({ bodyStatus: BodyStatus.INTANGIBLE });\n\t\t} else if (v4 == 9) {\n\t\t\tself.updateAnimationStats({ bodyStatus: BodyStatus.NONE });\n\t\t\thits.set(0);\n\t\t}\n");
    // a stat it changes, by the share its declared one changes; and the states it tests for
    has(&text, "\tif (self.getDamage() > 80 && !angry.get()) {\n\t\tangry.set(true);\n\t\tself.updateCharacterStats({ gravity: engineStat(\"gravity\") * 1.1 / 1.3 });\n\t}\n");
    has(&text, "\tif (self.inState(CState.LAND) || self.inState(CState.KO)) {\n\t\tcounts_now.set(0);\n\t}\n\tif (passes(counts_last())) {\n\t\thits.set(0);\n\t}\n");
}

#[test]
fn a_moves_code_is_on_its_frames() {
    let p = crafty::crafty();
    let text = plain(p, "crafty", "Crafty");
    let on = |anim: &str| frames(p, "crafty/library/entities/Crafty.entity", anim);
    let is = |anim: &str, want: &[(u64, &str)]| assert_eq!(on(anim), want.iter().map(|(at, c)| (*at, c.to_string())).collect::<Vec<_>>(), "{anim}");
    // (a frame of the source is two here: what is on its fourth is on the seventh)
    // the sound its declaration names
    is("jab1", &[
        (2, "AudioClip.play(self.getResource().getContent(\"crafty_ping\"));"),
    ]);
    // a charge let go, 20 out and 28 up at 1.3
    is("special_neutral", &[
        (0, "held.set(0);"),
        (6, "hold();"),
        (10, "var shot = match.createProjectile(self.getResource().getContent(\"craftydartProjectile\"), self);\nshot.setX(self.getX() + self.flipX(26));\nshot.setY(self.getY() - 36.4);\nheld2.set(0);"),
    ]);
    // a dash at 12 a frame, 7.8 here
    is("special_side", &[
        (0, "dashing.set(false);\nCommon.setIASA(false);"),
        (6, "dashing.set(true);\nself.setXSpeed(self.flipX(self.isFacingRight() ? 7.8 : -7.8));\nself.addEventListener(EntityEvent.COLLIDE_WALL, toWall);\nself.addEventListener(GameObjectEvent.HIT_DEALT, toHit);"),
        (14, "self.playFrameLabel(\"bounce\");"),
        (16, "Common.setIASA(true);"),
    ]);
    // a timer of 5 turns, the first at once, held while a hit holds it
    is("special_up", &[
        (0, "foe.set(null);"),
        (2, "foe.set(nearest());\nself.removeTimer(followTimer.get());\nfollowTimerLeft.set(4);\nfollowTimer.set(self.addTimer(2, 4, function() {\n\tfollowTimerLeft.dec();\n\tif (followTimerLeft.get() == 0) followTimer.set(-1);\n\tfollow();\n}, { pauseCondition: function() { return self.getHitstop() > 0; } }));\nfollow();\nself.setYSpeed(-9.1);"),
        (14, "self.removeTimer(followTimer.get());\nfollowTimer.set(-1);"),
        (16, "self.toState(CState.FALL_SPECIAL);"),
    ]);
    // what it reflects is told
    is("special_down", &[
        (0, "self.addEventListener(GameObjectEvent.REFLECTBOX_CONNECTED, turned);"),
        (8, "var shot = match.createProjectile(self.getResource().getContent(\"craftybombProjectile\"), self);\nshot.setX(self.getX() + self.flipX(13));\nshot.setY(self.getY() - 26);"),
    ]);
    // a landing listened for, and no longer
    is("aerial_neutral", &[
        (0, "self.addEventListener(GameObjectEvent.LAND, toLand);"),
        (14, "self.removeEventListener(GameObjectEvent.LAND, toLand);\nself.endAnimation();"),
    ]);
    // a box changed as it is out, its hits again, an effect of its own
    is("tilt_forward", &[
        (6, "self.updateHitboxStats(0, { damage: 11, baseKnockback: 25.2, hitstop: 8, selfHitstop: 6 });\nself.reactivateHitboxes();\nmatch.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(\"crafty_spark\"), animation: \"active\", scaleX: 1.95, scaleY: 1.3, x: 28.6, y: -36.4 }), self);"),
    ]);
    // what those frames name is in the script: a wall ends the dash, a hit bounces it (6 up, 3.9 here)
    has(&text, "function toWall(?event) {\n\tself.removeEventListener(EntityEvent.COLLIDE_WALL, toWall);\n\tdashing.set(false);\n\tself.setXSpeed(0);\n\tself.playFrameLabel(\"bounce\");\n}");
    has(&text, "function toHit(?event) {\n\tif (event.data.foe != null && dashing.get()) {\n\t\tself.setYSpeed(-3.9);\n");
    has(&text, "\tif (controls.SPECIAL && held.get() < 45) {\n\t\theld.inc();\n\t\theld2.set(held.get());\n\t\tself.playFrameLabel(\"holding\");\n\t} else {\n\t\tself.playFrameLabel(\"fire\");\n\t}\n");
    has(&text, "\trecover(2);\n\tself.removeEventListener(GameObjectEvent.REFLECTBOX_CONNECTED, turned);\n");
    has(&text, "\tfor (k8 in keysIn(fighters)) {\n\t\tvar v3 = fighters[k8];\n\t\tif (!(v3 == null || v3.getUid() == self.getUid())) {\n");
}

/// a call nothing answers is left out where it stands, and said
#[test]
fn what_cannot_be_written_is_said() {
    let p = Project::convert(&[("crafty", &crafty::package("self.frobnicate(3);\nself.setYSpeed(-2);"))], |_| {});
    assert_eq!(gaps(&p, "crafty"), ["not ported: calls frobnicate, which has no row in native_calls.jsonc"]);
    let jab = frames(&p, "crafty/library/entities/Crafty.entity", "jab1");
    assert_eq!(jab[0], (0, "// (not ported: calls frobnicate, which has no row in native_calls.jsonc)\nself.setYSpeed(-1.3);".to_string()));
    assert_eq!(p.summary.left_out, ["calls frobnicate, which Fraymakers has nothing for"]);
    assert!(crafty::crafty().summary.left_out.is_empty());
    // a state no fighter here has, a call that does nothing here, and an effect no file has (which is named as missing)
    let p = Project::convert(&[("crafty", &crafty::package("self.setState(CState.DEAD);\nself.startFinalCutscene(1);\nself.attachEffect(\"nobody_spark\");"))], |_| {});
    let (state, scene) = ("puts itself in its DEAD state, which this engine's fighters have none of", "startFinalCutscene: a final smash cutscene asked of another fighter");
    assert_eq!(gaps(&p, "crafty"), [state, scene, "the effect nobody_spark it shows, which has no art here"]);
    assert_eq!(p.summary.left_out, [state.replace("this engine's", "Fraymakers'").as_str(), scene]);
    assert!(p.summary.missing.borrowed.iter().any(|b| b == "nobody_spark"), "{:?}", p.summary.missing);
}

/// a report's gaps are said once each, with where or in how many places, but for what is named as missing
#[test]
fn equal_gaps_are_said_once() {
    let dir = tempfile::tempdir().unwrap();
    let said = |report: serde_json::Value| {
        std::fs::write(dir.path().join("port_report.json"), report.to_string()).unwrap();
        ssf2_converter::convert::left_out(dir.path(), &ssf2_converter::Missing { borrowed: vec!["boom".into()], ..Default::default() })
    };
    let jump = "not ported: calls leap, which has no row in native_calls.jsonc";
    assert_eq!(said(serde_json::json!({ "gaps": [jump, "the sound boom it plays: no package carries it"], "projectile_gaps": { "ball": [jump], "dart": ["reads its box's zap, which this engine keeps none of"] },
        "projectiles": ["ball", "dart"], "unplaced": ["glow"], "items_without_own_code": { "bat": "no class" } })),
        ["calls leap, which Fraymakers has nothing for (in 2 places)", "reads its box's zap, which Fraymakers keeps none of (dart)", "its own code is not written: no class (bat)"]);
    // (a stage's: an object that is not written says why itself)
    assert_eq!(said(serde_json::json!({ "gaps": ["its object crab is not written (its gaps say why)"], "objects": { "crab": { "gaps": ["not written: it has no clip"] } }, "projectiles": { "claw": { "gaps": [] } } })),
        ["not written: it has no clip (crab)"]);
    assert!(said(serde_json::json!({ "gaps": [] })).is_empty());
}

/// an effect whose clip has nothing in it to draw is warned of
#[test]
fn an_effect_that_shows_nothing_is_said() {
    let hero = Fighter::hero().edit(|f| f.of("a").code.push((3, "self.attachEffect(\"hero_smoke\");\nself.attachEffect(\"hero_spark\");".into())));
    let package = test_content::fighters_with(&[hero], |parts, _| {
        for f in &mut parts.clips.iter_mut().find(|c| c.class.as_deref() == Some("hero_smoke")).unwrap().frames { f.clear(); }
    });
    let warnings = Project::convert(&[("hero", &package)], |_| {}).summary.warnings;
    assert!(warnings.iter().any(|w| w == "hero: nothing could be drawn from the clips of its effects hero_smoke, so they show nothing"), "{warnings:?}");
}

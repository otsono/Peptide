//! what a box states beyond its launch: `boxer`, whose boxes state it and whose code writes it, and
//! the stats this engine is given for it.

use crate::common::Project;
use crate::native_fighters::{frames, gaps};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use test_content::{script::Script, Fighter, Move, Shot};

/// its shot, whose class writes one of its boxes
const SHOT: &str = r#"package {
	public class BoxerShot extends SSF2Projectile {
		public function BoxerShot(arg0:*) {
			super(arg0);
		}
		override public function initialize():void {
			this.updateAttackBoxStats(1, { damage: 8 });
		}
	}
}
"#;

/// boxer converted: its files are under `boxer/`
pub fn boxer() -> &'static Project {
    static ONE: OnceLock<Project> = OnceLock::new();
    ONE.get_or_init(|| {
        let front = [10.0, -36.0, 34.0, -20.0];
        let of = |d: u32, more: &str| format!("{{ damage: {d}, direction: 45, power: 40, kbConstant: 60{more} }}");
        // each write on a frame of its own, from the third
        let coded = |label: &str, writes: &[&str]| writes.iter().enumerate()
            .fold(Move::new(label, writes.len() + 4).boxed("attackBox", front, 2, 5), |m, (k, w)| m.coded(k + 2, &format!("self.updateAttackBoxStats(1, {w});")))
            .coded(writes.len() + 3, "self.endAttack();");
        let smash = |label: &str| Move::new(label, 9).labelled(0, "charging").labelled(3, "attack").boxed("attackBox", front, 5, 6)
            .coded(0, "xframe = \"charging\";").coded(2, "gotoAndPlay(\"charging\");").coded(3, "xframe = \"attack\";").coded(8, "self.endAttack();");
        let moves = [
            ("a", coded("a", &[]), of(8, ", shieldDamage: 20, sdiDistance: 0")),
            ("a_forward_tilt", coded("a_forward_tilt", &["{ damage: 16 }", "{ damage: self.getDamage() }", "{ power: 50 }"]), of(8, ", shieldDamage: 20")),
            ("a_up_tilt", coded("a_up_tilt", &["{ shieldDamage: 30 }", "{ damage: 10, shieldDamage: 25 }", "{ damage: 10, shieldDamage: -1 }", "{ damage: 12 }"]), of(8, "")),
            ("a_air_down", coded("a_air_down", &["{ damage: 16 }"]), of(8, ", shieldDamage: -1, pitfall: 0")),
            ("a_down", coded("a_down", &[]), of(8, ", shieldDamage: 0")),
            ("a_air_up", coded("a_air_up", &["{ pitfall: 20 }", "{ pitfall: 0 }", "{ pitfall: self.getDamage() }"]), of(8, ", pitfall: 30")),
            ("a_air_forward", coded("a_air_forward", &["{ sdiDistance: 0 }", "{ sdiDistance: self.getAttackBoxStat(1, \"sdiDistance\") / 2 }"]), of(8, ", sdiDistance: 3")),
            ("a_forwardsmash", smash("a_forwardsmash"), of(15, ", ignoreChargeDamage: true")),
            ("a_up", smash("a_up").coded(5, "self.updateAttackBoxStats(1, { ignoreChargeDamage: true, damage: 12 });").coded(6, "self.updateAttackBoxStats(1, { ignoreChargeDamage: false, damage: 14 });"), of(14, ", ignoreChargeDamage: false")),
            ("a_air", coded("a_air", &["self.isOnGround() ? { damage: 10, pitfall: 25 } : { power: 30, shieldDamage: 12, sdiDistance: 0 }"]), of(0, ", shieldDamage: 20")),
        ];
        let boxer = Fighter::hero().edit(|f| {
            (f.id, f.display) = ("boxer".into(), "Boxer".into());
            f.moves.retain(|m| moves.iter().all(|(l, _, _)| *l != m.label));
            f.moves.extend(moves.iter().map(|(_, m, _)| m.clone()));
            f.attacks = moves.iter().map(|(l, _, b)| format!("{l}: {{ chargetime_max: 30, attackBoxes: {{ attackBox: {b} }} }}")).collect::<Vec<_>>().join(", ");
            f.shots = vec![Shot { name: "shot".into(), frames: 3, class: Some(("BoxerShot".into(), SHOT.into())),
                stats: format!("width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, attack_idle: {{ attackBoxes: {{ attackBox: {} }} }}", of(4, ", shieldDamage: 20, sdiDistance: 0, pitfall: 15")) }];
        });
        Project::convert(&[("boxer", &boxer.package())], |_| {})
    })
}

/// the fields of a box in a stats file, by the animation
fn declared(file: &str, anim: &str) -> BTreeMap<String, String> {
    let text = boxer().text(&format!("boxer/library/scripts/{file}HitboxStats.hx"));
    let line = text.lines().skip_while(|l| l.trim() != format!("{anim}: {{")).nth(1).unwrap_or_else(|| panic!("no {anim} in\n{text}"));
    let line = regex::Regex::new(r"metadata: \{[^}]*\}").unwrap().replace(line, "");
    regex::Regex::new(r"\b(\w+): ([^,{} ]+)").unwrap().captures_iter(&line).map(|c| (c[1].to_string(), c[2].to_string())).collect()
}

/// what each write leaves the animation's box, in order: the last write of each frame with code
fn written(anim: &str) -> Vec<String> {
    frames(boxer(), "boxer/library/entities/Boxer.entity", anim).into_iter().map(|(_, c)| c).filter(|c| c.contains("updateHitboxStats(") || c.contains("boxWrite(")).collect()
}

#[track_caller]
fn states(file: &str, anim: &str, field: &str, want: Option<&str>) {
    assert_eq!(declared(file, anim).get(field).map(String::as_str), want, "{field} of {file}{anim}");
}

#[test]
fn it_leaves_nothing_out() { assert_eq!(gaps(boxer(), "boxer"), Vec::<String>::new()); }

/// a stat an attack, a box or a shot declares that nothing here takes is said, with how many declare
/// it; one declared as nothing (0, false), one with no counterpart to miss (`unsaid`), and one the
/// source's boxes have none of either (`zap`), are not
#[test]
fn a_declared_stat_nothing_takes_is_said() {
    let of = |more: &str| format!("{{ damage: 8, direction: 45, power: 40, kbConstant: 60, priority: 3{more} }}");
    let boxer = Fighter::hero().edit(|f| {
        (f.id, f.display) = ("boxer".into(), "Boxer".into());
        f.attacks = format!("a: {{ newStat: 5, offStat: false, attackBoxes: {{ attackBox: {} }} }}, a_air: {{ attackBoxes: {{ attackBox: {} }} }}", of(", bypassItems: true, zap: 30, poison: 0"), of(", bypassItems: true"));
        f.shots = vec![Shot { name: "shot".into(), frames: 3, class: None, stats: format!("width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, wobble: 4, attack_idle: {{ attackBoxes: {{ attackBox: {} }} }}", of("")) }];
        f.of("b").code[0].1 = "self.fireProjectile(\"boxer_shot\", 20, -28);".into();
    });
    let p = Project::convert(&[("boxer", &boxer.package())], |_| {});
    // (the sound its clip plays is in no package here)
    assert_eq!(gaps(&p, "boxer").into_iter().filter(|g| g.starts_with("declares")).collect::<Vec<_>>(), ["declares bypassItems on 2 of its boxes, which this engine keeps none of", "declares newStat on 1 of its attacks, which nothing here takes", "declares wobble, which nothing here takes"]);
    assert_eq!(p.summary.left_out, ["declares bypassItems on 2 of its boxes, which Fraymakers keeps none of", "declares newStat on 1 of its attacks, which nothing here takes", "declares wobble, which nothing here takes (boxer_shot)"]);
}

/// a box that states what a shield takes gives it as a share of its damage; one that states none
/// (-1), leaves it out or deals nothing gives none, and one a shield takes nothing from gives 0
#[test]
fn a_box_states_what_a_shield_takes() {
    for (anim, want) in [("jab1", Some("2.5")), ("tilt_forward", Some("2.5")), ("tilt_up", None), ("aerial_down", None), ("aerial_neutral", None), ("strong_down", Some("0"))] {
        states("Boxer/", anim, "shieldDamageMultiplier", want);
    }
    states("Projectile/BoxerShot", "projectileIdle", "shieldDamageMultiplier", Some("5"));
}

/// a write of the damage, of what a shield takes or of both moves the share
#[test]
fn a_write_moves_what_a_shield_takes() {
    let share = |anim: &str| -> Vec<String> {
        let re = regex::Regex::new(r"shieldDamageMultiplier: ([^,}]+?),? \}").unwrap();
        written(anim).iter().map(|c| re.captures_iter(c).last().map_or("none", |c| c.get(1).unwrap().as_str()).to_string()).collect()
    };
    // (20 stated: over 16, over what is worked out, and as it was where only the launch is written)
    assert_eq!(share("tilt_forward"), ["1.25", "20 / self.getHitboxStats(0).damage", "none"]);
    // (none stated, each written: over the box's own damage, over the one beside it, taken back, and
    // a damage alone, whatever the box says by then)
    let own = "self.getHitboxStats(0)";
    assert_eq!(share("tilt_up"), [format!("30 / {own}.damage"), "2.5".into(), "1".into(), format!("{own}.metadata.shieldDamage / {own}.damage")]);
    // (none stated and none written)
    assert_eq!(share("aerial_down"), ["none"]);
    let shot = boxer().text("boxer/library/scripts/Projectile/BoxerShotScript.hx");
    assert!(shot.contains("self.updateHitboxStats(0, { damage: 8, shieldDamageMultiplier: 2.5 });"), "{shot}");
}

/// a record worked out as it runs is written by the rule, run here: what it states over what the box has
#[test]
fn a_record_moves_what_a_shield_takes() {
    assert_eq!(written("aerial_neutral"), ["boxWrite(self, 0, (self.isOnFloor() ? { damage: 10, pitfall: 25 } : { power: 30, shieldDamage: 12, sdiDistance: 0 }));"]);
    let script = boxer().text("boxer/library/scripts/Boxer/Script.hx");
    let rule: Vec<&str> = script.lines().skip_while(|l| !l.starts_with("function boxWrite(")).take_while(|l| *l != "}").collect();
    let engine = Script::new();
    engine.run(&format!("{}\n}}
        var wrote = null;
        var box = {{ damage: 8, metadata: {{ shieldDamage: 20 }} }};
        box.updateMetadata = function(m) {{ if (m.shieldDamage != null) box.metadata.shieldDamage = m.shieldDamage; }};
        var self = {{ getHitboxStats: function(i) return box, updateHitboxStats: function(i, s) {{ wrote = s.shieldDamageMultiplier; }} }};
        function share(r) {{ boxWrite(self, 0, r); return Std.string(wrote); }}", rule.join("\n"))).unwrap_or_else(|e| panic!("{e}\n{script}"));
    for (record, want) in [("{ damage: 10 }", "2"), ("{ power: 30, shieldDamage: 12 }", "1.5"), ("{ damage: 24 }", "0.5"), ("{ damage: 0 }", "1"), ("{ shieldDamage: -1 }", "1"), ("{ damage: 5 }", "1")] {
        assert_eq!(engine.run(&format!("share({record});")).unwrap().text(), want, "{record}");
    }
}

/// how far the one it hits can move itself while it is held is what the box states, none of it
/// included, and is read back from there
#[test]
fn a_box_states_how_far_its_victim_moves() {
    for (anim, want) in [("jab1", Some("0")), ("aerial_forward", Some("3")), ("tilt_forward", None)] { states("Boxer/", anim, "hitstopNudgeMultiplier", want); }
    states("Projectile/BoxerShot", "projectileIdle", "hitstopNudgeMultiplier", Some("0"));
    assert_eq!(written("aerial_forward"), ["self.updateHitboxStats(0, { hitstopNudgeMultiplier: 0 });", "self.updateHitboxStats(0, { hitstopNudgeMultiplier: self.getHitboxStats(0).hitstopNudgeMultiplier / 2 });"]);
    assert!(boxer().text("boxer/library/scripts/Boxer/Script.hx").contains("if (r.sdiDistance != null) s.hitstopNudgeMultiplier = r.sdiDistance;"));
}

/// a box that buries a foe does so for two frames here to one of the source's, and longer for each
/// percent; one that states none, or none any more, does not
#[test]
fn a_box_states_how_long_it_buries() {
    let bury = |file: &str, anim: &str| ["buryType", "buryTimeBase", "buryTimeScaling"].map(|f| declared(file, anim).get(f).cloned().unwrap_or_default());
    assert_eq!(bury("Boxer/", "aerial_up"), ["BuryType.BURY", "60", "1.2"]);
    assert_eq!(bury("Projectile/BoxerShot", "projectileIdle"), ["BuryType.BURY", "30", "1.2"]);
    for none in ["aerial_down", "jab1"] { assert_eq!(bury("Boxer/", none), ["", "", ""], "{none}"); }
    assert_eq!(written("aerial_up"), [
        "self.updateHitboxStats(0, { buryType: BuryType.BURY, buryTimeBase: 40, buryTimeScaling: 1.2 });",
        "self.updateHitboxStats(0, { buryType: BuryType.NONE });",
        "self.updateHitboxStats(0, { buryTimeBase: self.getDamage() * 2, buryTimeScaling: 1.2 }); if (self.getHitboxStats(0) != null) self.updateHitboxStats(0, { buryType: self.getHitboxStats(0).buryTimeBase > 0 ? BuryType.BURY : BuryType.NONE });",
    ]);
    assert!(boxer().text("boxer/library/scripts/Boxer/Script.hx").contains("if (r.pitfall != null) { s.buryType = r.pitfall > 0 ? BuryType.BURY : BuryType.NONE; s.buryTimeBase = r.pitfall * 2; s.buryTimeScaling = 1.2; }"));
}

/// a smash whose box charging does not strengthen states so, and one that does not leaves it out
#[test]
fn a_box_states_that_charging_leaves_it_be() {
    states("Boxer/", "strong_forward_attack", "maxChargeDamageMultiplier", Some("1"));
    states("Boxer/", "strong_up_attack", "maxChargeDamageMultiplier", None);
    assert_eq!(written("strong_up_attack").iter().map(|c| c.contains("maxChargeDamageMultiplier: 1")).collect::<Vec<_>>(), [true, false]);
}

/// a stat written that this engine has none of is said
#[test]
fn a_stat_with_no_counterpart_is_said() {
    let p = Project::convert(&[("crafty", &crate::crafty::package("self.updateAttackBoxStats(1, { damage: 4, bypassItems: true });"))], |_| {});
    assert_eq!(gaps(&p, "crafty"), ["writes its box's bypassItems, which this engine keeps none of"]);
}

/// what a write gives the box of crafty's jab, which states none of these, and the gaps it leaves
fn jab(write: &str) -> (String, Vec<String>) {
    let p = Project::convert(&[("crafty", &crate::crafty::package(write))], |_| {});
    let code = frames(&p, "crafty/library/entities/Crafty.entity", "jab1").into_iter().map(|(_, c)| c).find(|c| c.contains("updateHitboxStats(")).unwrap_or_default();
    (code, gaps(&p, "crafty"))
}

/// a flag worked out as it runs is said, and leaves the rest of its write
#[test]
fn a_flag_worked_out_leaves_the_rest() {
    let (code, gaps) = jab("self.updateAttackBoxStats(1, { damage: 4, ignoreChargeDamage: self.isOnGround() });");
    assert_eq!(code, "self.updateHitboxStats(0, { damage: 4 });");
    assert_eq!(gaps, ["writes box flag ignoreChargeDamage worked out as it runs"]);
}

/// a value that comes out another each time is asked for once, and a box not there is not asked
#[test]
fn a_value_is_worked_out_once() {
    for write in ["{ damage: SSF2API.random() * 5, shieldDamage: 9 }", "{ shieldDamage: SSF2API.random() * 5 }", "{ damage: 4, shieldDamage: SSF2API.random() * 5 }", "{ pitfall: SSF2API.random() * 5 }"] {
        let (code, _) = jab(&format!("self.updateAttackBoxStats(1, {write});"));
        assert_eq!(code.matches("Random.").count(), 1, "{write}: {code}");
        assert!(code.contains("if (self.getHitboxStats(0) != null") && (code.contains("shieldDamageMultiplier: ") || code.contains("buryType: ")), "{write}: {code}");
    }
}

/// two moves that write their boxes by a function of their own share its rule: the shield damage one
/// of them states is kept, whichever it is
#[test]
fn a_rule_two_moves_share_keeps_what_either_states() {
    let of = |more: &str| format!("{{ attackBoxes: {{ attackBox: {{ damage: 8, direction: 45, power: 40, kbConstant: 60{more} }} }} }}");
    for (one, two) in [("a", "a_up_tilt"), ("a_up_tilt", "a")] {
        let f = Fighter::hero().edit(|f| {
            (f.id, f.display) = ("boxer".into(), "Boxer".into());
            f.moves.retain(|m| m.label != one && m.label != two);
            f.moves.extend([one, two].map(|l| Move::new(l, 6).boxed("attackBox", [10.0, -36.0, 34.0, -20.0], 1, 4).coded(2, "strike(1, { damage: 5 + self.getDamage() });").coded(5, "self.endAttack();")));
            f.attacks = format!("{one}: {}, {two}: {}", of(", shieldDamage: 20"), of(""));
        });
        let files = [one, two].map(|l| format!("{}.as", f.clip_class(l).rsplit('.').next().unwrap()));
        let package = test_content::fighters_with(&[f], |_, sources| for s in sources.iter_mut().filter(|s| files.contains(&s.path)) {
            s.text = s.text.replacen("\t\tpublic var xframe:String;\n", "\t\tpublic var xframe:String;\n\t\tpublic function strike(arg0:int, arg1:Object):void {\n\t\t\tself.updateAttackBoxStats(arg0, arg1);\n\t\t}\n", 1);
        });
        let script = Project::convert(&[("boxer", &package)], |_| {}).text("boxer/library/scripts/Boxer/Script.hx");
        assert!(script.contains("s.shieldDamageMultiplier = "), "{one} states it: {script}");
    }
}

/// a hit is heard and seen as the package's own sound and effect; one of the game's is this engine's own
/// (nothing written, and its sound not brought), and none is none
#[test]
fn a_hit_is_heard_and_seen_as_it_names() {
    let of = |more: &str| format!("{{ attackBoxes: {{ attackBox: {{ damage: 8, direction: 45, power: 40, kbConstant: 60{more} }} }} }}");
    let p = Project::convert(&[("boxer", &Fighter::hero().edit(|f| {
        (f.id, f.display) = ("boxer".into(), "Boxer".into());
        f.sounds = vec![("boxer_thud".into(), test_content::tone(300.0, 0.03))];
        f.effects = vec![("star".into(), 3)];
        f.attacks = [("a", ", effectSound: \"boxer_thud\", effect_id: \"boxer_star\""), ("a_forward_tilt", ", effectSound: \"boxer_thud\", effect_id: \"effect_hit1\""), ("a_up_tilt", ", effect_id: null"),
            ("a_down", ", effectSound: \"tune_track\", effect_id: \"effect_hit1\", meteorSFX: \"tune_track\""), ("a_air", ", meteorSFX: \"boxer_thud\"")]
            .iter().map(|(l, m)| format!("{l}: {}", of(m))).collect::<Vec<_>>().join(", ");
        f.moves.retain(|m| !["a", "a_forward_tilt", "a_up_tilt", "a_down", "a_air"].contains(&m.label.as_str()));
        f.moves.extend(["a", "a_forward_tilt", "a_up_tilt", "a_down", "a_air"].map(|l| Move::new(l, 6).boxed("attackBox", [10.0, -36.0, 34.0, -20.0], 2, 4).coded(5, "self.endAttack();")));
        f.of("a").code.push((3, "self.updateAttackBoxStats(1, { effect_id: \"effect_hit2\", effectSound: null });".into()));
        f.of("a_up_tilt").code.push((3, "self.updateAttackBoxStats(1, { effectSound: \"tune_track\", meteorSFX: \"tune_track\" });".into()));
    }).package()), ("music", &test_content::music())], |_| {});
    let text = p.text("boxer/library/scripts/Boxer/HitboxStats.hx");
    let line = |anim: &str| text.lines().skip_while(|l| l.trim() != format!("{anim}: {{")).nth(1).unwrap_or_else(|| panic!("no {anim} in\n{text}"));
    let (sound, effect) = ("hitSoundOverride: self.getResource().getContent(\"boxer_thud\")", "hitEffectOverride: self.getResource().getContent(\"boxer_star\") + \"#active\"");
    assert!(line("jab1").contains(sound) && line("jab1").contains(effect), "{}", line("jab1"));
    assert!(line("tilt_forward").contains(sound) && !line("tilt_forward").contains("hitEffectOverride"), "{}", line("tilt_forward"));
    assert!(!line("tilt_down").contains("SoundOverride") && !line("tilt_down").contains("meteorSFX"), "{}", line("tilt_down"));
    assert!(line("aerial_neutral").contains("meteorSFX: \"boxer_thud\""), "{}", line("aerial_neutral"));
    assert!(!p.has("boxer/library/audio/tune_track.wav"));
    // (a hit that names only the game's keeps its list whole)
    assert!(!text.contains("{ ,") && !text.contains(", ,"), "{text}");
    assert!(line("tilt_up").contains("hitSoundOverride: \"#n/a\"") && line("tilt_up").contains("hitEffectOverride: \"#n/a\""), "{}", line("tilt_up"));
    let write = frames(&p, "boxer/library/entities/Boxer.entity", "jab1").into_iter().map(|(_, c)| c).find(|c| c.contains("updateHitboxStats(")).unwrap();
    assert!(write.contains("hitEffectOverride: null") && write.contains("hitSoundOverride: \"#n/a\""), "{write}");
    let write = frames(&p, "boxer/library/entities/Boxer.entity", "tilt_up").into_iter().map(|(_, c)| c).find(|c| c.contains("updateHitboxStats(")).unwrap();
    assert!(write.contains("hitSoundOverride: null") && !write.contains("meteorSFX"), "{write}");
    assert_eq!(gaps(&p, "boxer"), Vec::<String>::new());
}

/// what a hit is made of, how long it holds the one it hits, and what the fighter's rules do with it
#[test]
fn a_write_states_what_the_engine_has_for_it() {
    for (write, want) in [
        ("{ burn: true }", "{ element: AttackElement.FIRE }"), ("{ shock: true, burn: true }", "{ element: AttackElement.ELECTRIC }"), ("{ burn: false }", "{ element: AttackElement.NORMAL }"),
        ("{ stun: 20 }", "{ hitstun: 40 }"), ("{ stun: 0, damage: 4 }", "{ damage: 4 }"), ("{ paralysis: 15, damage: 4 }", "{ damage: 4, hitstop: 30 }"),
        ("{ reversableAngle: false }", "{ reversibleAngle: false }"),
    ] {
        let (code, gaps) = jab(&format!("self.updateAttackBoxStats(1, {write});"));
        assert_eq!((code.as_str(), gaps), (format!("self.updateHitboxStats(0, {want});").as_str(), vec![]), "{write}");
    }
    let p = Project::convert(&[("crafty", &crate::crafty::package("self.updateAttackBoxStats(1, { camShake: 3, priority: 4 });"))], |_| {});
    let code = frames(&p, "crafty/library/entities/Crafty.entity", "jab1").remove(0).1;
    assert!(code.contains("updateMetadata({ camShake: 3") && !code.contains("priority"), "{code}");
    assert!(p.text("crafty/library/scripts/Crafty/Script.hx").contains("GameObjectEvent.HIT_DEALT, shakeBoxHit"));
    assert_eq!(gaps(&p, "crafty"), Vec::<String>::new());
}

/// calls that are one of this engine's: the pose of a held foe, the final smash's meter, the room
/// the camera keeps, the screen's flash and an effect put behind the fighter
#[test]
fn a_fighters_calls_are_the_engines() {
    for (call, want) in [
        ("self.forceGrabbedHurtFrame(\"downed\");", "if (self.getAllGrabbedFoes() != null) for (foe in self.getAllGrabbedFoes()) foe.playAnimation(\"crash_loop\");"),
        ("self.setFinalMeter(0);", "self.setAssistCharge(0);"),
        ("self.setCamBoxSize(100, 200);", "self.updateGameObjectStats({ cameraBoxWidth: 130, cameraBoxHeight: 260, cameraBoxOffsetX: 0, cameraBoxOffsetY: 0 });"),
        ("SSF2API.getCamera().lightFlash();", "flashScreen(true);"), ("SSF2API.getCamera().lightFlash(false);", "flashScreen(false);"),
        ("var fx:* = self.attachEffect(\"crafty_spark\");\nSSF2API.getStage().getMidground().swapChildren(self.getMC(), fx);", ".sendBehind(self);"),
    ] {
        let p = Project::convert(&[("crafty", &crate::crafty::package(call))], |_| {});
        let code = frames(&p, "crafty/library/entities/Crafty.entity", "jab1").remove(0).1;
        assert!(code.contains(want), "{call}\n{code}");
        assert_eq!(gaps(&p, "crafty"), Vec::<String>::new(), "{call}");
    }
}

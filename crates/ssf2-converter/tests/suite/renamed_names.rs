//! the converter reads what a package does, not what its author called things: one fighter written
//! twice, once with plain names and once with names that say something else (a shot called a
//! shield, a field called a box), converts to the same project but for the names

use crate::common::Project;
use std::collections::BTreeMap;
use test_content::{source, tone, Costume, Fighter, Move, Shot};

/// what an author names: the fighter, two fields, a method, a shot and its class, an effect, a
/// sound, a clip, and a label inside one
struct Names { id: &'static str, field: &'static str, flag: &'static str, method: &'static str, shot: &'static str, class: &'static str, count: &'static str, effect: &'static str, sound: &'static str, clip: &'static str, label: &'static str }

const PLAIN: Names = Names { id: "plum", field: "fuel", flag: "charged", method: "spend", shot: "dart", class: "PlumDart", count: "hops", effect: "gleam", sound: "plum_ting", clip: "Wave", label: "again" };
const MISLEADING: Names = Names { id: "stagemenu", field: "grabBoxProjectile", flag: "isDisposedSong", method: "attackIdleStance", shot: "shield_item", class: "StageHazardBox", count: "playerDamageKo", effect: "idle_music", sound: "bgm_attack_hurt", clip: "ProjectileMusicBox", label: "hurtBoxStand" };

fn fighter(n: &Names) -> Fighter {
    let Names { id, field, flag, method, shot, class, count, effect, sound, clip, label } = n;
    Fighter::rival().edit(|f| {
        (f.id, f.display) = (id.to_string(), id.to_string());
        f.moves.retain(|m| ["stand", "walk", "jump", "fall", "a"].contains(&m.label.as_str()));
        f.of("stand").labels = vec![(0, label.to_string())];
        f.of("stand").code = vec![(3, format!("gotoAndPlay(\"{label}\");"))];
        f.of("a").class = Some(format!("{id}_fla.{clip}_30"));
        f.of("a").code = vec![(1, format!("self.playSound(\"{sound}\");\nself.attachEffect(\"{id}_{effect}\", {{x: 10, y: -20}});")), (5, "self.endAttack();".into())];
        f.moves.push(Move::new("b", 6).coded(2, &format!("if (self.{method}(20)) {{\n\tself.fireProjectile(\"{id}_{shot}\", 20, -28);\n}}")).coded(5, "self.endAttack();"));
        f.members = format!(r#"
		public var {field}:Number = 100;
		public var {flag}:Boolean = false;

		override public function initialize():void {{
			{field} = 100;
			{flag} = false;
		}}

		override public function update():void {{
			if ({field} < 100 && isOnGround()) {{
				{field} += 0.5;
			}}
			if (getDamage() > 50) {{
				{flag} = true;
			}}
		}}

		public function {method}(arg0:Number):Boolean {{
			if ({field} < arg0 || {flag}) {{
				return false;
			}}
			{field} -= arg0;
			return true;
		}}
"#);
        f.effects = vec![(effect.to_string(), 3)];
        f.sounds = vec![(sound.to_string(), tone(300.0, 0.02))];
        f.shots = vec![Shot { name: shot.to_string(), frames: 3, class: Some((class.to_string(), format!(r#"package {{
	public class {class} extends SSF2Projectile {{
		public var {count}:int = 0;

		public function {class}(arg0:*) {{
			super(arg0);
		}}

		override public function update():void {{
			{count}++;
			if ({count} > 20) {{
				setYSpeed(-3);
			}}
		}}
	}}
}}
"#))), stats: "width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, attack_idle: { attackBoxes: { attackBox: { damage: 6, direction: 45, power: 40, kbConstant: 50 } } }".into() }];
        f.sources.push(source("Unused", "package {\n\tpublic class Unused {\n\t}\n}\n"));
    })
}

/// each form a name takes in what is written, with the plain one's: as it is, without its
/// underscores, and as a file's name
fn forms() -> Vec<(String, String)> {
    let squeezed = |s: &str| s.to_lowercase().replace('_', "");
    let pascal = |s: &str| s.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>();
    let (m, p) = (&MISLEADING, &PLAIN);
    let shots = [m, p].map(|n| format!("{}_{}", n.id, n.shot));
    let effects = [m, p].map(|n| format!("{}_{}", n.id, n.effect));
    let mut all = vec![];
    for [from, to] in [shots, effects] {
        for f in [str::to_string as fn(&str) -> String, squeezed, pascal] { all.push((f(&from), f(&to))); }
    }
    for (from, to) in [(m.field, p.field), (m.flag, p.flag), (m.method, p.method), (m.class, p.class), (m.count, p.count), (m.sound, p.sound), (m.clip, p.clip), (m.label, p.label), (m.id, p.id)] {
        all.push((from.into(), to.into()));
        all.push((pascal(from), pascal(to)));
    }
    all
}

/// a project's text files with every name made the plain one, identities (worked out from names)
/// taken out, and lines in order: what is listed by name is listed otherwise
fn plainly(p: &Project) -> BTreeMap<String, Vec<String>> {
    let forms = forms();
    let plain = |s: &str| forms.iter().fold(s.to_string(), |s, (from, to)| s.replace(from, to));
    p.texts().into_iter().map(|(path, text)| {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find(|c: char| c.is_ascii_hexdigit()) {
            let id = rest.get(at..at + 36).filter(|s| s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() }));
            let len = id.map_or(1, |_| 36);
            out += &rest[..at];
            out += if id.is_some() { "(id)" } else { &rest[at..at + 1] };
            rest = &rest[at + len..];
        }
        out += rest;
        // (one long line of json is as many as it has entries)
        let mut lines: Vec<String> = plain(&out).replace("},{", "},\n{").replace(",\"", ",\n\"").lines().map(|l| l.trim_end_matches(',').to_string()).collect();
        lines.sort();
        (plain(path), lines)
    }).collect()
}

#[test]
fn names_that_mislead_change_nothing_but_the_names() {
    let worn = [0xAA3C32, 0xCE6032, 0x202020];
    let table = test_content::misc(&[&PLAIN, &MISLEADING].map(|n| (n.id.to_string(), vec![Costume::swap("base: true", &worn, &worn), Costume::swap("", &worn, &worn.map(|c| c ^ 0x404040))])));
    let [a, b] = [&PLAIN, &MISLEADING].map(|n| Project::convert(&[(n.id, &fighter(n).package()), ("misc", &table)], |_| {}));
    let (a, b) = (plainly(&a), plainly(&b));
    // what it does is there at all: its field, its method's rule, its shot's count, its loop
    let all = |k: &str| a.iter().filter(|(p, _)| p.ends_with(k)).flat_map(|(_, l)| l.clone()).collect::<Vec<_>>().join("\n");
    for (file, text) in [("Plum/Script.hx", "fuel"), ("PlumDartScript.hx", "hops"), ("Plum.entity", "plum_ting"), ("Plum.entity", "plum_gleam"), ("Plum.entity", "plumdartProjectile")] {
        assert!(all(file).contains(text), "no {text} in {file}:\n{}", all(file));
    }
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "the files");
    for (path, was) in &a {
        let now = &b[path];
        let only = |x: &[String], y: &[String]| x.iter().filter(|l| !y.contains(l)).take(8).cloned().collect::<Vec<_>>().join("\n  ");
        assert!(was == now, "{path} ({} lines, {} with the others; the first that differ {:?})\nonly with plain names:\n  {}\nonly with the others:\n  {}", was.len(), now.len(), was.iter().zip(now).find(|(x, y)| x != y), only(was, now), only(now, was));
    }
}

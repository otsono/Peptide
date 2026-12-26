//! fighters: each of its moves a clip in the fighter's own timeline, with a picture, boxes and
//! frame code, its stats and attacks stated by its class.

use crate::{flat, package, picture, placed, rect, source, timeline, Clip, Parts, Source};
use ssf2_converter::sound_extractor::Pcm;
use std::collections::BTreeMap;

/// one labelled frame of the fighter's timeline: the clip it plays there
#[derive(Clone)]
pub struct Move {
    pub label: String,
    /// how many frames its clip plays
    pub frames: usize,
    /// the clip's class: `<id>_fla.<Label>_<n>` when none is given
    pub class: Option<String>,
    /// boxes: the name each is placed under, where (left, top, right, bottom), its first frame and its last
    pub boxes: Vec<(String, [f64; 4], usize, usize)>,
    /// boxes placed turned: the name, the matrix its square (a hundred across) is placed by, its first frame and its last
    pub turned: Vec<(String, [f64; 6], usize, usize)>,
    /// code on the clip's frames, from 0
    pub code: Vec<(usize, String)>,
    /// labels inside the clip, by frame
    pub labels: Vec<(usize, String)>,
}

impl Move {
    pub fn new(label: &str, frames: usize) -> Move {
        Move { label: label.into(), frames, class: None, boxes: vec![("hitBox".into(), [-12.0, -50.0, 12.0, 0.0], 0, frames - 1)], turned: vec![], code: vec![], labels: vec![] }
    }
    pub fn boxed(mut self, name: &str, at: [f64; 4], first: usize, last: usize) -> Move { self.boxes.push((name.into(), at, first, last)); self }
    /// a box turned by `degrees` about (x, y), its square's corner there, at `scale` times its size
    #[allow(clippy::too_many_arguments)]
    pub fn turned(mut self, name: &str, degrees: f64, scale: f64, x: f64, y: f64, first: usize, last: usize) -> Move {
        self.turned.push((name.into(), turn(degrees, scale, x, y), first, last));
        self
    }
    pub fn coded(mut self, frame: usize, code: &str) -> Move { self.code.push((frame, code.into())); self }
    pub fn labelled(mut self, frame: usize, label: &str) -> Move { self.labels.push((frame, label.into())); self }
}

/// the matrix that turns a thing by `degrees` (clockwise as seen), at `scale` times its size, its origin at (x, y)
pub fn turn(degrees: f64, scale: f64, x: f64, y: f64) -> [f64; 6] {
    let (s, c) = degrees.to_radians().sin_cos();
    [scale * c, scale * s, -scale * s, scale * c, x, y]
}

/// what it throws: linked under `<id>_<name>`
#[derive(Clone)]
pub struct Shot { pub name: String, pub stats: String, pub frames: usize, pub class: Option<(String, String)> }

#[derive(Clone)]
pub struct Fighter {
    pub id: String,
    pub display: String,
    /// its colour: every move is drawn in a shade of it no other move has
    pub color: [u8; 3],
    pub moves: Vec<Move>,
    /// the `key: value, …` inside its stats, and inside its attacks
    pub stats: String,
    pub attacks: String,
    /// more members of its class, as source
    pub members: String,
    pub shots: Vec<Shot>,
    /// clips linked by a class of their own that only show pictures: name, frames
    pub effects: Vec<(String, usize)>,
    /// more classes of the package
    pub sources: Vec<Source>,
    /// sounds the package carries, by the class each is linked to
    pub sounds: Vec<(String, Pcm)>,
    /// the clip its stats name as its picture: the size it is drawn at and its colour
    pub portrait: Option<(u32, u32, [u8; 3])>,
    /// how the package's getter spells it after `get`: its id where none is given
    pub getter: Option<String>,
    /// the fighter it is another form of: itself where none is given
    pub form_of: Option<String>,
    /// it has no class of its own, only what the package's getter states
    pub plain: bool,
}

const STATS: &str = "width: 24, height: 50, weight1: 95, gravity: 1.3, max_ySpeed: 9, fastFallSpeed: 14, jumpSpeed: 15, \
shortHopSpeed: 9, jumpSpeedMidair: 14, max_jump: 2, jumpStartup: 3, norm_xSpeed: 4, max_xSpeed: 8, max_jumpSpeed: 7, \
accel_start: 1.5, accel_start_dash: 5, accel_rate: 0.8, accel_rate_air: 0.6, decel_rate: -0.9, decel_rate_air: -0.3, \
roll_speed: 12, roll_decay: 0.8, grabDamage: 1, max_projectile: 1, holdJump: false, tetherGrab: false";

fn attack(damage: u32, direction: u32, power: u32, constant: u32) -> String {
    format!("{{ damage: {damage}, direction: {direction}, power: {power}, kbConstant: {constant}, priority: 1, effect_id: \"effect_hit1\" }}")
}

impl Fighter {
    /// a fighter with some of everything: more than fifteen moves, attacks with one box and two, a charge,
    /// frame code, a shot, effects, and a class with fields and methods of its own
    pub fn hero() -> Fighter {
        let front = [10.0, -36.0, 34.0, -20.0];
        let low = [8.0, -12.0, 30.0, 0.0];
        let play = |l: &str| format!("gotoAndPlay(\"{l}\");");
        let moves = vec![
            Move::new("stand", 4).labelled(0, "stand").coded(3, &play("stand")),
            Move::new("walk", 4).labelled(0, "walk").coded(3, &play("walk")),
            Move::new("run", 6).labelled(0, "run").coded(5, &play("run")),
            Move::new("jump", 5),
            Move::new("jump_midair", 5),
            Move::new("fall", 2).labelled(0, "fall").coded(1, &play("fall")),
            Move::new("land", 3),
            Move::new("crouch", 2),
            Move::new("hurt", 4),
            Move::new("flying", 3),
            Move::new("defend", 2),
            Move::new("grab", 6).boxed("grabBox", front, 2, 3),
            Move::new("a", 6).boxed("attackBox", front, 1, 2).coded(1, "self.playSound(\"hero_swing\");").coded(5, "self.endAttack();"),
            Move::new("a_forward_tilt", 7).boxed("attackBox", front, 2, 3).coded(6, "self.endAttack();"),
            Move::new("a_down", 7).boxed("attackBox", low, 2, 3).boxed("attackBox2", [30.0, -12.0, 42.0, 0.0], 2, 3).coded(6, "self.endAttack();"),
            Move::new("a_forwardsmash", 9).labelled(0, "charging").labelled(3, "attack").boxed("attackBox", front, 5, 6)
                .coded(0, "xframe = \"charging\";").coded(2, "gotoAndPlay(\"charging\");").coded(3, "xframe = \"attack\";").coded(8, "self.endAttack();"),
            Move::new("a_air", 8).boxed("attackBox", [-20.0, -40.0, 20.0, -8.0], 1, 5).coded(7, "self.endAttack();"),
            Move::new("b", 8).coded(3, "if (self && SSF2API.isReady()) {\n\tself.fireProjectile(\"hero_shot\", 20, -28);\n}").coded(7, "self.endAttack();"),
            Move::new("b_up", 8).boxed("attackBox", [-14.0, -60.0, 14.0, -30.0], 1, 4).coded(1, "self.setYSpeed(-14);").coded(7, "self.toHelpless();"),
            Move::new("b_up_air", 8).boxed("attackBox", [-14.0, -60.0, 14.0, -30.0], 1, 4).coded(1, "self.setYSpeed(-12);").coded(7, "self.toHelpless();"),
            Move::new("throw_forward", 6).coded(5, "self.endAttack();"),
        ];
        let one = |d, a, p, k| format!("{{ attackBoxes: {{ attackBox: {} }} }}", attack(d, a, p, k));
        let attacks = [
            ("a", one(3, 80, 20, 10)), ("a_forward_tilt", one(8, 35, 60, 70)),
            ("a_down", format!("{{ attackBoxes: {{ attackBox: {}, attackBox2: {} }} }}", attack(6, 65, 50, 60), attack(9, 30, 55, 75))),
            ("a_forwardsmash", format!("{{ chargetime_max: 30, attackBoxes: {{ attackBox: {} }} }}", attack(15, 40, 80, 90))),
            ("a_air", one(10, 361, 45, 75)), ("b_up", one(5, 90, 120, 40)), ("b_up_air", one(5, 90, 110, 40)), ("throw_forward", one(7, 45, 60, 55)),
        ].iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(",\n\t\t\t\t");
        Fighter {
            id: "hero".into(), display: "Hero".into(), color: [40, 90, 160], moves, stats: STATS.into(), attacks,
            members: r#"
		public static const LIMIT:int = 50;
		public var charged:Boolean = false;
		public var fuel:Number = 100;

		override public function initialize():void {
			fuel = 100;
			charged = false;
		}

		override public function update():void {
			if (fuel < 100 && isOnGround()) {
				fuel += 0.5;
			}
			if (getDamage() > LIMIT) {
				charged = true;
			}
		}

		override public function recover(arg0:int):void {
			super.recover(arg0);
			if (getDamage() - arg0 < LIMIT) {
				charged = false;
			}
		}

		public function spend(arg0:Number):Boolean {
			if (fuel < arg0) {
				return false;
			}
			fuel -= arg0;
			return true;
		}
"#.into(),
            shots: vec![Shot { name: "shot".into(), frames: 3, class: None,
                stats: format!("width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, attack_idle: {{ attackBoxes: {{ attackBox: {} }} }}", attack(6, 45, 40, 50)) }],
            effects: vec![("spark".into(), 3), ("smoke".into(), 2)],
            sources: vec![], sounds: vec![], portrait: None, getter: None, form_of: None, plain: false,
        }
    }

    /// a second one, small and plain, for packages of two and to be told apart from the first
    pub fn rival() -> Fighter {
        let hero = Fighter::hero();
        Fighter {
            id: "rival".into(), display: "Rival".into(), color: [170, 60, 50],
            stats: STATS.replace("weight1: 95", "weight1: 120").replace("gravity: 1.3", "gravity: 1.7"),
            attacks: format!("a: {{ attackBoxes: {{ attackBox: {} }} }}", attack(4, 70, 25, 12)),
            moves: hero.moves.into_iter().filter(|m| m.label != "b").collect(),
            members: String::new(), shots: vec![], effects: vec![], sources: vec![],
            sounds: vec![], portrait: None, getter: None, form_of: None, plain: false,
        }
    }

    pub fn edit(mut self, change: impl FnOnce(&mut Fighter)) -> Fighter { change(&mut self); self }

    /// the move under a label, to change it
    pub fn of(&mut self, label: &str) -> &mut Move { self.moves.iter_mut().find(|m| m.label == label).unwrap_or_else(|| panic!("no move {label}")) }

    /// the class of a move's clip
    pub fn clip_class(&self, label: &str) -> String {
        let (i, m) = self.moves.iter().enumerate().find(|(_, m)| m.label == label).unwrap_or_else(|| panic!("no move {label}"));
        m.class.clone().unwrap_or_else(|| {
            let mut c = m.label.chars();
            format!("{}_fla.{}{}_{}", self.id, c.next().unwrap_or('x').to_ascii_uppercase(), c.as_str(), i + 2)
        })
    }

    pub fn package(&self) -> Vec<u8> { fighters(std::slice::from_ref(self)) }

    fn cdata(&self) -> String {
        format!("{{ classAPI: {3}, statsName: \"{0}\", displayName: \"{1}\", linkage_id: \"{0}_fighter\", normalStats_id: \"{4}\", {5}{2} }}", self.id, self.display, self.stats,
            if self.plain { "SSF2Character".into() } else { format!("{}Ext", self.id) }, self.form_of.as_ref().unwrap_or(&self.id),
            if self.portrait.is_some() { format!("thumbnail: \"{}_portrait\", ", self.id) } else { String::new() })
    }

    fn getter(&self) -> String { format!("get{}", self.getter.as_ref().unwrap_or(&self.id)) }

    /// the names of its clips that others link to
    fn links(&self) -> Vec<String> {
        let own = |n: &str| format!("{}_{n}", self.id);
        std::iter::once(own("fighter")).chain(self.shots.iter().map(|s| own(&s.name))).chain(self.effects.iter().map(|e| own(&e.0)))
            .chain(self.portrait.map(|_| own("portrait"))).collect()
    }

    fn pdata(&self) -> String {
        format!("{{ {} }}", self.shots.iter().map(|s| format!("{0}_{1}: {{ classAPI: {2}, linkage_id: \"{0}_{1}\", {3} }}", self.id, s.name,
            s.class.as_ref().map_or("SSF2Projectile", |c| &c.0), s.stats)).collect::<Vec<_>>().join(", "))
    }

    fn lay_out(&self, parts: &mut Parts, sources: &mut Vec<Source>) {
        let id = &self.id;
        let shade = |i: usize| { let k = i as u8 * 4; [self.color[0].wrapping_add(k), self.color[1].wrapping_add(k), self.color[2]] };
        // (a box is a clip with a square a hundred across in it, sized where it is placed)
        parts.clips.push(Clip { class: None, frames: vec![vec![rect(1, [0.0, 0.0, 100.0, 100.0], [255, 0, 0])]], labels: BTreeMap::new() });
        let square = parts.clips.len() - 1;
        let mut root = Clip { class: Some(format!("{id}_fighter")), frames: vec![], labels: BTreeMap::new() };
        let mut root_code = vec![];
        for (i, m) in self.moves.iter().enumerate() {
            let key = format!("{id}_{}", m.label);
            parts.pictures.insert(key.clone(), flat(20 + i as u32, 44, shade(i)));
            let frames = (0..m.frames).map(|f| {
                let mut all = vec![picture(1, &key, -10.0 + f as f64, -44.0)];
                for (n, (name, at, first, last)) in m.boxes.iter().enumerate() {
                    if !(*first..=*last).contains(&f) { continue }
                    let mut b = placed(10 + n as u16, square, at[0], at[1], name);
                    (b.matrix[0], b.matrix[3], b.alpha) = ((at[2] - at[0]) / 100.0, (at[3] - at[1]) / 100.0, 0.0);
                    all.push(b);
                }
                for (n, (name, by, first, last)) in m.turned.iter().enumerate() {
                    if !(*first..=*last).contains(&f) { continue }
                    let mut b = placed(30 + n as u16, square, 0.0, 0.0, name);
                    (b.matrix, b.alpha) = (*by, 0.0);
                    all.push(b);
                }
                all
            }).collect();
            let class = self.clip_class(&m.label);
            let mut code = m.code.clone();
            let take = "self = SSF2API.getCharacter(this);";
            match code.iter_mut().find(|(f, _)| *f == 0) { Some((_, c)) => *c = format!("{take}\n{c}"), None => code.insert(0, (0, take.into())) }
            code.sort_by_key(|(f, _)| *f);
            sources.push(timeline(&class, "\t\tpublic var xframe:String;\n", &code));
            parts.clips.push(Clip { class: Some(class), frames, labels: m.labels.iter().cloned().collect() });
            root.frames.push(vec![placed(3, parts.clips.len() - 1, 0.0, 0.0, "stance")]);
            root.labels.insert(i, m.label.clone());
            root_code.push((i, format!("this.xframe = \"{}\";\nstop();", m.label)));
        }
        sources.push(timeline(&format!("{id}_fighter"), "\t\tpublic var xframe:String;\n", &root_code));
        parts.clips.push(root);
        for s in &self.shots {
            let key = format!("{id}_{}", s.name);
            parts.pictures.insert(key.clone(), flat(12, 12, [self.color[2], self.color[0], self.color[1]]));
            let frames = (0..s.frames).map(|f| {
                let mut b = placed(5, square, -6.0, -6.0, "attackBox");
                (b.matrix[0], b.matrix[3], b.alpha) = (0.12, 0.12, 0.0);
                vec![picture(1, &key, -6.0, -6.0 + f as f64), b]
            }).collect();
            parts.clips.push(Clip { class: None, frames, labels: BTreeMap::new() });
            let inner = parts.clips.len() - 1;
            parts.clips.push(Clip { class: Some(key.clone()), frames: vec![vec![placed(1, inner, 0.0, 0.0, "stance")]], labels: BTreeMap::from([(0, "attack_idle".into())]) });
            sources.push(timeline(&key, "", &[]));
            if let Some((class, text)) = &s.class { sources.push(source(class, text.clone())); }
        }
        for (n, (name, len)) in self.effects.iter().enumerate() {
            let class = format!("{id}_{name}");
            let frames = (0..*len).map(|f| {
                let key = format!("{class}_{f}");
                parts.pictures.insert(key.clone(), flat(8 + f as u32, 9 + n as u32, [250 - 10 * f as u8, 200, 30 + 40 * n as u8]));
                vec![picture(1, &key, f as f64 * 2.0, n as f64)]
            }).collect();
            parts.clips.push(Clip { class: Some(class.clone()), frames, labels: BTreeMap::new() });
            sources.push(timeline(&class, "", &[]));
        }
        for (class, pcm) in &self.sounds {
            parts.sounds.insert(class.clone(), pcm.clone());
            sources.push(source(class, format!("package {{\n\timport flash.media.Sound;\n\n\tpublic dynamic class {class} extends Sound {{\n\t}}\n}}\n")));
        }
        if let Some((w, h, rgb)) = self.portrait {
            let class = format!("{id}_portrait");
            parts.pictures.insert(class.clone(), flat(w, h, rgb));
            parts.clips.push(Clip { class: Some(class.clone()), frames: vec![vec![picture(1, &class, 0.0, 0.0)]], labels: BTreeMap::new() });
            sources.push(timeline(&class, "", &[]));
        }
        if self.plain { return sources.extend(self.sources.iter().cloned()) }
        let (cdata, adata, pdata) = (self.cdata(), format!("{{ {} }}", self.attacks), self.pdata());
        sources.push(source(&format!("{id}Ext"), format!(r#"package {{
	public class {id}Ext extends SSF2Character {{
{members}
		public function {id}Ext(arg0:*) {{
			super(arg0);
		}}

		override public function getOwnStats():Object {{
			return {cdata};
		}}

		override public function getAttackStats():Object {{
			return {adata};
		}}

		override public function getProjectileStats():Object {{
			return {pdata};
		}}

		override public function getItemStats():Object {{
			return null;
		}}
	}}
}}
"#, members = self.members)));
        sources.extend(self.sources.iter().cloned());
    }
}

/// a package of these fighters, the first's id its own
pub fn fighters(all: &[Fighter]) -> Vec<u8> { fighters_with(all, |_, _| {}) }

/// as `fighters`, with what the package is made of changed before it is written: its clips,
/// pictures and sounds, and its classes
pub fn fighters_with(all: &[Fighter], change: impl FnOnce(&mut Parts, &mut Vec<Source>)) -> Vec<u8> {
    let (mut parts, mut sources) = (Parts::default(), vec![]);
    for f in all { f.lay_out(&mut parts, &mut sources); }
    let id = &all[0].id;
    let quoted = |all: Vec<String>| all.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
    let linked = quoted(all.iter().flat_map(|f| f.links()).collect());
    let sounds = quoted(all.iter().flat_map(|f| f.sounds.iter().map(|s| s.0.clone())).collect());
    let getters = all.iter().map(|f| format!("{}()", f.getter())).collect::<Vec<_>>().join(", ");
    let functions: String = all.iter().map(|f| format!("\n\t\tpublic function {}():Object {{\n\t\t\treturn {{ cData: {}, aData: {{ {} }}, pData: {}, iData: null }};\n\t\t}}\n", f.getter(), f.cdata(), f.attacks, f.pdata())).collect();
    sources.push(source("Main", format!(r#"package {{
	public dynamic class Main extends SSF2Asset {{
		public function Main() {{
			super();
			addFrameScript(1, frame2);
			register("id", "{id}");
			register("guid", "{guid}");
			register("resources", {{ movieclips: [{linked}], sounds: [{sounds}] }});
			register("characters", [{getters}]);
		}}
{functions}
		internal function frame2():* {{
			stop();
		}}
	}}
}}
"#, guid = ssf2_converter::uuid_gen::det_uuid(&format!("test-content::{id}")))));
    change(&mut parts, &mut sources);
    package(parts, &sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the made-up fighter is one to the converter: found by what its package registers, with its
    /// moves, stats, boxes and shot in the project it becomes
    #[test]
    fn hero_converts_as_a_fighter() {
        let dir = std::env::temp_dir().join(format!("peptide-test-content-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut opts = ssf2_converter::ConvertOptions::new(crate::write(&dir, "hero", &Fighter::hero().package()));
        opts.output = dir.join("out");
        ssf2_converter::run_conversion(opts).unwrap();
        let read = |p: &str| std::fs::read_to_string(dir.join("out/hero/library").join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let entity = read("entities/Hero.entity");
        for name in ["\"stand\"", "\"jab1\"", "\"special_up\"", "\"strong_forward_attack\""] { assert!(entity.contains(name), "no {name}"); }
        assert!(read("scripts/Hero/HitboxStats.hx").contains("damage: 9"), "the second box of the down tilt");
        let script = read("scripts/Hero/Script.hx");
        assert!(script.contains("fuel") && !script.contains("not ported"), "its own code:\n{script}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

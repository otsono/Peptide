//! a fighter whose code does what fighters' code does: `crafty`, for the tests that read converted
//! code. each clip is one kind of thing a move does, and its class one kind of thing a fighter is.

use crate::common::Project;
use std::sync::OnceLock;
use test_content::{fighters_with, placed, source, timeline, Fighter, Move, Shot};

/// what each clip's class has beside its frames
const MEMBERS: &[(&str, &str)] = &[
    // a hold that charges, kept from one use of the move to the next, let go as the button is
    ("b", r#"
		public var controls:Object;
		public var held:int = 0;
		public function hold():void {
			controls = self.getControls();
			held = self.getGlobalVariable("held");
			if (controls.BUTTON1 && held < 45) {
				held++;
				self.setGlobalVariable("held", held);
				gotoAndPlay("holding");
			} else {
				gotoAndPlay("fire");
			}
		}
"#),
    // a dash by labels, ended by a wall or a hit
    ("b_forward", r#"
		public var dashing:Boolean = false;
		public function toWall(e:* = null):void {
			self.removeEventListener(SSF2Event.HIT_WALL, toWall);
			dashing = false;
			self.setXSpeed(0);
			self.stancePlayFrame("bounce");
		}
		public function toHit(e:* = null):void {
			if (e.data.receiver != null && dashing) {
				self.setYSpeed(-6);
				self.stancePlayFrame("bounce");
			}
		}
"#),
    // a turned-back shot, and the one who shot it
    ("b_down", r#"
		public function turned(e:* = null):void {
			self.playSound("crafty_ping");
			self.recover(2);
			self.removeEventListener(SSF2Event.REVERSE_HIT, turned);
		}
"#),
    // after the nearest foe, by a list it walks and a timer
    ("b_up", r#"
		public var foe:* = null;
		public function nearest():* {
			var found:* = null;
			var least:Number = 9999;
			for each (var p:* in SSF2API.getPlayers()) {
				if (p == null || p.getID() == self.getID()) {
					continue;
				}
				var dx:Number = p.getX() - self.getX();
				var dy:Number = p.getY() - self.getY();
				var far:Number = Math.sqrt(dx * dx + dy * dy);
				if (far < least) {
					least = far;
					found = p;
				}
			}
			return found;
		}
		public function follow():void {
			if (foe != null) {
				self.setXSpeed(foe.getX() > self.getX() ? 4 : -4);
			}
		}
"#),
    ("a_air", r#"
		public function toLand(e:* = null):void {
			self.removeEventListener(SSF2Event.GROUND_TOUCH, toLand);
			self.endAttack();
		}
"#),
];

/// its own class: listeners from its start, fields its updates keep, a helper it makes, stats it changes
const CLASS: &str = r#"
		public static const MOST:int = 3;
		public var hits:int = 0;
		public var angry:Boolean = false;
		public var counts:Counter;
		public var tally:Object = {};

		override public function initialize():void {
			counts = new Counter(MOST);
			this.addEventListener(SSF2Event.ATTACK_HIT, onHit, { persistent: true });
			this.addEventListener(SSF2Event.CHAR_HURT, onHurt, { persistent: true });
			this.addEventListener(SSF2Event.STATE_CHANGE, onState, { persistent: true });
			this.setGlobalVariable("held", 0);
			tally["ground"] = 1;
			tally["air"] = 2;
		}

		private function onHit(e:*):void {
			hits++;
			if (counts.add(1)) {
				this.playSound("crafty_ping");
			}
		}

		private function onHurt(e:*):void {
			if (this.getDamage() > 80 && !angry) {
				angry = true;
				this.updateCharacterStats({ max_xSpeed: 10, gravity: 1.1 });
			}
		}

		private function onState(e:*):void {
			if (this.inState(CState.LAND) || this.inState(CState.DEAD)) {
				counts.clear();
			}
			if (counts.last()) {
				hits = 0;
			}
		}

		override public function update():void {
			var sum:int = 0;
			for (var key:String in tally) {
				sum += tally[key];
			}
			if (sum > MOST && this.isOnGround()) {
				hits = 0;
			}
			switch (hits) {
				case 5:
				case 6:
					this.setIntangibility(true);
					break;
				case 9:
					this.setIntangibility(false);
					hits = 0;
					break;
				default:
					break;
			}
		}
"#;

const COUNTER: &str = r#"package {
	public class Counter {
		private var most:int;
		private var now:int = 0;
		public function Counter(arg0:int) {
			most = arg0;
		}
		public function add(arg0:int):* {
			now += arg0;
			if (now >= most) {
				now = 0;
				return true;
			}
			return false;
		}
		public function last():* {
			most--;
			if (most == 0) {
				return null;
			}
			return most;
		}
		public function clear():void { now = 0; }
	}
}
"#;

/// the dart: how long its owner held is how hard it hits, and what it meets is how it ends
const DART: &str = r#"
		public var dmg:Number = 4;
		public var turns:int = 0;
		public function toVanish(e:* = null):void {
			gotoAndPlay("vanish");
		}
		public function toStick(e:* = null):void {
			self.removeEventListener(SSF2Event.GROUND_TOUCH, toStick);
			self.setXSpeed(0);
			gotoAndPlay("stuck");
		}
"#;

fn events() -> String {
    // (a package carries the api's own words; these are the ones this one uses)
    let of = |class: &str, kind: &str, all: &[(&str, &str)]| format!("package {{\n\tpublic class {class} {{\n{}\t}}\n}}\n", all.iter().map(|(n, v)| format!("\t\tpublic static const {n}:{kind} = {v};\n")).collect::<String>());
    of("SSF2Event", "String", &[("HIT_WALL", "\"hitWall\""), ("GROUND_TOUCH", "\"groundTouch\""), ("ATTACK_HIT", "\"attackHit\""), ("ATTACK_HIT_SHIELD", "\"attackHitShield\""),
        ("CHAR_HURT", "\"charHurt\""), ("STATE_CHANGE", "\"stateChange\""), ("REVERSE_HIT", "\"reverseHit\"")]) + "\u{0}" + &of("CState", "int", &[("LAND", "8"), ("DEAD", "42")])
}

/// crafty, and `extra` said on the first frame of its jab
pub fn package(extra: &str) -> Vec<u8> {
    let front = [10.0, -36.0, 34.0, -20.0];
    let crafty = Fighter::hero().edit(|f| {
        (f.id, f.display) = ("crafty".into(), "Crafty".into());
        f.moves.retain(|m| !["a", "b", "b_up", "b_up_air", "a_air", "throw_forward", "a_forward_tilt"].contains(&m.label.as_str()));
        f.moves.extend([
            Move::new("a", 6).boxed("attackBox", front, 1, 2).coded(0, extra).coded(1, "self.playAttackSound(1);").coded(5, "self.endAttack();"),
            Move::new("a_forward_tilt", 7).boxed("attackBox", front, 2, 5).coded(3, "self.updateAttackBoxStats(1, { damage: 11, power: 30 });\nself.refreshAttackID();\nself.attachEffect(\"crafty_spark\", { x: 22, y: -28, scaleX: 1.5 });").coded(6, "self.endAttack();"),
            Move::new("a_air", 8).boxed("attackBox", [-20.0, -40.0, 20.0, -8.0], 1, 5).coded(0, "self.addEventListener(SSF2Event.GROUND_TOUCH, toLand);").coded(7, "self.removeEventListener(SSF2Event.GROUND_TOUCH, toLand);\nself.endAttack();"),
            Move::new("throw_forward", 6).boxed("attackBox", front, 3, 4).coded(3, "self.release();").coded(5, "self.endAttack();"),
            Move::new("b", 10).labelled(2, "holding").labelled(4, "fire").coded(0, "held = 0;").coded(3, "hold();")
                .coded(5, "self.fireProjectile(\"crafty_dart\", 20, -28);\nself.setGlobalVariable(\"held\", 0);").coded(9, "self.endAttack();"),
            Move::new("b_forward", 12).labelled(3, "dash").labelled(8, "bounce").boxed("attackBox", front, 3, 7)
                .coded(0, "self.setIASA(false);").coded(3, "dashing = true;\nself.setXSpeed(self.isFacingRight() ? 12 : -12);\nself.addEventListener(SSF2Event.HIT_WALL, toWall);\nself.addEventListener(SSF2Event.ATTACK_HIT, toHit);")
                .coded(7, "self.stancePlayFrame(\"bounce\");").coded(8, "self.setIASA(true);").coded(11, "self.endAttack();"),
            Move::new("b_down", 8).coded(4, "self.fireProjectile(\"crafty_bomb\", 10, -20);").boxed("reverseBox", [-20.0, -50.0, 20.0, 0.0], 1, 6).coded(0, "self.addEventListener(SSF2Event.REVERSE_HIT, turned);").coded(7, "self.endAttack();"),
            Move::new("b_up", 9).boxed("attackBox", [-14.0, -60.0, 14.0, -30.0], 1, 6).coded(1, "foe = nearest();\nself.createTimer(1, 5, follow);\nself.setYSpeed(-14);").coded(7, "self.destroyTimer(follow);").coded(8, "self.toHelpless();"),
        ]);
        let box_ = |d: u32, more: &str| format!("{{ damage: {d}, direction: 45, power: 40, kbConstant: 60, priority: 1, effect_id: \"effect_hit1\"{more} }}");
        f.attacks = [
            ("a", format!("{{ attackSound1_id: \"crafty_ping\", attackBoxes: {{ attackBox: {} }} }}", box_(3, ""))), ("a_forward_tilt", format!("{{ attackBoxes: {{ attackBox: {} }} }}", box_(8, ""))),
            ("a_air", format!("{{ attackBoxes: {{ attackBox: {} }} }}", box_(10, ""))), ("a_forwardsmash", format!("{{ chargetime_max: 30, attackBoxes: {{ attackBox: {} }} }}", box_(15, ""))),
            ("throw_forward", format!("{{ attackBoxes: {{ attackBox: {} }} }}", box_(7, ", bypassGrabbed: true"))), ("b_forward", format!("{{ attackBoxes: {{ attackBox: {} }} }}", box_(9, ""))),
            ("b_up", format!("{{ attackBoxes: {{ attackBox: {} }} }}", box_(5, ""))), ("b", "{ chargetime_max: 45 }".into()), ("b_down", "{ }".into()),
        ].iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ");
        f.members = CLASS.into();
        f.sounds = vec![("crafty_ping".into(), test_content::tone(500.0, 0.03))];
        let ends = events();
        let (events, states) = ends.split_once('\u{0}').unwrap();
        f.sources = vec![source("Counter", COUNTER), source("SSF2Event", events), source("CState", states)];
        f.shots = vec![Shot { name: "dart".into(), frames: 3, class: None, stats: format!("width: 12, height: 12, time_max: 90, xspeed: 11, yspeed: 0, gravity: 0.2, attack_idle: {{ attackBoxes: {{ attackBox: {} }} }}", box_(4, "")) },
            // (a bomb, which hits harder thrown than lying there)
            Shot { name: "bomb".into(), frames: 2, class: None, stats: format!("width: 14, height: 14, time_max: 60, xspeed: 3, yspeed: -4, gravity: 0.6, attack_idle: {{ attackBoxes: {{ attackBox: {} }} }}, attack_toss: {{ attackBoxes: {{ attackBox: {}, attackBox2: {} }} }}", box_(5, ""), box_(12, ""), box_(2, "")) }];
        f.effects = vec![("spark".into(), 3)];
    });
    let classes: Vec<(String, &str)> = MEMBERS.iter().map(|(l, m)| (crafty.clip_class(l), *m)).collect();
    fighters_with(&[crafty], |parts, sources| {
        for (class, members) in &classes {
            let s = sources.iter_mut().find(|s| s.path == format!("{}.as", class.rsplit('.').next().unwrap())).unwrap_or_else(|| panic!("no {class}"));
            s.text = s.text.replacen("\t\tpublic var xframe:String;\n", &format!("\t\tpublic var xframe:String;\n{members}"), 1);
        }
        // (the bomb's clip as it is thrown, before the one that shows it: nothing later shows another by its place)
        let at = parts.clips.iter().position(|c| c.class.as_deref() == Some("crafty_bomb")).unwrap();
        let thrown = parts.clips[at - 1].clone();
        parts.clips.insert(at, thrown);
        parts.clips[at + 1].frames.push(vec![placed(1, at, 0.0, 0.0, "stance")]);
        parts.clips[at + 1].labels.insert(1, "attack_toss".into());
        // the dart's own clip: nine frames of what it is drawn as, by its labels
        let outer = parts.clips.iter().find(|c| c.class.as_deref() == Some("crafty_dart")).unwrap();
        let ssf2_converter::package_build::What::Clip(inner) = outer.frames[0][0].what else { panic!("the dart shows a clip") };
        let dart = &mut parts.clips[inner];
        dart.class = Some("crafty_fla.dart_90".into());
        dart.frames = dart.frames.iter().cycle().take(9).cloned().collect();
        dart.labels = [(1, "fly"), (4, "stuck"), (6, "vanish")].map(|(f, l)| (f, l.to_string())).into();
        sources.push(timeline("crafty_fla.dart_90", DART, &[
            (0, "self = SSF2API.getProjectile(this);\nvar owner:* = self.getOwner();\nvar held:Number = owner.getGlobalVariable(\"held\");\ndmg = dmg + 10 * (held / owner.getAttackStat(\"chargetime_max\"));\nself.updateAttackBoxStats(1, { damage: dmg });\n\
                 self.addEventListener(SSF2Event.ATTACK_HIT, toVanish);\nself.addEventListener(SSF2Event.ATTACK_HIT_SHIELD, toVanish);\nself.addEventListener(SSF2Event.HIT_WALL, toVanish);\nself.addEventListener(SSF2Event.GROUND_TOUCH, toStick);".into()),
            (3, "turns++;\nif (turns < 20) {\n\tgotoAndPlay(\"fly\");\n} else {\n\tgotoAndPlay(\"vanish\");\n}".into()),
            (5, "gotoAndPlay(\"stuck\");".into()), (6, "self.playSound(\"crafty_ping\");".into()), (8, "self.destroy();\nstop();".into()),
        ]));
    })
}

/// crafty converted: its files are under `crafty/`
pub fn crafty() -> &'static Project {
    static ONE: OnceLock<Project> = OnceLock::new();
    ONE.get_or_init(|| Project::convert(&[("crafty", &package(""))], |_| {}))
}

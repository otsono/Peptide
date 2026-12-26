//! which of a stage's spawns wait on the hazards switch is the stage's own decision, made in its
//! class: read from its code, whichever way a compiler names a class in it.

use ssf2_converter::abc_parser::{extract_hazard_gate, HazardGate};
use test_content::Stage;

/// the yard's objects under a stage that does `members`, its class's name nothing like its id
fn yard(members: &str) -> Stage { Stage::yard().edit(|s| s.members = members.into()) }

/// the switch as the whole stage reads it, and the class it is read from
fn gate(stage: &Stage) -> HazardGate {
    let dir = tempfile::tempdir().unwrap();
    ssf2_converter::parse_stage_opts(&test_content::write(dir.path(), "it", &stage.package()), false).unwrap().hazard_gate
}

/// the same read off the one class, the way the stage reader asks for it
fn of_class(stage: &Stage, class: &str) -> HazardGate {
    let swf = ssf2_converter::ssf::decompress(&stage.package()).unwrap();
    let blocks: Vec<_> = ssf2_converter::swf_parser::parse(&swf).unwrap().abc_blocks.iter().map(|b| ssf2_converter::abc_parser::parse(b).unwrap()).collect();
    assert!(blocks.iter().any(|b| b.classes.iter().any(|c| c.name.ends_with(class))), "the package has {class}");
    blocks.iter().map(|b| extract_hazard_gate(b, class)).find(|g| g.checked).unwrap_or_default()
}

#[test]
fn only_what_is_spawned_with_the_switch_on_waits_for_it() {
    let table = [
        ("asked as the stage is made", Stage::yard().members, vec!["Faller"]),
        ("asked every frame", "
		override public function update():void {
			SSF2API.spawnEnemy(Pool);
			if (SSF2API.isHazardsOn()) {
				SSF2API.spawnEnemy(Faller);
			}
			SSF2API.spawnPlatform(Slider);
		}".into(), vec!["Faller"]),
        ("asked twice", "
		override public function initialize():void {
			if (SSF2API.isHazardsOn()) {
				SSF2API.spawnEnemy(Faller);
			}
		}

		override public function update():void {
			if (SSF2API.isHazardsOn()) {
				SSF2API.spawnEnemy(Pool);
			}
		}".into(), vec!["Faller", "Pool"]),
        ("a platform it asks for", "
		override public function initialize():void {
			SSF2API.spawnEnemy(Faller);
			if (SSF2API.isHazardsOn()) {
				SSF2API.spawnPlatform(Slider);
			}
		}".into(), vec!["Slider"]),
    ];
    for (what, members, want) in table {
        // (a class named in two steps, as our own compiler writes it, and in one)
        for getlex in [false, true] {
            let stage = yard(&members).edit(|s| s.getlex = getlex);
            for got in [gate(&stage), of_class(&stage, "YardStage")] {
                assert!(got.checked, "{what}, in one step {getlex}");
                let mut classes = got.gated_classes;
                classes.sort();
                assert_eq!(classes, want, "{what}, in one step {getlex}");
            }
        }
    }
}

/// asked and only written down: the switch is the stage's, with nothing waiting on it
#[test]
fn a_stage_that_keeps_the_answer_gates_nothing_by_it() {
    let stage = yard("
		private var on:Boolean = false;

		override public function initialize():void {
			on = SSF2API.isHazardsOn();
			SSF2API.spawnEnemy(Pool);
		}");
    for getlex in [false, true] {
        let got = gate(&stage.clone().edit(|s| s.getlex = getlex));
        assert_eq!((got.checked, got.gated_classes), (true, vec![]));
    }
}

#[test]
fn a_stage_that_never_asks_gates_nothing() {
    let stage = yard("
		override public function initialize():void {
			SSF2API.spawnEnemy(Faller);
		}");
    for (stage, class) in [(&stage, "YardStage"), (&Stage::plain(), "MeadowStage")] {
        for got in [gate(stage), of_class(stage, class)] { assert_eq!((got.checked, got.gated_classes), (false, vec![]), "{class}"); }
    }
}

//! stages ported from made-up packages (`test_content::Stage`): the ground, boxes, marks, art and
//! objects a package states, read back as numbers worked out by hand from what it states, and the
//! stage written from them. A stage's numbers come out 1.3 times what its package says.

use serde_json::Value;
use ssf2_converter::{emit_stage, parse_stage_opts, stage_parser::BgLayer, Rect, SpawnPoint, StageModel};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use test_content::{source, write, Source, Stage};

const PLUGIN: &str = "/pluginMetadata/com.fraymakers.FraymakersMetadata";

fn read(stage: &Stage) -> StageModel { read_with(stage, false) }

/// `art`: the pictures too, which take longer
fn read_with(stage: &Stage, art: bool) -> StageModel {
    let dir = tempfile::tempdir().unwrap();
    parse_stage_opts(&write(dir.path(), &stage.id, &stage.package()), art).unwrap()
}

/// the stage read with its art and written: the model, the package's folder, and what holds them
fn written(stage: &Stage) -> (StageModel, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    // (the writer takes the sounds and the code from the package itself)
    let m = parse_stage_opts(&write(dir.path(), &stage.id, &stage.package()), true).unwrap();
    let (out, project) = emit_stage(&m, &dir.path().join("out")).unwrap();
    assert!(project.is_file());
    (m, out, dir)
}

/// to the hundredth of a pixel, what a package's own units keep
fn near(v: f64) -> f64 { (v * 100.0).round() / 100.0 }

/// left, top, right, bottom
fn edges(r: &Rect) -> [f64; 4] { [near(r.left()), near(r.top()), near(r.right()), near(r.bottom())] }

/// the ground: whether a fighter drops through it, and its box, solid and widest first
fn ground(m: &StageModel) -> Vec<(bool, [f64; 4])> {
    let mut all: Vec<_> = m.platforms.iter().map(|p| (p.drop_through, edges(&p.rect))).collect();
    all.sort_by(|a, b| a.partial_cmp(b).unwrap());
    all
}

const FLOOR: (bool, [f64; 4]) = (false, [-339.95, 130.0, 339.95, 208.0]);
const DECKS: [(bool, [f64; 4]); 3] = [(true, [-234.0, 39.0, -104.0, 46.8]), (true, [-65.0, -52.0, 65.0, -44.2]), (true, [104.0, 39.0, 234.0, 46.8])];

type Pictures<'a> = Vec<(&'a str, Vec<(u32, u32, f64, f64)>)>;

/// art layers: the clip each is, and each picture's size and place
fn pictures(layers: &[BgLayer]) -> Pictures<'_> {
    layers.iter().map(|l| (l.clip.as_str(), l.frames.iter().map(|f| (f.w, f.h, near(f.x), near(f.y))).collect())).collect()
}

/// the camera's clips: a layer for each, and how far it follows the camera
fn pans(m: &StageModel) -> Vec<(&str, Option<(f64, f64)>)> {
    m.art.background.iter().filter(|l| m.cam_backgrounds.contains(&l.clip)).map(|l| (l.clip.as_str(), l.pan)).collect()
}

/// each kind of made-up stage reads as the ground it is laid out with, whatever its clips are named
#[test]
fn every_shape_of_stage_reads_as_its_ground() {
    let all = |more: &[(bool, [f64; 4])]| [more, &DECKS].concat();
    let table = [
        ("a floor and three decks", Stage::plain(), all(&[FLOOR])),
        ("clips named nothing like what they are", Stage::plain().edit(|s| s.unnamed = true), all(&[FLOOR])),
        ("code that names a class in one step", Stage::yard().edit(|s| s.getlex = true), all(&[FLOOR])),
        ("a floor alone", Stage::plain().edit(|s| s.soft.clear()), vec![FLOOR]),
        ("two floors with a pit between", Stage::plain().edit(|s| { s.soft.clear(); s.solids = vec![[-300.0, 100.0, -50.0, 160.0], [50.0, 100.0, 300.0, 160.0]] }),
            vec![(false, [-390.0, 130.0, -65.0, 208.0]), (false, [65.0, 130.0, 390.0, 208.0])]),
        ("a hill", Stage::plain().edit(|s| { s.solids.clear(); s.slopes = vec![hill()] }), all(&[(false, [-390.0, 78.0, 390.0, 208.0])])),
        ("a low ceiling over the floor", Stage::plain().edit(|s| { s.soft.clear(); s.solids.push([-100.0, -200.0, 100.0, -180.0]) }), vec![FLOOR, (false, [-130.0, -260.0, 130.0, -234.0])]),
    ];
    for (what, stage, want) in &table { assert_eq!(&ground(&read(stage)), want, "{what}"); }
}

/// up from the left, level, and down again
fn hill() -> Vec<(f64, f64)> { vec![(-300.0, 100.0), (-100.0, 60.0), (100.0, 60.0), (300.0, 100.0), (300.0, 160.0), (-300.0, 160.0)] }

/// a platform the stage places with a class of its own moves by its own code: an object that carries
/// what a fighter stands on, not a piece of the ground
#[test]
fn a_moving_platform_is_an_object_that_carries_its_top() {
    let m = read(&Stage::yard().edit(|s| s.placed.push(("yard_slider".into(), -100.0, -120.0, "slide".into()))));
    assert_eq!(ground(&m), [&[FLOOR][..], &DECKS].concat());
    let slides: Vec<_> = m.hazards.iter().filter(|h| h.class_name.as_deref() == Some("Slider")).collect();
    let [slide] = slides[..] else { panic!("one slider, got {}", slides.len()) };
    // (placed at -100, -120 with a box from -40, 0 to 40, 8: its middle is at -100, -116)
    assert_eq!((slide.instance_name.as_deref(), slide.declared_kind.as_str(), slide.parked), (Some("slide"), "platform", false));
    assert_eq!([slide.x, slide.y, slide.w, slide.h].map(near), [-130.0, -150.8, 104.0, 10.4]);
    let [(kind, top)] = &slide.body_faces[..] else { panic!("a top alone, got {:?}", slide.body_faces) };
    assert_eq!((*kind, top.iter().map(|p| (near(p.0), near(p.1))).collect::<Vec<_>>()), ("FLOOR", vec![(-52.0, -5.2), (52.0, -5.2)]));
    let code = slide.reconstructed_script.as_deref().unwrap();
    assert!(code.contains("self.setX(self.getX() + (right ? 2 : -2));"), "{code}");

    let plain = read(&Stage::plain());
    assert_eq!((plain.platforms.len(), plain.hazards.len(), plain.warnings.len()), (4, 0, 0), "a stage that moves nothing");
}

/// a clip that holds the box it is itself the ground of is one platform, not two. Two that only
/// look alike (under a name of their own, at another height, solid under soft) stay two
#[test]
fn a_platform_in_its_own_holder_is_one_platform() {
    let holding = |outer: &str, inner: &str, held: [f64; 4]| ground(&read(&Stage::plain().edit(|s| {
        s.soft.clear();
        s.holders.push((outer.into(), [-60.0, -100.0, 60.0, -92.0], inner.into(), held));
    })));
    let (deck, inside) = ((true, [-78.0, -130.0, 78.0, -119.6]), [-55.0, -100.0, 50.0, -94.0]);
    assert_eq!(holding("lift_platform", "", inside), [FLOOR, deck]);
    assert_eq!(holding("lift_platform", "step_platform", inside), [FLOOR, deck, (true, [-71.5, -130.0, 65.0, -122.2])]);
    assert_eq!(holding("lift_platform", "", [-55.0, -80.0, 50.0, -74.0]), [FLOOR, deck, (true, [-71.5, -104.0, 65.0, -96.2])]);
    assert_eq!(holding("lift_platform", "lift_terrain", inside), [FLOOR, (false, [-71.5, -130.0, 65.0, -122.2]), deck]);
}

/// a background whose clip starts on an empty frame still has its art: 300 by 180 around the two
/// pictures, from the left of the first and the top of the second
#[test]
fn art_after_an_empty_frame_is_found() {
    for late in [1, 3] {
        let m = read_with(&Stage::plain().edit(|s| s.late = late), true);
        let mut want = vec![(1, 1, -195.0, -26.0)];
        want.push((300, 180, -195.0, -26.0));
        let got = pictures(&m.art.background);
        assert_eq!((got.len(), got[0].0), (1, "background"));
        let mut frames = got[0].1.clone();
        frames.dedup();
        assert_eq!(frames, want, "{late} empty");
    }
}

/// a strip of scenery with `ground` in its name, wider than the floor, is a picture: never something to stand on
#[test]
fn scenery_named_like_ground_is_only_art() {
    let m = read_with(&Stage::plain().edit(|s| s.scenery.push(("meadow_groundloop".into(), [1200.0, 0.0, 2000.0, 80.0], [9, 9, 9]))), true);
    assert_eq!(ground(&m), [&[FLOOR][..], &DECKS].concat());
    assert_eq!(edges(&m.main_floor().unwrap().rect), FLOOR.1);
    let strip = pictures(&m.art.background).into_iter().find(|p| p.0 == "meadow_groundloop");
    assert_eq!(strip, Some(("meadow_groundloop", vec![(800, 80, 1560.0, 0.0)])));
}

/// everything a plain stage states, read back
#[test]
fn a_plain_stage_reads_as_it_is_laid_out() {
    let m = read_with(&Stage::plain().edit(|s| s.id = "test_stage".into()), true);
    assert_eq!((m.id.as_str(), m.display_name.as_str(), m.scale), ("test_stage", "Test Stage", 1.3));
    assert_eq!(ground(&m), [&[FLOOR][..], &DECKS].concat());
    assert_eq!(edges(&m.main_floor().unwrap().rect), FLOOR.1);
    // (the blast zone holds the camera's box)
    assert_eq!(edges(m.death_box.as_ref().unwrap()), [-780.0, -585.0, 780.0, 520.0]);
    assert_eq!(edges(m.camera_box.as_ref().unwrap()), [-546.0, -390.0, 546.0, 338.0]);
    let marks = |all: &[SpawnPoint]| all.iter().map(|p| (p.index, near(p.x), near(p.y))).collect::<Vec<_>>();
    assert_eq!(marks(&m.entrances), [(0, -195.0, 130.0), (1, 195.0, 130.0), (2, -78.0, 130.0), (3, 78.0, 130.0)]);
    assert_eq!(marks(&m.respawns), [(0, -156.0, -130.0), (1, 156.0, -130.0), (2, -52.0, -130.0), (3, 52.0, -130.0)]);
    assert_eq!(m.ledges.map(|(l, r)| (near(l), near(r))), Some((-339.95, 339.95)));
    assert_eq!(m.ssf2_music, ["bgm_meadow", "bgm_night"]);
    assert!(!m.fm_music.is_empty() && m.fm_music.iter().all(|b| b.starts_with("bgm_")), "{:?}", m.fm_music);
    assert_eq!(m.warnings, Vec::<String>::new());
    // art behind the fighters and none of the ground's own boxes drawn
    assert_eq!(pictures(&m.art.background), [("background", vec![(300, 180, -195.0, -26.0)])]);
    assert_eq!((m.art.foreground.len(), m.art.foreground_elements.len(), m.art.stage_frames.len(), m.art.stage_elements.len()), (0, 0, 0, 0));
}

fn scenic() -> Stage {
    Stage::plain().edit(|s| {
        s.id = "quarry".into();
        s.solids.clear();
        s.slopes = vec![hill()];
        s.foreground = vec![(80, 20, [40, 60, 40], -200.0, 90.0)];
        s.camera_art = [("sky", "xPanMultiplier: 0.5, yPanMultiplier: 0.4"), ("hills", ""), ("clouds", "xPanMultiplier: 0.02, yPanMultiplier: 0.03")]
            .map(|(n, pan)| (format!("quarry_{n}"), pan.to_string())).to_vec();
    })
}

/// a camera background with no clip, a clip its code makes that no package has, and a track none has are noted as missing
#[test]
fn what_a_stage_names_that_no_package_has_is_noted() {
    use ssf2_converter::shared_packages::take_stage_missing;
    take_stage_missing();
    written(&Stage::plain().edit(|s| s.camera_art = vec![("meadow_sky".into(), "xPanMultiplier: 0.5, yPanMultiplier: 0.4".into())]));
    let music = ["bgm_meadow", "bgm_night"];
    assert_eq!(take_stage_missing().borrowed, music);
    read_with(&Stage::plain().edit(|s| {
        s.camera_art = vec![("meadow_sky".into(), "xPanMultiplier: 0.5, yPanMultiplier: 0.4 }, { linkage_id: \"meadow_gone\"".into())];
        s.members = "\t\toverride public function initialize():void {\n\t\t\tvar c:* = SSF2API.getMCByLinkageName(\"meadow_lost\");\n\t\t}\n".into();
    }), true);
    let mut gone = take_stage_missing().borrowed;
    gone.sort();
    assert_eq!(gone, ["meadow_gone", "meadow_lost"]);
}

/// each clip the camera shows follows it as far as it says, or as far as the widest picture leaves
/// room for where it says nothing, and the written stage says the same
#[test]
fn camera_backgrounds_each_keep_their_own_pan() {
    let (m, out, _dir) = written(&scenic().edit(|s| (s.wide, s.tall) = (2560, 440)));
    // (nothing said: the widest picture's, 2560 on a 640 view: (2560 - 640) / (2 * (2560 + 640)), and 440 on 360)
    assert_eq!(pans(&m), [("quarry_sky", Some((0.5, 0.4))), ("quarry_hills", Some((0.3, 0.05))), ("quarry_clouds", Some((0.02, 0.03)))]);
    // (a picture too big for a texture ships at half its size and is drawn at twice that: what is said of it is as drawn)
    let sky = &m.art.background.iter().find(|l| l.clip == "quarry_sky").unwrap().frames[0];
    assert_eq!((sky.w, sky.h, sky.scale_x, sky.scale_y), (1280, 220, 2.0, 2.0));
    let none = read_with(&Stage::plain(), true);
    assert_eq!((pans(&none), none.art.background.iter().filter(|l| l.pan.is_some()).count()), (vec![], 0));

    let entity = json(&out.join("library/entities/quarry.entity"));
    let names: Vec<&str> = entity["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).filter(|n| n.starts_with("parallax")).collect();
    assert_eq!(names, ["parallax0", "parallax1", "parallax2"]);
    let stats = std::fs::read_to_string(out.join("library/scripts/stage/quarryStageStats.hx")).unwrap();
    let said = |key: &str| -> Vec<&str> { stats.lines().filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix(": ")).map(|v| v.trim_end_matches(',')).collect() };
    assert_eq!(said("animationId")[1..], ["\"parallax0\"", "\"parallax1\"", "\"parallax2\""]);
    assert_eq!(said("xPanMultiplier"), ["0.5", "0.3", "0.02"]);
    assert_eq!(said("yPanMultiplier"), ["0.4", "0.05", "0.03"]);
    assert_eq!((said("originalBGWidth"), said("originalBGHeight")), (vec!["2560"; 3], vec!["440"; 3]), "each is laid out on the widest one's plate");
    assert_eq!(said("mode"), ["ParallaxMode.PAN"; 3], "it follows the camera, and is not tiled to its bounds");
    assert_eq!(said("depth"), ["2000", "1990", "1980"]);
}

/// a floor that is not level keeps every corner along its top, in the model and in the written line
#[test]
fn a_hill_keeps_its_slope() {
    let (m, out, _dir) = written(&scenic());
    let floor = m.main_floor().unwrap();
    let top = [(-390.0, 130.0), (-130.0, 78.0), (130.0, 78.0), (390.0, 130.0)];
    let run = &floor.outline.iter().find(|(kind, _)| *kind == "FLOOR").unwrap().1;
    assert_eq!(run.iter().map(|p| (near(p.0), near(p.1))).collect::<Vec<_>>(), top);
    let entity = json(&out.join("library/entities/quarry.entity"));
    let lines: Vec<Vec<f64>> = all(&entity, "symbols").iter().filter(|s| s["type"] == "LINE_SEGMENT")
        .map(|s| s["points"].as_array().unwrap().iter().map(|v| near(v.as_f64().unwrap())).collect()).collect();
    assert!(lines.contains(&top.iter().flat_map(|p| [p.0, p.1]).collect()), "{lines:?}");
}

fn json(path: &Path) -> Value { serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap() }
fn all<'a>(entity: &'a Value, list: &str) -> &'a Vec<Value> { entity[list].as_array().unwrap() }

fn files(dir: &Path, ending: &str) -> Vec<PathBuf> {
    let mut found = vec![];
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() { found.extend(files(&p, ending)) } else if p.to_string_lossy().ends_with(ending) { found.push(p) }
    }
    found.sort();
    found
}

/// every name an entity gives for another part of itself (or a picture beside it) is there; `whole`:
/// and it has no part nothing names
fn check_graph(entity: &Value, pictures: &BTreeSet<String>, what: &str, whole: bool) {
    let ids = |list: &str| all(entity, list).iter().map(|x| x["$id"].as_str().unwrap().to_string()).collect::<BTreeSet<_>>();
    let named = |list: &str, key: &str| all(entity, list).iter().flat_map(|x| x[key].as_array().unwrap()).map(|v| v.as_str().unwrap().to_string()).collect::<BTreeSet<_>>();
    let symbols: BTreeSet<String> = all(entity, "keyframes").iter().filter_map(|k| k["symbol"].as_str().map(String::from)).collect();
    for (kind, asked, there) in [("layers", named("animations", "layers"), ids("layers")), ("keyframes", named("layers", "keyframes"), ids("keyframes")), ("symbols", symbols, ids("symbols"))] {
        assert_eq!(asked.difference(&there).collect::<Vec<_>>(), Vec::<&String>::new(), "{what}: {kind} that are not there");
        assert!(!asked.is_empty() && (!whole || asked == there), "{what}: {kind} nothing names");
    }
    let images: BTreeSet<String> = all(entity, "symbols").iter().filter(|s| s["type"] == "IMAGE").map(|s| s["imageAsset"].as_str().unwrap().to_string()).collect();
    assert_eq!(images.difference(pictures).collect::<Vec<_>>(), Vec::<&String>::new(), "{what}: pictures");
}

/// the written package holds together: every entity's parts all name each other, the stage has the
/// layers one needs, and its own art is behind the fighters with what goes before them in front
#[test]
fn a_written_stage_holds_together() {
    for (stage, front) in [(Stage::plain(), 0), (scenic(), 1), (Stage::yard(), 1)] {
        let (id, (m, out, _dir)) = (stage.id.as_str(), written(&stage));
        let pictures: BTreeSet<String> = files(&out, ".png.meta").iter().map(|p| json(p)["guid"].as_str().unwrap().to_string()).collect();
        let entities: BTreeMap<String, Value> = files(&out, ".entity").iter().map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), json(p))).collect();
        for (name, entity) in &entities { check_graph(entity, &pictures, name, name == id); }

        let entity = &entities[id];
        assert_eq!(entity.pointer(&format!("{PLUGIN}/objectType")).unwrap(), "STAGE");
        let manifest = json(&out.join("library/manifest.json"));
        assert_eq!((&manifest["resourceId"], &manifest["content"][0]["type"], &manifest["content"][0]["id"]), (&id.into(), &"stage".into(), &id.into()));
        let layers: BTreeMap<&str, &Value> = all(entity, "layers").iter().map(|l| (l["$id"].as_str().unwrap(), l)).collect();
        let anim = all(entity, "animations").iter().find(|a| a["name"] == "stage").unwrap();
        let order: Vec<&Value> = anim["layers"].as_array().unwrap().iter().map(|l| layers[l.as_str().unwrap()]).collect();
        let points = |kind: &str| order.iter().filter(|l| l.pointer(&format!("{PLUGIN}/pointType")).is_some_and(|t| t == kind)).count();
        assert_eq!((points("ENTRANCE_POINT"), points("RESPAWN_POINT")), (4, 4));
        let fighters = order.iter().position(|l| l.pointer(&format!("{PLUGIN}/containerType")).is_some_and(|t| t == "CHARACTERS_CONTAINER")).unwrap();
        assert!(order.iter().rposition(|l| l["type"] == "IMAGE").is_none_or(|last| last < fighters), "{id}: the stage's own art is behind the fighters");
        let pieces: Vec<&String> = entities.keys().filter(|n| n.contains("_foreground_")).collect();
        let script = std::fs::read_to_string(out.join(format!("library/scripts/stage/{id}Script.hx"))).unwrap();
        // (80 by 20 at -200, 90)
        let put: Vec<&str> = script.lines().filter(|l| l.contains("_foreground_") && l.contains("plane: \"foreground\" }")).collect();
        assert_eq!((m.art.foreground_elements.len(), pieces.len(), put.len()), (front, front, front), "{id}");
        for (piece, line) in pieces.iter().zip(put) { assert!(line.contains(&format!("id: \"{piece}\", seg: false, x: -260, y: 117,")), "{line}"); }
    }
}

/// a class of the stage's own, `body` its members
fn class(name: &str, base: &str, body: &str) -> Source {
    source(name, format!("package {{\n\tpublic class {name} extends {base} {{\n\t\tpublic function {name}(arg0:*) {{\n\t\t\tsuper(arg0);\n\t\t}}\n{body}\n\t}}\n}}\n"))
}

/// what a stage's code makes is there, where the code puts it, with the hit, the code and the art its
/// class states; a class nothing makes is only what another is built on
#[test]
fn what_a_stage_spawns_is_its_objects() {
    let stage = Stage::plain().edit(|s| {
        s.id = "quarry".into();
        s.members = "\t\toverride public function initialize():void {\n\t\t\tvar p:* = SSF2API.spawnEnemy(Crusher);\n\t\t\tp.setX(100);\n\t\t\tp.setY(-50);\n\t\t}\n".into();
        s.clips = vec![("quarry_crusher".into(), [90, 90, 110], [-20.0, -40.0, 20.0, 0.0], String::new())];
        s.sources = vec![class("Weight", "SSF2Enemy", ""), class("Crusher", "Weight", r#"
		override public function getOwnStats():Object {
			return { linkage_id: "quarry_crusher" };
		}

		override public function getAttackStats():Object {
			return { idle: { refreshRate: 20, attackBoxes: { attackBox: { damage: 12, direction: 45, power: 60, kbConstant: 70 } } } };
		}

		override public function update():void {
			setY(getY() + 9);
		}"#)];
    });
    for (getlex, how) in [(false, "found, then read"), (true, "read in one step")] {
        let (m, out, _dir) = written(&stage.clone().edit(|s| s.getlex = getlex));
        let [h] = &m.hazards[..] else { panic!("{how}: one object, got {:?}", m.hazards.iter().map(|h| &h.label).collect::<Vec<_>>()) };
        assert_eq!((h.class_name.as_deref(), h.linkage_id.as_deref(), h.parked), (Some("Crusher"), Some("quarry_crusher"), false), "{how}");
        assert_eq!([h.x, h.y].map(near), [130.0, -91.0], "{how}: 100 across, and the middle of a 40 tall box that stands at -50");
        assert_eq!((h.w, h.h), (52.0, 52.0), "{how}");
        // (a hit every 20 frames at thirty a second is every 40 at sixty)
        assert_eq!((h.damage, h.knockback, h.angle, h.kb_growth, h.rehit), (12.0, 60.0, 45.0, 70.0, 40), "{how}");
        assert_eq!(h.reconstructed_script.as_deref(), Some("function update() {\n\tself.setY(self.getY() + 9);\n\treturn;\n}\n"), "{how}");
        assert_eq!(m.deferred, [("Weight".to_string(), "SSF2Enemy".to_string(), None)], "{how}");
        if getlex { continue }
        let content: Vec<Value> = json(&out.join("library/manifest.json"))["content"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect();
        assert_eq!(content, ["quarry", "quarryCrusher"]);
        let script = |name: &str| std::fs::read_to_string(out.join(format!("library/scripts/hazard/quarryCrusher{name}.hx"))).unwrap();
        assert!(script("HitboxStats").contains("hitbox0: { damage: 12, angle: 45, "), "{}", script("HitboxStats"));
        assert!(script("Script").contains("self.setY(self.getY() + 11.7);"), "nine down is 11.7 in this engine's units:\n{}", script("Script"));
        let entity = json(&out.join("library/entities/quarryCrusher.entity"));
        let hit = all(&entity, "symbols").iter().find(|s| s["type"] == "COLLISION_BOX").unwrap();
        assert_eq!(["x", "y", "scaleX", "scaleY"].map(|k| hit[k].as_f64().unwrap()), [-26.0, -26.0, 52.0, 52.0]);
    }
    assert_eq!(read(&Stage::plain()).hazards.len(), 0);
}

/// an object the stage makes and never places (it stands where its own code goes to) is shipped all
/// the same, a platform as much as an enemy, however the stage's code names its class
#[test]
fn what_a_stage_spawns_and_does_not_place_is_still_shipped() {
    for getlex in [false, true] {
        let m = read(&Stage::yard().edit(|s| s.getlex = getlex));
        let objects: Vec<_> = m.hazards.iter().map(|h| (h.class_name.as_deref().unwrap(), h.linkage_id.as_deref().unwrap(), h.parked)).collect();
        assert_eq!(objects, [("Faller", "yard_faller", true), ("Pool", "yard_pool", true), ("Slider", "yard_slider", true)], "in one step {getlex}");
        assert_eq!(m.deferred, vec![], "in one step {getlex}");
    }
}

/// where the stage's code puts an object by its class is where it is, whichever call makes it
#[test]
fn an_object_is_put_where_the_code_that_makes_it_says() {
    for (call, base) in [("spawnEnemy", "SSF2Enemy"), ("spawnItem", "SSF2Item"), ("spawnPlatform", "SSF2Platform"), ("spawnProjectile", "SSF2Projectile")] {
        for getlex in [false, true] {
            let m = read(&Stage::plain().edit(|s| {
                s.getlex = getlex;
                s.members = format!("\t\toverride public function initialize():void {{\n\t\t\tvar p:* = SSF2API.{call}(Crate);\n\t\t\tp.setX(100);\n\t\t\tp.setY(-50);\n\t\t}}\n");
                s.clips = vec![("meadow_crate".into(), [90, 90, 110], [-20.0, -40.0, 20.0, 0.0], String::new())];
                s.sources = vec![class("Crate", base, "\t\toverride public function getOwnStats():Object { return { linkage_id: \"meadow_crate\" }; }")];
            }));
            let got: Vec<_> = m.hazards.iter().map(|h| (h.class_name.as_deref().unwrap(), near(h.x), h.parked)).collect();
            assert_eq!(got, [("Crate", 130.0, false)], "{call}, in one step {getlex}");
        }
    }
}

/// what a stage's code fills the air with is read off its class (how many, over how much, how each
/// moves), and written as the particle its own code moves, never more of them than this engine draws
#[test]
fn weather_is_written_as_its_class_states_it() {
    // (its class is named nothing like the stage's id, and the clip it drops is told by the class it is handed)
    let falling = |args: &str| Stage::plain().edit(|s| {
        s.members = format!(r#"
		private var drops:*;

		override public function initialize():void {{
			drops = new Drizzle(meadow_drop{args});
			SSF2API.getStage().getWeatherMC().addChild(drops.getContainer());
		}}"#);
        s.clips = vec![("meadow_drop".into(), [120, 160, 220], [-1.0, -4.0, 1.0, 4.0], String::new())];
        s.sources = vec![source("Drizzle", r#"package {
	public class Drizzle {
		private var m_count:int;
		private var m_width:Number;
		private var m_height:Number;
		private var holder:*;
		private var drop:*;

		public function Drizzle(arg0:Class, arg1:int = 40, arg2:Number = 640, arg3:Number = 360) {
			super();
			m_count = arg1;
			m_width = arg2;
			m_height = arg3;
			drop = new arg0();
			drop.scaleX = 0.5 + Math.random() * 0.25;
		}

		public function getContainer():* { return holder; }

		public function update():void {
			drop.y = drop.y + (6 + Math.random() * 2);
			drop.x = drop.x - 1;
		}
	}
}
"#)];
    });
    // (640 by 360 is 832 by 468 here)
    for (args, count, w, shown) in [("", 40, 832.0, 40), (", 12, 320", 12, 416.0, 12), (", 5000", 5000, 832.0, 200)] {
        let (m, out, _dir) = written(&falling(args));
        let [air] = &m.weathers[..] else { panic!("one weather, got {}", m.weathers.len()) };
        assert_eq!((air.linkage.as_str(), air.field.as_str(), air.count, near(air.width), near(air.height), air.art.w, air.art.h), ("meadow_drop", "drops", count, w, 468.0, 2, 8), "{args}");
        let how = air.motion.unwrap();
        assert_eq!([Some(how.dy), Some(how.dx), how.scale].map(|d| d.map(|d| (d.base, d.rand))), [Some((6.0, 2.0)), Some((-1.0, 0.0)), Some((0.5, 0.25))], "{args}");
        let plan = json(&out.join("verify.json"));
        let made: Vec<&Value> = plan["made"].as_array().unwrap().iter().filter(|p| p["kind"] == "weather").collect();
        assert_eq!(made.iter().map(|p| (p["id"].as_str().unwrap(), p["count"].as_u64().unwrap())).collect::<Vec<_>>(), [("meadow_weather0", shown)], "{args}");
        let script = std::fs::read_to_string(out.join("library/scripts/stage/meadowScript.hx")).unwrap();
        // (its class is handed the particle, with the size of its clip)
        let handed = format!("drops_new({{ id: \"meadow_weather0\", w: 2, h: 8 }}{args});");
        assert!(script.contains(&handed), "no {handed} in\n{}", script.lines().filter(|l| l.contains("drops_new")).collect::<Vec<_>>().join("\n"));
        // (drawn around its middle)
        let drop = json(&out.join("library/entities/meadow_weather0.entity"));
        assert_eq!(["x", "y", "scaleX", "scaleY"].map(|k| near(drop["symbols"][0][k].as_f64().unwrap())), [-1.3, -5.2, 1.3, 1.3]);
    }
    // (a drop trails behind the way it goes, however it was drawn: these go left, so its top is on the right)
    for top in [-3.0, 1.0] {
        let m = read(&falling("").edit(|s| {
            s.clips[0].2 = [-3.0, -4.0, 3.0, 4.0];
            s.cuts = vec![vec![(top, -4.0), (top + 2.0, -4.0), (-top, 4.0), (-top - 2.0, 4.0)]];
        }));
        let drop = image::load_from_memory(&m.weathers[0].art.png).unwrap().to_rgba8();
        assert_eq!([(0, 0), (5, 0), (0, 7), (5, 7)].map(|(x, y)| drop.get_pixel(x, y)[3] > 60), [false, true, true, false], "drawn with its top at {top}");
    }
    assert!(read(&Stage::plain()).weathers.is_empty());
}

/// ground that says how it grips, and ground that pushes, does so to whoever stands on it
#[test]
fn ground_keeps_the_grip_and_push_it_declares() {
    let (m, out, _dir) = written(&Stage::plain().edit(|s| {
        s.clips = vec![("meadow_ice".into(), [200, 220, 240], [0.0, 0.0, 100.0, 10.0], "type = \"terrain\";\nself.decel_friction = 0.2;\nself.accel_friction = 0.4;".into()),
            ("meadow_belt".into(), [60, 60, 60], [0.0, 0.0, 100.0, 10.0], "type = \"terrain\";\nself.x_influence = -4;".into())];
        s.placed = vec![("meadow_ice".into(), -200.0, -150.0, "ice".into()), ("meadow_belt".into(), 100.0, -150.0, "belt".into())];
    }));
    assert_eq!(m.platforms.iter().filter_map(|p| p.friction).collect::<Vec<_>>(), [(0.2, 0.4)]);
    let script = std::fs::read_to_string(out.join("library/scripts/stage/meadowScript.hx")).unwrap();
    // (a speed is 0.65 of what it was, what it gains each frame half that)
    for want in ["{ x0: -260.0, x1: -130.0, y0: -199.0, y1: -178.0, f: 0.06500, a: 0.13000 }", "{ x0: 130.0, x1: 260.0, y0: -199.0, y1: -178.0, dx: -2.6000 }"] {
        assert!(script.contains(want), "no {want} in\n{}", script.lines().filter(|l| l.contains("x0:")).collect::<Vec<_>>().join("\n"));
    }
}

/// a stage with nothing solid has its decks where its pairs of ledges are, and one with a floor has only that
#[test]
fn a_stage_with_no_floor_stands_on_the_decks_its_ledges_mark() {
    let pairs = vec![(-261.5, 100.0, "left"), (-60.0, 100.0, "right"), (60.0, 100.0, "left"), (261.5, 100.0, "right")];
    let bridges = Stage::plain().edit(|s| { s.solids.clear(); s.soft.truncate(1); s.soft[0] = [-40.0, 30.0, 40.0, 36.0]; s.ledges = pairs.clone(); });
    let m = read(&bridges);
    assert_eq!(ground(&m), [(false, [-339.95, 130.0, -78.0, 194.0]), (false, [78.0, 130.0, 339.95, 194.0]), (true, [-52.0, 39.0, 52.0, 46.8])]);
    assert_eq!(m.platforms.iter().map(|p| p.visible).collect::<Vec<_>>(), [false, true, true], "a deck is drawn, as nothing in the stage is it");
    // (a pair on a platform that is there already marks that one)
    let there = ground(&read(&bridges.edit(|s| s.soft[0] = [-261.5, 100.0, -60.0, 106.0])));
    assert_eq!(there.iter().map(|(soft, at)| (*soft, at[0])).collect::<Vec<_>>(), [(false, 78.0), (true, -339.95)]);
    assert_eq!(ground(&read(&Stage::plain().edit(|s| s.ledges = pairs))), [&[FLOOR][..], &DECKS].concat());
}

/// which side of the fighters a clip is on is what the stage's code takes it from, whatever it is
/// called and wherever it is placed: each of these is placed in the background and named for another side
#[test]
fn a_clip_is_in_the_layer_the_code_takes_it_from() {
    let clips = [("getForeground", "far_background"), ("getForeground", "shade_mask"), ("getBackground", "haze_fg"), ("getMidground", "mist_fg")];
    let named = |by_class: bool, told: bool| read_with(&Stage::plain().edit(|s| {
        for (n, (_, name)) in clips.iter().enumerate() {
            // (each 20 wide and a height no other is; the code goes by the name it is placed under, or by its class)
            let class = if by_class { name.to_string() } else { format!("meadow_piece{n}") };
            s.scenery.push((class.clone(), [n as f64 * 50.0, -200.0, n as f64 * 50.0 + 20.0, -190.0 + n as f64], [200, 10 * n as u8, 30]));
            if !by_class { s.scenery_names.insert(class, name.to_string()); }
        }
        let takes: String = clips.iter().enumerate().map(|(n, (from, name))| format!("\t\t\tparts[{n}] = {from}().{name};\n")).collect();
        if told { s.members = format!("\t\tprivate var parts:Array = [];\n\n\t\toverride public function initialize():void {{\n{takes}\t\t}}\n"); }
    }), true);
    // (which layers have each clip's colour where it is placed)
    let sides = |m: &StageModel| -> Vec<Vec<&str>> {
        let still = |l: &BgLayer| l.frames.clone();
        let art = &m.art;
        let layers = [("back", art.background.iter().flat_map(still).collect::<Vec<_>>()), ("middle", art.stage_elements.iter().flat_map(still).chain(art.stage_frames.iter().cloned()).collect()),
            ("front", art.foreground_elements.iter().flat_map(still).chain(art.foreground.iter().cloned()).collect())];
        (0..clips.len()).map(|n| layers.iter().filter(|(_, frames)| frames.iter().any(|f| {
            let (x, y) = (n as f64 * 50.0 + 10.0 - f.x / m.scale, -195.0 - f.y / m.scale);
            let img = image::load_from_memory(&f.png).unwrap().to_rgba8();
            x >= 0.0 && y >= 0.0 && img.get_pixel_checked(x as u32, y as u32).is_some_and(|p| p.0 == [200, 10 * n as u8, 30, 255])
        })).map(|l| l.0).collect()).collect()
    };
    let want = [vec!["front"], vec!["front"], vec!["back"], vec!["middle"]];
    for by_class in [false, true] { assert_eq!(sides(&named(by_class, true)), want, "by its class: {by_class}"); }
    // (with no code to say, a name is all there is)
    assert_eq!(sides(&named(false, false)), [vec!["back"], vec![], vec!["front"], vec!["front"]]);
}

/// something that hurts and is only placed on the stage, which nothing in the code makes, is an object
/// of the stage where it was placed, with the hit its class states; a class neither placed nor made is not
#[test]
fn a_placed_object_that_hurts_is_a_hazard() {
    let hit = |damage: u32| format!("\t\toverride public function getAttackStats():Object {{\n\t\t\treturn {{ idle: {{ refreshRate: 15, attackBoxes: {{ attackBox: {{ damage: {damage}, direction: 80, power: 50, kbConstant: 40 }} }} }} }};\n\t\t}}");
    let (m, out, _dir) = written(&Stage::plain().edit(|s| {
        s.clips = vec![("meadow_thing".into(), [90, 90, 110], [-20.0, -10.0, 20.0, 0.0], "type = \"enemy\";\nclassAPI = Bramble;".into())];
        s.placed = vec![("meadow_thing".into(), 200.0, -100.0, "corner".into())];
        s.sources = vec![class("Bramble", "SSF2Enemy", &hit(9)), class("Unused", "SSF2Enemy", &hit(7))];
    }));
    let [h] = &m.hazards[..] else { panic!("one object, got {:?}", m.hazards.iter().map(|h| &h.label).collect::<Vec<_>>()) };
    assert_eq!((h.class_name.as_deref(), h.instance_name.as_deref(), h.declared_kind.as_str(), h.parked), (Some("Bramble"), Some("corner"), "enemy", false));
    // (its box is from 180, -110 to 220, -100)
    assert_eq!([h.x, h.y, h.w, h.h].map(near), [260.0, -136.5, 52.0, 13.0]);
    assert_eq!((h.damage, h.knockback, h.angle, h.kb_growth, h.rehit), (9.0, 50.0, 80.0, 40.0, 30));
    assert_eq!(ground(&m), [&[FLOOR][..], &DECKS].concat(), "and nothing to stand on");
    let stats: Vec<String> = files(&out, "HitboxStats.hx").iter().map(|f| std::fs::read_to_string(f).unwrap()).collect();
    let [stats] = &stats[..] else { panic!("one object's hits, got {}", stats.len()) };
    assert!(stats.contains("damage: 9, angle: 80, "), "{stats}");
}

/// a point put into a package: its clip is defined before the one that places it, its class is linked after the code that
/// has it, and it is there from the first frame, over everything the clip ever shows
#[test]
fn a_point_put_in_is_defined_linked_and_placed_in_order() {
    use ssf2_converter::layout_write;
    let stage = Stage::plain();
    let (m, out, _dir) = written(&stage);
    let was: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(out.join(format!("library/entities/{}.entity", m.id))).unwrap()).unwrap();
    let mut now = was.clone();
    let list = |e: &mut serde_json::Value, k: &str, v: serde_json::Value| e[k].as_array_mut().unwrap().push(v);
    list(&mut now, "layers", serde_json::json!({ "$id": "l", "name": "spot", "type": "POINT", "keyframes": ["k"], "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "pointType": "PIVOT_POINT" } } }));
    list(&mut now, "keyframes", serde_json::json!({ "$id": "k", "length": 1, "symbol": "s" }));
    list(&mut now, "symbols", serde_json::json!({ "$id": "s", "type": "POINT", "x": 13.0, "y": 26.0, "rotation": 0 }));
    let camera = now["layers"].as_array().unwrap().iter().find(|l| l["name"] == "Camera Box").unwrap()["$id"].clone();
    now["animations"].as_array_mut().unwrap().iter_mut().find(|a| a["layers"].as_array().unwrap().contains(&camera)).unwrap()["layers"].as_array_mut().unwrap().push("l".into());
    let plan = layout_write::plan(&layout_write::read(&m, &was), Some(&m), &was, &now);
    assert!(plan.adds.len() == 1 && plan.moves.is_empty() && plan.not_written.is_empty(), "{plan:?}");
    let (bytes, _) = layout_write::write(&ssf2_converter::ssf::decompress(&stage.package()).unwrap(), &plan).unwrap();
    let buf = swf::decompress_swf(&bytes[..]).unwrap();
    let tags = swf::parse_swf(&buf).unwrap().tags;
    let links = tags.iter().rposition(|t| matches!(t, swf::Tag::SymbolClass(_))).unwrap();
    let swf::Tag::SymbolClass(new) = &tags[links] else { unreachable!() };
    assert!(new.len() == 1 && tags.iter().rposition(|t| matches!(t, swf::Tag::DoAbc2(_))).unwrap() < links && matches!(tags[links + 1], swf::Tag::ShowFrame));
    let places = |t: &swf::Tag| matches!(t, swf::Tag::PlaceObject(p) if p.action == swf::PlaceObjectAction::Place(new[0].id));
    let own = tags.iter().position(|t| matches!(t, swf::Tag::DefineSprite(s) if s.id == new[0].id)).unwrap();
    let (home, clip) = tags.iter().enumerate().find_map(|(i, t)| match t { swf::Tag::DefineSprite(s) if s.tags.iter().any(places) => Some((i, s)), _ => None }).unwrap();
    let at = clip.tags.iter().position(places).unwrap();
    let deepest = clip.tags.iter().filter_map(|t| match t { swf::Tag::PlaceObject(p) if !places(t) => Some(p.depth), _ => None }).max().unwrap();
    assert!(own < home && !clip.tags[..at].iter().any(|t| matches!(t, swf::Tag::ShowFrame)));
    assert!(matches!(&clip.tags[at], swf::Tag::PlaceObject(p) if p.depth > deepest && p.name.is_some()));
}

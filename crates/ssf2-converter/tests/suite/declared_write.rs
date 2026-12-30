//! a fighter's declared values written back into its package, and read back the way an import reads them.

use ssf2_converter::declared_write::{box_changes, read_from, write_into};
use test_content::{fighters_with, Fighter};

/// the hero with no class of its own, so all it is is stated once, whose forward tilt states the very numbers the first box of its down tilt does, and
/// whose getter only answers once it is asked to: what it states is jumped over, and so moves the
/// jump when a number takes more room
fn package() -> Vec<u8> {
    let hero = Fighter::hero().edit(|f| {
        f.plain = true;
        f.attacks = f.attacks.replace("a_forward_tilt: { attackBoxes: { attackBox: { damage: 8, direction: 35, power: 60, kbConstant: 70,", "a_forward_tilt: { attackBoxes: { attackBox: { damage: 6, direction: 65, power: 50, kbConstant: 60,");
    });
    let ssf = fighters_with(&[hero], |_, sources| {
        let main = sources.iter_mut().find(|s| s.path == "Main.as").unwrap();
        main.text = main.text.replace("\t\t\treturn { cData:", "\t\t\tif (SSF2API.isReady()) {\n\t\t\t\tregistered.asked = 7;\n\t\t\t}\n\t\t\treturn !SSF2API.isReady() ? null : { cData:");
    });
    ssf2_converter::ssf::decompress(&ssf).unwrap()
}

/// a package's method bodies, as the bytes of their code
fn methods(swf: &[u8]) -> Vec<Vec<u8>> {
    ssf2_converter::swf_parser::parse(swf).unwrap().abc_blocks.iter().flat_map(|b| ssf2_converter::abc_parser::parse(b).unwrap().method_bodies.into_iter().map(|m| m.bytecode)).collect()
}

#[test]
fn a_changed_value_is_written_into_the_package_and_nothing_else_moves() {
    let swf = package();
    let was = read_from(&swf, "hero").unwrap();
    let down = &was.attacks["strong_down_attack"].hitboxes;
    assert_eq!((down[0]["damage"], down[0]["direction"], down[1]["damage"], was.stats.as_ref().unwrap().values["gravity"]), (6.0, 65.0, 9.0, 1.3));
    let mut want = read_from(&swf, "hero").unwrap();
    // (a number a byte held that takes a double, one that takes two bytes, and a double)
    let hit = &mut want.attacks.get_mut("strong_down_attack").unwrap().hitboxes[0];
    hit.insert("damage".into(), 21.5);
    hit.insert("direction".into(), 135.0);
    want.stats.as_mut().unwrap().values.insert("gravity".into(), 1.55);

    let (out, written) = write_into(&swf, "hero", &want).unwrap();
    assert_eq!(written.changed, ["attacks.strong_down_attack.hitboxes.0.damage", "attacks.strong_down_attack.hitboxes.0.direction", "stats.gravity"]);
    assert!(written.not_written.is_empty(), "{written:?}");
    let json = |swf: &[u8]| serde_json::to_value(read_from(swf, "hero").unwrap()).unwrap();
    let mut told = json(&swf);
    let first = &mut told["attacks"]["strong_down_attack"]["hitboxes"][0];
    (first["damage"], first["direction"]) = (21.5.into(), 135.0.into());
    told["stats"]["values"]["gravity"] = 1.55.into();
    assert_eq!(json(&out), told);
    // the one method that states them is all that moved, and it still runs to its end
    let (a, b) = (methods(&swf), methods(&out));
    assert_eq!(a.len(), b.len());
    assert_eq!(a.iter().zip(&b).filter(|(a, b)| a != b).count(), 1, "methods written");
    assert!(ssf2_converter::clip_write::same_but_code(&swf, &out).unwrap());
    let block = ssf2_converter::swf_parser::parse(&out).unwrap().abc_blocks.into_iter().next_back().unwrap();
    let main = ssf2_converter::as3_source::classes(&block).unwrap().into_iter().find(|c| c.name == "Main").unwrap();
    assert!(main.text.contains("registered.asked = 7") && main.text.contains("damage: 21.5") && main.text.contains("gravity: 1.55"), "{}", main.text);
}

/// a number, a box or an attack taken out, and a text changed: each said once, with nothing written
#[test]
fn what_is_taken_out_or_is_a_text_is_said() {
    let hero = Fighter::hero().edit(|f| { f.plain = true; f.stats = format!("{}, crest: \"star\"", f.stats.trim_end().trim_end_matches(',')); });
    let swf = ssf2_converter::ssf::decompress(&fighters_with(&[hero], |_, _| ())).unwrap();
    let said = |change: &dyn Fn(&mut ssf2_converter::declared::Declared)| {
        let mut want = read_from(&swf, "hero").unwrap();
        change(&mut want);
        let written = write_into(&swf, "hero", &want).unwrap().1;
        assert!(written.changed.is_empty(), "{written:?}");
        written.not_written
    };
    assert!(said(&|_| ()).is_empty());
    let out = |path: &str| vec![format!("{path}: taken out, but the package still states it")];
    assert_eq!(said(&|d| { d.stats.as_mut().unwrap().values.remove("gravity"); }), out("stats.gravity"));
    assert_eq!(said(&|d| { d.attacks.get_mut("strong_down_attack").unwrap().hitboxes[1].remove("damage"); }), out("attacks.strong_down_attack.hitboxes.1.damage"));
    assert_eq!(said(&|d| { d.attacks.get_mut("strong_down_attack").unwrap().hitboxes.pop(); }), out("attacks.strong_down_attack.hitboxes.1"));
    assert_eq!(said(&|d| { d.attacks.remove("strong_down_attack"); }), out("attacks.strong_down_attack"));
    assert_eq!(said(&|d| { d.stats.as_mut().unwrap().names.insert("crest".into(), "moon".into()); }), ["stats.crest: a text, and only numbers are written"]);
}

/// only box values changed between the two is what a running game can take in place
#[test]
fn box_values_alone_are_told_from_other_changes() {
    let swf = package();
    let with = |change: &dyn Fn(&mut ssf2_converter::declared::Declared)| {
        let mut want = read_from(&swf, "hero").unwrap();
        change(&mut want);
        write_into(&swf, "hero", &want).unwrap().0
    };
    let boxes = with(&|d| { d.attacks.get_mut("strong_down_attack").unwrap().hitboxes[1].insert("damage".into(), 12.0); });
    let told: Vec<_> = box_changes(&swf, &boxes, "hero").unwrap().expect("box values only").iter().map(|c| (c.box_key.clone(), c.field.clone(), c.was, c.now)).collect();
    assert_eq!(told, [("attackBox2".to_string(), "damage".to_string(), 9.0, 12.0)]);
    assert!(box_changes(&swf, &swf, "hero").unwrap().is_some_and(|c| c.is_empty()));
    // and a stat is not one, with a box or without
    let both = with(&|d| {
        d.attacks.get_mut("strong_down_attack").unwrap().hitboxes[1].insert("damage".into(), 12.0);
        d.stats.as_mut().unwrap().values.insert("gravity".into(), 1.55);
    });
    assert!(box_changes(&swf, &both, "hero").unwrap().is_none());
}

/// a stat the package does not state goes in with its others, not in what one of them holds
#[test]
fn a_new_stat_goes_in_beside_the_others() {
    let hero = Fighter::hero().edit(|f| f.stats = format!("{}, crest: \"star\", marks: {{ one: 1 }}", f.stats.trim_end().trim_end_matches(',')));
    let swf = ssf2_converter::ssf::decompress(&fighters_with(&[hero], |_, _| ())).unwrap();
    let mut want = read_from(&swf, "hero").unwrap();
    assert_eq!(want.stats.as_ref().unwrap().names["crest"], "star");
    want.stats.as_mut().unwrap().values.insert("unstated".into(), 3.5);
    let (out, written) = write_into(&swf, "hero", &want).unwrap();
    assert_eq!(written.changed, ["stats.unstated"]);
    let json = |d| serde_json::to_value(d).unwrap();
    assert_eq!(json(read_from(&out, "hero").unwrap()), json(want));
}

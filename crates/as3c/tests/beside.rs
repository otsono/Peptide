//! code compiled across files and code blocks: a class before its base's file, a block cut down to
//! some of its classes, and classes compiled beside ones another block defines.

use as3c::Source;
use ssf2_converter::abc_codec::{self, TraitKindData};

fn src(path: &str, text: &str) -> Source { Source { path: path.into(), text: text.into() } }

/// the classes a block's scripts define, in the order the scripts come
fn defined(block: &[u8]) -> Vec<String> {
    let abc = abc_codec::parse(block).unwrap();
    abc.scripts.iter().flat_map(|s| &s.traits).filter_map(|t| match t.data {
        TraitKindData::Class { classi, .. } => abc.multiname_qualified(abc.instances[classi as usize].name),
        _ => None,
    }).collect()
}

#[test]
fn a_class_in_a_file_before_its_bases_is_defined_after_it() {
    let block = as3c::compile_bytes(&[
        src("Leaf.as", "package { public class Leaf extends Mid { } }"),
        src("Mid.as", "package { public class Mid extends Root { } }"),
        src("Other.as", "package { public class Other { } }"),
        src("Root.as", "package { public class Root { } }"),
    ]).unwrap();
    assert_eq!(defined(&block), ["Root", "Mid", "Leaf", "Other"]);
}

#[test]
fn a_block_cut_down_keeps_only_the_classes_named() {
    let block = as3c::compile_bytes(&[
        src("Gone.as", "package { public class Gone { public function Gone() { var f:Function = function():int { return 1; }; f(); } } }"),
        src("Root.as", "package { public class Root { public function hi():String { return \"hi\"; } } }"),
        src("Also.as", "package { public class Also { } }"),
        src("Kept.as", "package { public class Kept extends Root { override public function hi():String { return super.hi() + \"!\"; } } }"),
    ]).unwrap();
    let names = ["Root".to_string(), "Kept".to_string()];
    let cut = ssf2_converter::package_code::only_classes(&block, &names).unwrap().unwrap();
    let abc = abc_codec::parse(&cut).unwrap();
    assert_eq!(defined(&cut), ["Root", "Kept"]);
    assert_eq!((abc.instances.len(), abc.classes.len(), abc.scripts.len()), (2, 2, 2));
    // (each script makes the class its trait names)
    for s in &abc.scripts {
        let TraitKindData::Class { classi, .. } = s.traits[0].data else { panic!("a script with no class") };
        let body = abc.bodies.iter().find(|b| b.method == s.init).unwrap();
        let made = body.code.windows(2).find(|w| w[0] == 0x58).map(|w| w[1] as u32);
        assert_eq!(made, Some(classi));
    }
    assert!(ssf2_converter::package_code::only_classes(&block, &["Nobody".to_string()]).unwrap().is_none());
}

#[test]
fn classes_compile_beside_ones_another_block_defines() {
    let own = [src("Mine.as", "package { public class Mine extends Root { public function twice():String { return hi() + hi(); } } }")];
    assert!(as3c::compile_bytes(&own).is_err(), "the base is not named without the block beside it");
    let block = as3c::compile_beside(&["Root".to_string()], &own).unwrap();
    assert_eq!(defined(&block), ["Mine"]);
}

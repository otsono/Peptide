//! the source model finds a stage's class and its objects: the stage by what it extends, each object
//! with its kind (the class under the api root it reaches). The stage reader finds the same ones its
//! own way, and the two are held to each other.

use ssf2_converter::{abc_parser, compile::{short, Runtime}, ssf2_objects::game_object_classes, stage_abc, swf_parser};
use test_content::{source, Fighter, Stage};

#[test]
fn the_model_finds_each_stage_and_its_objects() {
    let runtime = Runtime::load(&Runtime::locate().expect("the runtime's tables are in the repo"));
    // the api's own names, as the converter renames them
    let name = |n: &str| runtime.names.classes.get(n).cloned().unwrap_or_else(|| n.to_string());
    let (enemy, item, platform) = ("SSF2Enemy", "SSF2Item", "SSF2Platform");
    let more = Stage::yard().edit(|s| {
        // an object two classes under the api's, and a class that is no object
        let of = |name: &str, base: &str| source(name, format!("package {{\n\tpublic class {name} extends {base} {{\n\t\tpublic function {name}(arg0:*) {{\n\t\t\tsuper(arg0);\n\t\t}}\n\t}}\n}}\n"));
        s.sources.extend([of("BigFaller", "Faller"), of("Crate", item), source("Tally", "package {\n\tpublic class Tally {\n\t\tpublic function Tally() {\n\t\t\tsuper();\n\t\t}\n\t}\n}\n")]);
    });
    type Row = (Stage, &'static str, Vec<(&'static str, &'static str)>);
    let table: [Row; 3] = [
        (Stage::plain(), "MeadowStage", vec![]),
        (Stage::yard(), "YardStage", vec![("Faller", enemy), ("Pool", enemy), ("Slider", platform)]),
        (more, "YardStage", vec![("BigFaller", enemy), ("Crate", item), ("Faller", enemy), ("Pool", enemy), ("Slider", platform)]),
    ];
    for (stage, class, objects) in table {
        let bytes = stage.package();
        let (model, _) = runtime.read_package(&bytes).unwrap();
        let (registered, _, clip) = model.stage().expect("the stage it registers");
        assert_eq!((short(&registered), model.sprites.contains_key(&clip)), (class, true));
        assert_eq!(model.descendants(&name("SSF2Stage")).iter().map(|c| short(&c.name)).collect::<Vec<_>>(), [class]);
        let want: Vec<(String, String)> = objects.iter().map(|(c, base)| (c.to_string(), name(base))).collect();
        let roots = [name("SSF2GameObject"), name("SSF2CollisionBoundary")];
        let mut got = model.kinds_under(&roots.iter().map(String::as_str).collect::<Vec<_>>());
        got.retain(|(c, _)| !c.starts_with("SSF2") && !c.starts_with("Peptide"));
        assert_eq!(got, want, "{class}: the model's");

        let swf = ssf2_converter::ssf::decompress(&bytes).unwrap();
        let blocks: Vec<_> = swf_parser::parse(&swf).unwrap().abc_blocks.iter().map(|b| abc_parser::parse(b).unwrap()).collect();
        assert_eq!(blocks.iter().find_map(|b| stage_abc::extract_stage_in(b, &blocks)).map(|m| m.doc_class).as_deref(), Some(class));
        let classes: Vec<_> = blocks.iter().flat_map(|b| b.classes.clone()).collect();
        let mut theirs: Vec<(String, String)> = game_object_classes(&classes).into_iter().map(|g| (g.class_name, name(&g.base))).collect();
        theirs.retain(|(c, _)| !c.starts_with("SSF2"));
        theirs.sort();
        assert_eq!(theirs, want, "{class}: the stage reader's");
    }
}

#[test]
fn a_fighter_has_no_stage() {
    let runtime = Runtime::load(&Runtime::locate().expect("the runtime's tables are in the repo"));
    let (model, _) = runtime.read_package(&Fighter::hero().package()).unwrap();
    assert!(model.stage().is_none());
}

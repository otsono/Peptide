//! which fighters a package holds, and what it calls itself: read off what its `Main` registers

use crate::common::{self, Project};
use ssf2_converter::abc_parser::{self, MainPackageMetadata};
use test_content::{source, Fighter, Parts};

#[test]
fn an_id_is_the_getters_name_in_lowercase() {
    for (getter, id) in [
        ("getZed", Some("zed")), ("getAlphaTwo", Some("alphatwo")), ("getalphatwo", Some("alphatwo")), ("getGiant_Morph", Some("giant_morph")),
        ("get", None), ("init", None), ("", None), ("forget", None),
    ] { assert_eq!(abc_parser::derive_id_from_bundle_method_name(getter).as_deref(), id, "{getter}"); }
}

/// the name of its files: the getter's words, or an id's where no getter is known
#[test]
fn file_names_keep_the_getters_words() {
    for (from, name) in [
        ("getZed", "Zed"), ("getAlphaTwo", "AlphaTwo"), ("getalphatwo", "Alphatwo"), ("getGiant_Morph", "GiantMorph"),
        ("zed", "Zed"), ("giant_morph", "Giantmorph"), ("get", ""), ("", ""),
    ] { assert_eq!(abc_parser::pascal_form(from), name, "{from}"); }
}

/// what a package whose `Main` has this constructor and these members says of itself
fn said(constructor: &str, members: &str) -> Option<MainPackageMetadata> {
    let main = source("Main", format!("package {{\n\tpublic dynamic class Main extends SSF2Asset {{\n\t\tpublic function Main() {{\n\t\t\tsuper();\n{constructor}\n\t\t}}\n{members}\n\t}}\n}}\n"));
    read(&test_content::swf(Parts::default(), &[main]))
}

fn read(swf: &[u8]) -> Option<MainPackageMetadata> {
    let blocks = ssf2_converter::swf_parser::parse(swf).unwrap().abc_blocks;
    assert!(!blocks.is_empty());
    blocks.iter().find_map(|b| abc_parser::extract_main_package_metadata(&abc_parser::parse(b).unwrap()))
}

const GETTERS: &str = "\t\tpublic function getZed():Object { return {}; }\n\t\tpublic function getAlpha_Two():Object { return {}; }\n\t\tpublic function getmoth():Object { return {}; }\n\t\tpublic function getLeftover():Object { return {}; }";

fn characters(constructor: &str) -> Vec<String> {
    said(constructor, GETTERS).expect("it has a Main").characters.iter().map(|(id, method)| format!("{id}={method}")).collect()
}

#[test]
fn the_fighters_are_the_ones_registered_in_their_order() {
    assert_eq!(characters("register(\"characters\", [getZed()]);"), ["zed=getZed"]);
    // (not by name, and not the getter that is in the class but not in the list)
    assert_eq!(characters("register(\"characters\", [getZed(), getAlpha_Two(), getmoth()]);"), ["zed=getZed", "alpha_two=getAlpha_Two", "moth=getmoth"]);
    assert_eq!(characters("register(\"characters\", [this.getmoth(), this.getZed()]);"), ["moth=getmoth", "zed=getZed"]);
    // (asked through a variable, as packages written with one do)
    assert_eq!(characters("var self:* = this;\nself.register(\"characters\", [self.getAlpha_Two(), self.getZed()]);"), ["alpha_two=getAlpha_Two", "zed=getZed"]);
    assert!(characters("register(\"characters\", []);\ngetZed();").is_empty());
    assert!(characters("register(\"id\", \"zed\");").is_empty());
}

#[test]
fn what_a_package_calls_itself_and_carries() {
    let m = said(r#"
register("music", [{ id: "bgm_dawn" }, { id: "bgm_ash" }]);
register("resources", { movieclips: ["zed_fighter", "a_puff"], sounds: ["zed_hit", "a_bell"] });
register("guid", "8d3f0c1e-0000-4000-8000-00000000c0de");
register("id", "zed");
register("characters", [getZed()]);"#, GETTERS).unwrap();
    assert_eq!((m.id.as_deref(), m.guid.as_deref()), (Some("zed"), Some("8d3f0c1e-0000-4000-8000-00000000c0de")));
    assert_eq!(m.music, ["bgm_dawn", "bgm_ash"]);
    assert_eq!(m.movieclips, ["zed_fighter", "a_puff"]);
    assert_eq!(m.sounds, ["zed_hit", "a_bell"]);
    let none = said("", "").unwrap();
    assert!(none.id.is_none() && none.guid.is_none() && none.characters.is_empty() && none.music.is_empty() && none.movieclips.is_empty() && none.sounds.is_empty());
}

/// a package with no `Main` (a table of costumes) says nothing, and that is no error
#[test]
fn a_package_without_a_main_says_nothing() {
    let shelf = source("Shelf", "package {\n\tpublic class Shelf {\n\t\tpublic function getZed():Object { return {}; }\n\t}\n}\n");
    assert!(read(&test_content::swf(Parts::default(), &[shelf])).is_none());
}

/// a `Main` that registers no list of fighters: each of its getters is one
#[test]
fn getters_are_taken_where_no_list_is_registered() {
    let small = |id: &str| Fighter::rival().edit(|f| { (f.id, f.display) = (id.into(), id.into()); f.moves.truncate(2); });
    let package = test_content::fighters_with(&[small("zed"), small("moth")], |_, sources| {
        let main = &mut sources.last_mut().unwrap().text;
        *main = main.replace("register(\"characters\", [getzed(), getmoth()]);", "");
        assert!(!main.contains("\"characters\""));
    });
    let p = Project::convert(&[("some_file", &package)], |_| {});
    assert_eq!(p.summary.characters, ["zed", "moth"]);
}

#[test]
fn the_log_says_where_a_fighter_came_from() {
    let source = common::hero().json("hero/conversion_log.json")["ssf2_source"].clone();
    assert_eq!(source, serde_json::json!({ "package_id": "hero", "package_guid": ssf2_converter::uuid_gen::det_uuid("test-content::hero"), "source_method": "Main::gethero" }));
}

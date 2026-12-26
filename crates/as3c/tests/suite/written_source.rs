//! every class of every kind of package, written out as the source an imported mod shows
//! (`ssf2_converter::as3_source`), reads as ActionScript: each file parses. what is in a class and
//! what running it gives is held in transplant_packages.rs

use as3_parser::ns::*;
use ssf2_converter::as3_source::classes;
use test_content::{avm::write_code, blocks, source, Fighter, Stage};

/// what is wrong with a file, as the parser says it
pub fn errors(name: &str, text: &str) -> Vec<String> {
    let cu = CompilationUnit::new(Some(name.into()), text.into());
    ParserFacade(&cu, ParserOptions::default()).parse_program();
    cu.diagnostics().iter().filter(|d| d.is_error()).map(|d| {
        let line = text.lines().nth(d.location().first_line_number().saturating_sub(1)).unwrap_or("").trim();
        format!("{} `{line}`", d.format_english())
    }).collect()
}

/// the classes of a package's own code (its blocks but the api's), each parsed
fn written(package: &[u8]) -> Vec<(String, String)> {
    let swf = ssf2_converter::ssf::decompress(package).unwrap();
    let api = &test_content::api().classes;
    let mut out: Vec<_> = ssf2_converter::swf_parser::parse(&swf).unwrap().abc_blocks.iter().flat_map(|b| classes(b).unwrap()).map(|c| (c.name, c.text)).collect();
    for (name, text) in &out {
        let wrong = errors(name, text);
        assert!(wrong.is_empty(), "{name}: {}\n{text}", wrong.join(" | "));
        // (what could not be read is marked, and still parses)
        assert!(!text.contains("/* ? */"), "{name}: not all of it is read:\n{text}");
    }
    out.retain(|c| !api.contains(&c.0));
    out.sort();
    out
}

/// the classes of a fighter's package: itself, its clips, and what it puts into a match
fn of(f: &Fighter, more: &[&str]) -> Vec<String> {
    let clips = f.moves.iter().map(|m| f.clip_class(&m.label));
    clips.chain([format!("{}Ext", f.id), format!("{}_fighter", f.id)]).chain(more.iter().map(|s| s.to_string())).collect()
}

#[test]
fn every_class_of_a_package_is_written_as_source_that_parses() {
    let (hero, rival) = (Fighter::hero(), Fighter::rival());
    let shots = ["hero_shot", "hero_smoke", "hero_spark"];
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    let starts = |id: &str| (1..=4).flat_map(|n| [format!("{id}_fla.p{n}_Start_{}", n + 8), format!("{id}_fla.p{n}_Spawn_{}", n + 8)]).collect::<Vec<_>>();
    for (what, package, own) in [
        ("a fighter", hero.package(), of(&hero, &shots)),
        ("one with nothing beside it", rival.package(), of(&rival, &[])),
        ("two fighters", test_content::fighters(&[hero.clone(), rival.clone()]), [of(&hero, &shots), of(&rival, &[])].concat()),
        ("a stage", Stage::yard().package(), [starts("yard"), words("YardStage stage_yard Faller Pool Slider yard_faller yard_pool yard_slider yard_bg yard_far yard_boundary
            yard_ledge_mc_left yard_ledge_mc_right yard_platform0 yard_platform1 yard_platform2 yard_terrain0")].concat()),
        ("a plain stage", Stage::plain().package(), [starts("meadow"), words("MeadowStage stage_meadow meadow_boundary meadow_ledge_mc_left meadow_ledge_mc_right
            meadow_platform0 meadow_platform1 meadow_platform2 meadow_terrain0")].concat()),
        ("what all share", test_content::misc(&test_content::costumes()), words("fx_ring fx_spark")),
        ("music", test_content::music(), words("tune_track")),
    ] {
        let mut want = [own, words("Main")].concat();
        want.sort();
        assert_eq!(written(&package).into_iter().map(|c| c.0).collect::<Vec<_>>(), want, "{what}");
    }
}

/// every kind of member, name and default a block can state, as the source that states it
#[test]
fn every_kind_of_member_is_written_as_it_is_declared() {
    let all = classes(&blocks::every_kind()).unwrap();
    for c in &all { assert_eq!(errors(&c.name, &c.text), [""; 0], "{}", c.text); }
    let text = |name: &str| all.iter().find(|c| c.name == name).unwrap().text.as_str();
    assert_eq!(all.len(), 3);
    assert_eq!(text("kit.Counts"), "package kit {\n\tpublic interface Counts {\n\t}\n}\n");
    assert_eq!(text("kit_fla.Widget_7"), "package kit_fla {\n\timport kit.Widget;\n\n\tpublic dynamic class Widget_7 extends Widget {\n\t}\n}\n");
    let widget: Vec<&str> = text("kit.Widget").lines().map(str::trim).filter(|l| l.starts_with("p") || l.starts_with("o")).collect();
    assert_eq!(widget, [
        "package kit {",
        "public final class Widget extends Base implements Counts {",
        "protected static const MOST:int = 2147483647;",
        "public var items:Vector.<int>;",
        "public var others:Vector.<Widget> = null;",
        "public var least:int = -2147483648;",
        "public var color:uint = 4279312947;",
        "public const RATE:Number = 0.65;",
        "public var title:String = \"caf\u{e9}\";",
        "public var worn:String = \"caf\u{fffd}\";",
        "public var on:Boolean = true;",
        "public var off:Boolean = false;",
        "public var space:*;",
        "public var nothing:*;",
        "public function Widget(arg0:int, arg1:Number = 0.65, arg2:Boolean = true, arg3:String = \"a \\\"b\\\" \\\\ c\", arg4:* = null) {",
        "public static function make(arg0:int = null, arg1:int = -2147483648, arg2:uint = 4294967295, arg3:Number = 3, arg4:Boolean = false, arg5:* = undefined):Widget {",
        "public final function run(arg0:int, ...rest):int {",
        "override public function get width():Number {",
        "override public final function set width(arg0:Number):* {",
        "private function hidden():* {",
    ]);
}

/// code with something in it there are no words for says so in that place, and still parses
#[test]
fn what_cannot_be_read_is_marked() {
    let block = blocks::block(&[], &[source("Odd", "package { public class Odd { public var n:*; public function look():void { n = 1; } public function other():int { return 2; } } }")]);
    let mut abc = ssf2_converter::abc_codec::parse(&block).unwrap();
    write_code(&mut abc, "Odd", "look", 2, 1, "getlocal0\npushscope\ngetlocal0\ngetouterscope 0\nsetproperty n\nreturnvoid");
    let all = classes(&ssf2_converter::abc_codec::write(&abc)).unwrap();
    let text = &all[0].text;
    assert_eq!(errors("Odd", text), [""; 0], "{text}");
    assert_eq!(text.matches("/* ? */").count(), 1, "{text}");
    assert!(text.contains("\t\tpublic function look():void {\n\t\t\tn = (/* ? */ null);\n\t\t}\n") && text.contains("return 2;"), "{text}");
}

/// a type called on a value by the way other compilers write it, and choices thirty deep (each one more
/// must not double the work)
#[test]
fn calls_on_nothing_and_deep_choices_are_read() {
    let deep = (0..30).rev().fold("30".to_string(), |rest, k| format!("(a == {k} ? {k} : {rest})"));
    let block = blocks::block(&[], &[source("Odd", format!("package {{ public class Odd {{ public var n:*; public function look():void {{ n = 1; }} public function pick(a:int):int {{ return {deep}; }} }} }}"))]);
    let mut abc = ssf2_converter::abc_codec::parse(&block).unwrap();
    write_code(&mut abc, "Odd", "look", 4, 1, "getlocal0\npushscope\ngetlocal0\ngetlex String\ngetglobalscope\npushbyte 5\ncall 1\nsetproperty n\nreturnvoid");
    let text = &classes(&ssf2_converter::abc_codec::write(&abc)).unwrap()[0].text;
    assert_eq!(errors("Odd", text), [""; 0], "{text}");
    assert!(text.contains("\t\t\tn = String(5);\n") && !text.contains("/* ? */"), "{text}");
    let row = text.lines().find(|l| l.contains("return (")).unwrap_or_else(|| panic!("{text}")).replace("arg0", "a");
    assert_eq!(row.trim(), format!("return {deep};"));
}

/// the parser these tests go by says what is wrong with a file
#[test]
fn a_file_that_does_not_parse_is_said_to() {
    assert_eq!(errors("A", "package { public class A { public var n:int = 1; } }"), [""; 0]);
    let wrong = errors("A", "package {\n public class A { public var an odd:int; }\n}");
    assert!(wrong.len() == 1 && wrong[0].starts_with("A:2:"), "{wrong:?}");
}

//! what a block of code reads as: a block with every kind of name, member, number and default
//! (`test_content::blocks::every_kind`), held to what it states, entry by entry. the pools count
//! from 1 with a filler at 0, and one that lost its filler would rename every symbol of a file
//! without failing anything, so each is pinned whole.

use ssf2_converter::abc_parser::{self, AbcFile, Trait};
use ssf2_converter::disasm;
use test_content::blocks;

fn read() -> AbcFile { abc_parser::parse(&blocks::every_kind()).expect("the block reads") }

/// a member as `kind name method slot type`, and its value in whichever of the three ways it is kept
fn shown(traits: &[Trait]) -> Vec<String> {
    traits.iter().map(|t| {
        let value = [t.default.map(|v| format!("number {v:?}")), t.default_str.clone().map(|v| format!("string {v}")), t.default_lit.clone().map(|v| format!("literal {v}"))];
        format!("{} {} {} {} {} = {}", t.kind, t.name, t.method_idx, t.slot_idx, t.type_name.as_deref().unwrap_or("-"), value.into_iter().flatten().collect::<Vec<_>>().join(" and "))
    }).collect()
}

#[test]
fn pools_count_from_one() {
    let abc = read();
    let strings: Vec<&str> = abc.strings.iter().map(|s| &**s).collect();
    assert_eq!(strings[..18], ["", "", "int", "__AS3__.vec", "Vector", "uint", "Number", "String", "Boolean", "kit", "Widget", "kit_fla", "Widget_7", "Counts", "Base", "kit:Widget", "made", "http://kit.example/ns"]);
    assert_eq!(strings[18..29], ["plainAttr", "loose", "looseAttr", "seen", "seenAttr", "caf\u{e9}", "caf\u{fffd}", "a \"b\" \\ c", "Tag", "key", "value"]);
    assert_eq!(abc.ints, [0, i32::MIN, i32::MAX, 1 << 28, -(1 << 28), 0x0FFF_FFFF, -1, 64]);
    assert_eq!(abc.uints, [0, 0xFF11_2233, 1 << 30, u32::MAX, 7]);
    let bits = |v: &[f64]| v.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert!(abc.doubles[0].is_nan() && abc.doubles[3].is_nan());
    assert_eq!(bits(&abc.doubles[1..3]), bits(&[0.65, -0.0]));
    assert_eq!(abc.doubles[4..], [f64::INFINITY, 3.0, 1e300]);
}

/// each of the eleven kinds of name keeps the format's number for it, its string and its namespace;
/// a type with parameters goes by its base, and what is only named as it runs has no name
#[test]
fn names_of_every_kind() {
    let abc = read();
    let names: Vec<(u8, u32, u32, &str)> = abc.multinames.iter().map(|m| (m.kind, m.name_idx, m.ns_idx, &*m.name)).collect();
    assert_eq!(names[..22], [
        (0, 0, 0, ""),
        (0x07, 2, 1, "int"), (0x07, 4, 2, "Vector"), (0x1D, 4, 0, "Vector"),
        (0x07, 5, 1, "uint"), (0x07, 6, 1, "Number"), (0x07, 7, 1, "String"), (0x07, 8, 1, "Boolean"),
        (0x07, 10, 3, "Widget"), (0x07, 12, 4, "Widget_7"), (0x07, 13, 3, "Counts"), (0x07, 14, 3, "Base"), (0x1D, 4, 0, "Vector"),
        (0x0D, 18, 1, "plainAttr"), (0x0F, 19, 0, "loose"), (0x10, 20, 0, "looseAttr"), (0x11, 0, 0, ""), (0x12, 0, 0, ""),
        (0x09, 21, 0, "seen"), (0x0E, 22, 0, "seenAttr"), (0x1B, 0, 0, ""), (0x1C, 0, 0, ""),
    ]);
}

#[test]
fn members_of_every_kind() {
    let abc = read();
    let names: Vec<(&str, &str, u32, u32)> = abc.classes.iter().map(|c| (c.name.as_str(), c.super_name.as_str(), c.constructor_idx, c.class_init_idx)).collect();
    // (a clip's class keeps its package, any other goes by its own name, and an interface has nothing above it)
    assert_eq!(names, [("Widget", "Base", 2, 1), ("kit_fla.Widget_7", "Widget", 8, 1), ("Counts", "", 9, 9)]);
    assert_eq!(shown(&abc.classes[0].instance_methods), [
        "0 items 0 1 Vector = ", "0 others 0 2 Vector = literal null", "0 least 0 3 int = number -2147483648.0", "0 color 0 4 uint = number 4279312947.0",
        "6 RATE 0 5 Number = number 0.65", "0 title 0 6 String = string caf\u{e9}", "0 worn 0 7 String = string caf\u{fffd}",
        "0 on 0 8 Boolean = literal true", "0 off 0 9 Boolean = literal false", "0 space 0 10 - = ", "0 nothing 0 0 - = literal null",
        "1 run 3 0 - = ", "2 width 4 0 - = ", "3 width 5 0 - = ", "1 hidden 6 0 - = ",
    ]);
    assert_eq!(shown(&abc.classes[0].class_methods), ["6 MOST 0 1 int = number 2147483647.0", "1 make 7 0 - = "]);
    assert!(abc.classes[1..].iter().all(|c| c.instance_methods.is_empty() && c.class_methods.is_empty()));
    let scripts: Vec<(u32, Vec<String>)> = abc.scripts.iter().map(|s| (s.init_method_idx, shown(&s.traits))).collect();
    assert_eq!(scripts, [
        (0, vec!["4 Widget 0 1 - = ".to_string(), "5 helper 6 2 - = ".into()]),
        (9, vec!["4 Widget_7 1 1 - = ".to_string(), "4 Counts 2 2 - = ".into()]),
    ]);
}

/// a parameter's default as the number it is and as the literal a script states: one entry for each
/// parameter, nothing where none is declared
#[test]
fn defaults_of_every_kind() {
    let abc = read();
    let methods: Vec<(&str, u32, u32)> = abc.methods.iter().map(|m| (&*m.name, m.param_count, m.return_type_idx)).collect();
    assert_eq!(methods, [("", 0, 0), ("", 0, 0), ("", 5, 0), ("Widget/run", 1, 1), ("", 0, 5), ("", 1, 0), ("", 0, 0), ("", 6, 8), ("", 0, 0), ("", 0, 0)]);
    let lit = |m: usize| abc.methods[m].optional_defaults.iter().map(|v| v.as_deref().unwrap_or("-")).collect::<Vec<_>>();
    assert_eq!(abc.methods[2].optionals, [None, Some(0.65), Some(1.0), None, Some(0.0)]);
    assert_eq!(lit(2), ["-", "0.65", "true", r#""a \"b\" \\ c""#, "-"]);
    // (the format's index 0 stands for 0, and a whole fraction loses its point)
    assert_eq!(abc.methods[7].optionals, [Some(0.0), Some(-2147483648.0), Some(4294967295.0), Some(3.0), Some(0.0), Some(0.0)]);
    assert_eq!(lit(7), ["0", "-2147483648", "4294967295", "3", "false", "-"]);
    assert_eq!((lit(3), lit(5)), (vec!["-"], vec!["-"]));
}

/// a missing argument is given its declared default on the way in, whichever parameter it is
#[test]
fn a_methods_defaults_are_applied_to_the_right_parameter() {
    let abc = read();
    assert_eq!(abc_parser::with_param_defaults("function make() {\n}\n".into(), abc.methods.get(2)),
        "function make() {\n\tif (arg1 == null) { arg1 = 0.65; }\n\tif (arg2 == null) { arg2 = true; }\n\tif (arg3 == null) { arg3 = \"a \\\"b\\\" \\\\ c\"; }\n}\n");
}

#[test]
fn bodies_keep_their_code_and_members() {
    let abc = read();
    let sizes: Vec<(u32, u32, u32)> = abc.method_bodies.iter().map(|b| (b.method_idx, b.max_stack, b.local_count)).collect();
    assert_eq!(sizes, [(0, 4, 1), (1, 4, 2), (2, 4, 3), (3, 4, 2), (4, 4, 5), (5, 4, 6), (6, 4, 7), (7, 4, 8), (8, 4, 9)]);
    assert_eq!(abc.method_bodies[3].bytecode, [0xD0, 0x30, 0x24, 200, 0x48, 0x29, 0x2D, 1, 0x48]);
    assert_eq!(shown(&abc.method_bodies[3].activation_traits), ["0 count 0 1 int = "]);
    for (i, b) in abc.method_bodies.iter().enumerate().filter(|(i, _)| *i != 3) {
        assert_eq!((b.bytecode.as_slice(), b.activation_traits.len()), (&[0xD0u8, 0x30, 0x47][..], 0), "body {i}");
    }
}

#[test]
fn a_block_with_nothing_in_it_and_a_broken_one() {
    let abc = abc_parser::parse(&blocks::nothing()).expect("an empty block reads");
    assert_eq!((abc.strings.len(), abc.ints.as_slice(), abc.uints.as_slice(), abc.doubles.len(), abc.multinames.len()), (1, &[0][..], &[0][..], 1, 1));
    assert!(abc.doubles[0].is_nan() && abc.methods.is_empty() && abc.classes.is_empty() && abc.scripts.is_empty() && abc.method_bodies.is_empty());
    let whole = blocks::every_kind();
    for cut in [0, 3, 40, whole.len() / 2, whole.len() - 1] { assert!(abc_parser::parse(&whole[..cut]).is_err(), "cut at {cut}"); }
}

/// the listing steps over every instruction there is by its own length, and calls it by its name:
/// one it took for shorter or longer would list the rest of a method as something else
#[test]
fn a_listing_steps_over_every_instruction() {
    let (abc, ops) = (read(), blocks::every_op());
    let (mut want, mut at) = (Vec::new(), 0);
    for op in &ops {
        let code = blocks::code(std::slice::from_ref(op));
        let said = format!("{op:?}").to_lowercase();
        // (the first four locals have an instruction each, of one byte)
        let own = if said.contains("local") && code.len() == 1 { said.chars().filter(char::is_ascii_digit).collect() } else { String::new() };
        let called = said.split(|c: char| !c.is_alphanumeric()).next().unwrap().to_string() + &own;
        want.push(format!("{at:05} {called}"));
        at += code.len();
    }
    let got: Vec<String> = disasm::listing(&blocks::code(&ops), &abc).lines().map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join(" ").replace('_', "")).collect();
    let first = want.iter().zip(&got).position(|(a, b)| a != b);
    assert_eq!((got.len(), first.map(|i| (&want[i], &got[i]))), (want.len(), None));
}

/// code no as3c block has (`blocks::rare`) says what it does: each comparison by the way it jumps, a
/// table of jumps as the tests it stands for, whatever falls outside it as the default
#[test]
fn code_other_compilers_write_reads_as_what_it_does() {
    let abc = abc_parser::parse(&blocks::rare()).expect("the block reads");
    let read = |name: &str| {
        let t = abc.classes[0].instance_methods.iter().find(|t| t.name == name).unwrap();
        let body = abc.method_bodies.iter().find(|b| b.method_idx == t.method_idx).unwrap();
        let params: Vec<String> = ["a", "b"][..abc.methods[t.method_idx as usize].param_count as usize].iter().map(|p| p.to_string()).collect();
        ssf2_converter::decompiler::decompile_method(body, &abc, name, &params).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    // (a jump past the first answer is an `if` for the second)
    for (name, jumps) in [("ifnlt", ">="), ("ifnle", ">"), ("ifngt", "<="), ("ifnge", "<"), ("iflt", "<"), ("ifle", "<="), ("ifgt", ">"), ("ifge", ">="), ("ifeq", "=="), ("ifne", "!="), ("ifstricteq", "=="), ("ifstrictne", "!=")] {
        assert_eq!(read(name), format!("function {name}(?a, ?b) {{ if (a {jumps} b) {{ return 2; }} else {{ return 1; }} }}"));
    }
    assert_eq!(read("choose"), "function choose(?a) { if (__truthy(a == 0)) { return 10; } else { if (__truthy(a == 1)) { return 11; } else { return 12; } } return; }");
    assert_eq!(read("both"), "function both(?a, ?b) { return ({ var _sc0 = (a); __truthy(_sc0) ? (b) : _sc0; }); }");
    assert_eq!(read("either"), "function either(?a, ?b) { return ({ var _sc1 = (a); __truthy(_sc1) ? _sc1 : (b); }); }");
    assert_eq!(read("counts"), "function counts(?a) { a = a + 1; return ((a + 1) + 1) - 1; }");
    assert_eq!(read("handled"), "function handled() { self.run(); return 1; }");
    assert_eq!(read("reset"), "function reset() { // super.reset() return; }");
}

/// a parameter or a local written again is read as it now is, and a value taken before the write is
/// the one from before
#[test]
fn a_write_is_what_later_reads_see() {
    let block = blocks::block(&[], &[test_content::source("Kit", "package { public class Kit {
        public function grown(a:Number):Number { a = a * 2; if (a > 3) { a = 1; } return a; }
        public function turned(a:Number):Number { while (a < 0) { a += 360; } return a; }
        public function taken(a:Array, i:int):* { a.push(i--); return i; }
        public function kept(n:Number):Number { var was:Number = n; n = 0; return was + n; } } }")]);
    let abc = abc_parser::parse(&block).unwrap();
    let read = |name: &str, params: &[&str]| {
        let t = abc.classes[0].instance_methods.iter().find(|t| t.name == name).unwrap();
        let body = abc.method_bodies.iter().find(|b| b.method_idx == t.method_idx).unwrap();
        let params: Vec<String> = params.iter().map(|p| p.to_string()).collect();
        ssf2_converter::decompiler::decompile_method(body, &abc, name, &params).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(read("grown", &["a"]), "function grown(?a) { a = a * 2; if (a > 3) { a = 1; } return a; }");
    assert_eq!(read("turned", &["a"]), "function turned(?a) { while (a < 0) { a = a + 360; } return a; }");
    assert_eq!(read("taken", &["a", "i"]), "function taken(?a, ?i) { var _v3 = null; _v3 = i; i = i - 1; a.push(_v3); return i; }");
    assert_eq!(read("kept", &["n"]), "function kept(?n) { var _v2 = null; _v2 = null; _v2 = n; n = 0; return _v2 + n; }");
    // the same, as the source it is shown as
    let text = ssf2_converter::as3_source::classes(&block).unwrap()[0].text.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in ["(arg0:Number):Number { arg0 *= 2; if (arg0 > 3) { arg0 = 1; } return arg0; }", "{ while (arg0 < 0) { arg0 += 360; } return arg0; }",
        "{ var local3 = arg1; arg1--; arg0.push(local3); return arg1; }", "{ var local2 = arg0; arg0 = 0; return local2 + arg0; }"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

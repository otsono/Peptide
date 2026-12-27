//! source that starts with a byte-order mark, as Windows editors save it.

use as3c::{changed_members, literal, Narrowed, Source};

const CODE: &str = "package game {\r\n\tpublic class Hero {\r\n\t\tpublic function weight():int { return 90; }\r\n\t\tpublic function stats():Object { var s:Object = { hp: 3 }; return s; }\r\n\t}\r\n}\r\n";

fn marked(text: &str) -> String { format!("\u{feff}{text}") }
fn compiled(text: String) -> Vec<u8> { as3c::compile_bytes(&[Source { path: "Hero.as".into(), text }]).unwrap() }

#[test]
fn a_marked_file_compiles_to_the_same_code() {
    assert_eq!(compiled(marked(CODE)), compiled(CODE.into()));
    let loose = "public class Hero { }";
    assert_eq!(compiled(marked(loose)), compiled(loose.into()));
}

#[test]
fn a_mark_is_no_change_and_hides_none() {
    assert!(matches!(changed_members(CODE, &marked(CODE), &[]).0, Narrowed::Unchanged));
    let edit = CODE.replace("90", "120");
    let Narrowed::Members(plain) = changed_members(CODE, &edit, &[]).0 else { panic!("the edit is one member") };
    let Narrowed::Members(cut) = changed_members(CODE, &marked(&edit), &[]).0 else { panic!("the marked edit is one member") };
    assert_eq!(compiled(cut), compiled(plain));
}

#[test]
fn a_marked_value_reads_the_same_and_keeps_its_place() {
    assert_eq!(literal::value(&marked("{ hp: 3 }")), literal::value("{ hp: 3 }"));
    let text = marked(CODE);
    let said = literal::stated(&text);
    let said: Vec<&str> = said.iter().map(|s| &text[s.at.0..s.at.1]).collect();
    assert_eq!(said, literal::stated(CODE).iter().map(|s| &CODE[s.at.0..s.at.1]).collect::<Vec<_>>());
    assert!(said.contains(&"{ hp: 3 }"));
}

#[test]
fn a_mark_or_a_wide_space_can_indent_a_string_of_many_lines() {
    for lead in ["\u{feff}", "\u{a0}", "  "] {
        compiled(format!("public class Hero {{ public var t:String = \"\"\"\n{lead}one\n{lead}two\"\"\"; }}"));
    }
}

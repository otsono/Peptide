//! a class file cut down to what was changed in it: every member that reads the same as it did in
//! an earlier copy of the file is left out, so compiling it into a package (`into_package`)
//! replaces only the members that were edited and adds the new ones. a member the earlier copy
//! has and this one does not stays in the package as it is: a file can't take a member away.

use as3_parser::ns::*;
use std::collections::HashMap;

/// what a file changes against an earlier copy of it
#[derive(Debug, PartialEq)]
pub enum Narrowed {
    /// every member reads as it did
    Unchanged,
    /// the file with the members that read as they did left out
    Members(String),
    /// one of the two doesn't parse: the file is taken whole, for the compiler to say why
    Unread,
}

/// `now` with each class member that reads exactly as it does in `was` (the same class, the same
/// name, kind and staticness) left out
pub fn changed_members(was: &str, now: &str) -> Narrowed {
    let (Some(before), Some(after)) = (members(was), members(now)) else { return Narrowed::Unread };
    let mut cut: Vec<(usize, usize)> = vec![];
    let mut kept = 0;
    for (key, (text, span)) in &after {
        if before.get(key).is_some_and(|(t, _)| t == text) { cut.push(*span); } else { kept += 1; }
    }
    if kept == 0 { return Narrowed::Unchanged; }
    cut.sort();
    let mut out = String::with_capacity(now.len());
    let mut at = 0;
    for (a, b) in cut {
        out.push_str(&now[at..a]);
        at = b;
    }
    out.push_str(&now[at..]);
    Narrowed::Members(out)
}

/// a member's text and where it runs, by its key
type Members = HashMap<String, (String, (usize, usize))>;

/// each class member of the source by (class, kind, static, name): its text with no whitespace,
/// and where it runs in the source
fn members(text: &str) -> Option<Members> {
    let cu = CompilationUnit::new(None, text.to_string());
    let prog = ParserFacade(&cu, ParserOptions::default()).parse_program();
    if cu.diagnostics().iter().any(|d| d.is_error()) { return None; }
    let even = no_space;
    let mut out = HashMap::new();
    let tops = prog.packages.iter().flat_map(|p| p.block.directives.iter()).chain(prog.directives.iter());
    for d in tops {
        let Directive::ClassDefinition(c) = &**d else { continue };
        for m in &c.block.directives {
            let (key, loc) = match &**m {
                Directive::FunctionDefinition(f) => {
                    let kind = if f.is_getter() { "get" } else if f.is_setter() { "set" } else { "fn" };
                    let st = f.attributes.iter().any(|a| matches!(a, Attribute::Static(_)));
                    (format!("{}|{kind}|{st}|{}", c.name.0, f.name_identifier().0), m.location())
                }
                Directive::VariableDefinition(v) => {
                    let st = v.attributes.iter().any(|a| matches!(a, Attribute::Static(_)));
                    let names: Vec<String> = v.bindings.iter().map(|b| even(&b.destructuring.location.text()).split(':').next().unwrap_or("").to_string()).collect();
                    (format!("{}|var|{st}|{}", c.name.0, names.join(",")), m.location())
                }
                _ => continue,
            };
            let (a, b) = (with_attributes(text, loc.first_offset()), loc.last_offset());
            // (a field's declaration runs to its semicolon)
            let b = if text[b..].starts_with(';') { b + 1 } else { b };
            out.insert(key, (even(&text[a..b]), (a, b)));
        }
    }
    Some(out)
}

/// where a member starts with the words in front of it that say how it is reached (`public`,
/// `override` and the like), which the parser's span of it can leave out
fn with_attributes(text: &str, mut at: usize) -> usize {
    const WORDS: [&str; 9] = ["public", "private", "protected", "internal", "static", "override", "final", "native", "dynamic"];
    loop {
        let before = text[..at].trim_end();
        let Some(word) = WORDS.iter().find(|w| before.ends_with(**w)
            && !before[..before.len() - w.len()].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$')) else { return at };
        at = before.len() - word.len();
    }
}

/// the text with its whitespace taken out, except inside a string literal
fn no_space(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut quote = None;
    let mut escaped = false;
    for c in t.chars() {
        match quote {
            Some(q) => {
                out.push(c);
                if escaped { escaped = false; } else if c == '\\' { escaped = true; } else if c == q { quote = None; }
            }
            None if c == '"' || c == '\'' => { quote = Some(c); out.push(c); }
            None if c.is_whitespace() => {}
            None => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{changed_members, Narrowed};
    fn cut(n: Narrowed) -> String { match n { Narrowed::Members(t) => t, other => panic!("{other:?}") } }

    const WAS: &str = "package {\n\tpublic class A extends B {\n\t\tpublic var count:int;\n\t\tprivate var list:Array = new Array();\n\n\t\tpublic function A(a:*) {\n\t\t\tsuper(a);\n\t\t}\n\n\t\toverride public function initialize():void {\n\t\t\ttrace(\"hi\");\n\t\t}\n\n\t\tpublic function flip(x:Number):Number {\n\t\t\treturn -x;\n\t\t}\n\t}\n}\n";

    #[test]
    fn only_the_edited_member_is_kept() {
        let now = WAS.replace("trace(\"hi\");", "trace(\"hi\"); count = 4;");
        let cut = cut(changed_members(WAS, &now));
        assert!(cut.contains("count = 4;"), "{cut}");
        for gone in ["public var count", "private var list", "super(a)", "function flip"] { assert!(!cut.contains(gone), "{gone} kept:\n{cut}"); }
        assert!(cut.contains("public class A extends B"), "{cut}");
        // (what is left parses, with nothing of a cut member left behind)
        assert_eq!(super::members(&cut).map(|m| m.len()), Some(1), "{cut}");
        assert!(!cut.lines().any(|l| l.trim() == "public" || l.trim() == "private"), "{cut}");
    }

    #[test]
    fn a_new_member_and_a_changed_field_are_kept() {
        let now = WAS.replace("private var list:Array = new Array();", "private var list:Array = [1];\n\t\tpublic function more():int { return 1; }");
        let cut = cut(changed_members(WAS, &now));
        assert!(cut.contains("[1]") && cut.contains("function more"), "{cut}");
        assert!(!cut.contains("function initialize"), "{cut}");
    }

    #[test]
    fn spacing_alone_is_no_change() {
        let now = WAS.replace("return -x;", "return   -x ;").replace("\t\tpublic var count:int;", "\t\tpublic var count : int;");
        assert_eq!(changed_members(WAS, &now), Narrowed::Unchanged);
    }

    #[test]
    fn spacing_inside_a_string_is_a_change() {
        let now = WAS.replace("trace(\"hi\");", "trace(\"h i\");");
        assert!(cut(changed_members(WAS, &now)).contains("h i"));
    }

    #[test]
    fn a_file_that_does_not_parse_is_taken_whole() {
        assert_eq!(changed_members(WAS, "package { public class A {"), Narrowed::Unread);
    }
}

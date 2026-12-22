//! a class file cut down to what was changed in it: every member that reads the same as it did in
//! an earlier copy of the file is left out, so compiling it into a package (`into_package`)
//! replaces only the members that were edited and adds the new ones. a member the earlier copy
//! has and this one does not stays in the package as it is, and so does what else a file can't
//! change there: each is said.

use as3_parser::ns::*;
use std::collections::BTreeMap;

/// what a file changes against an earlier copy of it
#[derive(Debug, PartialEq)]
pub enum Narrowed {
    /// nothing of it is to be compiled
    Unchanged,
    /// the file with the members that read as they did left out
    Members(String),
    /// one of the two doesn't parse: the file is taken whole, for the compiler to say why
    Unread,
}

/// `now` with each class member that reads exactly as it does in `was` (the same class, the same
/// name, kind and staticness) left out, and each change compiling what is left does not make, said.
/// a member that holds one of `marks`, which stand where the package's code did not read, is left
/// out and said too
pub fn changed_members(was: &str, now: &str, marks: &[&str]) -> (Narrowed, Vec<String>) {
    let (Some(before), Some(after)) = (read(was), read(now)) else { return (Narrowed::Unread, vec![]) };
    let mut cut: Vec<(usize, usize)> = vec![];
    let mut not = vec![];
    let mut kept = 0;
    for (key, m) in &after.members {
        let old = before.members.get(key);
        if old.is_some_and(|o| o.text == m.text) { cut.push(m.span); continue }
        if marks.iter().any(|k| now[m.span.0..m.span.1].contains(k)) {
            cut.push(m.span);
            not.push(format!("{}: it holds code that did not read, so it is left as the package has it", m.name));
            continue
        }
        kept += 1;
        if let Some(o) = old {
            if o.head != m.head { not.push(format!("{}: its type and access stay as the package has them", m.name)); }
            if o.valued && !m.valued { not.push(format!("{}: the value it starts with stays as the package has it", m.name)); }
        }
    }
    for (key, o) in &before.members {
        if after.classes.contains_key(&key.0) && !after.members.contains_key(key) { not.push(format!("{}: taken out, but it stays in the package", o.name)); }
    }
    for (name, class) in &after.classes {
        let old = before.classes.get(name);
        if old.is_none() { kept += 1; }
        if old.is_some_and(|o| o.head != class.head) { not.push(format!("{name}: what it extends and how it is declared stay as the package has them")); }
        let had: &[(String, (usize, usize))] = old.map_or(&[], |o| &o.loose);
        let gone = had.iter().any(|(t, _)| !class.loose.iter().any(|(n, _)| n == t));
        let unread = class.loose.iter().any(|(t, s)| !had.iter().any(|(o, _)| o == t) && marks.iter().any(|k| now[s.0..s.1].contains(k)));
        if gone || unread { not.push(format!("{name}: its code outside a function stays as the package has it")); }
        // (what is new there runs after the class's own)
        for (t, span) in &class.loose { if gone || unread || had.iter().any(|(o, _)| o == t) { cut.push(*span); } else { kept += 1; } }
    }
    for name in before.classes.keys().filter(|n| !after.classes.contains_key(*n)) { not.push(format!("{name}: taken out, but it stays in the package")); }
    let texts = |f: &File| f.outside.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>();
    if texts(&before) != texts(&after) { not.push("its code outside a class is not put in the package".into()); }
    cut.extend(after.outside.iter().map(|(_, span)| *span));
    if kept == 0 { return (Narrowed::Unchanged, not); }
    cut.sort();
    let mut out = String::with_capacity(now.len());
    let mut at = 0;
    for (a, b) in cut {
        out.push_str(&now[at..a]);
        at = b;
    }
    out.push_str(&now[at..]);
    (Narrowed::Members(out), not)
}

/// a class member: what it is called, its text with no whitespace and where that runs, the words
/// and types it is declared by, and whether it states a value to start with
struct Member { name: String, text: String, span: (usize, usize), head: String, valued: bool }

/// a class: how it is declared, and its statements outside a function, each with where it runs
struct Class { head: String, loose: Vec<(String, (usize, usize))> }

/// a file's classes by name, their members by class and by kind, static and name, and what else
/// it holds but its imports
#[derive(Default)]
struct File { classes: BTreeMap<String, Class>, members: BTreeMap<(String, String), Member>, outside: Vec<(String, (usize, usize))> }

fn read(text: &str) -> Option<File> {
    let cu = CompilationUnit::new(None, text.to_string());
    let prog = ParserFacade(&cu, ParserOptions::default()).parse_program();
    if cu.diagnostics().iter().any(|d| d.is_error()) { return None; }
    let even = no_space;
    // (the words it is declared by, in any order)
    let words = |t: &str| { let mut w: Vec<&str> = t.split_whitespace().collect(); w.sort(); w.join(" ") };
    // (a declaration runs to its semicolon)
    let span = |loc: Location| { let (a, b) = (with_attributes(text, loc.first_offset()), loc.last_offset()); (a, if text[b..].starts_with(';') { b + 1 } else { b }) };
    let mut out = File::default();
    let tops = prog.packages.iter().flat_map(|p| p.block.directives.iter()).chain(prog.directives.iter());
    for d in tops {
        let c = match &**d {
            Directive::ClassDefinition(c) => c,
            Directive::ImportDirective(_) | Directive::EmptyStatement(_) => continue,
            other => { let (a, b) = span(other.location()); out.outside.push((even(&text[a..b]), (a, b))); continue }
        };
        let mut class = Class { head: even(&text[with_attributes(text, c.location.first_offset())..c.block.location.first_offset()]), loose: vec![] };
        for m in &c.block.directives {
            let (a, b) = span(m.location());
            let (kind, name, head, valued) = match &**m {
                Directive::FunctionDefinition(f) => {
                    let kind = if f.is_getter() { "get" } else if f.is_setter() { "set" } else { "fn" };
                    let st = f.attributes.iter().any(|a| matches!(a, Attribute::Static(_)));
                    (format!("{kind}|{st}"), f.name_identifier().0, words(text[a..b].split("function").next().unwrap_or("")), false)
                }
                Directive::VariableDefinition(v) => {
                    let st = v.attributes.iter().any(|a| matches!(a, Attribute::Static(_)));
                    let each: Vec<String> = v.bindings.iter().map(|b| even(&b.destructuring.location.text())).collect();
                    let names: Vec<&str> = each.iter().map(|b| b.split(':').next().unwrap_or("")).collect();
                    let first = v.bindings.first().map_or(b, |b| b.destructuring.location.first_offset());
                    (format!("var|{st}"), names.join(","), format!("{} {}", words(&text[a..first]), each.join(",")), v.bindings.iter().any(|b| b.initializer.is_some()))
                }
                Directive::EmptyStatement(_) => continue,
                _ => { class.loose.push((even(&text[a..b]), (a, b))); continue }
            };
            out.members.insert((c.name.0.clone(), format!("{kind}|{name}")), Member { name: format!("{}.{name}", c.name.0), text: even(&text[a..b]), span: (a, b), head, valued });
        }
        out.classes.insert(c.name.0.clone(), class);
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
    const MARKS: [&str; 1] = ["/* ? */"];
    fn cut(n: (Narrowed, Vec<String>)) -> String { match n.0 { Narrowed::Members(t) => t, other => panic!("{other:?}") } }

    const WAS: &str = "package {\n\tpublic class A extends B {\n\t\tpublic var count:int;\n\t\tprivate var list:Array = new Array();\n\n\t\tpublic function A(a:*) {\n\t\t\tsuper(a);\n\t\t}\n\n\t\toverride public function initialize():void {\n\t\t\ttrace(\"hi\");\n\t\t}\n\n\t\tpublic function flip(x:Number):Number {\n\t\t\treturn -x;\n\t\t}\n\t}\n}\n";

    #[test]
    fn only_the_edited_member_is_kept() {
        let now = WAS.replace("trace(\"hi\");", "trace(\"hi\"); count = 4;");
        let cut = cut(changed_members(WAS, &now, &MARKS));
        assert!(cut.contains("count = 4;"), "{cut}");
        for gone in ["public var count", "private var list", "super(a)", "function flip"] { assert!(!cut.contains(gone), "{gone} kept:\n{cut}"); }
        assert!(cut.contains("public class A extends B"), "{cut}");
        // (what is left parses, with nothing of a cut member left behind)
        assert_eq!(super::read(&cut).map(|f| f.members.len()), Some(1), "{cut}");
        assert!(!cut.lines().any(|l| l.trim() == "public" || l.trim() == "private"), "{cut}");
    }

    #[test]
    fn a_new_member_and_a_changed_field_are_kept() {
        let now = WAS.replace("private var list:Array = new Array();", "private var list:Array = [1];\n\t\tpublic function more():int { return 1; }");
        let cut = cut(changed_members(WAS, &now, &MARKS));
        assert!(cut.contains("[1]") && cut.contains("function more"), "{cut}");
        assert!(!cut.contains("function initialize"), "{cut}");
    }

    #[test]
    fn spacing_alone_is_no_change() {
        let now = WAS.replace("return -x;", "return   -x ;").replace("\t\tpublic var count:int;", "\t\tpublic var count : int;");
        assert_eq!(changed_members(WAS, &now, &MARKS), (Narrowed::Unchanged, vec![]));
    }

    #[test]
    fn spacing_inside_a_string_is_a_change() {
        let now = WAS.replace("trace(\"hi\");", "trace(\"h i\");");
        assert!(cut(changed_members(WAS, &now, &MARKS)).contains("h i"));
    }

    #[test]
    fn a_file_that_does_not_parse_is_taken_whole() {
        assert_eq!(changed_members(WAS, "package { public class A {", &MARKS), (Narrowed::Unread, vec![]));
    }

    /// what compiling the file does not change in the package is said, whether or not anything of it is compiled
    #[test]
    fn a_change_a_package_does_not_take_is_said() {
        let said = |now: String| { let (n, not) = changed_members(WAS, &now, &MARKS); (n == Narrowed::Unchanged, not.join("; ")) };
        let flip = "\t\tpublic function flip(x:Number):Number {\n\t\t\treturn -x;\n\t\t}\n";
        let (none, not) = said(WAS.replace(flip, ""));
        assert!(none && not.contains("A.flip: taken out"), "{not}");
        let (none, not) = said(WAS.replace("extends B", "extends C"));
        assert!(none && not.contains("A: what it extends"), "{not}");
        let (_, not) = said(WAS.replace("count:int", "count:Number"));
        assert!(not.contains("A.count: its type"), "{not}");
        let (_, not) = said(WAS.replace(" = new Array()", ""));
        assert!(not.contains("A.list: the value"), "{not}");
        let (none, not) = said("package {\n}\n".into());
        assert!(none && not == "A: taken out, but it stays in the package", "{not}");
        let (none, not) = said(format!("{WAS}\nfunction free():void {{ }}\n"));
        assert!(none && not.contains("outside a class"), "{not}");
        // (the same words in another order are no change of access)
        assert_eq!(said(WAS.replace("override public", "public override").replace("\"hi\"", "\"ho\"")), (false, String::new()));
    }

    #[test]
    fn a_classs_own_statements_are_compiled_only_when_new() {
        let was = WAS.replace("\t\tpublic var count:int;\n", "\t\tpublic var count:int;\n\t\ttrace(\"one\");\n");
        let cut_of = |now: &str| changed_members(&was, now, &MARKS);
        let (n, not) = cut_of(&was.replace("return -x;", "return x;"));
        assert!(matches!(&n, Narrowed::Members(t) if !t.contains("one")) && not.is_empty(), "{n:?} {not:?}");
        let (n, not) = cut_of(&was.replace("trace(\"one\");", "trace(\"one\");\n\t\ttrace(\"two\");"));
        assert!(matches!(&n, Narrowed::Members(t) if t.contains("two") && !t.contains("one")) && not.is_empty(), "{n:?} {not:?}");
        let (n, not) = cut_of(&was.replace("\"one\"", "\"two\""));
        assert!(n == Narrowed::Unchanged && not.len() == 1 && not[0].contains("outside a function"), "{n:?} {not:?}");
    }

    #[test]
    fn a_member_with_code_that_did_not_read_is_left_to_the_package() {
        let was = WAS.replace("return -x;", "f(x);\n\t\t\treturn (/* ? */ null);");
        let (n, not) = changed_members(&was, &was.replace("f(x);", "f(2);").replace("\"hi\"", "\"ho\""), &MARKS);
        assert!(matches!(&n, Narrowed::Members(t) if t.contains("ho") && !t.contains("function flip")), "{n:?}");
        assert!(not.len() == 1 && not[0].starts_with("A.flip: "), "{not:?}");
        // (written over by hand, it is the file's to state)
        let (n, not) = changed_members(&was, &was.replace("return (/* ? */ null);", "return 1;"), &MARKS);
        assert!(matches!(&n, Narrowed::Members(t) if t.contains("return 1;")) && not.is_empty(), "{n:?} {not:?}");
    }
}

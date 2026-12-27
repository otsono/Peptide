//! a value written out as ActionScript (`{ weight: 90, attackBox: { damage: 3 } }`), read as the
//! data it is: a file that is one literal and nothing else, the way a project keeps what its
//! package declares.

use as3_parser::ns::*;
use std::rc::Rc;

/// a value
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    /// a class, named by the declaration (`base: SomeClass`)
    Class(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
    /// something worked out rather than stated
    Computed(String),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self { Value::Obj(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v), _ => None }
    }
    pub fn str(&self) -> Option<&str> { match self { Value::Str(s) => Some(s), _ => None } }
    pub fn class(&self) -> Option<&str> { match self { Value::Class(s) => Some(s), _ => None } }
    pub fn entries(&self) -> &[(String, Value)] { match self { Value::Obj(kv) => kv, _ => &[] } }
}

/// the value the text states, or why it is not one. a name on its own (`SomeClass`) reads as that
/// class; anything worked out (a call, a sum) is refused
pub fn value(text: &str) -> Result<Value, String> {
    let cu = CompilationUnit::new(None, text.to_string());
    let exp = ParserFacade(&cu, ParserOptions::default()).parse_expression();
    if let Some(d) = cu.diagnostics().iter().find(|d| d.is_error()) {
        return Err(format!("line {}: {}", d.location().first_line_number(), d.format_english()));
    }
    read(&exp)
}

fn read(e: &Expression) -> Result<Value, String> {
    let at = |what: &str| format!("line {}: {what}", e.location().first_line_number());
    Ok(match e {
        Expression::Paren(p) => read(&p.expression)?,
        Expression::NullLiteral(_) => Value::Null,
        Expression::BooleanLiteral(b) => Value::Bool(b.value),
        Expression::NumericLiteral(n) => Value::Num(n.parse_double(false).map_err(|_| at("not a number"))?),
        Expression::StringLiteral(s) => Value::Str(s.value.clone()),
        Expression::Unary(u) if u.operator == Operator::Negative => match read(&u.expression)? {
            Value::Num(n) => Value::Num(-n),
            _ => return Err(at("only a number can be negative")),
        },
        Expression::QualifiedIdentifier(id) => match id.to_identifier_name().map(|n| n.0) {
            Some(n) if n == "NaN" => Value::Num(f64::NAN),
            Some(n) if n == "Infinity" => Value::Num(f64::INFINITY),
            Some(n) => Value::Class(n),
            None => return Err(at("not a plain name")),
        },
        Expression::ArrayLiteral(a) => Value::Arr(a.elements.iter().map(|x| match x {
            Element::Expression(x) => read(x),
            _ => Err(at("a list states each of its values")),
        }).collect::<Result<_, _>>()?),
        Expression::ObjectInitializer(o) => Value::Obj(o.fields.iter().map(|f| {
            let InitializerField::Field { name, value: Some(v), .. } = &**f else { return Err(at("a field is a name and its value")) };
            let key = match &name.0 {
                FieldName::Identifier(id) => id.to_identifier_name().map(|n| n.0),
                FieldName::StringLiteral(s) | FieldName::NumericLiteral(s) => match &**s {
                    Expression::StringLiteral(s) => Some(s.value.clone()),
                    Expression::NumericLiteral(n) => Some(n.value.clone()),
                    _ => None,
                },
                FieldName::Brackets(_) => None,
            };
            Ok((key.ok_or_else(|| at("a field's name is a plain name or a text"))?, read(v)?))
        }).collect::<Result<_, _>>()?),
        _ => return Err(at("a value worked out in code is not a stated value")),
    })
}

/// a value a method states outright, where it gives a variable one (`var a = {…}`, `a = {…}`) or returns
/// (`return {…}`), and where that value's text runs in the source
#[derive(Debug, PartialEq)]
pub struct Stated {
    pub method: String,
    /// the variable given it; none for the value returned
    pub var: Option<String>,
    pub at: (usize, usize),
    pub value: Value,
}

/// every value the methods of the source's classes state outright, in the order written. one
/// worked out in code is left out
pub fn stated(text: &str) -> Vec<Stated> {
    let cu = CompilationUnit::new(None, text.to_string());
    let prog = ParserFacade(&cu, ParserOptions::default()).parse_program();
    if cu.diagnostics().iter().any(|d| d.is_error()) { return vec![]; }
    let mut out = vec![];
    for d in prog.packages.iter().flat_map(|p| p.block.directives.iter()).chain(prog.directives.iter()) {
        let Directive::ClassDefinition(c) = &**d else { continue };
        for m in &c.block.directives {
            let Directive::FunctionDefinition(f) = &**m else { continue };
            let Some(FunctionBody::Block(body)) = &f.common.body else { continue };
            let mut put = |var: Option<String>, e: &Rc<Expression>| {
                if let Ok(value) = read(e) {
                    out.push(Stated { method: f.name_identifier().0, var, at: (e.location().first_offset(), e.location().last_offset()), value });
                }
            };
            for s in &body.directives {
                match &**s {
                    Directive::VariableDefinition(v) => for b in &v.bindings {
                        let (Expression::QualifiedIdentifier(id), Some(init)) = (&*b.destructuring.destructuring, &b.initializer) else { continue };
                        put(id.to_identifier_name().map(|n| n.0), init);
                    },
                    Directive::ExpressionStatement(x) => {
                        let Expression::Assignment(set) = &*x.expression else { continue };
                        let (Expression::QualifiedIdentifier(id), None) = (&*set.left, &set.compound) else { continue };
                        put(id.to_identifier_name().map(|n| n.0), &set.right);
                    }
                    Directive::ReturnStatement(r) => if let Some(e) = &r.expression { put(None, e); },
                    _ => {}
                }
            }
        }
    }
    out
}

/// the value written out as ActionScript, as `value` reads it back. an object is one field to a
/// line while any field of it is an object, and on one line once none is
pub fn text(v: &Value, depth: usize) -> String {
    let name = |k: &str| if !k.is_empty() && !k.starts_with(|c: char| c.is_ascii_digit()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') { k.to_string() } else { format!("{k:?}") };
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) if n.is_nan() => "NaN".into(),
        Value::Num(n) if n.is_infinite() => format!("{}Infinity", if *n < 0.0 { "-" } else { "" }),
        Value::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
        Value::Num(n) => format!("{n:?}"),
        Value::Str(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"), '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
                    c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
                    c => out.push(c),
                }
            }
            out + "\""
        }
        Value::Class(n) | Value::Computed(n) => n.clone(),
        Value::Arr(items) => format!("[{}]", items.iter().map(|x| text(x, depth + 1)).collect::<Vec<_>>().join(", ")),
        Value::Obj(kv) if kv.is_empty() => "{}".into(),
        Value::Obj(kv) if depth == 0 || kv.iter().any(|(_, x)| matches!(x, Value::Obj(_))) => {
            let pad = "\t".repeat(depth + 1);
            format!("{{\n{}\n{}}}", kv.iter().map(|(k, x)| format!("{pad}{}: {}", name(k), text(x, depth + 1))).collect::<Vec<_>>().join(",\n"), "\t".repeat(depth))
        }
        Value::Obj(kv) => format!("{{ {} }}", kv.iter().map(|(k, x)| format!("{}: {}", name(k), text(x, depth + 1))).collect::<Vec<_>>().join(", ")),
    }
}

/// the source with each name `of` knows, where it stands as a value on its own, replaced by the
/// text `of` gives for it. a name inside a string or a comment, or reached through another
/// (`a.name`), is left as it is
pub fn with_names(source: &str, of: &dyn Fn(&str) -> Option<String>) -> String {
    let b = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let (mut i, mut kept) = (0, 0);
    let mut last = b' ';
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c { i += if b[i] == b'\\' { 2 } else { 1 }; }
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' { i += 1; }
            continue;
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i = source[i + 2..].find("*/").map_or(b.len(), |n| i + 2 + n + 2);
            continue;
        } else if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let from = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') { i += 1; }
            if let Some(put) = of(&source[from..i]).filter(|_| last != b'.') {
                out.push_str(&source[kept..from]);
                out.push_str(&put);
                kept = i;
            }
        } else if c.is_ascii_digit() {
            // (a number's letters, `0x1F` or `1e5`, are not a name)
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') { i += 1; }
        } else {
            i += 1;
            if c.is_ascii_whitespace() { continue; }
        }
        last = b[i.min(b.len()) - 1];
    }
    out.push_str(&source[kept.min(source.len())..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_written_as_actionscript_reads_as_its_values_in_order() {
        let v = value("// what it declares\n{\n\tweight: 90, speed: -1.35, \"odd key\": true,\n\tname: \"zelda\", runs: ZeldaExt,\n\tboxes: { b: { damage: 3 }, a: {} }, list: [1, 2]\n}\n").unwrap();
        assert_eq!(v, Value::Obj(vec![
            ("weight".into(), Value::Num(90.0)), ("speed".into(), Value::Num(-1.35)), ("odd key".into(), Value::Bool(true)),
            ("name".into(), Value::Str("zelda".into())), ("runs".into(), Value::Class("ZeldaExt".into())),
            ("boxes".into(), Value::Obj(vec![("b".into(), Value::Obj(vec![("damage".into(), Value::Num(3.0))])), ("a".into(), Value::Obj(vec![]))])),
            ("list".into(), Value::Arr(vec![Value::Num(1.0), Value::Num(2.0)])),
        ]));
    }

    #[test]
    fn a_value_written_out_reads_back_as_it_was() {
        let v = value("{ weight: 90, \"odd key\": true, name: \"a \\\"b\\\"\", runs: ZeldaExt, none: null, far: -Infinity, boxes: { b: { damage: 3.5 }, a: {} }, list: [1, 2] }").unwrap();
        assert_eq!(value(&text(&v, 0)).unwrap(), v);
        assert_eq!(text(&value("{ a: { b: 1 }, c: { d: { e: 2 } } }").unwrap(), 0), "{\n\ta: { b: 1 },\n\tc: {\n\t\td: { e: 2 }\n\t}\n}");
    }

    #[test]
    fn the_values_a_method_states_are_found_where_they_are_written() {
        let src = "package { public class A { public function get():Object { var a = { x: 1 }; var b = f(); b = [2]; return { c: a }; } } }";
        let got = stated(src);
        assert_eq!(got.len(), 3);
        assert_eq!((got[1].var.as_deref(), &src[got[1].at.0..got[1].at.1]), (Some("b"), "[2]"));
        let got = [&got[0], &got[2]];
        assert_eq!((got[0].method.as_str(), got[0].var.as_deref(), &src[got[0].at.0..got[0].at.1]), ("get", Some("a"), "{ x: 1 }"));
        assert_eq!((got[1].var.as_deref(), &got[1].value), (None, &Value::Obj(vec![("c".into(), Value::Class("a".into()))])));
    }

    #[test]
    fn a_name_standing_as_a_value_is_replaced_and_no_other() {
        let of = |n: &str| (n == "Stats").then(|| "{ a: 1 }".to_string());
        assert_eq!(with_names("return Stats; // Stats\nx = \"Stats\" + o.Stats + Stats2 + 0xStats;", &of), "return { a: 1 }; // Stats\nx = \"Stats\" + o.Stats + Stats2 + 0xStats;");
    }

    #[test]
    fn text_that_is_not_one_stated_value_says_where() {
        assert!(value("{ a: 1, }\n{").is_err());
        assert!(value("{ a: f(2) }").unwrap_err().contains("line 1"));
        assert!(value("{\n a: 1\n b: 2 }").unwrap_err().contains("line"));
    }
}

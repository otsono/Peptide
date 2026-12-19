//! a value written out as ActionScript (`{ weight: 90, attackBox: { damage: 3 } }`), read as the
//! data it is: a file that is one literal and nothing else, the way a project keeps what its
//! package declares.

use as3_parser::ns::*;
use ssf2_converter::model::declare::Value;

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
    fn text_that_is_not_one_stated_value_says_where() {
        assert!(value("{ a: 1, }\n{").is_err());
        assert!(value("{ a: f(2) }").unwrap_err().contains("line 1"));
        assert!(value("{\n a: 1\n b: 2 }").unwrap_err().contains("line"));
    }
}

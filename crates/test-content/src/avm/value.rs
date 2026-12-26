//! values, what objects hold, and the language's own rules for turning one kind into another.

use super::*;
use std::fmt;

#[derive(Clone)]
pub enum Value { Undefined, Null, Bool(bool), Int(i32), Uint(u32), Num(f64), Str(Rc<str>), Obj(Rc<Obj>) }

pub struct Obj {
    pub(crate) traits: Rc<Traits>, pub(crate) class: Option<Rc<Class>>, pub(crate) slots: RefCell<Vec<Value>>, pub(crate) props: RefCell<Props>, pub(crate) kind: Kind,
}

pub(crate) enum Kind {
    Plain, Global, Array(RefCell<Vec<Option<Value>>>), Vector(RefCell<Vec<Value>>, Cell<bool>), Class(usize), Dict,
    /// code with the scopes it was made in, and what it is held on to by
    Func { method: u32, scope: Scope, on: Option<Value> },
    Native(&'static str), Bound(Value, Sym),
}

/// what an entry is found by
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
pub(crate) enum Key { Name(Sym), Obj(usize) }

/// entries in the order they came
#[derive(Default)]
pub(crate) struct Props { pub list: Vec<Option<(Value, Value)>>, at: HashMap<Key, usize> }

impl Props {
    pub fn get(&self, k: Key) -> Option<&Value> { self.at.get(&k).and_then(|i| self.list[*i].as_ref()).map(|e| &e.1) }
    pub fn set(&mut self, k: Key, name: Value, v: Value) {
        if let Some(i) = self.at.get(&k) { self.list[*i] = Some((name, v)); return; }
        self.at.insert(k, self.list.len());
        self.list.push(Some((name, v)));
    }
    pub fn remove(&mut self, k: Key) -> bool { self.at.remove(&k).is_some_and(|i| self.list[i].take().is_some()) }
}

impl Obj {
    pub(crate) fn new(traits: Rc<Traits>, class: Option<Rc<Class>>, kind: Kind) -> Obj {
        Obj { slots: RefCell::new(traits.slots.iter().map(|s| s.1.clone()).collect()), traits, class, props: RefCell::default(), kind }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Undefined => write!(f, "undefined"), Value::Null => write!(f, "null"), Value::Bool(b) => write!(f, "{b}"), Value::Int(i) => write!(f, "{i}"), Value::Uint(u) => write!(f, "{u}"),
            Value::Num(n) => write!(f, "{}", number_text(*n)), Value::Str(s) => write!(f, "{s:?}"),
            Value::Obj(o) => match (&o.kind, &o.class) { (Kind::Class(_), _) => write!(f, "a class"), (_, Some(c)) => write!(f, "a {}", c.qualified()), _ => write!(f, "a scope") },
        }
    }
}

impl From<&str> for Value { fn from(s: &str) -> Value { Value::Str(s.into()) } }
impl From<String> for Value { fn from(s: String) -> Value { Value::Str(s.into()) } }

impl Value {
    /// a number that is one already
    pub fn number(&self) -> Option<f64> { match self { Value::Int(i) => Some(*i as f64), Value::Uint(u) => Some(*u as f64), Value::Num(n) => Some(*n), _ => None } }
    pub(crate) fn truth(&self) -> bool {
        match self { Value::Undefined | Value::Null => false, Value::Bool(b) => *b, Value::Str(s) => !s.is_empty(), Value::Obj(_) => true, n => { let n = n.number().unwrap(); n != 0.0 && !n.is_nan() } }
    }
    pub(crate) fn none(&self) -> bool { matches!(self, Value::Undefined | Value::Null) }
}

pub(crate) fn to_i32(n: f64) -> i32 { if !n.is_finite() { 0 } else if n.abs() < 9e18 { n as i64 as i32 } else { n.trunc().rem_euclid(4294967296.0) as u64 as u32 as i32 } }

/// a number as the language writes it: the fewest digits that read back as it
pub(crate) fn number_text(n: f64) -> String {
    if n.is_nan() { return "NaN".into(); }
    if n.is_infinite() { return if n > 0.0 { "Infinity" } else { "-Infinity" }.into(); }
    if n == 0.0 { return "0".into(); }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) { return format!("{n}"); }
    let s = format!("{n:e}");
    let (m, e) = s.split_once('e').unwrap();
    if e.starts_with('-') { s } else { format!("{m}e+{e}") }
}

/// text as a number: blank is 0, `0x` is hex, anything left over is not a number
pub(crate) fn text_number(s: &str) -> f64 {
    let t = s.trim();
    let (neg, u) = match t.as_bytes().first() { Some(b'-') => (true, &t[1..]), Some(b'+') => (false, &t[1..]), _ => (false, t) };
    let n = if t.is_empty() { 0.0 } else if let Some(h) = u.strip_prefix("0x").or_else(|| u.strip_prefix("0X")) {
        if h.is_empty() || !h.bytes().all(|b| b.is_ascii_hexdigit()) { f64::NAN } else { h.bytes().fold(0.0, |a, b| a * 16.0 + (b as char).to_digit(16).unwrap() as f64) }
    } else if u == "Infinity" { f64::INFINITY } else if u.bytes().all(|b| matches!(b, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')) { u.parse().unwrap_or(f64::NAN) } else { f64::NAN };
    if neg { -n } else { n }
}

/// the place in a list that text or a number names
pub(crate) fn place(v: &Value) -> Option<usize> {
    match v {
        Value::Int(i) if *i >= 0 => Some(*i as usize),
        Value::Uint(u) if *u < u32::MAX => Some(*u as usize),
        Value::Num(n) if *n >= 0.0 && *n < 4294967295.0 && n.fract() == 0.0 => Some(*n as usize),
        Value::Str(s) => text_place(s),
        _ => None,
    }
}
pub(crate) fn text_place(s: &str) -> Option<usize> { if s.is_empty() || s.len() > 9 || (s.len() > 1 && s.starts_with('0')) || !s.bytes().all(|b| b.is_ascii_digit()) { None } else { s.parse().ok() } }

impl Vm {
    /// an error of the player's thrown: its class and number, and what it was about for whoever reads the test
    pub(crate) fn throw<T>(&mut self, class: &str, number: u32, about: String) -> Res<T> {
        self.told = about;
        let made = self.class(class).map_err(Stop::Fail)?;
        let e = self.construct(&made, &[Value::from(format!("Error #{number}")), Value::Int(number as i32)])?;
        Err(Stop::Throw(e))
    }

    pub(crate) fn object_of(&mut self, class: usize, kind: Kind) -> Rc<Obj> { let c = self.classes[class].clone(); Rc::new(Obj::new(c.inst.clone(), Some(c), kind)) }
    pub(crate) fn array(&mut self, items: Vec<Value>) -> Value { Value::Obj(self.object_of(ARRAY, Kind::Array(RefCell::new(items.into_iter().map(Some).collect())))) }

    /// the class a value is of
    pub(crate) fn class_of(&self, v: &Value) -> Option<Rc<Class>> {
        Some(match v {
            Value::Undefined | Value::Null => return None,
            Value::Bool(_) => self.classes[BOOLEAN].clone(), Value::Int(_) => self.classes[INT].clone(), Value::Uint(_) => self.classes[UINT].clone(), Value::Num(_) => self.classes[NUMBER].clone(), Value::Str(_) => self.classes[STRING].clone(),
            Value::Obj(o) => return o.class.clone(),
        })
    }

    pub(crate) fn under(&self, mut c: usize, of: usize) -> bool {
        loop {
            if c == of || self.classes[c].faces.iter().any(|f| self.under(*f, of)) { return true; }
            match self.classes[c].base { Some(b) => c = b, None => return false }
        }
    }

    /// `v is` the class
    pub(crate) fn is(&self, v: &Value, class: usize) -> bool {
        if v.none() { return false; }
        if let Some(n) = v.number() { return match class { OBJECT | NUMBER => true, INT => n == n as i32 as f64, UINT => n == n as u32 as f64, _ => false }; }
        class == OBJECT || self.class_of(v).is_some_and(|c| self.under(c.id, class))
    }
    pub(crate) fn is_type(&self, v: &Value, t: Type) -> bool {
        match t { Type::Any => true, Type::Void => matches!(v, Value::Undefined), Type::Object => self.is(v, OBJECT), Type::Int => self.is(v, INT), Type::Uint => self.is(v, UINT), Type::Number => self.is(v, NUMBER), Type::Boolean => self.is(v, BOOLEAN), Type::String => self.is(v, STRING), Type::Class(c) => self.is(v, c) }
    }

    /// a value put where one of a type goes
    pub(crate) fn coerce(&mut self, v: Value, t: Type) -> Res {
        Ok(match (t, v) {
            (Type::Any, v) => v,
            (Type::Object, v) => if let Value::Undefined = v { Value::Null } else { v },
            (Type::Void, _) => Value::Undefined,
            (Type::Int, v @ Value::Int(_)) | (Type::Uint, v @ Value::Uint(_)) | (Type::Number, v @ Value::Num(_)) | (Type::Boolean, v @ Value::Bool(_)) | (Type::String, v @ Value::Str(_)) => v,
            (Type::Int, v) => Value::Int(self.to_int(&v)?),
            (Type::Uint, v) => Value::Uint(self.to_int(&v)? as u32),
            (Type::Number, v) => Value::Num(self.to_number(&v)?),
            (Type::Boolean, v) => Value::Bool(v.truth()),
            (Type::String, v) => if v.none() { Value::Null } else { Value::Str(self.to_text(&v)?) },
            (Type::Class(c), v) => if v.none() { Value::Null } else if self.is(&v, c) { v } else { let of = self.classes[c].qualified(); return self.throw("TypeError", 1034, format!("{v:?} is no {of}")); },
        })
    }

    pub(crate) fn to_int(&mut self, v: &Value) -> Res<i32> { Ok(match v { Value::Int(i) => *i, Value::Uint(u) => *u as i32, v => to_i32(self.to_number(v)?) }) }

    pub fn to_number(&mut self, v: &Value) -> Res<f64> {
        Ok(match v {
            Value::Undefined => f64::NAN, Value::Null => 0.0, Value::Bool(b) => *b as u8 as f64, Value::Str(s) => text_number(s),
            Value::Obj(_) => { let p = self.plain(v, false)?; return self.to_number(&p); }
            n => n.number().unwrap(),
        })
    }

    pub fn to_text(&mut self, v: &Value) -> Res<Rc<str>> {
        Ok(match v {
            Value::Undefined => "undefined".into(), Value::Null => "null".into(), Value::Bool(b) => if *b { "true" } else { "false" }.into(), Value::Str(s) => s.clone(),
            Value::Obj(_) => { let p = self.plain(v, true)?; return self.to_text(&p); }
            n => number_text(n.number().unwrap()).into(),
        })
    }

    /// an object as a value that is none, by its own `valueOf` and `toString`
    pub(crate) fn plain(&mut self, v: &Value, text: bool) -> Res {
        let Value::Obj(_) = v else { return Ok(v.clone()) };
        for name in if text { ["toString", "valueOf"] } else { ["valueOf", "toString"] } {
            let n = self.public(name);
            let got = self.call_name(v, &n, vec![])?;
            if !matches!(got, Value::Obj(_)) { return Ok(got); }
        }
        self.throw("TypeError", 1050, format!("{v:?} is no plain value"))
    }

    pub(crate) fn strict(&self, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Obj(a), Value::Obj(b)) => Rc::ptr_eq(a, b) || match (&a.kind, &b.kind) {
                // (a method taken off an object twice is one function)
                (Kind::Func { method: m, on: Some(x), .. }, Kind::Func { method: n, on: Some(y), .. }) => m == n && self.strict(x, y),
                (Kind::Bound(x, m), Kind::Bound(y, n)) => m == n && self.strict(x, y),
                _ => false,
            },
            (a, b) => matches!((a.number(), b.number()), (Some(a), Some(b)) if a == b),
        }
    }

    pub(crate) fn equal(&mut self, a: &Value, b: &Value) -> Res<bool> {
        Ok(match (a, b) {
            (a, b) if a.none() || b.none() => a.none() && b.none(),
            (Value::Obj(_), Value::Obj(_)) | (Value::Str(_), Value::Str(_)) | (Value::Bool(_), Value::Bool(_)) => self.strict(a, b),
            (Value::Obj(_), Value::Bool(_)) | (Value::Bool(_), Value::Obj(_)) => { let (a, b) = if let Value::Bool(_) = a { (Value::Num(self.to_number(a)?), b.clone()) } else { (a.clone(), Value::Num(self.to_number(b)?)) }; return self.equal(&a, &b); }
            (Value::Obj(_), b) => { let a = self.plain(a, false)?; return self.equal(&a, b); }
            (a, Value::Obj(_)) => { let b = self.plain(b, false)?; return self.equal(a, &b); }
            _ => self.to_number(a)? == self.to_number(b)?,
        })
    }

    /// `a < b`, or neither where one is not a number
    pub(crate) fn less(&mut self, a: &Value, b: &Value) -> Res<Option<bool>> {
        if let (Some(a), Some(b)) = (a.number(), b.number()) { return Ok(if a.is_nan() || b.is_nan() { None } else { Some(a < b) }); }
        let (a, b) = (self.plain(a, false)?, self.plain(b, false)?);
        if let (Value::Str(a), Value::Str(b)) = (&a, &b) { return Ok(Some(a.encode_utf16().lt(b.encode_utf16()))); }
        let (a, b) = (self.to_number(&a)?, self.to_number(&b)?);
        Ok(if a.is_nan() || b.is_nan() { None } else { Some(a < b) })
    }

    pub(crate) fn add(&mut self, a: &Value, b: &Value) -> Res {
        if let (Some(a), Some(b)) = (a.number(), b.number()) { return Ok(Value::Num(a + b)); }
        let (a, b) = (self.plain(a, false)?, self.plain(b, false)?);
        if matches!(a, Value::Str(_)) || matches!(b, Value::Str(_)) { let (a, b) = (self.to_text(&a)?, self.to_text(&b)?); return Ok(Value::from([&*a, &*b].concat())); }
        Ok(Value::Num(self.to_number(&a)? + self.to_number(&b)?))
    }

    pub(crate) fn type_text(&self, v: &Value) -> &'static str {
        match v {
            Value::Undefined => "undefined", Value::Null => "object", Value::Bool(_) => "boolean", Value::Str(_) => "string", Value::Int(_) | Value::Uint(_) | Value::Num(_) => "number",
            Value::Obj(o) => if matches!(o.kind, Kind::Func { .. } | Kind::Native(_) | Kind::Bound(..)) { "function" } else { "object" },
        }
    }
}

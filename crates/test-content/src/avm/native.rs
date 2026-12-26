//! what the language itself brings: lists, text, numbers, `Math`, `JSON`, and the few things
//! `as/player.as` leaves to the machine. a member the player has and this lacks is named in
//! `LACKS`, so that code asking for it is told so.

use super::value::{number_text, text_number};
use super::*;

const ANY: &[&str] = &["toString", "valueOf", "hasOwnProperty", "propertyIsEnumerable", "isPrototypeOf", "toLocaleString"];
const LISTS: &[&str] = &["push", "pop", "shift", "unshift", "join", "slice", "splice", "concat", "reverse", "indexOf", "lastIndexOf", "sort", "sortOn", "forEach", "map", "filter", "some", "every"];
const TEXTS: &[&str] = &["charAt", "charCodeAt", "indexOf", "lastIndexOf", "substr", "substring", "slice", "split", "toUpperCase", "toLowerCase", "concat", "replace"];
const NUMBERS: &[&str] = &["toFixed"];
const MATHS: &[&str] = &["abs", "acos", "asin", "atan", "atan2", "ceil", "cos", "exp", "floor", "log", "max", "min", "pow", "random", "round", "sin", "sqrt", "tan"];
const LACKS: &[&str] = &["match", "search", "localeCompare", "toLocaleUpperCase", "toLocaleLowerCase", "toExponential", "toPrecision", "parse", "setPropertyIsEnumerable", "insertAt", "removeAt"];

fn unknown<T>(what: impl std::fmt::Display) -> Res<T> { Err(Stop::Fail(format!("{what} is not known to the test machine"))) }
fn units(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
fn text(u: &[u16]) -> Value { Value::from(String::from_utf16_lossy(u)) }
/// a place counted from the start, or from the end where it is below 0
fn from_end(n: f64, len: usize) -> usize { if n.is_nan() { 0 } else if n < 0.0 { (len as f64 + n.trunc()).max(0.0) as usize } else { n.min(len as f64) as usize } }

/// a number to a count of places, a half away from nothing
fn fixed(n: f64, places: usize) -> String {
    if !n.is_finite() || n.abs() >= 1e21 { return number_text(n); }
    // (every digit there is, so that a half is one)
    let all = format!("{:.*}", places + 1080, n.abs());
    let cut = all.len() - 1080;
    let up = all.as_bytes()[cut..].iter().find(|b| **b != b'.').is_some_and(|b| *b >= b'5');
    let mut d: Vec<u8> = all.as_bytes()[..cut].to_vec();
    if d.last() == Some(&b'.') { d.pop(); }
    if up {
        let mut i = d.len();
        loop {
            if i == 0 { d.insert(0, b'1'); break; }
            i -= 1;
            match d[i] { b'.' => {} b'9' => d[i] = b'0', _ => { d[i] += 1; break; } }
        }
    }
    let s = String::from_utf8(d).unwrap();
    if n < 0.0 && s.bytes().any(|b| (b'1'..=b'9').contains(&b)) { format!("-{s}") } else { s }
}

fn radix(n: f64, base: u32) -> String {
    let (mut v, mut out) = (n.abs().trunc() as u64, vec![]);
    while v > 0 || out.is_empty() { out.push(char::from_digit((v % base as u64) as u32, base).unwrap()); v /= base as u64; }
    if n < 0.0 { out.push('-'); }
    out.iter().rev().collect()
}

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() { match c { '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"), '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"), c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)), c => out.push(c) } }
    out + "\""
}

impl Vm {
    /// a member that is no function: `length`, a constant of the language
    pub(crate) fn native_get(&mut self, of: &Value, sym: Sym) -> Res<Option<Value>> {
        let name = self.text_of(sym);
        let Value::Obj(o) = of else { return Ok(match of { Value::Str(s) if &*name == "length" => Some(Value::Int(s.encode_utf16().count() as i32)), _ => None }) };
        Ok(match (&o.kind, &*name) {
            (Kind::Array(a), "length") => Some(Value::Uint(a.borrow().len() as u32)),
            (Kind::Vector(a, _), "length") => Some(Value::Uint(a.borrow().len() as u32)),
            (Kind::Vector(_, fixed), "fixed") => Some(Value::Bool(fixed.get())),
            (Kind::Func { method, .. }, "length") => Some(Value::Int(self.methods[*method as usize].params.len() as i32)),
            (Kind::Class(id), "prototype") => self.classes[*id].made.borrow().as_ref().map(|m| Value::Obj(m.proto.clone())),
            (Kind::Class(ARRAY), n) => Some(Value::Int(match n { "CASEINSENSITIVE" => 1, "DESCENDING" => 2, "UNIQUESORT" => 4, "RETURNINDEXEDARRAY" => 8, "NUMERIC" => 16, _ => return Ok(None) })),
            (Kind::Class(MATH), n) => { use std::f64::consts::*; Some(Value::Num(match n { "PI" => PI, "E" => E, "LN10" => LN_10, "LN2" => LN_2, "LOG10E" => LOG10_E, "LOG2E" => LOG2_E, "SQRT1_2" => FRAC_1_SQRT_2, "SQRT2" => SQRT_2, _ => return Ok(None) })) }
            (Kind::Class(NUMBER), n) => Some(Value::Num(match n { "MAX_VALUE" => f64::MAX, "MIN_VALUE" => 5e-324, "NaN" => f64::NAN, "POSITIVE_INFINITY" => f64::INFINITY, "NEGATIVE_INFINITY" => f64::NEG_INFINITY, _ => return Ok(None) })),
            (Kind::Class(INT), "MAX_VALUE") => Some(Value::Int(i32::MAX)), (Kind::Class(INT), "MIN_VALUE") => Some(Value::Int(i32::MIN)),
            (Kind::Class(UINT), "MAX_VALUE") => Some(Value::Uint(u32::MAX)), (Kind::Class(UINT), "MIN_VALUE") => Some(Value::Uint(0)),
            (_, "constructor") => o.class.as_ref().and_then(|c| c.object()).map(Value::Obj),
            (Kind::Global, n) => match n { "undefined" => Some(Value::Undefined), "NaN" => Some(Value::Num(f64::NAN)), "Infinity" => Some(Value::Num(f64::INFINITY)), _ => None },
            _ => None,
        })
    }

    pub(crate) fn has_native(&mut self, of: &Value, sym: Sym) -> Res<bool> {
        let name = self.text_of(sym);
        let own: &[&str] = match of {
            Value::Str(_) => TEXTS,
            Value::Obj(o) => match &o.kind { Kind::Array(_) | Kind::Vector(..) => LISTS, Kind::Class(MATH) => MATHS, Kind::Class(STRING) => &["fromCharCode"], Kind::Class(JSON) => &["stringify"], Kind::Func { .. } | Kind::Native(_) | Kind::Bound(..) => &["call", "apply"], _ => &[] },
            v if v.number().is_some() => NUMBERS,
            _ => &[],
        };
        if own.contains(&&*name) || ANY.contains(&&*name) { return Ok(true); }
        let of_language = !matches!(of, Value::Obj(o) if matches!(o.kind, Kind::Plain | Kind::Global | Kind::Dict) || matches!(o.kind, Kind::Class(id) if id > DICTIONARY));
        if of_language && LACKS.contains(&&*name) { return unknown(format!("{name} of {of:?}")); }
        Ok(false)
    }

    pub(crate) fn native_call(&mut self, on: &Value, sym: Sym, args: Vec<Value>) -> Res {
        let name = self.text_of(sym);
        let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Undefined);
        match &*name {
            "toString" | "toLocaleString" => return self.words(on, &args),
            "valueOf" => return Ok(on.clone()),
            "hasOwnProperty" | "propertyIsEnumerable" => { let v = self.own_has(on, &a(0))?; return Ok(Value::Bool(v)); }
            "isPrototypeOf" => return unknown("isPrototypeOf"),
            _ => {}
        }
        if let Value::Str(s) = on { return self.of_text(s, &name, &args); }
        if let Some(n) = on.number() { let p = self.to_int(&a(0))?; return Ok(Value::from(fixed(n, p.clamp(0, 20) as usize))); }
        let Value::Obj(o) = on else { return unknown(format!("{name} of {on:?}")) };
        match &o.kind {
            Kind::Array(_) | Kind::Vector(..) => self.of_list(on, o, &name, args),
            Kind::Class(MATH) => self.math(&name, &args),
            Kind::Class(STRING) => { let u = args.iter().map(|v| self.to_int(v).map(|n| n as u16)).collect::<Res<Vec<_>>>()?; Ok(text(&u)) }
            Kind::Class(JSON) => { if args.len() > 1 && !a(1).none() || args.len() > 2 { return unknown("JSON.stringify with a replacer or a space"); } let v = self.json(&a(0))?; Ok(v.map_or(Value::Undefined, Value::from)) }
            _ if &*name == "call" => self.call_value(on, a(0), args.get(1..).unwrap_or(&[]).to_vec()),
            _ if &*name == "apply" => { let list = match a(1) { Value::Obj(l) => match &l.kind { Kind::Array(l) => l.borrow().iter().map(|v| v.clone().unwrap_or(Value::Undefined)).collect(), _ => vec![] }, _ => vec![] }; self.call_value(on, a(0), list) }
            _ => unknown(format!("{name} of {on:?}")),
        }
    }

    /// `toString`
    fn words(&mut self, on: &Value, args: &[Value]) -> Res {
        if let (Some(n), Some(base)) = (on.number(), args.first()) { let b = self.to_int(base)?; if !(2..=36).contains(&b) { return self.throw("RangeError", 1003, format!("numbers to the base {b}")); }
                if b != 10 { return Ok(Value::from(radix(n, b as u32))); } }
        let Value::Obj(o) = on else { return Ok(Value::Str(self.to_text(on)?)) };
        Ok(match &o.kind {
            Kind::Array(_) | Kind::Vector(..) => { let s = self.join(o, ",")?; Value::from(s) }
            Kind::Class(id) => Value::from(format!("[class {}]", self.classes[*id].name)),
            Kind::Func { .. } | Kind::Native(_) | Kind::Bound(..) => "function Function() {}".into(),
            Kind::Global => "[object global]".into(),
            _ => {
                let Some(c) = &o.class else { return Ok("[object scope]".into()) };
                let error = self.id_of("Error").is_some_and(|e| self.under(c.id, e));
                if !error { return Ok(Value::from(format!("[object {}]", c.name))); }
                let (n, m) = (self.public("name"), self.public("message"));
                let (n, m) = (self.get_name(on, &n)?, self.get_name(on, &m)?);
                let (n, m) = (self.to_text(&n)?, self.to_text(&m)?);
                Value::from(if m.is_empty() { n.to_string() } else { format!("{n}: {m}") })
            }
        })
    }

    fn items(&self, o: &Rc<Obj>) -> Vec<Value> { match &o.kind { Kind::Array(a) => a.borrow().iter().map(|v| v.clone().unwrap_or(Value::Undefined)).collect(), Kind::Vector(a, _) => a.borrow().clone(), _ => vec![] } }
    fn put(&self, o: &Rc<Obj>, items: Vec<Value>) { match &o.kind { Kind::Array(a) => *a.borrow_mut() = items.into_iter().map(Some).collect(), Kind::Vector(a, _) => *a.borrow_mut() = items, _ => {} } }

    fn join(&mut self, o: &Rc<Obj>, between: &str) -> Res<String> {
        let mut out = String::new();
        for (i, v) in self.items(o).iter().enumerate() {
            if i > 0 { out.push_str(between); }
            // (a vector writes null out, a list leaves it blank)
            if !v.none() || matches!(o.kind, Kind::Vector(..)) { out.push_str(&self.to_text(v)?); }
        }
        Ok(out)
    }

    fn of_list(&mut self, on: &Value, o: &Rc<Obj>, name: &str, args: Vec<Value>) -> Res {
        let of = o.class.as_ref().and_then(|c| c.of);
        // a list of the same kind
        let like = |vm: &mut Vm, items: Vec<Value>| if of.is_some() { vm.vector(o.class.as_ref().unwrap().id, items) } else { Ok(vm.array(items)) };
        let typed = |vm: &mut Vm, v: Vec<Value>| match of { Some(t) => v.into_iter().map(|v| vm.coerce(v, t)).collect::<Res<Vec<_>>>(), None => Ok(v) };
        if let (Kind::Vector(_, f), "push" | "pop" | "shift" | "unshift" | "splice") = (&o.kind, name) { if f.get() { return self.throw("RangeError", 1126, "a fixed vector".into()); } }
        let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Undefined);
        let callback = |vm: &mut Vm, i: usize, v: &Value| vm.call_value(&a(0), a(1), vec![v.clone(), Value::Int(i as i32), on.clone()]);
        Ok(match name {
            "push" => {
                let args = typed(self, args)?;
                match &o.kind { Kind::Array(l) => l.borrow_mut().extend(args.into_iter().map(Some)), Kind::Vector(l, _) => l.borrow_mut().extend(args), _ => {} }
                match &o.kind { Kind::Array(l) => Value::Uint(l.borrow().len() as u32), Kind::Vector(l, _) => Value::Uint(l.borrow().len() as u32), _ => Value::Null }
            }
            "pop" => match &o.kind { Kind::Array(l) => l.borrow_mut().pop().flatten().unwrap_or(Value::Undefined), Kind::Vector(l, _) => { let v = l.borrow_mut().pop(); match v { Some(v) => v, None => self.coerce(Value::Undefined, of.unwrap())? } } _ => Value::Null },
            "shift" => { let mut l = self.items(o); if l.is_empty() { return if let Some(t) = of { self.coerce(Value::Undefined, t) } else { Ok(Value::Undefined) }; } let v = l.remove(0); self.put(o, l); v }
            "unshift" => { let mut l = typed(self, args)?; l.extend(self.items(o)); let n = l.len(); self.put(o, l); Value::Uint(n as u32) }
            "join" => { let b = if a(0).none() { ",".into() } else { self.to_text(&a(0))? }; Value::from(self.join(o, &b)?) }
            "reverse" => { let mut l = self.items(o); l.reverse(); self.put(o, l); on.clone() }
            "slice" => {
                let l = self.items(o);
                let from = if let Value::Undefined = a(0) { 0 } else { from_end(self.to_number(&a(0))?, l.len()) };
                let to = if let Value::Undefined = a(1) { l.len() } else { from_end(self.to_number(&a(1))?, l.len()) };
                like(self, l.get(from..to.max(from)).unwrap_or(&[]).to_vec())?
            }
            "splice" => {
                if args.is_empty() { return Ok(Value::Undefined); }
                let mut l = self.items(o);
                let from = from_end(self.to_number(&a(0))?, l.len());
                let n = if args.len() < 2 { l.len() - from } else { (self.to_int(&a(1))?.max(0) as usize).min(l.len() - from) };
                let new = typed(self, args.get(2..).unwrap_or(&[]).to_vec())?;
                let gone = l.splice(from..from + n, new).collect();
                self.put(o, l);
                like(self, gone)?
            }
            "concat" => {
                let mut l = self.items(o);
                for v in &args { match v { Value::Obj(x) if matches!(x.kind, Kind::Array(_) | Kind::Vector(..)) => l.extend(self.items(x)), v => l.push(v.clone()) } }
                like(self, l)?
            }
            "indexOf" => { let l = self.items(o); let from = if args.len() > 1 { from_end(self.to_number(&a(1))?, l.len()) } else { 0 }; Value::Int((from..l.len()).find(|i| self.strict(&l[*i], &a(0))).map_or(-1, |i| i as i32)) }
            "lastIndexOf" => { if args.len() > 1 { return unknown("lastIndexOf from a place"); } let l = self.items(o); Value::Int((0..l.len()).rev().find(|i| self.strict(&l[*i], &a(0))).map_or(-1, |i| i as i32)) }
            "forEach" => { for (i, v) in self.items(o).iter().enumerate() { callback(self, i, v)?; } Value::Undefined }
            "map" => { let mut out = vec![]; for (i, v) in self.items(o).iter().enumerate() { out.push(callback(self, i, v)?); } like(self, out)? }
            "filter" => { let mut out = vec![]; for (i, v) in self.items(o).iter().enumerate() { if callback(self, i, v)?.truth() { out.push(v.clone()); } } like(self, out)? }
            "some" => { for (i, v) in self.items(o).iter().enumerate() { if callback(self, i, v)?.truth() { return Ok(Value::Bool(true)); } } Value::Bool(false) }
            "every" => { for (i, v) in self.items(o).iter().enumerate() { if !callback(self, i, v)?.truth() { return Ok(Value::Bool(false)); } } Value::Bool(true) }
            "sort" => {
                let (by, how) = if a(0).number().is_some() { (None, self.to_int(&a(0))?) } else { (Some(a(0)).filter(|v| !v.none()), if args.len() > 1 { self.to_int(&a(1))? } else { 0 }) };
                if of.is_some() && by.is_none() { return unknown("a vector sorted without a function"); }
                let l = self.items(o);
                let l = self.sorted(l, &mut |vm, x, y| if let Some(f) = &by { let n = vm.call_value(f, Value::Null, vec![x.clone(), y.clone()])?; let n = vm.to_number(&n)?; Ok(if how & 2 != 0 { -n } else { n }) } else { vm.ordered(x, y, how) })?;
                if how & !(1 | 2 | 16) != 0 { return unknown(format!("a sort with the options {how}")); }
                self.put(o, l);
                on.clone()
            }
            "sortOn" => {
                let names: Vec<Value> = match a(0) { Value::Obj(x) if matches!(x.kind, Kind::Array(_)) => self.items(&x), v => vec![v] };
                let hows: Vec<i32> = match a(1) { Value::Obj(x) if matches!(x.kind, Kind::Array(_)) => self.items(&x).iter().map(|v| self.to_int(v)).collect::<Res<_>>()?, v => { let n = self.to_int(&v)?; vec![n; names.len()] } };
                if hows.len() != names.len() || hows.iter().any(|h| h & !(1 | 2 | 16) != 0) { return unknown(format!("a sort with the options {hows:?}")); }
                let names = names.iter().map(|n| self.to_text(n).map(|t| self.public(&t))).collect::<Res<Vec<_>>>()?;
                let l = self.items(o);
                let l = self.sorted(l, &mut |vm, x, y| { for (n, how) in names.iter().zip(&hows) { let (x, y) = (vm.get_name(x, n)?, vm.get_name(y, n)?); let c = vm.ordered(&x, &y, *how)?; if c != 0.0 { return Ok(c); } } Ok(0.0) })?;
                self.put(o, l);
                on.clone()
            }
            _ => return unknown(format!("{name} of a list")),
        })
    }

    /// which of two comes first, by a sort's options
    fn ordered(&mut self, x: &Value, y: &Value, how: i32) -> Res<f64> {
        let n = if how & 16 != 0 { let (x, y) = (self.to_number(x)?, self.to_number(y)?); x - y } else {
            let (mut x, mut y) = (self.to_text(x)?.to_string(), self.to_text(y)?.to_string());
            if how & 1 != 0 { (x, y) = (x.to_lowercase(), y.to_lowercase()); }
            match units(&x).cmp(&units(&y)) { std::cmp::Ordering::Less => -1.0, std::cmp::Ordering::Equal => 0.0, _ => 1.0 }
        };
        Ok(if how & 2 != 0 { -n } else { n })
    }

    fn sorted(&mut self, l: Vec<Value>, by: &mut dyn FnMut(&mut Vm, &Value, &Value) -> Res<f64>) -> Res<Vec<Value>> {
        if l.len() < 2 { return Ok(l); }
        let mut left = l;
        let right = left.split_off(left.len() / 2);
        let (left, right) = (self.sorted(left, by)?, self.sorted(right, by)?);
        let mut out = Vec::with_capacity(left.len() + right.len());
        let (mut a, mut b) = (left.into_iter().peekable(), right.into_iter().peekable());
        while let (Some(x), Some(y)) = (a.peek(), b.peek()) { if by(self, x, y)? > 0.0 { out.extend(b.next()); } else { out.extend(a.next()); } }
        out.extend(a);
        out.extend(b);
        Ok(out)
    }

    fn of_text(&mut self, s: &Rc<str>, name: &str, args: &[Value]) -> Res {
        let u = units(s);
        let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Undefined);
        let number = |vm: &mut Vm, i: usize, or: f64| if let Value::Undefined = a(i) { Ok(or) } else { vm.to_number(&a(i)) };
        let find = |u: &[u16], t: &[u16], from: usize| (from..=u.len().saturating_sub(t.len())).find(|i| u[*i..].starts_with(t));
        let len = u.len() as f64;
        Ok(match name {
            "charAt" => { let i = number(self, 0, 0.0)?; text(if i >= 0.0 && i < len { &u[i as usize..i as usize + 1] } else { &[] }) }
            "charCodeAt" => { let i = number(self, 0, 0.0)?; Value::Num(if i >= 0.0 && i < len { u[i as usize] as f64 } else { f64::NAN }) }
            "indexOf" => { let t = units(&self.to_text(&a(0))?); let from = number(self, 1, 0.0)?.clamp(0.0, len) as usize; Value::Int(find(&u, &t, from).map_or(-1, |i| i as i32)) }
            "lastIndexOf" => { let t = units(&self.to_text(&a(0))?); let from = number(self, 1, f64::INFINITY)?.clamp(0.0, len) as usize; Value::Int((0..=from).rev().find(|i| u[*i..].starts_with(&t)).map_or(-1, |i| i as i32)) }
            "substr" => { let from = from_end(number(self, 0, 0.0)?, u.len()); let n = number(self, 1, f64::INFINITY)?.clamp(0.0, len) as usize; text(&u[from..(from + n).min(u.len())]) }
            "substring" => { let (x, y) = (number(self, 0, 0.0)?.max(0.0).min(len) as usize, number(self, 1, len)?.max(0.0).min(len) as usize); text(&u[x.min(y)..x.max(y)]) }
            "slice" => { let (x, y) = (from_end(number(self, 0, 0.0)?, u.len()), from_end(number(self, 1, len)?, u.len())); text(if x < y { &u[x..y] } else { &[] }) }
            "split" => {
                if args.len() > 1 { return unknown("split with a limit"); }
                if let Value::Undefined = a(0) { return Ok(self.array(vec![Value::Str(s.clone())])); }
                let by = self.to_text(&a(0))?;
                let parts = if by.is_empty() { u.chunks(1).map(text).collect() } else { s.split(&*by).map(Value::from).collect() };
                self.array(parts)
            }
            "toUpperCase" => Value::from(s.to_uppercase()),
            "toLowerCase" => Value::from(s.to_lowercase()),
            "concat" => { let mut out = s.to_string(); for v in args { out.push_str(&self.to_text(v)?); } Value::from(out) }
            "replace" => { let (from, to) = (self.to_text(&a(0))?, a(1)); if matches!(to, Value::Obj(_)) { return unknown("replace with a function"); } let to = self.to_text(&to)?; if to.contains('$') { return unknown("replace with a $"); } Value::from(s.replacen(&*from, &to, 1)) }
            _ => return unknown(format!("{name} of text")),
        })
    }

    fn math(&mut self, name: &str, args: &[Value]) -> Res {
        let n = args.iter().map(|v| self.to_number(v)).collect::<Res<Vec<f64>>>()?;
        let needs = match name { "max" | "min" => n.len(), "random" => 0, "atan2" | "pow" => 2, _ => 1 };
        if n.len() != needs { return self.throw("ArgumentError", 1063, format!("Math.{name} takes {needs}, given {}", n.len())); }
        // (of two zeros, max gives the one above and min the one below)
        let pick = |up: bool| n.iter().fold(if up { f64::NEG_INFINITY } else { f64::INFINITY }, |a, b| if a.is_nan() || b.is_nan() { f64::NAN } else if a == *b { if a.is_sign_negative() == up { *b } else { a } } else if (*b > a) == up { *b } else { a });
        Ok(Value::Num(match name {
            "abs" => n[0].abs(), "acos" => n[0].acos(), "asin" => n[0].asin(), "atan" => n[0].atan(), "atan2" => n[0].atan2(n[1]), "ceil" => n[0].ceil(), "cos" => n[0].cos(), "exp" => n[0].exp(), "floor" => n[0].floor(), "log" => n[0].ln(),
            "max" => pick(true), "min" => pick(false), "pow" => if n[1].is_nan() || (n[0].abs() == 1.0 && n[1].is_infinite()) { f64::NAN } else { n[0].powf(n[1]) },
            "random" => { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 7; self.seed ^= self.seed << 17; (self.seed >> 11) as f64 / (1u64 << 53) as f64 }
            "round" => (n[0] + 0.5).floor(), "sin" => n[0].sin(), "sqrt" => n[0].sqrt(), "tan" => n[0].tan(),
            _ => return unknown(format!("Math.{name}")),
        }))
    }

    fn json(&mut self, v: &Value) -> Res<Option<String>> {
        Ok(Some(match v {
            Value::Undefined => return Ok(None), Value::Null => "null".into(), Value::Bool(b) => b.to_string(), Value::Str(s) => quoted(s),
            Value::Obj(o) => match &o.kind {
                Kind::Func { .. } | Kind::Native(_) | Kind::Bound(..) | Kind::Class(_) => return Ok(None),
                Kind::Array(_) | Kind::Vector(..) => { let mut out = vec![]; for v in self.items(o) { out.push(self.json(&v)?.unwrap_or("null".into())); } format!("[{}]", out.join(",")) }
                _ => {
                    let mut all: Vec<(Value, Value)> = o.props.borrow().list.iter().flatten().cloned().collect();
                    for s in o.traits.open.clone() { let n = self.text_of(s); let p = self.public(&n); all.push((Value::Str(n), self.get_name(v, &p)?)); }
                    let mut out = vec![];
                    for (k, v) in all { if let Some(v) = self.json(&v)? { out.push(format!("{}:{v}", quoted(&self.to_text(&k)?))); } }
                    format!("{{{}}}", out.join(","))
                }
            },
            n => { let n = n.number().unwrap(); if n.is_finite() { number_text(n) } else { "null".into() } }
        }))
    }

    pub(crate) fn native_function(&mut self, name: &'static str, args: Vec<Value>) -> Res {
        let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Undefined);
        Ok(match name {
            "trace" => { let line = args.iter().map(|v| self.to_text(v).map(|t| t.to_string())).collect::<Res<Vec<_>>>()?.join(" "); self.log.push(line); Value::Undefined }
            "isNaN" => Value::Bool(self.to_number(&a(0))?.is_nan()),
            "isFinite" => Value::Bool(self.to_number(&a(0))?.is_finite()),
            "parseInt" => {
                let s = self.to_text(&a(0))?;
                let t = s.trim_start();
                let (neg, t) = match t.as_bytes().first() { Some(b'-') => (true, &t[1..]), Some(b'+') => (false, &t[1..]), _ => (false, t) };
                let base = self.to_int(&a(1))?;
                let (base, t) = match (base, t.strip_prefix("0x").or(t.strip_prefix("0X"))) { (0 | 16, Some(t)) => (16, t), (0, None) => (10, t), (b, _) => (b, t) };
                if !(2..=36).contains(&base) { return Ok(Value::Num(f64::NAN)); }
                let d: Vec<u32> = t.chars().map_while(|c| c.to_digit(base as u32)).collect();
                let n = if d.is_empty() { f64::NAN } else { d.iter().fold(0.0, |n, d| n * base as f64 + *d as f64) };
                Value::Num(if neg { -n } else { n })
            }
            "parseFloat" => {
                let s = self.to_text(&a(0))?;
                let t = s.trim_start();
                if t.starts_with("0x") { return Ok(Value::Num(0.0)); }
                // (the longest start that is a number)
                let n = (1..=t.len()).rev().filter(|i| t.is_char_boundary(*i) && !t[..*i].ends_with(char::is_whitespace)).map(|i| text_number(&t[..i])).find(|n| !n.is_nan());
                Value::Num(n.unwrap_or(f64::NAN))
            }
            "getQualifiedClassName" => { let v = a(0); match &v { Value::Undefined => "void".into(), Value::Null => "null".into(), Value::Obj(o) if matches!(o.kind, Kind::Class(_)) => { let Kind::Class(id) = o.kind else { unreachable!() }; Value::from(self.classes[id].qualified()) } v => { let v = if self.is(v, INT) { Value::Int(0) } else { v.clone() }; Value::from(self.class_of(&v).map_or("global".into(), |c| c.qualified())) } } }
            "getDefinitionByName" => { let n = self.to_text(&a(0))?.replace("::", "."); if self.id_of(&n).is_none() { return self.throw("ReferenceError", 1065, format!("nothing is called {n}")); } self.class(&n).map_err(Stop::Fail)? }
            "__native" => return self.picture(&args),
            _ => return unknown(name),
        })
    }

    /// what `BitmapData` and `Graphics` leave to the machine: pictures are vectors of colours, a row after another
    fn picture(&mut self, args: &[Value]) -> Res {
        let what = self.to_text(&args[0])?;
        let list = |i: usize| match args.get(i) { Some(Value::Obj(o)) => match &o.kind { Kind::Vector(l, _) => l, _ => panic!("a picture's vector") }, _ => panic!("a picture's vector") };
        let numbers = |i: usize| -> Vec<f64> { match args.get(i) { Some(Value::Obj(o)) => self.items(o).iter().map(|v| v.number().unwrap_or(0.0)).collect(), _ => vec![] } };
        let int = |i: usize| args[i].number().unwrap() as i64;
        let split = |c: u32| [c >> 16 & 255, c >> 8 & 255, c & 255, c >> 24].map(|v| v as f64);
        let whole = |c: [f64; 4]| { let [r, g, b, a] = c.map(|v| v.round().clamp(0.0, 255.0) as u32); Value::Uint(a << 24 | r << 16 | g << 8 | b) };
        match &*what {
            // how far a list of points goes: left, top, right, bottom
            "span" => {
                let l = list(1).borrow();
                let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
                for (i, v) in l.iter().enumerate() { let v = v.number().unwrap(); out[i % 2] = out[i % 2].min(v); out[i % 2 + 2] = out[i % 2 + 2].max(v); }
                drop(l);
                Ok(self.array(out.map(Value::Num).to_vec()))
            }
            // onto, its width, from, its width, the matrix from `from` to `onto`, the room as left top right bottom, colours turned (4 times, 4 more) or nothing
            "draw" => {
                let (onto, w, from, fw, m, room, turn) = (list(1), int(2), list(3).borrow().clone(), int(4), numbers(5), numbers(6), numbers(7));
                let (h, fh) = (onto.borrow().len() as i64 / w, from.len() as i64 / fw);
                let d = m[0] * m[3] - m[1] * m[2];
                if d == 0.0 { return Ok(Value::Undefined); }
                let mut onto = onto.borrow_mut();
                for y in (room[1].max(0.0) as i64)..(room[3].min(h as f64) as i64) {
                    for x in (room[0].max(0.0) as i64)..(room[2].min(w as f64) as i64) {
                        let (px, py) = (x as f64 + 0.5 - m[4], y as f64 + 0.5 - m[5]);
                        let (sx, sy) = (((m[3] * px - m[2] * py) / d).floor() as i64, ((m[0] * py - m[1] * px) / d).floor() as i64);
                        if sx < 0 || sy < 0 || sx >= fw || sy >= fh { continue; }
                        let Value::Uint(c) = from[(sy * fw + sx) as usize] else { continue };
                        let mut c = split(c);
                        if !turn.is_empty() { for k in 0..4 { c[k] = (c[k] * turn[k] + turn[k + 4]).clamp(0.0, 255.0); } }
                        let at = &mut onto[(y * w + x) as usize];
                        let Value::Uint(under) = *at else { continue };
                        let under = split(under);
                        let (a, b) = (c[3] / 255.0, under[3] / 255.0 * (1.0 - c[3] / 255.0));
                        if a + b > 0.0 { *at = whole([0, 1, 2, 3].map(|k| if k == 3 { (a + b) * 255.0 } else { (c[k] * a + under[k] * b) / (a + b) })); }
                    }
                }
                Ok(Value::Undefined)
            }
            // a picture's colours, each made of the others by a matrix of 4 rows of 5
            "mix" => {
                let m = numbers(2);
                for at in list(1).borrow_mut().iter_mut() { if let Value::Uint(c) = *at { let c = split(c); *at = whole([0, 1, 2, 3].map(|r| (0..4).map(|k| c[k] * m[r * 5 + k]).sum::<f64>() + m[r * 5 + 4])); } }
                Ok(Value::Undefined)
            }
            what => unknown(format!("{what} of pictures")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::value::place, *};
    #[test]
    fn numbers_are_written_as_the_language_writes_them() {
        for (n, want) in [(0.1 + 0.2, "0.30000000000000004"), (-0.0, "0"), (1e21, "1e+21"), (1e20, "100000000000000000000"), (1e-7, "1e-7"), (0.000001, "0.000001"), (-1.5e300, "-1.5e+300"), (f64::NAN, "NaN")] { assert_eq!(number_text(n), want); }
        for (n, p, want) in [(2.5, 0, "3"), (1.005, 2, "1.00"), (9.995, 1, "10.0"), (-0.04, 1, "0.0"), (-1.25, 1, "-1.3"), (3.0, 2, "3.00")] { assert_eq!(fixed(n, p), want, "{n} to {p}"); }
        for (s, want) in [("", 0.0), (" 12 ", 12.0), ("0x1F", 31.0), ("-Infinity", f64::NEG_INFINITY), ("1e3", 1000.0)] { assert_eq!(text_number(s), want, "{s}"); }
        for s in ["1a", "0x", "inf", "nan", "1 2"] { assert!(text_number(s).is_nan(), "{s}"); }
        assert_eq!((place(&"12".into()), place(&"012".into()), place(&Value::Num(1.5))), (Some(12), None, None));
        assert_eq!(radix(255.0, 16), "ff");
    }
}

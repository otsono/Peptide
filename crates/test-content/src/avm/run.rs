//! code run: one instruction after another, and what they ask of objects.

use super::op::op;
use super::value::{place, text_place, Key};
use super::verify::Body;
use super::*;

/// a method running
struct Frame { stack: Vec<Value>, locals: Vec<Value>, scopes: Vec<Value>, outer: Scope, method: Rc<Method> }

impl Frame {
    fn pop(&mut self) -> Value { self.stack.pop().expect("the checker counted the stack") }
    fn args(&mut self, n: u32) -> Vec<Value> { self.stack.split_off(self.stack.len() - n as usize) }
    fn global(&self) -> Value { self.outer.first().or(self.scopes.first()).cloned().unwrap_or(Value::Null) }
    fn captured(&self) -> Scope { Rc::new(self.outer.iter().chain(&self.scopes).cloned().collect()) }
}

fn unknown<T>(what: impl std::fmt::Display) -> Res<T> { Err(Stop::Fail(format!("{what} is not known to the test machine"))) }

/// names the player has and this machine does not: code that asks for one is told, rather than that there is none
const NOT_HERE: [&str; 13] = ["Date", "RegExp", "XML", "XMLList", "QName", "Namespace", "ByteArray", "describeType", "escape", "unescape", "encodeURI", "encodeURIComponent", "Proxy"];

impl Vm {
    /// a public name
    pub(crate) fn public(&mut self, name: &str) -> Rc<Name> {
        let (sym, ns) = (self.sym(name), self.space(codec::NS_PACKAGE, ""));
        Rc::new(Name { id: NONE, sym: Some(sym), spaces: vec![ns], open: true, late: true, spaced: false, of: None, attr: false, text: String::new() })
    }
    pub(crate) fn get_name(&mut self, of: &Value, n: &Name) -> Res { self.get(of, n, n.sym.unwrap()) }
    pub(crate) fn call_name(&mut self, on: &Value, n: &Name, args: Vec<Value>) -> Res { self.call_prop(on, n, n.sym.unwrap(), args) }

    fn nothing<T>(&mut self, v: &Value, sym: Option<Sym>) -> Res<T> {
        let of = sym.map_or("[]".into(), |s| self.text_of(s).to_string());
        if let Value::Null = v { self.throw("TypeError", 1009, format!("{of} of null")) } else { self.throw("TypeError", 1010, format!("{of} of undefined")) }
    }

    fn key_sym(&mut self, k: &Value) -> Res<Sym> { let t = self.to_text(k)?; Ok(self.sym(&t)) }

    // ── members ───────────────────────────────────────────────────────────

    pub(crate) fn get(&mut self, of: &Value, n: &Name, sym: Sym) -> Res {
        if of.none() { return self.nothing(of, Some(sym)); }
        if let Value::Obj(o) = of {
            match self.bind(&o.traits, n, sym)? {
                Some(Bind::Slot(k) | Bind::Const(k)) => return Ok(o.slots.borrow()[k as usize - 1].clone()),
                Some(Bind::Method(d)) => { let id = o.traits.methods[d as usize]; return Ok(self.closure(id, self.scope_of(o, id), Some(of.clone()))); }
                Some(Bind::Access(NONE, _)) => return { let t = self.text_of(sym); self.throw("ReferenceError", 1077, format!("{t} is only set")) },
                Some(Bind::Access(g, _)) => { let m = self.methods[o.traits.methods[g as usize] as usize].clone(); let s = self.scope_of(o, m.id()); return self.invoke(&m, of.clone(), &[], s); }
                None => {}
            }
            if n.open {
                let text = self.text_of(sym);
                match &o.kind {
                    Kind::Array(a) => if let Some(i) = text_place(&text) { if let Some(Some(v)) = a.borrow().get(i) { return Ok(v.clone()); } },
                    Kind::Vector(a, _) => if let Some(i) = text_place(&text) { return self.vector_get(a, i); },
                    _ => {}
                }
                if let Some(v) = o.props.borrow().get(Key::Name(sym)) { return Ok(v.clone()); }
            }
        }
        let sealed = matches!(of, Value::Obj(o) if !o.traits.dynamic && !matches!(o.kind, Kind::Vector(..)));
        if n.open {
            if let Some(v) = self.native_get(of, sym)? { return Ok(v); }
            if let Some(v) = self.inherited(of, sym) { return Ok(v); }
            if self.has_native(of, sym)? { let on = Kind::Bound(of.clone(), sym); return Ok(Value::Obj(self.object_of(FUNCTION, on))); }
            if !sealed && matches!(of, Value::Obj(_)) { return Ok(Value::Undefined); }
        }
        let t = self.text_of(sym);
        self.throw("ReferenceError", 1069, format!("{t} of {of:?}{}", if n.open { "" } else { ", which is not public" }))
    }

    /// what a class's `prototype` was given
    fn inherited(&self, of: &Value, sym: Sym) -> Option<Value> {
        let mut at = self.class_of(of);
        while let Some(c) = at {
            if let Some(v) = c.made.borrow().as_ref().and_then(|m| m.proto.props.borrow().get(Key::Name(sym)).cloned()) { return Some(v); }
            at = c.base.map(|b| self.classes[b].clone());
        }
        None
    }

    fn vector_get(&mut self, a: &RefCell<Vec<Value>>, i: usize) -> Res {
        if let Some(v) = a.borrow().get(i) { return Ok(v.clone()); }
        let n = a.borrow().len();
        self.throw("RangeError", 1125, format!("{i} of a vector of {n}"))
    }

    pub(crate) fn get_key(&mut self, of: &Value, n: &Name, key: Option<Value>) -> Res {
        let Some(k) = key else { return self.get(of, n, n.sym.unwrap()) };
        if of.none() { return self.nothing(of, None); }
        if let Value::Obj(o) = of {
            match &o.kind {
                Kind::Array(a) if k.number().is_some() => if let Some(i) = place(&k) { return Ok(a.borrow().get(i).cloned().flatten().unwrap_or(Value::Undefined)); },
                Kind::Vector(a, _) if k.number().is_some() => return match place(&k) { Some(i) => self.vector_get(a, i), None => self.throw("RangeError", 1125, format!("{k:?} of a vector")) },
                Kind::Dict => if let Value::Obj(x) = &k { return Ok(o.props.borrow().get(Key::Obj(Rc::as_ptr(x) as usize)).cloned().unwrap_or(Value::Undefined)); },
                _ => {}
            }
        }
        let sym = self.key_sym(&k)?;
        self.get(of, n, sym)
    }

    pub(crate) fn set(&mut self, of: &Value, n: &Name, sym: Sym, v: Value, starts: bool) -> Res<()> {
        if of.none() { return self.nothing(of, Some(sym)); }
        let Value::Obj(o) = of else { let t = self.text_of(sym); return self.throw("ReferenceError", 1056, format!("{t} of {of:?}")) };
        match self.bind(&o.traits, n, sym)? {
            Some(Bind::Slot(k)) => return self.slot_set(o, k, v),
            Some(Bind::Const(k)) => return if starts { self.slot_set(o, k, v) } else { let t = self.text_of(sym); self.throw("ReferenceError", 1074, format!("{t} is a constant")) },
            Some(Bind::Method(_)) => { let t = self.text_of(sym); return self.throw("ReferenceError", 1037, format!("{t} is a method")); }
            Some(Bind::Access(_, NONE)) => { let t = self.text_of(sym); return self.throw("ReferenceError", 1074, format!("{t} is only read")); }
            Some(Bind::Access(_, s)) => { let m = self.methods[o.traits.methods[s as usize] as usize].clone(); let s = self.scope_of(o, m.id()); self.invoke(&m, of.clone(), &[v], s)?; return Ok(()); }
            None => {}
        }
        let text = self.text_of(sym);
        if n.open {
            if let Some(i) = text_place(&text) { if matches!(o.kind, Kind::Array(_) | Kind::Vector(..)) { return self.item_set(o, i, v); } }
            if &*text == "length" && matches!(o.kind, Kind::Array(_) | Kind::Vector(..)) { return self.resize(o, &v); }
            if o.traits.dynamic { o.props.borrow_mut().set(Key::Name(sym), Value::Str(text), v); return Ok(()); }
        }
        self.throw("ReferenceError", 1056, format!("{text} of {of:?}{}", if n.open { "" } else { ", which is not public" }))
    }

    fn slot_set(&mut self, o: &Rc<Obj>, k: u32, v: Value) -> Res<()> {
        let t = o.traits.slots[k as usize - 1].0;
        let v = if t == 0 { v } else { let t = self.type_of(t).map_err(Stop::Fail)?; self.coerce(v, t)? };
        o.slots.borrow_mut()[k as usize - 1] = v;
        Ok(())
    }

    fn item_set(&mut self, o: &Rc<Obj>, i: usize, v: Value) -> Res<()> {
        match &o.kind {
            Kind::Array(a) => {
                let mut a = a.borrow_mut();
                if i > a.len() + 10_000_000 { return unknown(format!("an array of {i}")); }
                if i >= a.len() { a.resize(i + 1, None); }
                a[i] = Some(v);
            }
            Kind::Vector(a, fixed) => {
                let v = self.coerce(v, o.class.as_ref().unwrap().of.unwrap())?;
                let n = a.borrow().len();
                if i > n || (i == n && fixed.get()) { return self.throw("RangeError", 1125, format!("{i} of a vector of {n}")); }
                if i == n { a.borrow_mut().push(v); } else { a.borrow_mut()[i] = v; }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn resize(&mut self, o: &Rc<Obj>, v: &Value) -> Res<()> {
        let n = self.to_int(v)? as u32 as usize;
        match &o.kind {
            Kind::Array(a) => a.borrow_mut().resize(n, None),
            Kind::Vector(a, fixed) => {
                if fixed.get() { return self.throw("RangeError", 1126, "a fixed vector".into()); }
                let start = self.coerce(Value::Undefined, o.class.as_ref().unwrap().of.unwrap())?;
                a.borrow_mut().resize(n, start);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn set_key(&mut self, of: &Value, n: &Name, key: Option<Value>, v: Value, starts: bool) -> Res<()> {
        let Some(k) = key else { return self.set(of, n, n.sym.unwrap(), v, starts) };
        if of.none() { return self.nothing(of, None); }
        if let Value::Obj(o) = of {
            if matches!(o.kind, Kind::Array(_) | Kind::Vector(..)) && k.number().is_some() {
                if let Some(i) = place(&k) { return self.item_set(o, i, v); }
                if let Kind::Vector(..) = o.kind { return self.throw("RangeError", 1125, format!("{k:?} of a vector")); }
            }
            if let (Kind::Dict, Value::Obj(x)) = (&o.kind, &k) { o.props.borrow_mut().set(Key::Obj(Rc::as_ptr(x) as usize), k.clone(), v); return Ok(()); }
        }
        let sym = self.key_sym(&k)?;
        self.set(of, n, sym, v, starts)
    }

    fn delete(&mut self, of: &Value, n: &Name, key: Option<Value>) -> Res<bool> {
        if of.none() { return self.nothing(of, n.sym); }
        let Value::Obj(o) = of else { return Ok(false) };
        if let (Kind::Dict, Some(Value::Obj(x))) = (&o.kind, &key) { return Ok(o.props.borrow_mut().remove(Key::Obj(Rc::as_ptr(x) as usize))); }
        let sym = match &key { Some(k) => self.key_sym(k)?, None => n.sym.unwrap() };
        if self.bind(&o.traits, n, sym)?.is_some() { return Ok(false); }
        if let (Kind::Array(a), Some(i)) = (&o.kind, text_place(&self.text_of(sym))) { return Ok(a.borrow_mut().get_mut(i).is_some_and(|x| x.take().is_some())); }
        if !o.traits.dynamic { let t = self.text_of(sym); return self.throw("ReferenceError", 1120, format!("{t} of {of:?}")); }
        o.props.borrow_mut().remove(Key::Name(sym));
        Ok(true)
    }

    /// `key in of`
    pub(crate) fn within(&mut self, of: &Value, key: &Value) -> Res<bool> {
        if of.none() { return self.nothing(of, None); }
        if self.own_has(of, key)? { return Ok(true); }
        let sym = self.key_sym(key)?;
        Ok(self.native_get(of, sym)?.is_some() || self.inherited(of, sym).is_some() || self.has_native(of, sym)?)
    }
    pub(crate) fn own_has(&mut self, of: &Value, key: &Value) -> Res<bool> {
        let Value::Obj(o) = of else { return Ok(false) };
        if let (Kind::Dict, Value::Obj(x)) = (&o.kind, key) { return Ok(o.props.borrow().get(Key::Obj(Rc::as_ptr(x) as usize)).is_some()); }
        if let Some(i) = place(key) {
            match &o.kind { Kind::Array(a) => return Ok(matches!(a.borrow().get(i), Some(Some(_)))), Kind::Vector(a, _) => return Ok(i < a.borrow().len()), _ => {} }
        }
        let t = self.to_text(key)?;
        let n = self.public(&t);
        Ok(self.bind(&o.traits, &n, n.sym.unwrap())?.is_some() || o.props.borrow().get(Key::Name(n.sym.unwrap())).is_some())
    }

    /// the entry after place `i` (from 1, 0 before the first), 0 when there are no more
    fn next(&self, of: &Value, i: usize) -> usize {
        let Value::Obj(o) = of else { return 0 };
        let list = match &o.kind { Kind::Array(a) => a.borrow().len(), Kind::Vector(a, _) => a.borrow().len(), _ => 0 };
        let mut at = i;
        while at < list {
            at += 1;
            if let Kind::Array(a) = &o.kind { if a.borrow()[at - 1].is_none() { continue; } }
            return at;
        }
        let props = o.props.borrow();
        while at < list + props.list.len() { at += 1; if props.list[at - 1 - list].is_some() { return at; } }
        0
    }
    /// the name or the value of the entry at a place
    fn entry(&self, of: &Value, i: usize, name: bool) -> Value {
        let Value::Obj(o) = of else { return Value::Undefined };
        if i == 0 { return Value::Undefined; }
        let list = match &o.kind {
            Kind::Array(a) => { if let Some(v) = a.borrow().get(i - 1) { return if name { Value::Int(i as i32 - 1) } else { v.clone().unwrap_or(Value::Undefined) }; } a.borrow().len() }
            Kind::Vector(a, _) => { if let Some(v) = a.borrow().get(i - 1) { return if name { Value::Int(i as i32 - 1) } else { v.clone() }; } a.borrow().len() }
            _ => 0,
        };
        match o.props.borrow().list.get(i - 1 - list) {
            Some(Some((k, v))) => if !name { v.clone() } else if let (Value::Str(s), true) = (k, true) { text_place(s).map_or(k.clone(), |n| Value::Int(n as i32)) } else { k.clone() },
            _ => Value::Undefined,
        }
    }

    // ── calls ─────────────────────────────────────────────────────────────

    /// the scopes a method of an object's class was made in
    fn scope_of(&self, o: &Rc<Obj>, method: u32) -> Scope {
        let Some(home) = self.methods[method as usize].home.get() else { return Rc::new(vec![]) };
        let made = self.classes[home].made.borrow();
        let Some(m) = made.as_ref() else { return Rc::new(vec![]) };
        // (an instance's sees its class as well)
        if matches!(o.kind, Kind::Class(_)) { m.scope.clone() } else { m.inner.clone() }
    }

    fn closure(&mut self, method: u32, scope: Scope, on: Option<Value>) -> Value { Value::Obj(self.object_of(FUNCTION, Kind::Func { method, scope, on })) }

    fn call_prop(&mut self, on: &Value, n: &Name, sym: Sym, args: Vec<Value>) -> Res {
        if on.none() { return self.nothing(on, Some(sym)); }
        if let Value::Obj(o) = on {
            if let Some(Bind::Method(d)) = self.bind(&o.traits, n, sym)? {
                let m = self.methods[o.traits.methods[d as usize] as usize].clone();
                let s = self.scope_of(o, m.id());
                return self.invoke(&m, on.clone(), &args, s);
            }
        }
        // (its own natives without a function made for each call)
        let own = matches!(on, Value::Obj(o) if self.bind(&o.traits, n, sym)?.is_some() || o.props.borrow().get(Key::Name(sym)).is_some());
        if n.open && !own && self.inherited(on, sym).is_none() && self.has_native(on, sym)? { return self.native_call(on, sym, args); }
        let f = self.get(on, n, sym)?;
        if self.type_text(&f) != "function" && !matches!(&f, Value::Obj(o) if matches!(o.kind, Kind::Class(_))) { let t = self.text_of(sym); return self.throw("TypeError", 1006, format!("{t} of {on:?} is {f:?}")); }
        self.call_value(&f, on.clone(), args)
    }

    pub(crate) fn call_value(&mut self, f: &Value, this: Value, mut args: Vec<Value>) -> Res {
        if let Value::Obj(o) = f {
            match &o.kind {
                Kind::Func { method, scope, on } => {
                    let m = self.methods[*method as usize].clone();
                    // (a function that states no types takes what it is given)
                    if m.home.get().is_none() && m.flags & (REST | ARGUMENTS) == 0 && m.options.is_empty() && m.ret == 0 && m.params.iter().all(|p| *p == 0) { args.resize(m.params.len(), Value::Undefined); }
                    let this = match on { Some(on) => on.clone(), None if this.none() => scope.first().cloned().unwrap_or(Value::Null), None => this };
                    return self.invoke(&m, this, &args, scope.clone());
                }
                Kind::Native(name) => return self.native_function(name, args),
                Kind::Bound(on, sym) => { let on = on.clone(); return self.native_call(&on, *sym, args); }
                Kind::Class(id) => return self.convert(*id, args),
                _ => {}
            }
        }
        self.throw("TypeError", 1006, format!("{f:?} called"))
    }

    /// `Class(value)`
    fn convert(&mut self, id: usize, args: Vec<Value>) -> Res {
        let v = args.first().cloned();
        Ok(match id {
            STRING => match v { Some(v) => Value::Str(self.to_text(&v)?), None => "".into() },
            NUMBER => match v { Some(v) => Value::Num(self.to_number(&v)?), None => Value::Num(0.0) },
            INT => match v { Some(v) => Value::Int(self.to_int(&v)?), None => Value::Int(0) },
            UINT => match v { Some(v) => Value::Uint(self.to_int(&v)? as u32), None => Value::Uint(0) },
            BOOLEAN => Value::Bool(v.is_some_and(|v| v.truth())),
            ARRAY => { let c = Value::Obj(self.classes[ARRAY].object().unwrap()); self.construct(&c, &args)? }
            OBJECT => match v { Some(v) if !v.none() => v, _ => Value::Obj(self.object_of(OBJECT, Kind::Plain)) },
            _ => {
                if args.len() != 1 { return self.throw("ArgumentError", 1112, format!("{} values for a class called", args.len())); }
                let v = v.unwrap();
                // (a vector of another type, or a list, is copied into one)
                if self.classes[id].of.is_some() && !v.none() && !self.is(&v, id) {
                    let items = match &v { Value::Obj(o) => match &o.kind { Kind::Array(a) => Some(a.borrow().iter().map(|x| x.clone().unwrap_or(Value::Undefined)).collect::<Vec<_>>()), Kind::Vector(a, _) => Some(a.borrow().clone()), _ => None }, _ => None };
                    if let Some(items) = items { return self.vector(id, items); }
                }
                self.coerce(v, Type::Class(id))?
            }
        })
    }

    /// a vector of the class with the items in it
    pub(crate) fn vector(&mut self, id: usize, items: Vec<Value>) -> Res {
        let t = self.classes[id].of.unwrap();
        let items = items.into_iter().map(|v| self.coerce(v, t)).collect::<Res<Vec<_>>>()?;
        Ok(Value::Obj(self.object_of(id, Kind::Vector(RefCell::new(items), Cell::new(false)))))
    }

    pub(crate) fn construct(&mut self, class: &Value, args: &[Value]) -> Res {
        let Value::Obj(o) = class else { return self.throw("TypeError", 1007, format!("{class:?} made")) };
        let Kind::Class(id) = o.kind else { return if let Kind::Func { .. } = o.kind { unknown("`new` of a function") } else { self.throw("TypeError", 1007, format!("{class:?} made")) } };
        let c = self.classes[id].clone();
        match id {
            OBJECT | STRING | NUMBER | INT | UINT | BOOLEAN => return self.convert(id, args.to_vec()),
            CLASS | FUNCTION | MATH | JSON | VECTOR => return self.throw("TypeError", 1076, format!("{} made", c.name)),
            _ => {}
        }
        if c.is_face { return self.throw("VerifyError", 1001, format!("{} made, an interface", c.name)); }
        if let Some(t) = c.of {
            let n = match args.first() { Some(v) => self.to_int(v)? as u32 as usize, None => 0 };
            let start = self.coerce(Value::Undefined, t)?;
            return Ok(Value::Obj(self.object_of(id, Kind::Vector(RefCell::new(vec![start; n]), Cell::new(args.get(1).is_some_and(|v| v.truth()))))));
        }
        let kind = match c.root { ARRAY => Kind::Array(RefCell::default()), DICTIONARY => Kind::Dict, OBJECT => Kind::Plain, r => return unknown(format!("a class built on {}", self.classes[r].name)) };
        let v = Value::Obj(self.object_of(id, kind));
        self.start(id, &v, args)?;
        Ok(v)
    }

    /// a class's constructor on an object
    fn start(&mut self, id: usize, on: &Value, args: &[Value]) -> Res<()> {
        let c = self.classes[id].clone();
        if let Some(m) = c.iinit {
            let m = self.methods[m as usize].clone();
            let Some(s) = c.made.borrow().as_ref().map(|m| m.inner.clone()) else { return Err(Stop::Fail(format!("{} is used before its script has made it", c.name))) };
            self.invoke(&m, on.clone(), args, s)?;
            return Ok(());
        }
        let Value::Obj(o) = on else { unreachable!() };
        match (&o.kind, args) {
            (Kind::Array(a), [n]) if n.number().is_some() => { let n = self.to_int(n)? as usize; a.borrow_mut().resize(n, None); }
            (Kind::Array(a), all) => a.borrow_mut().extend(all.iter().cloned().map(Some)),
            (Kind::Dict, _) => {}
            (_, []) => {}
            (_, all) => return self.throw("ArgumentError", 1063, format!("{} given {}", c.name, all.len())),
        }
        Ok(())
    }

    /// a class's object made: its variables, nothing of its own run yet
    pub(crate) fn finish(&mut self, id: usize, scope: Scope) -> Rc<Obj> {
        let c = self.classes[id].clone();
        let object = Rc::new(Obj::new(c.stat.clone(), Some(self.classes[CLASS.min(id)].clone()), Kind::Class(id)));
        let proto = Rc::new(Obj::new(self.classes[OBJECT].inst.clone(), Some(self.classes[OBJECT].clone()), Kind::Plain));
        let inner = Rc::new(scope.iter().cloned().chain([Value::Obj(object.clone())]).collect());
        *c.made.borrow_mut() = Some(Made { scope, inner, object: object.clone(), proto });
        object
    }

    pub(crate) fn invoke(&mut self, m: &Rc<Method>, this: Value, args: &[Value], scope: Scope) -> Res {
        let (most, least) = (m.params.len(), m.params.len() - m.options.len());
        if args.len() < least || (args.len() > most && m.flags & (REST | ARGUMENTS | IGNORES_REST) == 0) {
            let about = format!("{} takes {}, given {}", m.name.borrow(), if least == most { most.to_string() } else { format!("{least} to {most}") }, args.len());
            return self.throw("ArgumentError", 1063, about);
        }
        let Some(body) = m.body.borrow().clone() else { return unknown(format!("{}, which has no code", m.name.borrow())) };
        let mut locals = Vec::with_capacity(body.locals);
        locals.push(this);
        for (i, p) in m.params.iter().enumerate() {
            let v = match args.get(i) { Some(v) => { let v = v.clone(); if *p == 0 { v } else { let t = self.type_of(*p).map_err(Stop::Fail)?; self.coerce(v, t)? } } None => m.options[i - least].clone() };
            locals.push(v);
        }
        if m.flags & REST != 0 { let rest = self.array(args.get(most..).unwrap_or(&[]).to_vec()); locals.push(rest); }
        else if m.flags & ARGUMENTS != 0 { let all = self.array(args.to_vec()); locals.push(all); }
        locals.resize(body.locals, Value::Undefined);
        self.deep += 1;
        if self.deep > DEEPEST { self.deep -= 1; return self.throw("StackOverflowError", 1023, m.name.borrow().clone()); }
        let mut f = Frame { stack: Vec::with_capacity(body.stack), locals, scopes: vec![], outer: scope, method: m.clone() };
        let got = self.steps(&mut f, &body);
        self.deep -= 1;
        let got = got?;
        if m.ret == 0 { Ok(got) } else { let t = self.type_of(m.ret).map_err(Stop::Fail)?; self.coerce(got, t) }
    }

    // ── instructions ──────────────────────────────────────────────────────

    fn steps(&mut self, f: &mut Frame, body: &Body) -> Res {
        let mut at = 0;
        loop {
            match self.go(f, body, &mut at) {
                Ok(v) => return Ok(v),
                Err(Stop::Fail(e)) => return Err(Stop::Fail(if e.contains("\n  in ") || e.starts_with("  ") { e } else { format!("{e}\n  in {}", f.method.name.borrow()) })),
                Err(Stop::Throw(v)) => {
                    let mut caught = None;
                    for h in &body.handlers {
                        if at < h.from || at >= h.to { continue; }
                        let t = if h.kind == 0 { Type::Any } else { self.type_of(h.kind).map_err(Stop::Fail)? };
                        if self.is_type(&v, t) { caught = Some(h.target); break; }
                    }
                    let Some(t) = caught else { return Err(Stop::Throw(v)) };
                    f.stack.clear();
                    f.scopes.clear();
                    f.stack.push(v);
                    at = t;
                }
            }
        }
    }

    /// what a name on the stack stands for
    fn name(&mut self, f: &mut Frame, id: u32) -> Res<(Rc<Name>, Option<Value>)> {
        let n = self.names[id as usize].clone();
        if n.spaced || n.attr { return unknown(format!("the name {}, with a namespace or an attribute given as it runs,", n.text)); }
        if n.of.is_some() { return unknown("a member named by a vector's type"); }
        let key = n.late.then(|| f.pop());
        Ok((n, key))
    }

    /// what holds a name: the innermost scope that has it, or the script that defines it
    fn find(&mut self, f: &Frame, n: &Name, sym: Sym, strict: bool) -> Res {
        for s in f.scopes.iter().rev().chain(f.outer.iter().rev()) {
            let Value::Obj(o) = s else { continue };
            if self.bind(&o.traits, n, sym)?.is_some() { return Ok(s.clone()); }
            if n.open && matches!(o.kind, Kind::Global) && o.props.borrow().get(Key::Name(sym)).is_some() { return Ok(s.clone()); }
        }
        if let Some(g) = self.defining(n, sym)? { return Ok(Value::Obj(g)); }
        let t = self.text_of(sym);
        if NOT_HERE.contains(&&*t) { return unknown(&t); }
        if strict { return self.throw("ReferenceError", 1065, format!("nothing is called {t}")); }
        Ok(f.global())
    }

    fn above(&self, f: &Frame) -> Res<Rc<Class>> {
        let home = f.method.home.get().and_then(|h| self.classes[h].base);
        home.map(|b| self.classes[b].clone()).ok_or_else(|| Stop::Fail(format!("super in {}, which is no class's", f.method.name.borrow())))
    }

    /// `super.name` as the class above has it
    fn above_member(&mut self, f: &Frame, n: &Name, sym: Sym) -> Res<(Rc<Class>, Option<Bind>)> {
        let c = self.above(f)?;
        let b = self.bind(&c.inst, n, sym)?;
        Ok((c, b))
    }

    fn call_super(&mut self, f: &mut Frame, i: verify::Ins) -> Res {
        let args = f.args(i.b);
        let (n, key) = self.name(f, i.a)?;
        let on = f.pop();
        if on.none() { return self.nothing(&on, n.sym); }
        let sym = match key { Some(k) => self.key_sym(&k)?, None => n.sym.unwrap() };
        let (c, b) = self.above_member(f, &n, sym)?;
        match b {
            Some(Bind::Method(d)) => { let m = self.methods[c.inst.methods[d as usize] as usize].clone(); let s = self.made_scope(&m); self.invoke(&m, on, &args, s) }
            None if n.open && self.has_native(&on, sym)? => self.native_call(&on, sym, args),
            Some(_) => { let v = self.get_super(f, &n, sym, &on)?; self.call_value(&v, on, args) }
            None => { let t = self.text_of(sym); self.throw("ReferenceError", 1070, format!("super.{t} of {}", c.name)) }
        }
    }
    fn made_scope(&self, m: &Method) -> Scope { m.home.get().and_then(|h| self.classes[h].made.borrow().as_ref().map(|m| m.inner.clone())).unwrap_or_default() }

    fn get_super(&mut self, f: &Frame, n: &Name, sym: Sym, on: &Value) -> Res {
        let (c, b) = self.above_member(f, n, sym)?;
        let Value::Obj(o) = on else { return self.nothing(on, Some(sym)) };
        match b {
            Some(Bind::Access(g, _)) if g != NONE => { let m = self.methods[c.inst.methods[g as usize] as usize].clone(); let s = self.made_scope(&m); self.invoke(&m, on.clone(), &[], s) }
            Some(Bind::Slot(k) | Bind::Const(k)) => Ok(o.slots.borrow()[k as usize - 1].clone()),
            Some(Bind::Method(d)) => { let id = c.inst.methods[d as usize]; let s = self.made_scope(&self.methods[id as usize].clone()); Ok(self.closure(id, s, Some(on.clone()))) }
            _ => { let t = self.text_of(sym); self.throw("ReferenceError", 1069, format!("super.{t} of {}", c.name)) }
        }
    }

    fn go(&mut self, f: &mut Frame, body: &Body, pc: &mut usize) -> Res {
        use op::*;
        macro_rules! num { ($op:expr) => {{ let b = f.pop(); let a = f.pop(); let (a, b) = match (a.number(), b.number()) { (Some(a), Some(b)) => (a, b), _ => { let a = self.to_number(&a)?; (a, self.to_number(&b)?) } }; #[allow(clippy::redundant_closure_call)] f.stack.push(Value::Num($op(a, b))); }} }
        macro_rules! bits { ($kind:ident, $op:expr) => {{ let b = f.pop(); let a = f.pop(); let a = self.to_int(&a)?; let b = self.to_int(&b)?; #[allow(clippy::redundant_closure_call)] f.stack.push(Value::$kind($op(a, b))); }} }
        macro_rules! branch { ($i:expr, $yes:expr) => { if $yes { *pc = $i.a as usize; continue; } } }
        let starts = f.method.starts.get();
        loop {
            let i = body.code[*pc];
            if self.left == 0 { return Err(Stop::Fail("it never ends: the test machine gave up on it".into())); }
            self.left -= 1;
            match i.op {
                NOP | LABEL | DEBUG | DEBUGLINE | DEBUGFILE | BKPT => {}
                GETLOCAL => { let v = f.locals[i.a as usize].clone(); f.stack.push(v); }
                SETLOCAL => { let v = f.pop(); f.locals[i.a as usize] = v; }
                KILL => f.locals[i.a as usize] = Value::Undefined,
                PUSHNULL => f.stack.push(Value::Null),
                PUSHUNDEFINED => f.stack.push(Value::Undefined),
                PUSHTRUE => f.stack.push(Value::Bool(true)),
                PUSHFALSE => f.stack.push(Value::Bool(false)),
                PUSHNAN => f.stack.push(Value::Num(f64::NAN)),
                PUSHBYTE | PUSHSHORT => f.stack.push(Value::Int(i.a as i32)),
                PUSHSTRING | PUSHINT | PUSHUINT | PUSHDOUBLE => f.stack.push(body.values[i.a as usize].clone()),
                POP => { f.pop(); }
                DUP => { let v = f.stack.last().unwrap().clone(); f.stack.push(v); }
                SWAP => { let n = f.stack.len(); f.stack.swap(n - 1, n - 2); }
                PUSHSCOPE => { let v = f.pop(); if v.none() { return self.throw("TypeError", if let Value::Null = v { 1009 } else { 1010 }, "a scope".into()); } f.scopes.push(v); }
                POPSCOPE => { f.scopes.pop(); }
                GETSCOPEOBJECT => { let v = f.scopes[i.a as usize].clone(); f.stack.push(v); }
                GETOUTERSCOPE => { let v = f.outer.get(i.a as usize).cloned().ok_or_else(|| Stop::Fail(format!("outer scope {} of {}", i.a, f.outer.len())))?; f.stack.push(v); }
                GETGLOBALSCOPE => { let v = f.global(); f.stack.push(v); }
                NEWACTIVATION => f.stack.push(Value::Obj(Rc::new(Obj::new(body.act.clone().unwrap(), None, Kind::Plain)))),
                NEWCATCH => f.stack.push(Value::Obj(Rc::new(Obj::new(body.handlers[i.a as usize].traits.clone(), None, Kind::Plain)))),
                FINDPROPSTRICT | FINDPROPERTY => { let (n, key) = self.name(f, i.a)?; let sym = match key { Some(k) => self.key_sym(&k)?, None => n.sym.unwrap() }; let v = self.find(f, &n, sym, i.op == FINDPROPSTRICT)?; f.stack.push(v); }
                GETLEX => { let n = self.names[i.a as usize].clone(); if n.of.is_some() { return unknown("a vector's type looked up by one name"); } let sym = n.sym.unwrap(); let on = self.find(f, &n, sym, true)?; let v = self.get(&on, &n, sym)?; f.stack.push(v); }
                GETPROPERTY => { let (n, key) = self.name(f, i.a)?; let on = f.pop(); let v = self.get_key(&on, &n, key)?; f.stack.push(v); }
                SETPROPERTY | INITPROPERTY => { let v = f.pop(); let (n, key) = self.name(f, i.a)?; let on = f.pop(); self.set_key(&on, &n, key, v, starts && i.op == INITPROPERTY)?; }
                DELETEPROPERTY => { let (n, key) = self.name(f, i.a)?; let on = f.pop(); let v = self.delete(&on, &n, key)?; f.stack.push(Value::Bool(v)); }
                GETSLOT => { let on = f.pop(); let v = self.slot_of(&on, i.a)?.1; f.stack.push(v); }
                SETSLOT => { let v = f.pop(); let on = f.pop(); let o = self.slot_of(&on, i.a)?.0; self.slot_set(&o, i.a, v)?; }
                GETGLOBALSLOT => { let on = f.global(); let v = self.slot_of(&on, i.a)?.1; f.stack.push(v); }
                SETGLOBALSLOT => { let v = f.pop(); let on = f.global(); let o = self.slot_of(&on, i.a)?.0; self.slot_set(&o, i.a, v)?; }
                CALL => { let args = f.args(i.a); let this = f.pop(); let func = f.pop(); let v = self.call_value(&func, this, args)?; f.stack.push(v); }
                CONSTRUCT => { let args = f.args(i.a); let c = f.pop(); let v = self.construct(&c, &args)?; f.stack.push(v); }
                CONSTRUCTPROP => { let args = f.args(i.b); let (n, key) = self.name(f, i.a)?; let on = f.pop(); let c = self.get_key(&on, &n, key)?; let v = self.construct(&c, &args)?; f.stack.push(v); }
                CALLPROPERTY | CALLPROPVOID | CALLPROPLEX => {
                    let args = f.args(i.b);
                    let (n, key) = self.name(f, i.a)?;
                    let on = f.pop();
                    let v = match key {
                        // (what is in a list or under an object is called as itself)
                        Some(k) if k.number().is_some() || matches!(k, Value::Obj(_)) => { let func = self.get_key(&on, &n, Some(k))?; self.call_value(&func, on, args)? }
                        Some(k) => { let sym = self.key_sym(&k)?; self.call_prop(&on, &n, sym, args)? }
                        None => self.call_prop(&on, &n, n.sym.unwrap(), args)?,
                    };
                    if i.op != CALLPROPVOID { f.stack.push(v); }
                }
                CALLSUPER | CALLSUPERVOID => { let v = self.call_super(f, i)?; if i.op == CALLSUPER { f.stack.push(v); } }
                GETSUPER => { let (n, key) = self.name(f, i.a)?; let on = f.pop(); let sym = match key { Some(k) => self.key_sym(&k)?, None => n.sym.unwrap() }; let v = self.get_super(f, &n, sym, &on)?; f.stack.push(v); }
                SETSUPER => {
                    let v = f.pop();
                    let (n, key) = self.name(f, i.a)?;
                    let on = f.pop();
                    let sym = match key { Some(k) => self.key_sym(&k)?, None => n.sym.unwrap() };
                    let (c, b) = self.above_member(f, &n, sym)?;
                    match b {
                        Some(Bind::Access(_, s)) if s != NONE => { let m = self.methods[c.inst.methods[s as usize] as usize].clone(); let s = self.made_scope(&m); self.invoke(&m, on, &[v], s)?; }
                        _ => self.set(&on, &n, sym, v, starts)?,
                    }
                }
                CONSTRUCTSUPER => { let args = f.args(i.a); let on = f.pop(); let c = self.above(f)?; self.start(c.id, &on, &args)?; }
                NEWOBJECT => {
                    let all = f.args(i.a * 2);
                    let o = self.object_of(OBJECT, Kind::Plain);
                    // (from the last pair to the first: of a name written twice, the first one's value stays)
                    for p in all.chunks(2).rev() { let k = self.key_sym(&p[0])?; let name = Value::Str(self.text_of(k)); o.props.borrow_mut().set(Key::Name(k), name, p[1].clone()); }
                    f.stack.push(Value::Obj(o));
                }
                NEWARRAY => { let all = f.args(i.a); let v = self.array(all); f.stack.push(v); }
                NEWFUNCTION => { let s = f.captured(); let v = self.closure(i.a, s, None); f.stack.push(v); }
                NEWCLASS => {
                    let base = f.pop();
                    let c = self.classes[i.a as usize].clone();
                    let up = c.base.and_then(|b| self.classes[b].object());
                    match (&base, &up) { (Value::Obj(b), Some(u)) if Rc::ptr_eq(b, u) => {} (Value::Null, None) if c.base.is_none() => {} _ => return self.throw("VerifyError", 1014, format!("{} is made on {base:?}, not the class it is built on", c.name)) }
                    if c.made.borrow().is_some() { return Err(Stop::Fail(format!("{} is made twice", c.name))); }
                    let s = f.captured();
                    let o = self.finish(c.id, s.clone());
                    let m = self.methods[c.cinit.unwrap() as usize].clone();
                    self.invoke(&m, Value::Obj(o.clone()), &[], s)?;
                    f.stack.push(Value::Obj(o));
                }
                APPLYTYPE => {
                    let args = f.args(i.a);
                    let base = f.pop();
                    let is_vector = matches!(&base, Value::Obj(o) if matches!(o.kind, Kind::Class(VECTOR)));
                    if !is_vector || args.len() != 1 { return self.throw("TypeError", 1127, format!("{base:?} given a type")); }
                    let t = match &args[0] { v if v.none() => Type::Any, Value::Obj(o) => match o.kind { Kind::Class(OBJECT) => Type::Object, Kind::Class(INT) => Type::Int, Kind::Class(UINT) => Type::Uint, Kind::Class(NUMBER) => Type::Number, Kind::Class(BOOLEAN) => Type::Boolean, Kind::Class(STRING) => Type::String, Kind::Class(c) => Type::Class(c), _ => return self.throw("TypeError", 1127, "a type that is none".into()) }, _ => return self.throw("TypeError", 1127, "a type that is none".into()) };
                    let id = self.vector_of(t);
                    f.stack.push(Value::Obj(self.classes[id].object().unwrap()));
                }
                RETURNVALUE => return Ok(f.pop()),
                RETURNVOID => return Ok(Value::Undefined),
                THROW => { let v = f.pop(); self.told.clear(); return Err(Stop::Throw(v)); }
                JUMP => { *pc = i.a as usize; continue; }
                IFTRUE => { let v = f.pop(); branch!(i, v.truth()); }
                IFFALSE => { let v = f.pop(); branch!(i, !v.truth()); }
                IFEQ | IFNE | EQUALS => { let b = f.pop(); let a = f.pop(); let e = self.equal(&a, &b)?; if i.op == EQUALS { f.stack.push(Value::Bool(e)); } else { branch!(i, e == (i.op == IFEQ)); } }
                IFSTRICTEQ | IFSTRICTNE | STRICTEQUALS => { let b = f.pop(); let a = f.pop(); let e = self.strict(&a, &b); if i.op == STRICTEQUALS { f.stack.push(Value::Bool(e)); } else { branch!(i, e == (i.op == IFSTRICTEQ)); } }
                IFLT | IFNLT | LESSTHAN | IFGT | IFNGT | GREATERTHAN | IFLE | IFNLE | LESSEQUALS | IFGE | IFNGE | GREATEREQUALS => {
                    let b = f.pop();
                    let a = f.pop();
                    // (`a <= b` is not `b < a`, unless neither holds)
                    let yes = match i.op {
                        IFLT | IFNLT | LESSTHAN => self.less(&a, &b)? == Some(true),
                        IFGT | IFNGT | GREATERTHAN => self.less(&b, &a)? == Some(true),
                        IFLE | IFNLE | LESSEQUALS => self.less(&b, &a)? == Some(false),
                        _ => self.less(&a, &b)? == Some(false),
                    };
                    match i.op { LESSTHAN | LESSEQUALS | GREATERTHAN | GREATEREQUALS => f.stack.push(Value::Bool(yes)), IFLT | IFGT | IFLE | IFGE => branch!(i, yes), _ => branch!(i, !yes) }
                }
                LOOKUPSWITCH => { let v = f.pop(); let v = self.to_int(&v)?; let s = &body.switches[i.a as usize]; *pc = usize::try_from(v).ok().and_then(|v| s.get(v + 1)).copied().unwrap_or(s[0]); continue; }
                HASNEXT => { let at = f.pop(); let on = f.pop(); let at = self.to_int(&at)?; let v = self.next(&on, at as usize); f.stack.push(Value::Int(v as i32)); }
                HASNEXT2 => {
                    let Value::Int(at) = f.locals[i.b as usize] else { return Err(Stop::Fail("a place that is no int".into())) };
                    let v = self.next(&f.locals[i.a as usize], at as usize);
                    f.locals[i.b as usize] = Value::Int(v as i32);
                    if v == 0 { f.locals[i.a as usize] = Value::Null; }
                    f.stack.push(Value::Bool(v != 0));
                }
                NEXTNAME | NEXTVALUE => { let at = f.pop(); let on = f.pop(); let at = self.to_int(&at)?; let v = self.entry(&on, at as usize, i.op == NEXTNAME); f.stack.push(v); }
                CONVERT_S => { let v = f.pop(); let v = self.to_text(&v)?; f.stack.push(Value::Str(v)); }
                COERCE_S => { let v = f.pop(); let v = self.coerce(v, Type::String)?; f.stack.push(v); }
                CONVERT_I | COERCE_I => { let v = f.pop(); let v = self.to_int(&v)?; f.stack.push(Value::Int(v)); }
                CONVERT_U | COERCE_U => { let v = f.pop(); let v = self.to_int(&v)?; f.stack.push(Value::Uint(v as u32)); }
                CONVERT_D | COERCE_D => { let v = f.pop(); let v = self.to_number(&v)?; f.stack.push(Value::Num(v)); }
                CONVERT_B | COERCE_B => { let v = f.pop(); f.stack.push(Value::Bool(v.truth())); }
                CONVERT_O => { let v = f.stack.last().unwrap().clone(); if v.none() { return self.nothing(&v, None); } }
                COERCE_A => {}
                COERCE_O => { let v = f.pop(); let v = self.coerce(v, Type::Object)?; f.stack.push(v); }
                COERCE => { let v = f.pop(); let t = self.type_of(i.a).map_err(Stop::Fail)?; let v = self.coerce(v, t)?; f.stack.push(v); }
                ASTYPE | ISTYPE => { let v = f.pop(); let t = self.type_of(i.a).map_err(Stop::Fail)?; let is = self.is_type(&v, t); f.stack.push(if i.op == ISTYPE { Value::Bool(is) } else if is { v } else { Value::Null }); }
                ASTYPELATE | ISTYPELATE | INSTANCEOF => {
                    let c = f.pop();
                    let v = f.pop();
                    let Value::Obj(o) = &c else { return self.nothing(&c, None) };
                    let Kind::Class(id) = o.kind else { return self.throw("TypeError", 1041, format!("{c:?} is no type")) };
                    let is = self.is(&v, id);
                    f.stack.push(if i.op == ASTYPELATE { if is { v } else { Value::Null } } else { Value::Bool(is) });
                }
                IN => { let on = f.pop(); let k = f.pop(); let v = self.within(&on, &k)?; f.stack.push(Value::Bool(v)); }
                TYPEOF => { let v = f.pop(); let t = self.type_text(&v); let t = self.string(t); f.stack.push(t); }
                NOT => { let v = f.pop(); f.stack.push(Value::Bool(!v.truth())); }
                NEGATE => { let v = f.pop(); let v = self.to_number(&v)?; f.stack.push(Value::Num(-v)); }
                INCREMENT | DECREMENT => { let v = f.pop(); let v = self.to_number(&v)?; f.stack.push(Value::Num(if i.op == INCREMENT { v + 1.0 } else { v - 1.0 })); }
                INCLOCAL | DECLOCAL => { let v = f.locals[i.a as usize].clone(); let v = self.to_number(&v)?; f.locals[i.a as usize] = Value::Num(if i.op == INCLOCAL { v + 1.0 } else { v - 1.0 }); }
                INCREMENT_I | DECREMENT_I | NEGATE_I | BITNOT => { let v = f.pop(); let v = self.to_int(&v)?; f.stack.push(Value::Int(match i.op { INCREMENT_I => v.wrapping_add(1), DECREMENT_I => v.wrapping_sub(1), NEGATE_I => v.wrapping_neg(), _ => !v })); }
                INCLOCAL_I | DECLOCAL_I => { let v = f.locals[i.a as usize].clone(); let v = self.to_int(&v)?; f.locals[i.a as usize] = Value::Int(if i.op == INCLOCAL_I { v.wrapping_add(1) } else { v.wrapping_sub(1) }); }
                ADD => { let b = f.pop(); let a = f.pop(); let v = self.add(&a, &b)?; f.stack.push(v); }
                SUBTRACT => num!(|a: f64, b: f64| a - b),
                MULTIPLY => num!(|a: f64, b: f64| a * b),
                DIVIDE => num!(|a: f64, b: f64| a / b),
                MODULO => num!(|a: f64, b: f64| a % b),
                LSHIFT => bits!(Int, |a: i32, b: i32| a.wrapping_shl(b as u32)),
                RSHIFT => bits!(Int, |a: i32, b: i32| a.wrapping_shr(b as u32)),
                URSHIFT => bits!(Uint, |a: i32, b: i32| (a as u32).wrapping_shr(b as u32)),
                BITAND => bits!(Int, |a: i32, b: i32| a & b),
                BITOR => bits!(Int, |a: i32, b: i32| a | b),
                BITXOR => bits!(Int, |a: i32, b: i32| a ^ b),
                ADD_I => bits!(Int, |a: i32, b: i32| a.wrapping_add(b)),
                SUBTRACT_I => bits!(Int, |a: i32, b: i32| a.wrapping_sub(b)),
                MULTIPLY_I => bits!(Int, |a: i32, b: i32| a.wrapping_mul(b)),
                o => return unknown(format!("instruction {o:#04x} ({})", super::op::form(o).map_or("", |f| f.0))),
            }
            *pc += 1;
        }
    }

    fn slot_of(&mut self, on: &Value, k: u32) -> Res<(Rc<Obj>, Value)> {
        let Value::Obj(o) = on else { return self.nothing(on, None) };
        let v = o.slots.borrow().get(k as usize - 1).cloned();
        v.map(|v| (o.clone(), v)).ok_or_else(|| Stop::Fail(format!("slot {k} of {on:?}, which has {}", o.traits.slots.len())))
    }
}

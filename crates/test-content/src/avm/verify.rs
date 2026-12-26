//! a method's code read and checked before any of it runs, as the player checks it: whole
//! instructions, operands that name something, branches to where an instruction starts (back only to
//! a `label`), the stack, scopes and registers within what the body declares and the same however a
//! place is reached, no end to run off. what fails here never runs. it is the harder of the two: code
//! other compilers wrote can meet with a number held two ways, or jump somewhere odd where nothing
//! reaches, and still run on the player; what we write has no need to.

use super::HashMap;
use super::op::{form, op};
use super::{Method, Traits, Value, Vm};
use ssf2_converter::abc_codec::{Abc, MethodBody};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct Ins { pub op: u8, pub a: u32, pub b: u32 }

/// a handler, its places as instructions
pub struct Handler { pub from: usize, pub to: usize, pub target: usize, pub kind: u32, pub traits: Rc<Traits> }

pub struct Body {
    pub code: Vec<Ins>, pub values: Vec<Value>, pub switches: Vec<Vec<usize>>, pub handlers: Vec<Handler>,
    pub locals: usize, pub stack: usize, pub act: Option<Rc<Traits>>,
}

/// what the checker knows of a value: how the player would hold it. two ways to one place have to
/// hold each value the same way
#[derive(Clone, Copy, PartialEq, Debug)]
enum T {
    /// anything, held as anything
    Any,
    /// what a call or a member gave: the player may know more of it than this checker does
    Loose,
    Int, Uint, Num, Bool, Null, Text, Object, Activation, Catch(u32),
    /// a register given up
    Gone,
}

fn join(a: T, b: T) -> Option<T> {
    use T::*;
    let pointer = |t| matches!(t, Null | Text | Object | Activation | Catch(_));
    Some(match (a, b) {
        _ if a == b => a,
        (Gone, _) | (_, Gone) => Gone,
        (Loose, _) | (_, Loose) => Loose,
        (Null, x) | (x, Null) if pointer(x) => x,
        (x, y) if pointer(x) && pointer(y) => Object,
        (Null, Any) | (Any, Null) => Any,
        // (the player takes these two as one where code joins: the runs test's `uint` in a loop)
        (Int, Uint) | (Uint, Int) => Int,
        _ => return None,
    })
}

#[derive(Clone, PartialEq)]
struct State { stack: Vec<T>, scopes: Vec<T>, locals: Vec<T> }

impl State {
    /// what holds whichever way the place was reached. None when it already held
    fn meet(&self, other: &State) -> Result<Option<State>, String> {
        if self.stack.len() != other.stack.len() { return Err(format!("the stack is {} deep one way and {} another", self.stack.len(), other.stack.len())); }
        if self.scopes.len() != other.scopes.len() { return Err(format!("{} scopes are open one way and {} another", self.scopes.len(), other.scopes.len())); }
        let all = |a: &[T], b: &[T], what: &str| -> Result<Vec<T>, String> {
            a.iter().zip(b).enumerate().map(|(i, (x, y))| join(*x, *y).ok_or_else(|| format!("{what} {i} is {x:?} one way and {y:?} another"))).collect()
        };
        let s = State { stack: all(&self.stack, &other.stack, "stack value")?, scopes: all(&self.scopes, &other.scopes, "scope")?, locals: all(&self.locals, &other.locals, "register")? };
        Ok((s != *self).then_some(s))
    }
}

struct Read<'a> { code: &'a [u8], at: usize }

impl Read<'_> {
    fn u8(&mut self) -> Result<u8, String> { let b = *self.code.get(self.at).ok_or("the code ends inside an instruction")?; self.at += 1; Ok(b) }
    fn u30(&mut self) -> Result<u32, String> {
        let mut v = 0u32;
        for shift in [0, 7, 14, 21, 28] { let b = self.u8()?; v |= ((b & 0x7f) as u32) << shift; if b & 0x80 == 0 { break; } }
        Ok(v)
    }
    fn s24(&mut self) -> Result<i64, String> { let (a, b, c) = (self.u8()?, self.u8()?, self.u8()?); Ok(i32::from_le_bytes([0, a, b, c]) as i64 >> 8) }
}

/// where the block's names, methods and classes start among all the machine holds
#[derive(Clone, Copy)]
pub struct Base { pub names: u32, pub methods: u32, pub classes: usize }

pub fn body(vm: &mut Vm, abc: &Abc, base: Base, b: &MethodBody, m: &Method) -> Result<Body, String> {
    let mut r = Read { code: &b.code, at: 0 };
    let (mut code, mut starts, mut values, mut switches) = (vec![], vec![], vec![], vec![]);
    // (branches as byte places, turned into instructions once all are read)
    let mut place: HashMap<usize, usize> = HashMap::default();
    let mut jumps: Vec<(usize, i64)> = vec![];
    let mut tables: Vec<(usize, Vec<i64>)> = vec![];
    let bad = |at: usize, name: &str, e: String| format!("at byte {at} ({name}): {e}");
    while r.at < b.code.len() {
        let at = r.at;
        let c = r.u8()?;
        let Some((name, kinds)) = form(c) else { return Err(format!("at byte {at}: {c:#04x} is not an instruction this machine runs")) };
        let mut ins = Ins { op: c, a: 0, b: 0 };
        let mut given = vec![];
        place.insert(at, code.len());
        for k in kinds.chars() {
            let within = |v: u32, n: usize, what: &str| if v == 0 || v as usize > n { Err(bad(at, name, format!("{what} {v} of {n}"))) } else { Ok(v) };
            match k {
                'm' => given.push(base.names + within(r.u30()?, abc.multinames.len(), "name")?),
                'n' | 'g' | 'x' => given.push(r.u30()?),
                'l' => { let v = r.u30()?; if v >= b.local_count { return Err(bad(at, name, format!("register {v} of {}", b.local_count))); } given.push(v); }
                'o' => { let off = r.s24()?; jumps.push((code.len(), r.at as i64 + off)); }
                's' => { let v = within(r.u30()?, abc.strings.len(), "string")?; if c == op::PUSHSTRING { given.push(values.len() as u32); values.push(vm.string(&abc.strings[v as usize - 1])); } }
                'i' => { let v = within(r.u30()?, abc.ints.len(), "int")?; given.push(values.len() as u32); values.push(Value::Int(abc.ints[v as usize - 1])); }
                'u' => { let v = within(r.u30()?, abc.uints.len(), "uint")?; given.push(values.len() as u32); values.push(Value::Uint(abc.uints[v as usize - 1])); }
                'd' => { let v = within(r.u30()?, abc.doubles.len(), "double")?; given.push(values.len() as u32); values.push(Value::Num(abc.doubles[v as usize - 1])); }
                'f' => { let v = r.u30()?; if v as usize >= abc.methods.len() { return Err(bad(at, name, format!("method {v}"))); } given.push(base.methods + v); }
                'c' => { let v = r.u30()?; if v as usize >= abc.instances.len() { return Err(bad(at, name, format!("class {v}"))); } given.push(v + base.classes as u32); }
                'e' => { let v = r.u30()?; if v as usize >= b.exceptions.len() { return Err(bad(at, name, format!("handler {v}"))); } given.push(v); }
                'b' => given.push(r.u8()? as i8 as i32 as u32),
                'h' => given.push(r.u30()? as i16 as i32 as u32),
                'y' => given.push(r.u8()? as u32),
                'S' => {
                    let mut to = vec![at as i64 + r.s24()?];
                    for _ in 0..=r.u30()? { to.push(at as i64 + r.s24()?); }
                    given.push(tables.len() as u32);
                    tables.push((code.len(), to));
                }
                'D' => { r.u8()?; r.u30()?; r.u8()?; r.u30()?; }
                _ => unreachable!(),
            }
        }
        (ins.a, ins.b) = (given.first().copied().unwrap_or(0), given.get(1).copied().unwrap_or(0));
        if (op::GETLOCAL0..=op::GETLOCAL3).contains(&c) { ins = Ins { op: op::GETLOCAL, a: (c - op::GETLOCAL0) as u32, b: 0 }; }
        if (op::SETLOCAL0..=op::SETLOCAL3).contains(&c) { ins = Ins { op: op::SETLOCAL, a: (c - op::SETLOCAL0) as u32, b: 0 }; }
        if matches!(ins.op, op::GETLOCAL | op::SETLOCAL) && ins.a >= b.local_count { return Err(bad(at, name, format!("register {} of {}", ins.a, b.local_count))); }
        code.push(ins);
        starts.push(at);
    }
    let to = |from: usize, byte: i64| -> Result<usize, String> {
        let name = form(code[from].op).map_or("", |f| f.0);
        let t = usize::try_from(byte).ok().and_then(|b| place.get(&b).copied()).ok_or_else(|| bad(starts[from], name, format!("goes to byte {byte}, where no instruction starts")))?;
        if t <= from && code[t].op != op::LABEL { return Err(bad(starts[from], name, format!("goes back to byte {byte}, which is no label"))); }
        Ok(t)
    };
    let mut goes = vec![];
    for (i, byte) in &jumps { goes.push((*i, to(*i, *byte)?)); }
    for (i, all) in &tables { switches.push(all.iter().map(|x| to(*i, *x)).collect::<Result<Vec<_>, _>>()?); }
    for (i, t) in goes { code[i].a = t as u32; }
    let mut handlers = vec![];
    for (i, e) in b.exceptions.iter().enumerate() {
        let at = |byte: u32| place.get(&(byte as usize)).copied().or((byte as usize == b.code.len()).then_some(code.len())).ok_or_else(|| format!("handler {i} names byte {byte}, where no instruction starts"));
        let (from, to, target) = (at(e.from)?, at(e.to)?, at(e.target)?);
        if from > to || target < to || target >= code.len() { return Err(format!("handler {i} covers bytes {} to {} and is at {}", e.from, e.to, e.target)); }
        for n in [e.exc_type, e.var_name] { if n as usize > abc.multinames.len() { return Err(format!("handler {i} names {n}")); } }
        let var: Vec<_> = if e.var_name == 0 { vec![] } else {
            use ssf2_converter::abc_codec::{Trait, TraitKindData};
            vec![Trait { name: e.var_name, kind_byte: 0, data: TraitKindData::Slot { slot_id: 1, type_name: e.exc_type, vindex: 0, vkind: 0 }, metadata: vec![] }]
        };
        let traits = Rc::new(vm.traits(abc, base, &var, None, "catch", None)?);
        handlers.push(Handler { from, to, target, kind: if e.exc_type == 0 { 0 } else { base.names + e.exc_type }, traits });
    }
    let act = if m.flags & super::ACTIVATION != 0 { Some(Rc::new(vm.traits(abc, base, &b.traits, None, "activation", None)?)) } else { None };
    let out = Body { code, values, switches, handlers, locals: b.local_count as usize, stack: b.max_stack as usize, act };
    flow(vm, &out, b, m, &starts)?;
    Ok(out)
}

fn flow(vm: &Vm, body: &Body, b: &MethodBody, m: &Method, starts: &[usize]) -> Result<(), String> {
    let code = &body.code;
    let takes = m.params.len() + 1 + (m.flags & (super::REST | super::ARGUMENTS) != 0) as usize;
    if takes > body.locals { return Err(format!("{takes} registers hold what it is given, and it declares {}", body.locals)); }
    if b.max_scope_depth < b.init_scope_depth { return Err(format!("its scopes start at {} and end by {}", b.init_scope_depth, b.max_scope_depth)); }
    let most = (b.max_scope_depth - b.init_scope_depth) as usize;
    let held = |n: u32| match vm.type_named(n) { "int" => T::Int, "uint" => T::Uint, "Number" => T::Num, "Boolean" => T::Bool, "String" => T::Text, "Object" | "void" | "*" | "" => T::Any, _ => T::Object };
    let mut locals = vec![T::Any; body.locals];
    locals[0] = T::Object;
    for (i, p) in m.params.iter().enumerate() { locals[i + 1] = held(*p); }
    if takes > m.params.len() + 1 { locals[takes - 1] = T::Object; }
    // (a place another instruction goes to: what is known there, met from every way in)
    let mut known: HashMap<usize, State> = HashMap::default();
    let mut leads = vec![false; code.len()];
    for i in code { if form(i.op).is_some_and(|f| f.1 == "o") { leads[i.a as usize] = true; } }
    for t in body.switches.iter().flatten() { leads[*t] = true; }
    for h in &body.handlers { leads[h.target] = true; }
    known.insert(0, State { stack: vec![], scopes: vec![], locals });
    let mut todo = vec![0];
    if code.is_empty() { return Err("it has no code".into()); }
    while let Some(start) = todo.pop() {
        let mut s = known[&start].clone();
        let mut i = start;
        loop {
            let ins = code[i];
            let (name, kinds) = form(ins.op).unwrap();
            let at = starts[i];
            let bad = |e: String| format!("at byte {at} ({name}): {e}");
            for h in &body.handlers {
                if i < h.from || i >= h.to { continue; }
                let there = State { stack: vec![T::Any], scopes: vec![], locals: s.locals.clone() };
                reach(&mut known, &mut todo, h.target, there).map_err(|e| bad(format!("into its handler: {e}")))?;
            }
            step(vm, body, &mut s, ins).map_err(bad)?;
            if s.stack.len() > body.stack { return Err(bad(format!("the stack is {} deep, and it declares {}", s.stack.len(), body.stack))); }
            if s.scopes.len() > most { return Err(bad(format!("{} scopes are open, and it declares {most}", s.scopes.len()))); }
            if kinds == "o" { reach(&mut known, &mut todo, ins.a as usize, s.clone()).map_err(bad)?; }
            if ins.op == op::LOOKUPSWITCH { for t in &body.switches[ins.a as usize] { reach(&mut known, &mut todo, *t, s.clone()).map_err(bad)?; } }
            if matches!(ins.op, op::JUMP | op::LOOKUPSWITCH | op::THROW | op::RETURNVALUE | op::RETURNVOID) { break; }
            i += 1;
            if i >= code.len() { return Err("its code runs off its end".into()); }
            if leads[i] { reach(&mut known, &mut todo, i, s).map_err(bad)?; break; }
        }
    }
    Ok(())
}

fn reach(known: &mut HashMap<usize, State>, todo: &mut Vec<usize>, at: usize, s: State) -> Result<(), String> {
    match known.get(&at) {
        None => { known.insert(at, s); todo.push(at); }
        Some(k) => if let Some(now) = k.meet(&s)? { known.insert(at, now); if !todo.contains(&at) { todo.push(at); } },
    }
    Ok(())
}

/// what one instruction does to the stack, scopes and registers
fn step(vm: &Vm, body: &Body, s: &mut State, i: Ins) -> Result<(), String> {
    use op::*;
    use T::*;
    let slot = |t: T, n: u32| -> Result<(), String> {
        let count = match t {
            Activation => body.act.as_ref().map_or(0, |a| a.slots.len()),
            Catch(h) => body.handlers[h as usize].traits.slots.len(),
            Object | Loose => return if n == 0 { Err("slot 0".into()) } else { Ok(()) },
            t => return Err(format!("a slot of {t:?}")),
        };
        if n == 0 || n as usize > count { Err(format!("slot {n} of {count}")) } else { Ok(()) }
    };
    // (what a name takes from the stack besides)
    let mn = |a: u32| vm.names[a as usize].pops();
    match i.op {
        BKPT | NOP | LABEL | DEBUG | DEBUGLINE | DEBUGFILE | JUMP => {}
        THROW | POP | IFTRUE | IFFALSE | RETURNVALUE | LOOKUPSWITCH => { take(s, 1)?; }
        RETURNVOID => {}
        IFNLT..=IFNGE | IFEQ..=IFSTRICTNE => { take(s, 2)?; }
        GETSUPER => { take(s, 1 + mn(i.a))?; s.stack.push(Loose); }
        SETSUPER => { take(s, 2 + mn(i.a))?; }
        KILL => s.locals[i.a as usize] = Gone,
        PUSHSCOPE | PUSHWITH => {
            let t = take(s, 1)?[0];
            if matches!(t, Null) { return Err("null as a scope".into()); }
            s.scopes.push(t);
        }
        POPSCOPE => { s.scopes.pop().ok_or("no scope is open")?; }
        NEXTNAME | NEXTVALUE => { let t = take(s, 2)?; if !matches!(t[1], Int | Loose) { return Err(format!("a place that is {:?}", t[1])); } s.stack.push(Any); }
        HASNEXT => { take(s, 2)?; s.stack.push(Int); }
        HASNEXT2 => {
            if i.a == i.b { return Err("one register for both".into()); }
            if s.locals[i.b as usize] != Int { return Err(format!("its place is in a register that is {:?}", s.locals[i.b as usize])); }
            s.locals[i.a as usize] = Loose;
            s.stack.push(Bool);
        }
        PUSHNULL => s.stack.push(Null),
        PUSHUNDEFINED => s.stack.push(Any),
        PUSHBYTE | PUSHSHORT | PUSHINT => s.stack.push(Int),
        PUSHUINT => s.stack.push(Uint),
        PUSHDOUBLE | PUSHNAN => s.stack.push(Num),
        PUSHTRUE | PUSHFALSE => s.stack.push(Bool),
        PUSHSTRING => s.stack.push(Text),
        DUP => { let t = take(s, 1)?[0]; s.stack.extend([t, t]); }
        SWAP => { let t = take(s, 2)?; s.stack.extend([t[1], t[0]]); }
        NEWFUNCTION | GETGLOBALSCOPE | GETOUTERSCOPE => s.stack.push(Object),
        CALL => { take(s, 2 + i.a as usize)?; s.stack.push(Loose); }
        CONSTRUCT | APPLYTYPE => { take(s, 1 + i.a as usize)?; s.stack.push(Loose); }
        CALLSUPER | CALLPROPERTY | CALLPROPLEX | CONSTRUCTPROP => { take(s, 1 + i.b as usize)?; take(s, mn(i.a))?; s.stack.push(Loose); }
        CALLSUPERVOID | CALLPROPVOID => { take(s, 1 + i.b as usize)?; take(s, mn(i.a))?; }
        CONSTRUCTSUPER => { take(s, 1 + i.a as usize)?; }
        NEWOBJECT => { take(s, 2 * i.a as usize)?; s.stack.push(Any); }
        NEWARRAY => { take(s, i.a as usize)?; s.stack.push(Object); }
        NEWACTIVATION => { if body.act.is_none() { return Err("the method is not marked as having one".into()); } s.stack.push(Activation); }
        NEWCLASS => { take(s, 1)?; s.stack.push(Object); }
        NEWCATCH => s.stack.push(Catch(i.a)),
        FINDPROPSTRICT | FINDPROPERTY => { take(s, mn(i.a))?; s.stack.push(Loose); }
        GETLEX => { if mn(i.a) > 0 { return Err("a name given as it runs".into()); } s.stack.push(Loose); }
        SETPROPERTY | INITPROPERTY => { take(s, 2 + mn(i.a))?; }
        GETLOCAL => { let t = s.locals[i.a as usize]; s.stack.push(if t == Gone { Any } else { t }); }
        SETLOCAL => { let t = take(s, 1)?[0]; s.locals[i.a as usize] = t; }
        GETSCOPEOBJECT => { let t = *s.scopes.get(i.a as usize).ok_or_else(|| format!("scope {} of {}", i.a, s.scopes.len()))?; s.stack.push(t); }
        GETPROPERTY | DELETEPROPERTY => { take(s, 1 + mn(i.a))?; s.stack.push(if i.op == GETPROPERTY { Loose } else { Bool }); }
        GETSLOT => { let t = take(s, 1)?[0]; slot(t, i.a)?; s.stack.push(Loose); }
        SETSLOT => { let t = take(s, 2)?[0]; slot(t, i.a)?; }
        GETGLOBALSLOT => s.stack.push(Loose),
        SETGLOBALSLOT => { take(s, 1)?; }
        CONVERT_S | COERCE_S | TYPEOF => { take(s, 1)?; s.stack.push(Text); }
        CONVERT_I | COERCE_I | BITNOT | INCREMENT_I | DECREMENT_I | NEGATE_I => { take(s, 1)?; s.stack.push(Int); }
        CONVERT_U | COERCE_U => { take(s, 1)?; s.stack.push(Uint); }
        CONVERT_D | COERCE_D | NEGATE | INCREMENT | DECREMENT => { take(s, 1)?; s.stack.push(Num); }
        CONVERT_B | COERCE_B | NOT | ISTYPE => { take(s, 1)?; s.stack.push(Bool); }
        CONVERT_O => { let t = take(s, 1)?[0]; s.stack.push(t); }
        COERCE_A | COERCE_O => { take(s, 1)?; s.stack.push(Any); }
        COERCE => {
            take(s, 1)?;
            s.stack.push(match vm.type_named(i.a) { "int" => Int, "uint" => Uint, "Number" => Num, "Boolean" => Bool, "String" => Text, "Object" | "*" => Any, _ => Object });
        }
        ASTYPE => { take(s, 1)?; s.stack.push(Loose); }
        ASTYPELATE => { take(s, 2)?; s.stack.push(Any); }
        INCLOCAL | DECLOCAL => s.locals[i.a as usize] = Num,
        INCLOCAL_I | DECLOCAL_I => s.locals[i.a as usize] = Int,
        ADD => {
            let t = take(s, 2)?;
            let number = |t| matches!(t, Int | Uint | Num);
            s.stack.push(if number(t[0]) && number(t[1]) { Num } else if t.contains(&Text) { Text } else if t.contains(&Loose) { Loose } else { Any });
        }
        SUBTRACT..=MODULO => { take(s, 2)?; s.stack.push(Num); }
        LSHIFT | RSHIFT | BITAND | BITOR | BITXOR | ADD_I | SUBTRACT_I | MULTIPLY_I => { take(s, 2)?; s.stack.push(Int); }
        URSHIFT => { take(s, 2)?; s.stack.push(Uint); }
        EQUALS..=INSTANCEOF | ISTYPELATE | IN => { take(s, 2)?; s.stack.push(Bool); }
        o => return Err(format!("{o:#04x} is not checked")),
    }
    Ok(())
}

fn take(s: &mut State, n: usize) -> Result<Vec<T>, String> {
    if s.stack.len() < n { return Err(format!("takes {n} from a stack of {}", s.stack.len())); }
    Ok(s.stack.split_off(s.stack.len() - n))
}

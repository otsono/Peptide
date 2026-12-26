//! ActionScript 3 bytecode checked and run with nothing installed: what the compiler and the package
//! writers make, run by the tests on any system.
//!
//! a block is checked whole as it is loaded (`verify`), harder than the player checks it: every
//! method, whether anything calls it or not. then its scripts run as the player runs them, each the
//! first time something asks for a name it defines. what this machine does not know is an error that
//! says so, never a quiet nothing. its answers are held to ones recorded on the player itself
//! (`crates/as3c/tests/suite/runs.rs` and its neighbours; `cargo run --release -p as3c --example air` runs the
//! same cases there).
//!
//! `flash.*` is `as/player.as`, compiled by our own compiler: what a test's code uses, and no more.

// (turning a value into a number may run code of its own)
#![allow(clippy::wrong_self_convention)]

mod native;
mod op;
mod run;
mod value;
mod verify;

pub use value::{Obj, Value};

use ssf2_converter::abc_codec::{self as codec, Abc, Multiname, Trait, TraitKindData};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;
use value::Kind;

pub type Res<T = Value> = Result<T, Stop>;

/// why code stopped: something it may catch, or something wrong with the code or beyond this machine
pub enum Stop { Throw(Value), Fail(String) }

pub type Sym = u32;
pub(crate) type Scope = Rc<Vec<Value>>;

// a method's flags
pub(crate) const ARGUMENTS: u8 = 0x01;
pub(crate) const ACTIVATION: u8 = 0x02;
pub(crate) const REST: u8 = 0x04;
pub(crate) const IGNORES_REST: u8 = 0x10;
/// how much one test may run before it is taken to never end
const MOST: u64 = 2_000_000_000;
/// how deep calls go before the player gives up on them
const DEEPEST: u32 = 1000;

// the classes the machine has of its own, by their place in the list
pub(crate) const OBJECT: usize = 0;
pub(crate) const CLASS: usize = 1;
pub(crate) const FUNCTION: usize = 2;
pub(crate) const ARRAY: usize = 3;
pub(crate) const STRING: usize = 4;
pub(crate) const NUMBER: usize = 5;
pub(crate) const INT: usize = 6;
pub(crate) const UINT: usize = 7;
pub(crate) const BOOLEAN: usize = 8;
pub(crate) const MATH: usize = 9;
pub(crate) const JSON: usize = 10;
pub(crate) const VECTOR: usize = 11;
pub(crate) const DICTIONARY: usize = 12;
const OWN: [(&str, &str); 13] = [("", "Object"), ("", "Class"), ("", "Function"), ("", "Array"), ("", "String"), ("", "Number"), ("", "int"), ("", "uint"),
    ("", "Boolean"), ("", "Math"), ("", "JSON"), ("__AS3__.vec", "Vector"), ("flash.utils", "Dictionary")];
const FUNCTIONS: [(&str, &str); 8] = [("", "trace"), ("", "parseInt"), ("", "parseFloat"), ("", "isNaN"), ("", "isFinite"), ("", "__native"),
    ("flash.utils", "getQualifiedClassName"), ("flash.utils", "getDefinitionByName")];

/// where a member is
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Bind { Slot(u32), Const(u32), Method(u32), Access(u32, u32) }
const NONE: u32 = u32::MAX;

/// the members of an instance, a class, a script or a function's variables
pub struct Traits {
    pub(crate) binds: HashMap<(Sym, u32), Bind>,
    /// each slot's type (a name) and what it starts as
    pub(crate) slots: Vec<(u32, Value)>,
    pub(crate) methods: Vec<u32>,
    pub(crate) dynamic: bool,
    protected: u32,
    /// the slots stated `public var`, by name
    pub(crate) open: Vec<Sym>,
    seen: RefCell<HashMap<u32, Option<Bind>>>,
}

/// tables looked in for every name code uses, by small numbers
pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<Quick>>;
#[derive(Default)]
pub(crate) struct Quick(u64);
impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, bytes: &[u8]) { for b in bytes { self.write_u64(*b as u64); } }
    fn write_u32(&mut self, n: u32) { self.write_u64(n as u64); }
    fn write_usize(&mut self, n: usize) { self.write_u64(n as u64); }
    fn write_u64(&mut self, n: u64) { self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95); }
}

/// a name as code gives it
pub(crate) struct Name { pub id: u32, pub sym: Option<Sym>, spaces: Vec<u32>, pub open: bool, late: bool, spaced: bool, of: Option<(u32, Vec<u32>)>, attr: bool, text: String }
impl Name { pub fn pops(&self) -> usize { self.late as usize + self.spaced as usize } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Type { Any, Object, Void, Int, Uint, Number, Boolean, String, Class(usize) }

pub(crate) struct Method {
    pub at: u32, pub name: RefCell<String>, pub params: Vec<u32>, pub ret: u32, pub options: Vec<Value>, pub flags: u8,
    pub body: RefCell<Option<Rc<verify::Body>>>, pub home: Cell<Option<usize>>,
    /// it starts a class, an instance or a script, and may give a constant its value
    pub starts: Cell<bool>,
}

impl Method { pub fn id(&self) -> u32 { self.at } }

/// a class made: the scopes its own members see, and an instance's
pub(crate) struct Made { pub scope: Scope, pub inner: Scope, pub object: Rc<Obj>, pub proto: Rc<Obj> }

pub struct Class {
    pub(crate) id: usize, pub(crate) name: String, pub(crate) package: String, pub(crate) base: Option<usize>, pub(crate) inst: Rc<Traits>, pub(crate) stat: Rc<Traits>,
    /// the machine's own class it is built on, however far up
    pub(crate) root: usize, faces: Vec<usize>, pub(crate) of: Option<Type>, is_final: bool, is_face: bool,
    pub(crate) iinit: Option<u32>, pub(crate) cinit: Option<u32>, pub(crate) made: RefCell<Option<Made>>,
}
impl Class {
    pub(crate) fn qualified(&self) -> String { if self.package.is_empty() { self.name.clone() } else { format!("{}::{}", self.package, self.name) } }
    pub(crate) fn object(&self) -> Option<Rc<Obj>> { self.made.borrow().as_ref().map(|m| m.object.clone()) }
}

struct Script { init: u32, traits: Rc<Traits>, global: RefCell<Option<Rc<Obj>>> }

pub struct Vm {
    syms: HashMap<Rc<str>, Sym>, texts: Vec<Rc<str>>, spaces: HashMap<(u8, String), u32>, spaces_made: u32,
    pub(crate) names: Vec<Rc<Name>>, types: RefCell<HashMap<u32, Type>>,
    pub(crate) classes: Vec<Rc<Class>>, by_name: HashMap<(Sym, u32), usize>, pub(crate) vectors: HashMap<String, usize>,
    scripts: Vec<Rc<Script>>, defs: HashMap<(Sym, u32), usize>, found: HashMap<u32, Option<usize>>,
    pub(crate) methods: Vec<Rc<Method>>, pub(crate) deep: u32, pub(crate) left: u64, pub(crate) seed: u64,
    /// what `trace` was given
    pub log: Vec<String>,
    /// where the last error the machine threw came from, and what of
    pub(crate) told: String,
}

/// the player's classes, compiled
fn player() -> &'static Abc {
    static PLAYER: OnceLock<Abc> = OnceLock::new();
    PLAYER.get_or_init(|| {
        let sources: Vec<as3c::Source> = include_str!("../../as/player.as").split("\n----\n").enumerate().map(|(i, t)| as3c::Source { path: format!("player{i}.as"), text: t.into() }).collect();
        as3c::compile(&sources).unwrap_or_else(|e| panic!("the player's classes do not compile: {}", e.join("\n")))
    })
}

/// runs `f` with a new machine, on a stack deep enough for code that calls itself
pub fn with<R: Send>(f: impl FnOnce(&mut Vm) -> R + Send) -> R {
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, || f(&mut Vm::new())).expect("a thread");
        t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// what each class's `public static function run():String` gives back or throws, one after another on
/// one machine. an error for a block that is refused
pub fn run(block: &[u8], classes: &[String]) -> Result<Vec<Result<String, String>>, String> {
    with(|vm| {
        vm.load(block)?;
        Ok(classes.iter().map(|c| { let v = vm.call_static(c, "run", &[])?; vm.text(&v) }).collect())
    })
}

/// a method's code written by hand (`op::assemble`), in the place of what the class's method of that name
/// has: with what stack, registers and handlers (from, to, target as places in the code; the type caught)
pub fn write_code(abc: &mut Abc, class: &str, method: &str, stack: u32, locals: u32, text: &str) {
    let at = abc.find_class_by_name(class).unwrap_or_else(|| panic!("no class {class}"));
    let members = abc.instances[at].traits.clone();
    let code = op::assemble(text, abc, |abc, n| {
        if let Some(t) = members.iter().find(|t| abc.multiname_local(t.name).as_deref() == Some(n)) { return t.name; }
        let (empty, name) = (abc.intern_string(""), abc.intern_string(n));
        let public = abc.intern_namespace(codec::NS_PACKAGE, empty);
        abc.intern_qname(public, name)
    });
    let id = members.iter().find_map(|t| match t.data { TraitKindData::Method { method: m, .. } if abc.multiname_local(t.name).as_deref() == Some(method) => Some(m), _ => None }).unwrap_or_else(|| panic!("no method {method}"));
    let body = abc.bodies.iter_mut().find(|b| b.method == id).expect("the method has a body");
    (body.code, body.max_stack, body.local_count) = (code, stack, locals);
}

/// whether the machine takes the block: its error where it does not
pub fn check(block: &[u8]) -> Result<(), String> { with(|vm| vm.load(block)) }

impl Vm {
    pub fn new() -> Vm {
        let none = || Rc::new(Traits { binds: HashMap::default(), slots: vec![], methods: vec![], dynamic: true, protected: 0, open: vec![], seen: RefCell::default() });
        let mut vm = Vm {
            syms: HashMap::default(), texts: vec![], spaces: HashMap::default(), spaces_made: 1, names: vec![], types: RefCell::default(), classes: vec![], by_name: HashMap::default(), vectors: HashMap::default(),
            scripts: vec![], defs: HashMap::default(), found: HashMap::default(), methods: vec![], deep: 0, left: MOST, seed: 0x2545_F491_4F6C_DD1D, log: vec![], told: String::new(),
        };
        // (name 0 is any)
        vm.names.push(Rc::new(Name { id: 0, sym: None, spaces: vec![], open: false, late: false, spaced: false, of: None, attr: false, text: "*".into() }));
        let mut own = Traits { binds: HashMap::default(), slots: vec![], methods: vec![], dynamic: true, protected: 0, open: vec![], seen: RefCell::default() };
        for (i, (package, name)) in OWN.iter().enumerate() {
            let class = Class {
                id: i, name: name.to_string(), package: package.to_string(), base: (i > 0).then_some(OBJECT),
                inst: Rc::new(Traits { dynamic: matches!(i, OBJECT | ARRAY | FUNCTION | CLASS | DICTIONARY), binds: HashMap::default(), slots: vec![], methods: vec![], protected: 0, open: vec![], seen: RefCell::default() }),
                stat: none(), root: i, faces: vec![], of: None, is_final: false, is_face: false, iinit: None, cinit: None, made: RefCell::new(None),
            };
            vm.classes.push(Rc::new(class));
            let object = vm.finish(i, Rc::new(vec![]));
            let at = (vm.sym(name), vm.space(codec::NS_PACKAGE, package));
            vm.by_name.insert(at, i);
            own.slots.push((0, Value::Obj(object)));
            own.binds.insert(at, Bind::Const(own.slots.len() as u32));
        }
        for (package, name) in FUNCTIONS {
            let at = (vm.sym(name), vm.space(codec::NS_PACKAGE, package));
            own.slots.push((0, Value::Obj(vm.object_of(FUNCTION, Kind::Native(name)))));
            own.binds.insert(at, Bind::Const(own.slots.len() as u32));
        }
        for at in own.binds.keys() { vm.defs.insert(*at, 0); }
        let own = Rc::new(own);
        let global = Rc::new(Obj::new(own.clone(), None, Kind::Global));
        vm.scripts.push(Rc::new(Script { init: NONE, traits: own, global: RefCell::new(Some(global)) }));
        vm.link(player()).unwrap_or_else(|e| panic!("the player's classes: {e}"));
        vm
    }

    // ── loading ───────────────────────────────────────────────────────────

    /// how many instructions more it runs before it says the code never ends
    pub fn patience(&mut self, n: u64) { self.left = n; }

    /// a block into the machine, checked whole. the classes it defines that the machine has already stay
    /// the ones it has
    pub fn load(&mut self, block: &[u8]) -> Result<(), String> { self.link(&codec::parse(block).map_err(|e| format!("not a block: {e}"))?) }

    /// every block of a movie, in order
    pub fn load_movie(&mut self, movie: &[u8]) -> Result<(), String> {
        let buf = swf::decompress_swf(movie).map_err(|e| format!("not a movie: {e}"))?;
        let parsed = swf::parse_swf(&buf).map_err(|e| format!("not a movie: {e}"))?;
        for t in &parsed.tags { if let swf::Tag::DoAbc2(a) = t { self.load(a.data)?; } }
        // (what a link names has to be there, or the player shows nothing in its place)
        for t in &parsed.tags {
            if let swf::Tag::SymbolClass(links) = t { for l in links { let n = l.class_name.to_str_lossy(swf::UTF_8); if self.id_of(&n).is_none() { return Err(format!("symbol {} is linked to {n}, which nothing defines", l.id)); } } }
        }
        Ok(())
    }

    fn link(&mut self, abc: &Abc) -> Result<(), String> {
        let base = verify::Base { names: self.names.len() as u32 - 1, methods: self.methods.len() as u32, classes: self.classes.len() };
        self.take_names(abc, base)?;
        let index = |i: u32, n: usize, what: &str| if i as usize >= n { Err(format!("{what} {i} of {n}")) } else { Ok(()) };
        // the methods first, so that a class can name its own
        for (i, m) in abc.methods.iter().enumerate() {
            for t in m.param_types.iter().chain([&m.return_type]) { index(*t, abc.multinames.len() + 1, "a method's type")?; }
            if m.options.len() > m.param_types.len() || (m.flags & 0x08 != 0) != !m.options.is_empty() { return Err(format!("method {i} states {} defaults for {} parameters", m.options.len(), m.param_types.len())); }
            let name = match m.name { 0 => String::new(), n => abc.strings.get(n as usize - 1).cloned().ok_or("a method's name")? };
            let global = |t: u32| if t == 0 { 0 } else { base.names + t };
            self.methods.push(Rc::new(Method {
                at: self.methods.len() as u32, name: RefCell::new(name), params: m.param_types.iter().map(|t| global(*t)).collect(), ret: global(m.return_type), options: vec![], flags: m.flags,
                body: RefCell::new(None), home: Cell::new(None), starts: Cell::new(false),
            }));
        }
        // each class is known by name before any is laid out, but built on one that is laid out already
        let mut ids = vec![];
        for (i, inst) in abc.instances.iter().enumerate() {
            let Some(Multiname::QName { .. }) = inst.name.checked_sub(1).and_then(|n| abc.multinames.get(n as usize)) else { return Err(format!("class {i} has no name of its own")) };
            let n = self.names[(base.names + inst.name) as usize].clone();
            let at = (n.sym.unwrap(), n.spaces[0]);
            // (one it has already is laid out all the same, and left where nothing finds it)
            let is_new = !self.by_name.contains_key(&at);
            if is_new { self.by_name.insert(at, base.classes + i); }
            ids.push(is_new.then_some(at));
        }
        self.types.borrow_mut().clear();
        self.found.clear();
        for (i, inst) in abc.instances.iter().enumerate() {
            let class = self.lay_out(abc, base, i).map_err(|e| format!("{}: {e}", abc.multiname_qualified(inst.name).unwrap_or_default()))?;
            self.classes.push(Rc::new(class));
        }
        for i in 0..abc.methods.len() {
            let m = self.methods[base.methods as usize + i].clone();
            let from = m.params.len() - abc.methods[i].options.len();
            let options = abc.methods[i].options.iter().enumerate().map(|(k, (index, kind))| self.default(abc, m.params[from + k], *index, *kind)).collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("a default of {}: {e}", m.name.borrow()))?;
            if !options.is_empty() { self.methods[base.methods as usize + i] = Rc::new(Method { options, at: m.at, name: m.name.clone(), params: m.params.clone(), ret: m.ret, flags: m.flags, body: RefCell::new(None), home: m.home.clone(), starts: m.starts.clone() }); }
        }
        let first = self.scripts.len();
        for s in &abc.scripts {
            index(s.init, abc.methods.len(), "a script's method")?;
            let mut traits = self.traits(abc, base, &s.traits, None, "script", None)?;
            traits.dynamic = true;
            for at in traits.binds.keys() { self.defs.entry(*at).or_insert(self.scripts.len()); }
            let init = base.methods + s.init;
            self.methods[init as usize].starts.set(true);
            if self.methods[init as usize].name.borrow().is_empty() { *self.methods[init as usize].name.borrow_mut() = "a script".into(); }
            self.scripts.push(Rc::new(Script { init, traits: Rc::new(traits), global: RefCell::new(None) }));
        }
        if first == self.scripts.len() && !abc.instances.is_empty() { return Err("a block with classes and no script to make them".into()); }
        for b in &abc.bodies {
            index(b.method, abc.methods.len(), "a body's method")?;
            let m = self.methods[(base.methods + b.method) as usize].clone();
            if m.body.borrow().is_some() { return Err(format!("{} has two bodies", m.name.borrow())); }
            let body = verify::body(self, abc, base, b, &m).map_err(|e| format!("VerifyError: {} (method {}) {e}", m.name.borrow(), b.method))?;
            *m.body.borrow_mut() = Some(Rc::new(body));
        }
        // (what nothing holds is left be: a constructor another took the place of)
        for m in &self.methods[base.methods as usize..] {
            for i in m.body.borrow().iter().flat_map(|b| &b.code).filter(|i| i.op == op::op::NEWFUNCTION) {
                let made = &self.methods[i.a as usize];
                if made.home.get().is_none() && made.body.borrow().iter().flat_map(|b| &b.code).any(|i| matches!(i.op, op::op::GETSUPER | op::op::SETSUPER | op::op::CALLSUPER | op::op::CALLSUPERVOID | op::op::CONSTRUCTSUPER)) {
                    return Err(format!("VerifyError: a function made in {} uses super, and it is no class's", m.name.borrow()));
                }
            }
        }
        for m in &self.methods[base.methods as usize..] {
            if m.home.get().is_some_and(|c| !self.classes[c].is_face) && m.body.borrow().is_none() { return Err(format!("{} has no body", m.name.borrow())); }
        }
        // every type a class states is one there is
        for (i, at) in ids.iter().enumerate() {
            if at.is_none() { continue; }
            let c = self.classes[base.classes + i].clone();
            for t in [&c.inst, &c.stat] {
                for (n, _) in &t.slots { self.type_of(*n).map_err(|e| format!("{}: {e}", c.qualified()))?; }
                for m in &t.methods { let m = self.methods[*m as usize].clone(); for n in m.params.iter().chain([&m.ret]) { self.type_of(*n).map_err(|e| format!("VerifyError: {}: {e}", m.name.borrow()))?; } }
            }
        }
        Ok(())
    }

    fn take_names(&mut self, abc: &Abc, base: verify::Base) -> Result<(), String> {
        let string = |i: u32| -> Result<String, String> { if i == 0 { Ok(String::new()) } else { abc.strings.get(i as usize - 1).cloned().ok_or_else(|| format!("string {i} of {}", abc.strings.len())) } };
        let mut spaces = vec![];
        for n in &abc.namespaces {
            let name = string(n.name)?;
            // (a private one is its own, whatever it is called)
            spaces.push(if n.kind == codec::NS_PRIVATE { self.spaces_made += 1; self.spaces_made } else { self.space(n.kind, &name) });
        }
        let one = |i: u32| i.checked_sub(1).and_then(|i| spaces.get(i as usize).copied()).ok_or_else(|| format!("namespace {i} of {}", spaces.len()));
        let set = |i: u32| -> Result<Vec<u32>, String> { abc.ns_sets.get((i as usize).wrapping_sub(1)).ok_or_else(|| format!("namespace set {i} of {}", abc.ns_sets.len()))?.namespaces.iter().map(|n| one(*n)).collect() };
        let public = self.space(codec::NS_PACKAGE, "");
        let builtin = self.space(0x08, "http://adobe.com/AS3/2006/builtin");
        for (i, m) in abc.multinames.iter().enumerate() {
            use codec::Multiname::*;
            let (mut spaced, mut late, mut of) = (false, false, None);
            let (name, held) = match m {
                QName { ns, name } | QNameA { ns, name } => (Some(*name), vec![one(*ns)?]),
                RTQName { name } | RTQNameA { name } => { spaced = true; (Some(*name), vec![]) }
                RTQNameL | RTQNameLA => { spaced = true; late = true; (None, vec![]) }
                Multiname { name, ns_set } | MultinameA { name, ns_set } => (Some(*name), set(*ns_set)?),
                MultinameL { ns_set } | MultinameLA { ns_set } => { late = true; (None, set(*ns_set)?) }
                TypeName { name, params } => {
                    for p in params.iter().chain([name]) { if *p as usize > abc.multinames.len() { return Err(format!("name {p}")); } }
                    of = Some((base.names + name, params.iter().map(|p| if *p == 0 { 0 } else { base.names + p }).collect()));
                    (None, vec![])
                }
            };
            let text = match name { Some(n) => string(n)?, None if of.is_some() => "Vector".into(), None => "[]".into() };
            let sym = name.map(|_| self.sym(&text));
            let id = base.names + i as u32 + 1;
            let open = held.contains(&public) || held.contains(&builtin);
            self.names.push(Rc::new(Name { id, sym, spaces: held, open, late, spaced, of, attr: matches!(m, QNameA { .. } | RTQNameA { .. } | RTQNameLA | MultinameA { .. } | MultinameLA { .. }), text }));
        }
        Ok(())
    }

    fn lay_out(&mut self, abc: &Abc, base: verify::Base, i: usize) -> Result<Class, String> {
        let (inst, stat) = (&abc.instances[i], &abc.classes[i]);
        let id = base.classes + i;
        let n = self.names[(base.names + inst.name) as usize].clone();
        let is_face = inst.flags & 0x04 != 0;
        let up = if inst.super_name == 0 { if !is_face { return Err("it is built on nothing".into()); } None } else {
            let at = self.class_named(base.names + inst.super_name).ok_or_else(|| format!("VerifyError: nothing defines {}, which it is built on", self.names[(base.names + inst.super_name) as usize].text))?;
            if at >= id { return Err(format!("VerifyError: it comes before {}, which it is built on", self.names[(base.names + inst.super_name) as usize].text)); }
            Some(self.classes[at].clone())
        };
        if let Some(u) = &up { if u.is_final { return Err(format!("VerifyError: it is built on {}, which is final", u.name)); }
            if u.is_face { return Err(format!("VerifyError: it is built on {}, an interface", u.name)); } }
        let mut faces = vec![];
        for f in &inst.interfaces { let at = self.class_named(base.names + f).ok_or("an interface nothing defines")?; if !self.classes[at].is_face { return Err(format!("{} is no interface", self.classes[at].name)); } faces.push(at); }
        let package = abc.multiname_qualified(inst.name).unwrap_or_default().rsplit_once('.').map_or(String::new(), |(p, _)| p.to_string());
        let name = n.text.clone();
        let own = if inst.flags & 0x08 != 0 { let ns = abc.namespaces.get((inst.protected_ns as usize).wrapping_sub(1)).ok_or("its protected namespace")?; let s = if ns.name == 0 { "" } else { &abc.strings[ns.name as usize - 1] }; self.space(ns.kind, s) } else { 0 };
        let mut traits = self.traits(abc, base, &inst.traits, up.as_ref().map(|u| u.inst.clone()).as_deref(), &name, Some((id, own)))?;
        traits.dynamic = inst.flags & 0x01 == 0;
        let mut statics = self.traits(abc, base, &stat.traits, None, &name, Some((id, 0)))?;
        statics.dynamic = true;
        for (m, what) in [(inst.iinit, "constructor"), (stat.cinit, "start")] {
            let m = self.methods.get((base.methods + m) as usize).ok_or("its constructor")?;
            m.home.set(Some(id));
            m.starts.set(true);
            *m.name.borrow_mut() = format!("{name}.{what}");
        }
        Ok(Class {
            id, name, package, base: up.as_ref().map(|u| u.id), inst: Rc::new(traits), stat: Rc::new(statics), root: up.map_or(OBJECT, |u| u.root), faces, of: None,
            is_final: inst.flags & 0x02 != 0, is_face, iinit: Some(base.methods + inst.iinit), cinit: Some(base.methods + stat.cinit), made: RefCell::new(None),
        })
    }

    /// members laid out over the ones of the class above: an override has to say so, and fit
    fn traits(&mut self, abc: &Abc, base: verify::Base, list: &[Trait], up: Option<&Traits>, what: &str, class: Option<(usize, u32)>) -> Result<Traits, String> {
        let mut t = Traits { binds: HashMap::default(), slots: vec![], methods: vec![], dynamic: false, protected: 0, open: vec![], seen: RefCell::default() };
        if let Some(u) = up { (t.binds, t.slots, t.methods, t.open) = (u.binds.clone(), u.slots.clone(), u.methods.clone(), u.open.clone()); }
        if let Some((_, own)) = class {
            t.protected = own;
            // (what the class above keeps to its own line is this one's too, under this one's name for it)
            if let Some(u) = up.filter(|u| u.protected != 0) { for ((s, ns), b) in &u.binds { if *ns == u.protected { t.binds.insert((*s, own), *b); } } }
        }
        // (a class's own come after those of the one above, whatever they are numbered)
        let above = t.slots.len();
        let public = self.space(codec::NS_PACKAGE, "");
        let mut stated: Vec<(Sym, u32, u8)> = vec![];
        let mut numbered: Vec<u32> = vec![];
        for x in list {
            let Some(Multiname::QName { .. }) = (x.name as usize).checked_sub(1).and_then(|n| abc.multinames.get(n)) else { return Err(format!("a member of {what} with no plain name")) };
            let n = self.names[(base.names + x.name) as usize].clone();
            let at = (n.sym.unwrap(), n.spaces[0]);
            let kind = x.kind_byte & 0x0f;
            let (full, over) = (format!("{what}.{}", n.text), x.kind_byte & 0x20 != 0);
            if stated.iter().any(|s| (s.0, s.1) == at && !matches!((s.2, kind), (2, 3) | (3, 2))) { return Err(format!("VerifyError: {full} is stated twice")); }
            stated.push((at.0, at.1, kind));
            let had = up.and_then(|_| t.binds.get(&at).copied());
            let attach = |vm: &Vm, m: u32, get: &str| -> Result<u32, String> {
                let id = base.methods + m;
                let m = vm.methods.get(id as usize).filter(|_| (m as usize) < abc.methods.len()).ok_or_else(|| format!("{full}: method {m}"))?;
                if m.home.replace(class.map(|c| c.0)).is_some() { return Err(format!("{full}: its method is another member's too")); }
                *m.name.borrow_mut() = format!("{full}{get}");
                Ok(id)
            };
            let illegal = |why: &str| Err(format!("VerifyError: Error #1053: illegal override of {full}: {why}"));
            // a method in the place of the one above, or in one of its own
            let put = |vm: &Vm, t: &mut Traits, above: Option<u32>, id: u32| -> Result<u32, String> {
                match (above, over) {
                    (Some(p), true) => { vm.fits(t.methods[p as usize], id).map_err(|e| format!("VerifyError: Error #1053: illegal override of {full}: {e}"))?; t.methods[p as usize] = id; Ok(p) }
                    (Some(_), false) => Err(format!("VerifyError: Error #1053: illegal override of {full}: it is not marked as one")),
                    (None, true) => Err(format!("VerifyError: Error #1053: illegal override of {full}: there is nothing above to override")),
                    (None, false) => { t.methods.push(id); Ok(t.methods.len() as u32 - 1) }
                }
            };
            let bind = match &x.data {
                TraitKindData::Slot { slot_id, type_name, vindex, vkind } | TraitKindData::Const { slot_id, type_name, vindex, vkind } => {
                    if had.is_some() { return illegal("a variable in its place"); }
                    let type_name = if *type_name == 0 { 0 } else if *type_name as usize > abc.multinames.len() { return Err(format!("{full}: type {type_name}")) } else { base.names + type_name };
                    let start = self.default(abc, type_name, *vindex, *vkind).map_err(|e| format!("VerifyError: {full}: {e}"))?;
                    let k = slot(&mut t, &mut numbered, if above > 0 { 0 } else { *slot_id }, (type_name, start)).ok_or_else(|| format!("{full}: slot {slot_id} is another's"))?;
                    if kind == 0 { if at.1 == public && class.is_some() { t.open.push(at.0); } Bind::Slot(k) } else { Bind::Const(k) }
                }
                TraitKindData::Class { slot_id, classi } => {
                    if *classi as usize >= abc.instances.len() { return Err(format!("{full}: class {classi}")); }
                    Bind::Const(slot(&mut t, &mut numbered, *slot_id, (0, Value::Undefined)).ok_or_else(|| format!("{full}: slot {slot_id} is another's"))?)
                }
                TraitKindData::Function { .. } => return Err(format!("{full}: a function member is not known here")),
                TraitKindData::Method { method, .. } => {
                    let id = attach(self, *method, "")?;
                    let above = match had { None => None, Some(Bind::Method(p)) => Some(p), Some(_) => return illegal("a method in the place of another kind") };
                    Bind::Method(put(self, &mut t, above, id)?)
                }
                TraitKindData::Getter { method, .. } | TraitKindData::Setter { method, .. } => {
                    let get = kind == 2;
                    let id = attach(self, *method, if get { " (read)" } else { " (set)" })?;
                    let (mut g, mut s) = match t.binds.get(&at) { None => (NONE, NONE), Some(Bind::Access(g, s)) => (*g, *s), Some(_) => return illegal("an accessor in the place of another kind") };
                    let above = match had { Some(Bind::Access(g, s)) => Some(if get { g } else { s }).filter(|p| *p != NONE), _ => None };
                    let m = &self.methods[id as usize];
                    if m.params.len() != !get as usize { return Err(format!("{full}: an accessor that takes {}", m.params.len())); }
                    let p = put(self, &mut t, above, id)?;
                    if get { g = p } else { s = p }
                    Bind::Access(g, s)
                }
            };
            t.binds.insert(at, bind);
            // (code of the class above finds its accessor's new half as well)
            if let (Some(u), Some((_, own))) = (up, class) { if own != 0 && at.1 == own && u.protected != 0 && u.binds.contains_key(&(at.0, u.protected)) { t.binds.insert((at.0, u.protected), bind); } }
        }
        Ok(t)
    }

    /// what a slot or a parameter starts as. one of the wrong kind is refused
    fn default(&mut self, abc: &Abc, type_name: u32, index: u32, kind: u8) -> Result<Value, String> {
        let t = self.type_named(type_name).to_string();
        if index == 0 { return Ok(match t.as_str() { "" | "*" => Value::Undefined, "int" => Value::Int(0), "uint" => Value::Uint(0), "Number" => Value::Num(f64::NAN), "Boolean" => Value::Bool(false), _ => Value::Null }); }
        let i = index as usize - 1;
        let v = match kind {
            0x00 => Value::Undefined,
            0x01 => Value::Str(abc.strings.get(i).ok_or("a default's string")?.as_str().into()),
            0x03 => Value::Int(*abc.ints.get(i).ok_or("a default's int")?),
            0x04 => Value::Uint(*abc.uints.get(i).ok_or("a default's uint")?),
            0x06 => Value::Num(*abc.doubles.get(i).ok_or("a default's number")?),
            0x0A => Value::Bool(false), 0x0B => Value::Bool(true), 0x0C => Value::Null,
            k => return Err(format!("a default of kind {k:#04x}")),
        };
        let n = v.number();
        let fits = match t.as_str() {
            "" | "*" => true, "Object" => !matches!(v, Value::Undefined), "Number" => n.is_some(), "Boolean" => matches!(v, Value::Bool(_)), "String" => matches!(v, Value::Null | Value::Str(_)),
            "int" => n.is_some_and(|n| n == n as i32 as f64), "uint" => n.is_some_and(|n| n == n as u32 as f64), _ => matches!(v, Value::Null),
        };
        if !fits { return Err(format!("{v:?} is no default for a {t}")); }
        Ok(match (t.as_str(), n) { ("int", Some(n)) => Value::Int(n as i32), ("uint", Some(n)) => Value::Uint(n as u32), ("Number", Some(n)) => Value::Num(n), _ => v })
    }

    /// whether a method can stand where another is
    fn fits(&self, above: u32, own: u32) -> Result<(), String> {
        let (a, b) = (&self.methods[above as usize], &self.methods[own as usize]);
        if a.params.len() != b.params.len() { return Err(format!("{} parameters where there are {}", b.params.len(), a.params.len())); }
        if a.flags & REST != b.flags & REST { return Err("one of them takes the rest".into()); }
        let same = |x: u32, y: u32| self.class_named(x) == self.class_named(y) && self.type_named(x) == self.type_named(y);
        for (i, (x, y)) in a.params.iter().zip(&b.params).enumerate() { if !same(*x, *y) { return Err(format!("parameter {} is {} where it is {}", i + 1, self.type_named(*y), self.type_named(*x))); } }
        if !same(a.ret, b.ret) { return Err(format!("it gives back {} where it gives back {}", self.type_named(b.ret), self.type_named(a.ret))); }
        Ok(())
    }

    // ── names ─────────────────────────────────────────────────────────────

    pub(crate) fn sym(&mut self, s: &str) -> Sym {
        if let Some(i) = self.syms.get(s) { return *i; }
        let r: Rc<str> = s.into();
        self.texts.push(r.clone());
        self.syms.insert(r, self.texts.len() as Sym - 1);
        self.texts.len() as Sym - 1
    }
    pub(crate) fn text_of(&self, s: Sym) -> Rc<str> { self.texts[s as usize].clone() }
    pub(crate) fn string(&mut self, s: &str) -> Value { let i = self.sym(s); Value::Str(self.text_of(i)) }

    fn space(&mut self, kind: u8, name: &str) -> u32 {
        // (a package's public namespace is the plain one of its name)
        let kind = if kind == 0x08 { codec::NS_PACKAGE } else { kind };
        let next = self.spaces_made + 1;
        let at = *self.spaces.entry((kind, name.to_string())).or_insert(next);
        if at == next { self.spaces_made = next; }
        at
    }

    /// the class a name stands for
    fn class_named(&self, name: u32) -> Option<usize> {
        let n = &self.names[name as usize];
        n.spaces.iter().find_map(|s| self.by_name.get(&(n.sym?, *s)).copied())
    }

    /// what a type is called: a plain one by its name, one the code finds nowhere by the name it gives
    pub(crate) fn type_named(&self, name: u32) -> &str { if name == 0 { "" } else { &self.names[name as usize].text } }

    pub(crate) fn type_of(&mut self, name: u32) -> Result<Type, String> {
        if name == 0 { return Ok(Type::Any); }
        if let Some(t) = self.types.borrow().get(&name) { return Ok(*t); }
        let n = self.names[name as usize].clone();
        let t = if let Some((of, params)) = &n.of {
            if self.class_named(*of) != Some(VECTOR) || params.len() != 1 { return Err(format!("{} takes no type", self.type_named(*of))); }
            let t = self.type_of(params[0])?;
            Type::Class(self.vector_of(t))
        } else if n.text == "void" { Type::Void } else if n.text == "*" { Type::Any } else {
            match self.class_named(name).ok_or_else(|| format!("Error #1014: class {} could not be found", n.text))? {
                OBJECT => Type::Object, INT => Type::Int, UINT => Type::Uint, NUMBER => Type::Number, BOOLEAN => Type::Boolean, STRING => Type::String, c => Type::Class(c),
            }
        };
        self.types.borrow_mut().insert(name, t);
        Ok(t)
    }

    /// `Vector` of a type: one class for each
    pub(crate) fn vector_of(&mut self, t: Type) -> usize {
        let of = match t { Type::Any | Type::Void => "*".into(), Type::Object => "Object".into(), Type::Int => "int".into(), Type::Uint => "uint".into(), Type::Number => "Number".into(), Type::Boolean => "Boolean".into(), Type::String => "String".into(), Type::Class(c) => self.classes[c].qualified() };
        if let Some(c) = self.vectors.get(&of) { return *c; }
        let v = self.classes[VECTOR].clone();
        let id = self.classes.len();
        self.classes.push(Rc::new(Class { id, name: format!("Vector.<{of}>"), package: v.package.clone(), base: Some(VECTOR), inst: v.inst.clone(), stat: v.stat.clone(), root: VECTOR, faces: vec![], of: Some(t), is_final: true, is_face: false, iinit: None, cinit: None, made: RefCell::new(None) }));
        self.finish(id, Rc::new(vec![]));
        self.vectors.insert(of, id);
        id
    }

    /// where the member a name means is, if there is one
    pub(crate) fn bind(&self, t: &Traits, n: &Name, sym: Sym) -> Res<Option<Bind>> {
        if !n.late { if let Some(b) = t.seen.borrow().get(&n.id) { return Ok(*b); } }
        let mut found = None;
        for s in &n.spaces {
            let Some(b) = t.binds.get(&(sym, *s)) else { continue };
            if found.is_some_and(|f| f != *b) { return Err(Stop::Fail(format!("ReferenceError: Error #1008: {} is ambiguous", self.text_of(sym)))); }
            found = Some(*b);
        }
        if !n.late { t.seen.borrow_mut().insert(n.id, found); }
        Ok(found)
    }

    /// the global object of the script that defines a name, the script run first if it has not been
    pub(crate) fn defining(&mut self, n: &Name, sym: Sym) -> Res<Option<Rc<Obj>>> {
        let at = match self.found.get(&n.id).filter(|_| !n.late) { Some(f) => *f, None => { let f = n.spaces.iter().find_map(|s| self.defs.get(&(sym, *s)).copied()); if !n.late { self.found.insert(n.id, f); } f } };
        let Some(at) = at else { return Ok(None) };
        let s = self.scripts[at].clone();
        if let Some(g) = &*s.global.borrow() { return Ok(Some(g.clone())); }
        let g = Rc::new(Obj::new(s.traits.clone(), None, Kind::Global));
        *s.global.borrow_mut() = Some(g.clone());
        let m = self.methods[s.init as usize].clone();
        self.invoke(&m, Value::Obj(g.clone()), &[], Rc::new(vec![]))?;
        Ok(Some(g))
    }

    // ── what a test asks for ──────────────────────────────────────────────

    fn id_of(&mut self, class: &str) -> Option<usize> {
        let (package, name) = class.rsplit_once('.').unwrap_or(("", class));
        let at = (self.sym(name), self.space(codec::NS_PACKAGE, package));
        self.by_name.get(&at).copied()
    }

    /// what was thrown, as the player words it, and what this machine knows of where
    fn said(&mut self, e: Stop) -> String {
        match e {
            Stop::Fail(e) => e,
            Stop::Throw(v) => {
                let told = std::mem::take(&mut self.told);
                let text = self.to_text(&v).map_or_else(|_| "an error with no words".into(), |t| t.to_string());
                if told.is_empty() || !text.contains("Error #") { text } else { format!("{text} [{told}]") }
            }
        }
    }

    /// a class by its full name (`pkg.Name`), its script run if it has not been
    pub fn class(&mut self, name: &str) -> Result<Value, String> {
        let id = self.id_of(name).ok_or_else(|| format!("no class {name}"))?;
        if self.classes[id].made.borrow().is_none() {
            let (package, short) = name.rsplit_once('.').unwrap_or(("", name));
            let (sym, ns) = (self.sym(short), self.space(codec::NS_PACKAGE, package));
            let n = Name { id: NONE, sym: Some(sym), spaces: vec![ns], open: package.is_empty(), late: true, spaced: false, of: None, attr: false, text: short.into() };
            self.defining(&n, sym).map_err(|e| self.said(e))?;
        }
        let made = self.classes[id].object();
        made.map(Value::Obj).ok_or_else(|| format!("the script that defines {name} did not make it"))
    }

    pub fn make(&mut self, class: &str, args: &[Value]) -> Result<Value, String> { let c = self.class(class)?; self.construct(&c, args).map_err(|e| self.said(e)) }

    /// a public method called
    pub fn call(&mut self, on: &Value, method: &str, args: &[Value]) -> Result<Value, String> { let n = self.public(method); self.call_name(on, &n, args.to_vec()).map_err(|e| self.said(e)) }

    pub fn call_static(&mut self, class: &str, method: &str, args: &[Value]) -> Result<Value, String> { let c = self.class(class)?; self.call(&c, method, args) }

    /// a public member read
    pub fn read(&mut self, of: &Value, name: &str) -> Result<Value, String> { let n = self.public(name); self.get_name(of, &n).map_err(|e| self.said(e)) }

    /// a value as text, as `String(v)` gives it
    pub fn text(&mut self, v: &Value) -> Result<String, String> { self.to_text(v).map(|t| t.to_string()).map_err(|e| self.said(e)) }

    /// how many parameters a class's constructor takes
    pub fn takes(&mut self, class: &str) -> Result<usize, String> { let id = self.id_of(class).ok_or_else(|| format!("no class {class}"))?; Ok(self.classes[id].iinit.map_or(0, |m| self.methods[m as usize].params.len())) }

    /// every `public var` of an object and its value, by name: `a=1;b=x`
    pub fn fields(&mut self, of: &Value) -> Result<String, String> {
        let Value::Obj(o) = of else { return Err("no object".into()) };
        let mut all = vec![];
        for s in o.traits.open.clone() { let n = self.text_of(s); let v = self.read(of, &n)?; all.push(format!("{n}={}", self.text(&v)?)); }
        all.sort();
        Ok(all.join(";"))
    }
}

fn slot(t: &mut Traits, numbered: &mut Vec<u32>, asked: u32, s: (u32, Value)) -> Option<u32> {
    if numbered.contains(&asked) { return None; }
    if asked == 0 {
        t.slots.push(s);
        return Some(t.slots.len() as u32);
    }
    // (numbered ones come first in what a compiler writes; a gap between them holds nothing)
    while t.slots.len() < asked as usize { t.slots.push((0, Value::Undefined)); }
    numbered.push(asked);
    t.slots[asked as usize - 1] = s;
    Some(asked)
}

impl Default for Vm { fn default() -> Vm { Vm::new() } }

#[cfg(test)]
mod tests;

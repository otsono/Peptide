//! from the parse tree to the block: each package's classes and functions, each method's body.
//!
//! names are looked up the way the runtime looks them up: a local is a register (or a slot of
//! the method's activation, where a closure inside can see it), and any other name is found at
//! run time along the scope chain, by a multiname whose namespace set is every namespace the code
//! is allowed to see there. so the compiler needs no description of Flash's own classes: the
//! runtime resolves `Sprite` or `Math.sin` exactly as it would for code another compiler wrote.

use crate::code::{op, Code, Label};
use crate::pool::*;
use as3_parser::ns::*;
use crate::abc::{Abc, ClassInfo, Exception, InstanceInfo, MethodBody, MethodInfo, ScriptInfo, Trait, TraitKindData};
use std::collections::HashMap;
use std::rc::Rc;

// method flags
const NEED_ACTIVATION: u8 = 0x02;
const NEED_REST: u8 = 0x04;
const HAS_OPTIONAL: u8 = 0x08;
// instance flags
const SEALED: u8 = 0x01;
const FINAL: u8 = 0x02;
const PROTECTED_NS: u8 = 0x08;
// trait attributes (high nibble of the kind byte)
const ATTR_FINAL: u8 = 0x10;
const ATTR_OVERRIDE: u8 = 0x20;
// constant kinds a slot's or a parameter's default value is stored as
const K_UTF8: u8 = 0x01;
const K_INT: u8 = 0x03;
const K_UINT: u8 = 0x04;
const K_DOUBLE: u8 = 0x06;
const K_FALSE: u8 = 0x0A;
const K_TRUE: u8 = 0x0B;
const K_NULL: u8 = 0x0C;

/// what a value stored in a typed variable is converted to
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ty { Any, Int, Uint, Number, Boolean, String, Object }

impl Ty {
    fn of(name: &str) -> Ty {
        match name {
            "int" => Ty::Int,
            "uint" => Ty::Uint,
            "Number" => Ty::Number,
            "Boolean" => Ty::Boolean,
            "String" => Ty::String,
            "*" => Ty::Any,
            _ => Ty::Object,
        }
    }
}

/// classes every AS3 program sees without an import, by their top-level name
const TOP_LEVEL: &[&str] = &[
    "int", "uint", "Number", "Boolean", "String", "Object", "Array", "Function", "Class", "Math",
    "Error", "RegExp", "Date", "XML", "XMLList", "Namespace", "QName", "JSON", "ArgumentError",
    "RangeError", "TypeError", "ReferenceError", "SecurityError", "SyntaxError", "EvalError", "URIError",
];

#[derive(Clone)]
pub struct Source { pub path: String, pub text: String }

/// where the code of one class (or of a package's own functions) is compiled: the namespaces it
/// declares in and the ones it can see
#[derive(Clone)]
struct Ctx {
    open: u32,
    open_list: Vec<u32>,
    public: u32,
    package: u32,
    internal: u32,
    private: Option<u32>,
    protected: Option<u32>,
    static_protected: Option<u32>,
    /// names a type annotation can mean: short name to its package
    types: HashMap<String, String>,
}

struct Local { reg: Option<u32>, slot: Option<u32>, ty: Ty }

struct Loop { brk: Label, cont: Option<Label>, name: Option<String> }

#[derive(Clone, Copy, PartialEq)]
enum Kind { Method, Constructor, ClassInit, ScriptInit, Closure }

/// one method's body as it is compiled
struct Func {
    code: Code,
    locals: HashMap<String, Local>,
    next_reg: u32,
    free: Vec<u32>,
    activation: Option<u32>,
    act_traits: Vec<Trait>,
    /// scope stack slot of the activation, counted from the method's own first scope
    act_scope: u8,
    pushes_this: bool,
    init_scope: u32,
    loops: Vec<Loop>,
    pending_label: Option<String>,
    kind: Kind,
    /// (from, to, target, type) of each catch, as labels until the code is placed
    handlers: Vec<(Label, Label, Label, u32)>,
}

pub struct Compiler {
    pub abc: Abc,
    pool: Pool,
    pub errors: Vec<String>,
    file: String,
    /// every class the sources declare, as (package, name): a class is known by its short name
    /// across its package's files and wherever its package is imported whole
    known: Vec<(String, String)>,
    /// classes the block compiled into already has, by full name (`pkg.Name`), with where each is:
    /// one of these the sources declare is compiled into `merges` instead of as a class of its own
    into: HashMap<String, usize>,
    pub merges: Vec<Merge>,
}

/// a class of the sources that the block already has: its members, compiled into the block's pool,
/// to go into the block's class in place of its own
pub struct Merge {
    pub name: String,
    /// the block's class (its index)
    pub into: usize,
    pub instance: InstanceInfo,
    pub class: ClassInfo,
    /// the namespaces its private and protected members were compiled in
    pub private: u32,
    pub protected: u32,
    pub static_protected: u32,
    /// it states a constructor of its own
    pub constructor: bool,
    /// a field of it starts with a value the constructor computes
    pub field_code: bool,
    /// it has static fields computed as the class is made, or loose code in its body
    pub static_code: bool,
}

fn line(loc: &Location) -> usize { loc.first_line_number() }

impl Compiler {
    fn new() -> Self {
        Compiler {
            abc: Abc {
                minor: 16, major: 46,
                ints: vec![], uints: vec![], doubles: vec![], strings: vec![], strings_raw: vec![],
                namespaces: vec![], ns_sets: vec![], multinames: vec![],
                methods: vec![], metadata: vec![], instances: vec![], classes: vec![], scripts: vec![], bodies: vec![],
            },
            pool: Pool::default(),
            errors: vec![],
            file: String::new(),
            known: vec![],
            into: HashMap::new(),
            merges: vec![],
        }
    }

    /// classes another block of the package defines (`pkg.Name`), known by name to the sources
    fn beside(&mut self, classes: &[String]) {
        self.known.extend(classes.iter().map(|full| full.rsplit_once('.').map_or((String::new(), full.clone()), |(p, n)| (p.to_string(), n.to_string()))));
    }

    fn error(&mut self, loc: &Location, msg: impl std::fmt::Display) {
        self.errors.push(format!("{}:{}:{}: {}", self.file, line(loc), loc.first_column() + 1, msg));
    }

    fn s(&mut self, v: &str) -> u32 { self.pool.string(&mut self.abc, v) }
    fn ns(&mut self, kind: u8, name: &str) -> u32 { self.pool.namespace(&mut self.abc, kind, name) }
    fn qname(&mut self, ns: u32, name: &str) -> u32 { self.pool.qname(&mut self.abc, ns, name) }
    fn mn(&mut self, ctx: &Ctx, name: &str) -> u32 { self.pool.multiname(&mut self.abc, name, ctx.open) }
    fn late(&mut self, ctx: &Ctx) -> u32 { self.pool.multiname_late(&mut self.abc, ctx.open) }

    fn method(&mut self, info: MethodInfo) -> u32 {
        self.abc.methods.push(info);
        self.abc.methods.len() as u32 - 1
    }

    // ── types ─────────────────────────────────────────────────────────────

    fn type_text(e: &Expression) -> Option<String> {
        match e {
            Expression::QualifiedIdentifier(q) => q.to_identifier_name_or_asterisk().map(|n| n.0),
            Expression::Member(m) => Self::type_text(&m.base).zip(m.identifier.to_identifier_name()).map(|(b, n)| format!("{b}.{}", n.0)),
            Expression::AnyType(_) => Some("*".into()),
            Expression::VoidType(_) => Some("void".into()),
            Expression::WithTypeArguments(w) => Self::type_text(&w.base),
            _ => None,
        }
    }

    fn ty_of(ann: &Option<Rc<Expression>>) -> Ty {
        ann.as_ref().and_then(|e| Self::type_text(e)).map_or(Ty::Any, |t| Ty::of(&t))
    }

    /// the name a type annotation stands for, where the code says which one it is; 0 (any) where
    /// it does not, so the runtime is never asked for a class it may not find
    fn type_ref(&mut self, ctx: &Ctx, ann: &Option<Rc<Expression>>) -> u32 {
        let Some(e) = ann else { return 0 };
        let Some(t) = Self::type_text(e) else { return 0 };
        if t == "*" || t == "void" { return 0; }
        if let Expression::WithTypeArguments(_) = &**e { return 0; }
        if let Some((pkg, name)) = t.rsplit_once('.') {
            let n = self.ns(NS_PACKAGE, pkg);
            return self.qname(n, name);
        }
        if TOP_LEVEL.contains(&t.as_str()) {
            return self.qname(ctx.public, &t);
        }
        if let Some(pkg) = ctx.types.get(&t).cloned() {
            let n = self.ns(NS_PACKAGE, &pkg);
            return self.qname(n, &t);
        }
        0
    }

    // ── programs ──────────────────────────────────────────────────────────

    fn program(&mut self, path: &str, prog: &Rc<Program>) {
        self.file = path.to_string();
        let public = self.ns(NS_PACKAGE, "");
        let vec_ns = self.ns(NS_PACKAGE, "__AS3__.vec");
        let mut script_traits = vec![];
        let mut init = Func::new(Kind::ScriptInit, 0);
        init.code.getlocal(0);
        init.code.pushscope();
        let script_ctx_base = |c: &mut Compiler, pkg: &str, imports: &[String], types: HashMap<String, String>| {
            let package = c.ns(NS_PACKAGE, pkg);
            let internal = c.ns(NS_INTERNAL, pkg);
            let mut list = vec![public, package, internal, vec_ns];
            for i in imports {
                let n = c.ns(NS_PACKAGE, i);
                if !list.contains(&n) { list.push(n); }
            }
            let open = c.pool.ns_set(&mut c.abc, &list);
            Ctx { open, open_list: list, public, package, internal, private: None, protected: None, static_protected: None, types }
        };

        // the classes this program declares, in the order their bases need
        let mut classes: Vec<(Ctx, Rc<ClassDefinition>)> = vec![];
        let mut loose: Vec<(Ctx, Rc<Directive>)> = vec![];
        let mut blocks: Vec<(String, Vec<Rc<Directive>>)> = prog.packages.iter()
            .map(|p| (p.name.iter().map(|n| n.0.clone()).collect::<Vec<_>>().join("."), p.block.directives.clone()))
            .collect();
        blocks.push((String::new(), prog.directives.clone()));
        for (pkg, directives) in blocks {
            let mut imports = vec![];
            let mut types = HashMap::new();
            for d in &directives {
                if let Directive::ImportDirective(i) = &**d {
                    let p = i.package_name.iter().map(|n| n.0.clone()).collect::<Vec<_>>().join(".");
                    if let ImportSpecifier::Identifier((name, _)) = &i.import_specifier { types.insert(name.clone(), p.clone()); }
                    imports.push(p);
                }
            }
            for (p, n) in &self.known {
                if *p == pkg || imports.contains(p) { types.entry(n.clone()).or_insert_with(|| p.clone()); }
            }
            // (a class of no package is seen from every one, behind the package's own)
            for (p, n) in &self.known { if p.is_empty() { types.entry(n.clone()).or_default(); } }
            let ctx = script_ctx_base(self, &pkg, &imports, types);
            for d in &directives {
                match &**d {
                    Directive::ImportDirective(_) => {}
                    Directive::ClassDefinition(c) => classes.push((ctx.clone(), Rc::new(c.clone()))),
                    Directive::InterfaceDefinition(i) => self.error(&i.location, "interfaces are not compiled yet"),
                    _ => loose.push((ctx.clone(), d.clone())),
                }
            }
        }
        // one script per class: a script whose initialiser stops on a name the game already has
        // takes every later class in it along, so each class is installed on its own
        let order = Self::base_order(&classes);
        for i in order {
            let (ctx, c) = &classes[i];
            let mut own = Func::new(Kind::ScriptInit, 0);
            own.code.getlocal(0);
            own.code.pushscope();
            let Some(t) = self.class(ctx, c, &mut own) else { continue };
            own.code.op(op::RETURNVOID, 0, 0);
            let base = script_ctx_base(self, "", &[], HashMap::new());
            let m = self.method(MethodInfo { param_types: vec![], return_type: 0, name: 0, flags: 0, options: vec![], param_names: vec![] });
            own.finish(self, &base, m);
            self.abc.scripts.push(ScriptInfo { init: m, traits: vec![t] });
        }
        if loose.is_empty() && !classes.is_empty() { return; }
        // a package's own functions and variables, then its statements, run as the script starts
        for (ctx, d) in &loose {
            match &**d {
                Directive::FunctionDefinition(f) => {
                    let (name, _) = f.name_identifier();
                    let m = self.function(ctx, &f.common, Kind::Closure, &name, 1);
                    let q = self.qname(ctx.package, &name);
                    script_traits.push(Trait { name: q, kind_byte: 1, data: TraitKindData::Method { disp_id: 0, method: m }, metadata: vec![] });
                }
                Directive::VariableDefinition(v) => {
                    for b in &v.bindings {
                        let Some((name, _)) = binding_name(b) else { self.error(&v.location, "only a plain name can be declared here"); continue };
                        let q = self.qname(ctx.package, &name);
                        let type_name = self.type_ref(ctx, &b.destructuring.type_annotation);
                        script_traits.push(Trait { name: q, kind_byte: 0, data: TraitKindData::Slot { slot_id: 0, type_name, vindex: 0, vkind: 0 }, metadata: vec![] });
                        if let Some(e) = &b.initializer {
                            init.code.getscopeobject(0);
                            init.expr(self, ctx, e);
                            init.code.op_u30(op::INITPROPERTY, &[q], 2, 0);
                        }
                    }
                }
                _ => init.statement(self, ctx, d),
            }
        }
        if !init.code.is_dead() { init.code.op(op::RETURNVOID, 0, 0); }
        let ctx = script_ctx_base(self, "", &[], HashMap::new());
        let m = self.method(MethodInfo { param_types: vec![], return_type: 0, name: 0, flags: 0, options: vec![], param_names: vec![] });
        init.finish(self, &ctx, m);
        self.abc.scripts.push(ScriptInfo { init: m, traits: script_traits });
    }

    /// classes whose base is declared here come after their base
    fn base_order(classes: &[(Ctx, Rc<ClassDefinition>)]) -> Vec<usize> {
        let names: Vec<String> = classes.iter().map(|c| c.1.name.0.clone()).collect();
        let mut done = vec![false; classes.len()];
        let mut out = vec![];
        fn visit(i: usize, classes: &[(Ctx, Rc<ClassDefinition>)], names: &[String], done: &mut Vec<bool>, out: &mut Vec<usize>, depth: usize) {
            if done[i] || depth > classes.len() { return; }
            if let Some(b) = classes[i].1.extends_clause.as_ref().and_then(|e| Compiler::type_text(e)) {
                let short = b.rsplit('.').next().unwrap_or(&b).to_string();
                if let Some(j) = names.iter().position(|n| *n == short) { if j != i { visit(j, classes, names, done, out, depth + 1); } }
            }
            if !done[i] { done[i] = true; out.push(i); }
        }
        for i in 0..classes.len() { visit(i, classes, &names, &mut done, &mut out, 0); }
        out
    }

    // ── classes ───────────────────────────────────────────────────────────

    fn class(&mut self, outer: &Ctx, c: &ClassDefinition, init: &mut Func) -> Option<Trait> {
        let name = c.name.0.clone();
        let pkg_name = self.abc.strings[self.abc.namespaces[outer.package as usize - 1].name as usize - 1].clone();
        let full = if pkg_name.is_empty() { name.clone() } else { format!("{pkg_name}:{name}") };
        let private = self.pool.private_namespace(&mut self.abc, &full);
        let protected = self.ns(NS_PROTECTED, &full);
        let static_protected = self.ns(NS_STATIC_PROTECTED, &full);
        let mut list = vec![private, protected, static_protected];
        list.extend(outer.open_list.iter().copied());
        let open = self.pool.ns_set(&mut self.abc, &list);
        let ctx = Ctx { open, open_list: list, private: Some(private), protected: Some(protected), static_protected: Some(static_protected), ..outer.clone() };

        let class_q = self.qname(outer.package, &name);
        let super_name = match &c.extends_clause {
            None => {  self.qname(ctx.public, "Object") }
            Some(e) => {
                let r = self.type_ref(&ctx, &Some(e.clone()));
                if r == 0 { self.error(&e.location(), "the base class has to be named by an import, a full name or a class of its own package"); return None; }
                r
            }
        };
        let dynamic = c.attributes.iter().any(|a| matches!(a, Attribute::Dynamic(_)));
        let is_final = c.attributes.iter().any(|a| matches!(a, Attribute::Final(_)));

        let mut itraits = vec![];
        let mut ctraits = vec![];
        let mut field_inits: Vec<(u32, Rc<Expression>, Ty)> = vec![];
        let mut static_inits: Vec<(u32, Rc<Expression>, Ty)> = vec![];
        let mut ctor: Option<Rc<FunctionCommon>> = None;
        let mut static_code: Vec<Rc<Directive>> = vec![];

        for d in &c.block.directives {
            match &**d {
                Directive::VariableDefinition(v) => {
                    let is_static = v.attributes.iter().any(|a| matches!(a, Attribute::Static(_)));
                    let ns = self.member_ns(&ctx, &v.attributes, is_static);
                    let is_const = matches!(v.kind.0, VariableDefinitionKind::Const);
                    for b in &v.bindings {
                        let Some((n, _)) = binding_name(b) else { self.error(&v.location, "only a plain name can be declared here"); continue };
                        let q = self.qname(ns, &n);
                        let type_name = self.type_ref(&ctx, &b.destructuring.type_annotation);
                        let ty = Self::ty_of(&b.destructuring.type_annotation);
                        let (vindex, vkind) = match &b.initializer { Some(e) => self.constant(e, ty).unwrap_or((0, 0)), None => (0, 0) };
                        if vkind == 0 && vindex == 0 {
                            if let Some(e) = &b.initializer {
                                if is_static { static_inits.push((q, e.clone(), ty)); } else { field_inits.push((q, e.clone(), ty)); }
                            }
                        }
                        let data = if is_const { TraitKindData::Const { slot_id: 0, type_name, vindex, vkind } } else { TraitKindData::Slot { slot_id: 0, type_name, vindex, vkind } };
                        let t = Trait { name: q, kind_byte: if is_const { 6 } else { 0 }, data, metadata: vec![] };
                        if is_static { ctraits.push(t); } else { itraits.push(t); }
                    }
                }
                Directive::FunctionDefinition(f) => {
                    if f.is_constructor() || (f.is_normal() && f.name_identifier().0 == name) { ctor = Some(f.common.clone()); continue; }
                    let is_static = f.attributes.iter().any(|a| matches!(a, Attribute::Static(_)));
                    let ns = self.member_ns(&ctx, &f.attributes, is_static);
                    let (n, _) = f.name_identifier();
                    let m = self.function(&ctx, &f.common, Kind::Method, &n, if is_static { 1 } else { 2 });
                    let q = self.qname(ns, &n);
                    let mut attrs = 0;
                    if f.attributes.iter().any(|a| matches!(a, Attribute::Override(_))) { attrs |= ATTR_OVERRIDE; }
                    if f.attributes.iter().any(|a| matches!(a, Attribute::Final(_))) { attrs |= ATTR_FINAL; }
                    let (kind, data) = if f.is_getter() { (2, TraitKindData::Getter { disp_id: 0, method: m }) }
                        else if f.is_setter() { (3, TraitKindData::Setter { disp_id: 0, method: m }) }
                        else { (1, TraitKindData::Method { disp_id: 0, method: m }) };
                    let t = Trait { name: q, kind_byte: kind | attrs, data, metadata: vec![] };
                    if is_static { ctraits.push(t); } else { itraits.push(t); }
                }
                Directive::EmptyStatement(_) => {}
                _ => static_code.push(d.clone()),
            }
        }

        // the constructor: field initializers, the base's constructor, then its own code
        let iinit = {
            let mut f = Func::new(Kind::Constructor, 2);
            let common = ctor.clone();
            f.begin(self, &ctx, common.as_deref());
            for (q, e, ty) in &field_inits {
                f.code.getlocal(0);
                f.expr(self, &ctx, e);
                f.coerce(*ty);
                f.code.op_u30(op::INITPROPERTY, &[*q], 2, 0);
            }
            let explicit = common.as_ref().and_then(|c| match &c.body { Some(FunctionBody::Block(b)) => Some(b.clone()), _ => None });
            let calls_super = explicit.as_ref().is_some_and(|b| b.directives.iter().any(|d| matches!(&**d, Directive::SuperStatement(_))));
            if !calls_super {
                f.code.getlocal(0);
                f.code.op_u30(op::CONSTRUCTSUPER, &[0], 1, 0);
            }
            if let Some(b) = explicit { for d in &b.directives { f.statement(self, &ctx, d); } }
            if !f.code.is_dead() { f.code.op(op::RETURNVOID, 0, 0); }
            let info = self.method_info(&ctx, common.as_deref(), "");
            let m = self.method(info);
            f.finish(self, &ctx, m);
            m
        };

        // the class's own initializer: its static fields that are not constants, and any loose code
        let cinit = {
            let mut f = Func::new(Kind::ClassInit, 1);
            f.code.getlocal(0);
            f.code.pushscope();
            for (q, e, ty) in &static_inits {
                f.code.getlocal(0);
                f.expr(self, &ctx, e);
                f.coerce(*ty);
                f.code.op_u30(op::INITPROPERTY, &[*q], 2, 0);
            }
            for d in &static_code { f.statement(self, &ctx, d); }
            if !f.code.is_dead() { f.code.op(op::RETURNVOID, 0, 0); }
            let m = self.method(MethodInfo { param_types: vec![], return_type: 0, name: 0, flags: 0, options: vec![], param_names: vec![] });
            f.finish(self, &ctx, m);
            m
        };

        let mut flags = PROTECTED_NS;
        if !dynamic { flags |= SEALED; }
        if is_final { flags |= FINAL; }
        let dotted = if pkg_name.is_empty() { name.clone() } else { format!("{pkg_name}.{name}") };
        if let Some(&into) = self.into.get(&dotted) {
            self.merges.push(Merge {
                name: dotted, into,
                instance: InstanceInfo { name: class_q, super_name, flags, protected_ns: protected, interfaces: vec![], iinit, traits: itraits },
                class: ClassInfo { cinit, traits: ctraits },
                private, protected, static_protected,
                constructor: ctor.is_some(), field_code: !field_inits.is_empty(), static_code: !static_inits.is_empty() || !static_code.is_empty(),
            });
            return None;
        }
        self.abc.instances.push(InstanceInfo { name: class_q, super_name, flags, protected_ns: protected, interfaces: vec![], iinit, traits: itraits });
        self.abc.classes.push(ClassInfo { cinit, traits: ctraits });
        let index = self.abc.classes.len() as u32 - 1;

        // made as the script starts: the global object, the base class, the new class
        init.code.op(op::GETGLOBALSCOPE, 0, 1);
        init.code.op_u30(op::FINDPROPSTRICT, &[super_name], 0, 1);
        init.code.op_u30(op::GETPROPERTY, &[super_name], 1, 1);
        init.code.pushscope();
        init.code.op_u30(op::FINDPROPSTRICT, &[super_name], 0, 1);
        init.code.op_u30(op::GETPROPERTY, &[super_name], 1, 1);
        init.code.op_u30(op::NEWCLASS, &[index], 1, 1);
        init.code.popscope();
        init.code.op_u30(op::INITPROPERTY, &[class_q], 2, 0);
        Some(Trait { name: class_q, kind_byte: 4, data: TraitKindData::Class { slot_id: 0, classi: index }, metadata: vec![] })
    }

    fn member_ns(&mut self, ctx: &Ctx, attrs: &[Attribute], is_static: bool) -> u32 {
        for a in attrs {
            match a {
                Attribute::Public(_) => return ctx.public,
                Attribute::Private(_) => return ctx.private.unwrap_or(ctx.internal),
                Attribute::Protected(_) => return if is_static { ctx.static_protected.unwrap_or(ctx.internal) } else { ctx.protected.unwrap_or(ctx.internal) },
                Attribute::Internal(_) => return ctx.internal,
                _ => {}
            }
        }
        ctx.internal
    }

    /// a literal a slot can hold as its default, with the kind it is stored as
    fn constant(&mut self, e: &Expression, ty: Ty) -> Option<(u32, u8)> {
        match e {
            Expression::NumericLiteral(n) => self.number_constant(n.parse_double(false).ok()?, ty),
            Expression::Unary(u) if u.operator == Operator::Negative => match &*u.expression {
                Expression::NumericLiteral(n) => self.number_constant(n.parse_double(true).ok()?, ty),
                _ => None,
            },
            Expression::StringLiteral(s) => Some((self.s(&s.value), K_UTF8)),
            Expression::BooleanLiteral(b) => Some(if b.value { (K_TRUE as u32, K_TRUE) } else { (K_FALSE as u32, K_FALSE) }),
            Expression::NullLiteral(_) => Some((K_NULL as u32, K_NULL)),
            _ => None,
        }
    }

    fn number_constant(&mut self, v: f64, ty: Ty) -> Option<(u32, u8)> {
        if v.fract() == 0.0 && v >= i32::MIN as f64 && v <= i32::MAX as f64 && matches!(ty, Ty::Int | Ty::Any | Ty::Object) {
            Some((self.pool.int(&mut self.abc, v as i32), K_INT))
        } else if matches!(ty, Ty::Int | Ty::Uint) {
            None
        } else {
            Some((self.pool.double(&mut self.abc, v), K_DOUBLE))
        }
    }

    // ── functions ─────────────────────────────────────────────────────────

    fn method_info(&mut self, ctx: &Ctx, common: Option<&FunctionCommon>, name: &str) -> MethodInfo {
        let mut info = MethodInfo { param_types: vec![], return_type: 0, name: if name.is_empty() { 0 } else { self.s(name) }, flags: 0, options: vec![], param_names: vec![] };
        let Some(common) = common else { return info };
        for p in &common.signature.parameters {
            match p.kind {
                ParameterKind::Rest => { info.flags |= NEED_REST; }
                _ => {
                    let t = self.type_ref(ctx, &p.destructuring.type_annotation);
                    info.param_types.push(t);
                    if let Some(d) = &p.default_value {
                        let ty = Self::ty_of(&p.destructuring.type_annotation);
                        let whole = match &**d { Expression::NumericLiteral(n) if ty == Ty::Uint => n.parse_double(false).ok().filter(|v| v.fract() == 0.0 && (0.0..=u32::MAX as f64).contains(v)), _ => None };
                        match whole.map(|v| (self.pool.uint(&mut self.abc, v as u32), K_UINT)).or_else(|| self.constant(d, ty)) {
                            Some(v) => info.options.push(v),
                            None => { self.error(&d.location(), "a parameter's default has to be a literal"); info.options.push((0, 0)); }
                        }
                        info.flags |= HAS_OPTIONAL;
                    } else if !info.options.is_empty() {
                        self.error(&p.location, "a parameter without a default cannot follow one with a default");
                    }
                }
            }
        }
        // (`void` is named, as other compilers name it: an override is held to its base's return type)
        let void = common.signature.result_type.as_ref().and_then(|e| Self::type_text(e)).as_deref() == Some("void");
        info.return_type = if void { self.qname(ctx.public, "void") } else { self.type_ref(ctx, &common.signature.result_type) };
        info
    }

    /// a method, a package function or a closure: its index. `outer_scopes` is how deep the scope
    /// chain it runs in already is
    fn function(&mut self, ctx: &Ctx, common: &FunctionCommon, kind: Kind, name: &str, outer_scopes: u32) -> u32 {
        let mut f = Func::new(kind, outer_scopes);
        f.begin(self, ctx, Some(common));
        match &common.body {
            Some(FunctionBody::Block(b)) => for d in &b.directives { f.statement(self, ctx, d); },
            Some(FunctionBody::Expression(e)) => { f.expr(self, ctx, e); f.code.op(op::RETURNVALUE, 1, 0); }
            None => { self.error(&common.location, "a function without a body (native or abstract) is not compiled"); }
        }
        if !f.code.is_dead() { f.code.op(op::RETURNVOID, 0, 0); }
        let info = self.method_info(ctx, Some(common), name);
        let m = self.method(info);
        f.finish(self, ctx, m);
        m
    }
}

fn binding_name(b: &VariableBinding) -> Option<(String, Location)> {
    match &*b.destructuring.destructuring {
        Expression::QualifiedIdentifier(q) => q.to_identifier_name(),
        _ => None,
    }
}

/// every `var` in a body, wherever it is, and whether a function is made inside it
fn hoist(directives: &[Rc<Directive>], vars: &mut Vec<(String, Ty)>, closures: &mut bool) {
    fn add(vars: &mut Vec<(String, Ty)>, name: String, ty: Ty) { if !vars.iter().any(|v| v.0 == name) { vars.push((name, ty)); } }
    fn simple(v: &SimpleVariableDefinition, vars: &mut Vec<(String, Ty)>) {
        for b in &v.bindings { if let Some((n, _)) = binding_name(b) { add(vars, n, Compiler::ty_of(&b.destructuring.type_annotation)); } }
    }
    fn expr_has_closure(e: &Expression) -> bool {
        // a function written inside an expression: looked for in the text, which is enough to
        // decide whether the body's variables have to live where a closure can reach them
        matches!(e, Expression::Function(_)) || e.location().text().contains("function")
    }
    for d in directives {
        match &**d {
            Directive::VariableDefinition(v) => {
                for b in &v.bindings {
                    if let Some((n, _)) = binding_name(b) { add(vars, n, Compiler::ty_of(&b.destructuring.type_annotation)); }
                    if b.initializer.as_ref().is_some_and(|e| expr_has_closure(e)) { *closures = true; }
                }
            }
            Directive::FunctionDefinition(f) => { add(vars, f.name_identifier().0, Ty::Object); *closures = true; }
            Directive::Block(b) => hoist(&b.directives, vars, closures),
            Directive::IfStatement(s) => {
                hoist(std::slice::from_ref(&s.consequent), vars, closures);
                if let Some(a) = &s.alternative { hoist(std::slice::from_ref(a), vars, closures); }
                if expr_has_closure(&s.test) { *closures = true; }
            }
            Directive::WhileStatement(s) => hoist(std::slice::from_ref(&s.body), vars, closures),
            Directive::DoStatement(s) => hoist(std::slice::from_ref(&s.body), vars, closures),
            Directive::ForStatement(s) => {
                if let Some(ForInitializer::VariableDefinition(v)) = &s.init { simple(v, vars); }
                hoist(std::slice::from_ref(&s.body), vars, closures);
            }
            Directive::ForInStatement(s) => {
                if let ForInBinding::VariableDefinition(v) = &s.left { simple(v, vars); }
                hoist(std::slice::from_ref(&s.body), vars, closures);
            }
            Directive::LabeledStatement(s) => hoist(std::slice::from_ref(&s.substatement), vars, closures),
            Directive::SwitchStatement(s) => for c in &s.cases { hoist(&c.directives, vars, closures); },
            Directive::TryStatement(s) => {
                hoist(&s.block.directives, vars, closures);
                for c in &s.catch_clauses { hoist(&c.block.directives, vars, closures); }
                if let Some(f) = &s.finally_clause { hoist(&f.block.directives, vars, closures); }
            }
            Directive::ExpressionStatement(e) => if expr_has_closure(&e.expression) { *closures = true; },
            Directive::ReturnStatement(r) if r.expression.as_ref().is_some_and(|e| expr_has_closure(e)) => { *closures = true; },
            _ => {}
        }
    }
}

/// what an assignment writes to
enum Place { Local(String), Name(u32), Prop(u32), Late, Super(u32) }

impl Func {
    fn new(kind: Kind, outer_scopes: u32) -> Self {
        Func {
            code: Code::new(), locals: HashMap::new(), next_reg: 1, free: vec![], activation: None, act_traits: vec![],
            act_scope: 0, pushes_this: false, init_scope: outer_scopes, loops: vec![], pending_label: None, kind, handlers: vec![],
        }
    }

    /// the start of a body: its scopes, its parameters, its variables at their defaults
    fn begin(&mut self, cc: &mut Compiler, ctx: &Ctx, common: Option<&FunctionCommon>) {
        if self.kind != Kind::Closure {
            self.code.getlocal(0);
            self.code.pushscope();
            self.pushes_this = true;
        }
        let mut params = vec![];
        if let Some(c) = common {
            for p in &c.signature.parameters {
                let name = match &*p.destructuring.destructuring {
                    Expression::QualifiedIdentifier(q) => q.to_identifier_name().map(|n| n.0),
                    _ => None,
                };
                let Some(name) = name else { cc.error(&p.location, "only a plain name can be a parameter"); continue };
                params.push((name, Compiler::ty_of(&p.destructuring.type_annotation)));
            }
        }
        let mut vars = vec![];
        let mut closures = false;
        if let Some(Some(FunctionBody::Block(b))) = common.map(|c| &c.body) { hoist(&b.directives, &mut vars, &mut closures); }
        for (i, (n, ty)) in params.iter().enumerate() {
            self.locals.insert(n.clone(), Local { reg: Some(i as u32 + 1), slot: None, ty: *ty });
        }
        self.next_reg = params.len() as u32 + 1;
        if closures {
            // the variables a closure can see live in the method's activation
            let act = self.alloc();
            self.code.op(op::NEWACTIVATION, 0, 1);
            self.code.op(op::DUP, 0, 1);
            self.code.setlocal(act);
            self.act_scope = self.code.scope_depth() as u8;
            self.code.pushscope();
            self.activation = Some(act);
            let mut slot = 0;
            for (n, ty) in params.iter().chain(vars.iter()) {
                if self.locals.get(n).is_some_and(|l| l.slot.is_some()) { continue; }
                slot += 1;
                let q = cc.qname(ctx.public, n);
                let type_name = match ty { Ty::Int => cc.qname(ctx.public, "int"), Ty::Uint => cc.qname(ctx.public, "uint"), Ty::Number => cc.qname(ctx.public, "Number"), Ty::Boolean => cc.qname(ctx.public, "Boolean"), Ty::String => cc.qname(ctx.public, "String"), _ => 0 };
                self.act_traits.push(Trait { name: q, kind_byte: 0, data: TraitKindData::Slot { slot_id: slot, type_name, vindex: 0, vkind: 0 }, metadata: vec![] });
                let reg = self.locals.get(n).and_then(|l| l.reg);
                if let Some(r) = reg {
                    self.code.getscopeobject(self.act_scope);
                    self.code.getlocal(r);
                    self.code.op_u30(op::SETSLOT, &[slot], 2, 0);
                }
                self.locals.insert(n.clone(), Local { reg: None, slot: Some(slot), ty: *ty });
            }
        } else {
            for (n, ty) in &vars {
                if self.locals.contains_key(n) { continue; }
                let r = self.alloc();
                self.locals.insert(n.clone(), Local { reg: Some(r), slot: None, ty: *ty });
                // a variable holds its type's default before anything is stored in it
                match ty {
                    Ty::Int | Ty::Uint => { self.code.push_byte(0); }
                    Ty::Number => self.code.op(op::PUSHNAN, 0, 1),
                    Ty::Boolean => self.code.op(op::PUSHFALSE, 0, 1),
                    Ty::Any => self.code.op(op::PUSHUNDEFINED, 0, 1),
                    _ => self.code.op(op::PUSHNULL, 0, 1),
                }
                self.code.setlocal(r);
            }
        }
        // functions declared in the body exist from its first line
        if let Some(Some(FunctionBody::Block(b))) = common.map(|c| &c.body) {
            for d in &b.directives {
                if let Directive::FunctionDefinition(f) = &**d {
                    let (n, _) = f.name_identifier();
                    let depth = self.init_scope + self.code.scope_depth();
                    let m = cc.function(ctx, &f.common, Kind::Closure, &n, depth);
                    self.code.op_u30(op::NEWFUNCTION, &[m], 0, 1);
                    self.store_local(&n);
                }
            }
        }
    }

    fn alloc(&mut self) -> u32 {
        if let Some(r) = self.free.pop() { return r; }
        let r = self.next_reg;
        self.next_reg += 1;
        r
    }
    fn release(&mut self, r: u32) { self.code.kill(r); self.free.push(r); }

    fn finish(self, cc: &mut Compiler, _ctx: &Ctx, method: u32) {
        let max_scope = self.init_scope + self.code.max_scope().max(1);
        let handlers = self.handlers.clone();
        let local_count = self.next_reg;
        let traits = self.act_traits.clone();
        let code = match self.code.finish() {
            Ok(c) => c,
            Err(e) => { cc.errors.push(format!("{}: {e}", cc.file)); return; }
        };
        let mut exceptions = vec![];
        for (from, to, target, ty) in handlers {
            let (Some(f), Some(t), Some(g)) = (code.position(from), code.position(to), code.position(target)) else { continue };
            exceptions.push(Exception { from: f as u32, to: t as u32, target: g as u32, exc_type: ty, var_name: 0 });
        }
        if self.activation.is_some() { cc.abc.methods[method as usize].flags |= NEED_ACTIVATION; }
        cc.abc.bodies.push(MethodBody {
            method, max_stack: code.max_stack().max(1), local_count, init_scope_depth: self.init_scope,
            max_scope_depth: max_scope, code: code.bytes, exceptions, traits,
        });
    }

    // ── values ────────────────────────────────────────────────────────────

    fn coerce(&mut self, ty: Ty) {
        match ty {
            Ty::Int => self.code.op(op::CONVERT_I, 1, 1),
            Ty::Uint => self.code.op(op::CONVERT_U, 1, 1),
            Ty::Number => self.code.op(op::CONVERT_D, 1, 1),
            Ty::Boolean => self.code.op(op::CONVERT_B, 1, 1),
            Ty::String => self.code.op(op::COERCE_S, 1, 1),
            _ => {}
        }
    }

    fn load_local(&mut self, name: &str) -> bool {
        let Some(l) = self.locals.get(name) else { return false };
        match (l.reg, l.slot) {
            (Some(r), _) => self.code.getlocal(r),
            (_, Some(s)) => { self.code.getscopeobject(self.act_scope); self.code.op_u30(op::GETSLOT, &[s], 1, 1); }
            _ => return false,
        }
        true
    }

    /// stores the value on top of the stack in a local, converted to its type
    fn store_local(&mut self, name: &str) {
        let Some(l) = self.locals.get(name) else { return };
        let (reg, slot, ty) = (l.reg, l.slot, l.ty);
        self.coerce(ty);
        // (a register holds a number and anything else in ways that do not meet where code joins)
        if ty == Ty::Any && reg.is_some() { self.code.op(op::COERCE_A, 1, 1); }
        match (reg, slot) {
            (Some(r), _) => self.code.setlocal(r),
            (_, Some(s)) => {
                let t = self.alloc();
                self.code.setlocal(t);
                self.code.getscopeobject(self.act_scope);
                self.code.getlocal(t);
                self.code.op_u30(op::SETSLOT, &[s], 2, 0);
                self.release(t);
            }
            _ => {}
        }
    }

    fn number(&mut self, cc: &mut Compiler, v: f64) {
        if v.fract() == 0.0 && !(v == 0.0 && v.is_sign_negative()) && v.abs() < 2147483648.0 {
            let i = v as i32;
            if (-128..=127).contains(&i) { self.code.push_byte(i as i8); }
            else if (-32768..=32767).contains(&i) { self.code.push_short(i as i16); }
            else { let k = cc.pool.int(&mut cc.abc, i); self.code.op_u30(op::PUSHINT, &[k], 0, 1); }
        } else if v.is_nan() {
            self.code.op(op::PUSHNAN, 0, 1);
        } else {
            let k = cc.pool.double(&mut cc.abc, v);
            self.code.op_u30(op::PUSHDOUBLE, &[k], 0, 1);
        }
    }

    /// a name as code reads it: a local, a literal the language names, or whatever the scope
    /// chain finds by it at run time
    fn read_name(&mut self, cc: &mut Compiler, ctx: &Ctx, name: &str) {
        if self.load_local(name) { return; }
        match name {
            "undefined" => self.code.op(op::PUSHUNDEFINED, 0, 1),
            "NaN" => self.code.op(op::PUSHNAN, 0, 1),
            "Infinity" => self.number(cc, f64::INFINITY),
            // (found when the code runs, never bound when it is checked: a class named directly is
            // bound before its own script has run, and the player refuses the whole method)
            _ => { let m = cc.mn(ctx, name); self.code.op_u30(op::FINDPROPSTRICT, &[m], 0, 1); self.code.op_u30(op::GETPROPERTY, &[m], 1, 1); }
        }
    }

    fn args(&mut self, cc: &mut Compiler, ctx: &Ctx, args: &[Rc<Expression>]) -> u32 {
        for a in args { self.expr(cc, ctx, a); }
        args.len() as u32
    }

    /// an expression, its value left on the stack
    fn expr(&mut self, cc: &mut Compiler, ctx: &Ctx, e: &Expression) {
        match e {
            Expression::Paren(p) => self.expr(cc, ctx, &p.expression),
            Expression::NullLiteral(_) => self.code.op(op::PUSHNULL, 0, 1),
            Expression::BooleanLiteral(b) => self.code.op(if b.value { op::PUSHTRUE } else { op::PUSHFALSE }, 0, 1),
            Expression::NumericLiteral(n) => match n.parse_double(false) {
                Ok(v) => self.number(cc, v),
                Err(_) => cc.error(&n.location, "this number cannot be read"),
            },
            Expression::StringLiteral(s) => { let k = cc.s(&s.value); self.code.op_u30(op::PUSHSTRING, &[k], 0, 1); }
            Expression::ThisLiteral(_) => self.code.getlocal(0),
            Expression::RegExpLiteral(r) => {
                let m = cc.mn(ctx, "RegExp");
                self.code.op_u30(op::FINDPROPSTRICT, &[m], 0, 1);
                let b = cc.s(&r.body);
                let f = cc.s(&r.flags);
                self.code.op_u30(op::PUSHSTRING, &[b], 0, 1);
                self.code.op_u30(op::PUSHSTRING, &[f], 0, 1);
                self.code.op_u30(op::CONSTRUCTPROP, &[m, 2], 3, 1);
            }
            Expression::QualifiedIdentifier(q) => match q.to_identifier_name() {
                Some((n, _)) => self.read_name(cc, ctx, &n),
                None => cc.error(&q.location, "this kind of name is not compiled yet"),
            },
            Expression::ArrayLiteral(a) => {
                let mut n = 0;
                for el in &a.elements {
                    match el {
                        Element::Expression(x) => self.expr(cc, ctx, x),
                        Element::Elision => self.code.op(op::PUSHUNDEFINED, 0, 1),
                        Element::Rest((x, _)) => { cc.error(&x.location(), "spreading into an array is not AS3"); self.code.op(op::PUSHUNDEFINED, 0, 1); }
                    }
                    n += 1;
                }
                self.code.op_u30(op::NEWARRAY, &[n], n as i32, 1);
            }
            Expression::ObjectInitializer(o) => {
                let mut n = 0;
                for f in &o.fields {
                    match &**f {
                        InitializerField::Field { name, value, .. } => {
                            let key = match &name.0 {
                                FieldName::Identifier(q) => q.to_identifier_name().map(|x| x.0),
                                FieldName::StringLiteral(e) => match &**e { Expression::StringLiteral(s) => Some(s.value.clone()), _ => None },
                                FieldName::NumericLiteral(e) => match &**e { Expression::NumericLiteral(x) => x.parse_double(false).ok().map(|v| if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }), _ => None },
                                FieldName::Brackets(e) => { self.expr(cc, ctx, e); None }
                            };
                            if let Some(k) = &key { let s = cc.s(k); self.code.op_u30(op::PUSHSTRING, &[s], 0, 1); }
                            match value {
                                Some(v) => self.expr(cc, ctx, v),
                                None => match &name.0 { FieldName::Identifier(q) => { let n = q.to_identifier_name().map(|x| x.0).unwrap_or_default(); self.read_name(cc, ctx, &n); } _ => self.code.op(op::PUSHUNDEFINED, 0, 1) },
                            }
                            n += 1;
                        }
                        InitializerField::Rest((x, _)) => cc.error(&x.location(), "spreading into an object is not AS3"),
                    }
                }
                self.code.op_u30(op::NEWOBJECT, &[n], 2 * n as i32, 1);
            }
            Expression::VectorLiteral(v) => {
                self.vector_type(cc, ctx, &v.element_type);
                self.code.op_u30(op::CONSTRUCT, &[0], 1, 1);
                let late = cc.late(ctx);
                for (i, el) in v.elements.iter().enumerate() {
                    if let Element::Expression(x) = el {
                        self.code.op(op::DUP, 0, 1);
                        self.number(cc, i as f64);
                        self.expr(cc, ctx, x);
                        self.code.op_u30(op::SETPROPERTY, &[late], 3, 0);
                    }
                }
            }
            Expression::WithTypeArguments(w) => {
                self.expr(cc, ctx, &w.base);
                for a in &w.arguments { self.type_value(cc, ctx, a); }
                self.code.op_u30(op::APPLYTYPE, &[w.arguments.len() as u32], w.arguments.len() as i32 + 1, 1);
            }
            Expression::Function(f) => {
                let depth = self.init_scope + self.code.scope_depth();
                let name = f.name.as_ref().map(|n| n.0.clone()).unwrap_or_default();
                let m = cc.function(ctx, &f.common, Kind::Closure, &name, depth);
                self.code.op_u30(op::NEWFUNCTION, &[m], 0, 1);
            }
            Expression::Member(m) => {
                let Some((n, _)) = m.identifier.to_identifier_name() else { cc.error(&m.location, "this kind of member name is not compiled yet"); return };
                if let Some(q) = self.package_member(cc, ctx, m) { self.code.op_u30(op::GETLEX, &[q], 0, 1); return; }
                let q = cc.mn(ctx, &n);
                if let Expression::Super(_) = &*m.base {
                    self.code.getlocal(0);
                    self.code.op_u30(op::GETSUPER, &[q], 1, 1);
                } else {
                    self.expr(cc, ctx, &m.base);
                    self.code.op_u30(op::GETPROPERTY, &[q], 1, 1);
                }
            }
            Expression::ComputedMember(m) => {
                self.expr(cc, ctx, &m.base);
                self.expr(cc, ctx, &m.key);
                let late = cc.late(ctx);
                self.code.op_u30(op::GETPROPERTY, &[late], 2, 1);
            }
            Expression::Call(c) => self.call(cc, ctx, c, true),
            Expression::New(n) => {
                let args = n.arguments.clone().unwrap_or_default();
                match &*n.base {
                    Expression::QualifiedIdentifier(q) if q.to_identifier_name().is_some_and(|x| !self.locals.contains_key(&x.0)) => {
                        let name = q.to_identifier_name().unwrap().0;
                        let m = cc.mn(ctx, &name);
                        self.code.op_u30(op::FINDPROPSTRICT, &[m], 0, 1);
                        let k = self.args(cc, ctx, &args);
                        self.code.op_u30(op::CONSTRUCTPROP, &[m, k], k as i32 + 1, 1);
                    }
                    Expression::Member(mb) if mb.identifier.to_identifier_name().is_some() && !matches!(&*mb.base, Expression::Super(_)) => {
                        let full = self.package_member(cc, ctx, mb);
                        let m = match full {
                            Some(q) => { self.code.op_u30(op::FINDPROPSTRICT, &[q], 0, 1); q }
                            None => { self.expr(cc, ctx, &mb.base); let name = mb.identifier.to_identifier_name().unwrap().0; cc.mn(ctx, &name) }
                        };
                        let k = self.args(cc, ctx, &args);
                        self.code.op_u30(op::CONSTRUCTPROP, &[m, k], k as i32 + 1, 1);
                    }
                    other => {
                        self.expr(cc, ctx, other);
                        let k = self.args(cc, ctx, &args);
                        self.code.op_u30(op::CONSTRUCT, &[k], k as i32 + 1, 1);
                    }
                }
            }
            Expression::Unary(u) => self.unary(cc, ctx, u, true),
            Expression::Binary(b) => self.binary(cc, ctx, b),
            Expression::Conditional(c) => {
                let (alt, end) = (self.code.new_label(), self.code.new_label());
                self.expr(cc, ctx, &c.test);
                self.code.branch(op::IFFALSE, alt);
                self.expr(cc, ctx, &c.consequent);
                self.code.op(op::COERCE_A, 1, 1);
                self.code.branch(op::JUMP, end);
                self.code.bind(alt);
                self.expr(cc, ctx, &c.alternative);
                self.code.op(op::COERCE_A, 1, 1);
                self.code.bind(end);
            }
            Expression::Assignment(a) => self.assign(cc, ctx, a, true),
            Expression::Sequence(s) => {
                self.expr(cc, ctx, &s.left);
                self.code.op(op::POP, 1, 0);
                self.expr(cc, ctx, &s.right);
            }
            Expression::Super(s) => { cc.error(&s.location, "`super` alone is not a value"); self.code.op(op::PUSHUNDEFINED, 0, 1); }
            other => {
                cc.error(&other.location(), "this kind of expression is not compiled yet");
                self.code.op(op::PUSHUNDEFINED, 0, 1);
            }
        }
    }

    /// `Vector.<T>` as a class value
    fn vector_type(&mut self, cc: &mut Compiler, ctx: &Ctx, element: &Expression) {
        let m = cc.mn(ctx, "Vector");
        self.code.op_u30(op::FINDPROPSTRICT, &[m], 0, 1);
        self.code.op_u30(op::GETPROPERTY, &[m], 1, 1);
        self.type_value(cc, ctx, element);
        self.code.op_u30(op::APPLYTYPE, &[1], 2, 1);
    }

    /// a type written in code (`Vector.<Number>`'s `Number`), as the class it names
    fn type_value(&mut self, cc: &mut Compiler, ctx: &Ctx, e: &Expression) {
        match e {
            Expression::AnyType(_) => self.code.op(op::PUSHNULL, 0, 1),
            _ => self.expr(cc, ctx, e),
        }
    }

    /// `a.b.Name` written in full: the name `Name` of the package `a.b`, where `a` is no local and the
    /// package is one the code sees (imported, or one the sources or the block declare classes in)
    fn package_member(&self, cc: &mut Compiler, ctx: &Ctx, m: &MemberExpression) -> Option<u32> {
        let (name, _) = m.identifier.to_identifier_name()?;
        let pkg = Compiler::type_text(&m.base)?;
        let first = pkg.split('.').next()?;
        if self.locals.contains_key(first) { return None; }
        let open = ctx.open_list.iter().any(|n| {
            let ns = &cc.abc.namespaces[*n as usize - 1];
            ns.kind == NS_PACKAGE && ns.name != 0 && cc.abc.strings[ns.name as usize - 1] == pkg
        });
        if !open && !cc.known.iter().any(|(p, _)| *p == pkg) { return None; }
        let ns = cc.ns(NS_PACKAGE, &pkg);
        Some(cc.qname(ns, &name))
    }

    fn call(&mut self, cc: &mut Compiler, ctx: &Ctx, c: &CallExpression, keep: bool) {
        let (op_call, push) = if keep { (op::CALLPROPERTY, 1) } else { (op::CALLPROPVOID, 0) };
        match &*c.base {
            Expression::QualifiedIdentifier(q) if q.to_identifier_name().is_some_and(|x| !self.locals.contains_key(&x.0)) => {
                let name = q.to_identifier_name().unwrap().0;
                let m = cc.mn(ctx, &name);
                self.code.op_u30(op::FINDPROPSTRICT, &[m], 0, 1);
                let k = self.args(cc, ctx, &c.arguments);
                self.code.op_u30(op_call, &[m, k], k as i32 + 1, push);
            }
            Expression::Member(mb) if mb.identifier.to_identifier_name().is_some() => {
                let name = mb.identifier.to_identifier_name().unwrap().0;
                let m = cc.mn(ctx, &name);
                if let Expression::Super(_) = &*mb.base {
                    self.code.getlocal(0);
                    let k = self.args(cc, ctx, &c.arguments);
                    self.code.op_u30(op::CALLSUPER, &[m, k], k as i32 + 1, 1);
                    if !keep { self.code.op(op::POP, 1, 0); }
                } else if let Some(q) = self.package_member(cc, ctx, mb) {
                    self.code.op_u30(op::FINDPROPSTRICT, &[q], 0, 1);
                    let k = self.args(cc, ctx, &c.arguments);
                    self.code.op_u30(op_call, &[q, k], k as i32 + 1, push);
                } else {
                    self.expr(cc, ctx, &mb.base);
                    let k = self.args(cc, ctx, &c.arguments);
                    self.code.op_u30(op_call, &[m, k], k as i32 + 1, push);
                }
            }
            Expression::ComputedMember(mb) => {
                self.expr(cc, ctx, &mb.base);
                self.expr(cc, ctx, &mb.key);
                let late = cc.late(ctx);
                let k = self.args(cc, ctx, &c.arguments);
                self.code.op_u30(op_call, &[late, k], k as i32 + 2, push);
            }
            other => {
                self.expr(cc, ctx, other);
                self.code.op(op::PUSHNULL, 0, 1);
                let k = self.args(cc, ctx, &c.arguments);
                self.code.op_u30(op::CALL, &[k], k as i32 + 2, 1);
                if !keep { self.code.op(op::POP, 1, 0); }
            }
        }
    }

    fn binary(&mut self, cc: &mut Compiler, ctx: &Ctx, b: &BinaryExpression) {
        use Operator as O;
        match b.operator {
            O::LogicalAnd | O::LogicalOr => {
                let end = self.code.new_label();
                self.expr(cc, ctx, &b.left);
                self.code.op(op::COERCE_A, 1, 1);
                self.code.op(op::DUP, 0, 1);
                self.code.branch(if b.operator == O::LogicalAnd { op::IFFALSE } else { op::IFTRUE }, end);
                self.code.op(op::POP, 1, 0);
                self.expr(cc, ctx, &b.right);
                self.code.op(op::COERCE_A, 1, 1);
                self.code.bind(end);
                return;
            }
            O::NotIn => {
                self.expr(cc, ctx, &b.left);
                self.expr(cc, ctx, &b.right);
                self.code.op(op::IN, 2, 1);
                self.code.op(op::NOT, 1, 1);
                return;
            }
            _ => {}
        }
        self.expr(cc, ctx, &b.left);
        self.expr(cc, ctx, &b.right);
        let (code, then_not) = match b.operator {
            O::Add => (op::ADD, false), O::Subtract => (op::SUBTRACT, false), O::Multiply => (op::MULTIPLY, false),
            O::Divide => (op::DIVIDE, false), O::Remainder => (op::MODULO, false),
            O::ShiftLeft => (op::LSHIFT, false), O::ShiftRight => (op::RSHIFT, false), O::ShiftRightUnsigned => (op::URSHIFT, false),
            O::BitwiseAnd => (op::BITAND, false), O::BitwiseOr => (op::BITOR, false), O::BitwiseXor => (op::BITXOR, false),
            O::Equals => (op::EQUALS, false), O::NotEquals => (op::EQUALS, true),
            O::StrictEquals => (op::STRICTEQUALS, false), O::StrictNotEquals => (op::STRICTEQUALS, true),
            O::Lt => (op::LESSTHAN, false), O::Le => (op::LESSEQUALS, false), O::Gt => (op::GREATERTHAN, false), O::Ge => (op::GREATEREQUALS, false),
            O::In => (op::IN, false), O::Instanceof => (op::INSTANCEOF, false),
            O::Is => (op::ISTYPELATE, false), O::IsNot => (op::ISTYPELATE, true), O::As => (op::ASTYPELATE, false),
            _ => { cc.error(&b.location, "this operator is not AS3"); (op::ADD, false) }
        };
        self.code.op(code, 2, 1);
        if then_not { self.code.op(op::NOT, 1, 1); }
    }

    // ── assignment ────────────────────────────────────────────────────────

    /// pushes what a place needs under the value written to it (its object, its key)
    fn place(&mut self, cc: &mut Compiler, ctx: &Ctx, e: &Expression) -> Option<Place> {
        match e {
            Expression::Paren(p) => self.place(cc, ctx, &p.expression),
            Expression::QualifiedIdentifier(q) => {
                let (n, _) = q.to_identifier_name()?;
                if self.locals.contains_key(&n) { return Some(Place::Local(n)); }
                let m = cc.mn(ctx, &n);
                self.code.op_u30(op::FINDPROPERTY, &[m], 0, 1);
                Some(Place::Name(m))
            }
            Expression::Member(mb) => {
                let (n, _) = mb.identifier.to_identifier_name()?;
                let m = cc.mn(ctx, &n);
                if let Expression::Super(_) = &*mb.base { self.code.getlocal(0); return Some(Place::Super(m)); }
                self.expr(cc, ctx, &mb.base);
                Some(Place::Prop(m))
            }
            Expression::ComputedMember(mb) => {
                self.expr(cc, ctx, &mb.base);
                self.expr(cc, ctx, &mb.key);
                Some(Place::Late)
            }
            _ => None,
        }
    }

    /// reads a place's current value, keeping what it needs to be written to afterwards
    fn place_read(&mut self, cc: &mut Compiler, ctx: &Ctx, p: &Place) -> Option<(u32, u32)> {
        match p {
            Place::Local(n) => { let n = n.clone(); self.load_local(&n); None }
            Place::Name(m) | Place::Prop(m) => { self.code.op(op::DUP, 0, 1); self.code.op_u30(op::GETPROPERTY, &[*m], 1, 1); None }
            Place::Super(m) => { self.code.op(op::DUP, 0, 1); self.code.op_u30(op::GETSUPER, &[*m], 1, 1); None }
            Place::Late => {
                // object and key go to registers, to be pushed again for the write
                let (o, k) = (self.alloc(), self.alloc());
                self.code.setlocal(k);
                self.code.setlocal(o);
                self.code.getlocal(o);
                self.code.getlocal(k);
                self.code.getlocal(o);
                self.code.getlocal(k);
                let late = cc.late(ctx);
                self.code.op_u30(op::GETPROPERTY, &[late], 2, 1);
                Some((o, k))
            }
        }
    }

    fn place_write(&mut self, cc: &mut Compiler, ctx: &Ctx, p: &Place) {
        match p {
            Place::Local(n) => { let n = n.clone(); self.store_local(&n); }
            Place::Name(m) | Place::Prop(m) => self.code.op_u30(op::SETPROPERTY, &[*m], 2, 0),
            Place::Super(m) => self.code.op_u30(op::SETSUPER, &[*m], 2, 0),
            Place::Late => { let late = cc.late(ctx); self.code.op_u30(op::SETPROPERTY, &[late], 3, 0); }
        }
    }

    /// the value just computed is the expression's value too: kept in a register across the write
    fn keep_value(&mut self, keep: bool) -> Option<u32> {
        if !keep { return None; }
        let t = self.alloc();
        self.code.op(op::DUP, 0, 1);
        self.code.setlocal(t);
        Some(t)
    }

    fn give_value(&mut self, t: Option<u32>) {
        if let Some(t) = t { self.code.getlocal(t); self.release(t); }
    }

    fn assign(&mut self, cc: &mut Compiler, ctx: &Ctx, a: &AssignmentExpression, keep: bool) {
        let Some(place) = self.place(cc, ctx, &a.left) else {
            cc.error(&a.left.location(), "this cannot be assigned to");
            if keep { self.code.op(op::PUSHUNDEFINED, 0, 1); }
            return;
        };
        let regs = match a.compound {
            None => None,
            Some(_) => self.place_read(cc, ctx, &place),
        };
        match a.compound {
            None => self.expr(cc, ctx, &a.right),
            Some(o) => {
                if matches!(o, Operator::LogicalAnd | Operator::LogicalOr) {
                    cc.error(&a.location, "`&&=` and `||=` are not compiled yet");
                }
                self.expr(cc, ctx, &a.right);
                self.binary_op(cc, &a.location, o);
            }
        }
        if let Place::Local(n) = &place {
            if let Some(ty) = self.locals.get(n).map(|l| l.ty) { self.coerce(ty); }
        }
        let t = self.keep_value(keep);
        self.place_write(cc, ctx, &place);
        if let Some((o, k)) = regs { self.release(o); self.release(k); }
        self.give_value(t);
    }

    fn binary_op(&mut self, cc: &mut Compiler, loc: &Location, o: Operator) {
        use Operator as O;
        let code = match o {
            O::Add => op::ADD, O::Subtract => op::SUBTRACT, O::Multiply => op::MULTIPLY, O::Divide => op::DIVIDE,
            O::Remainder => op::MODULO, O::ShiftLeft => op::LSHIFT, O::ShiftRight => op::RSHIFT,
            O::ShiftRightUnsigned => op::URSHIFT, O::BitwiseAnd => op::BITAND, O::BitwiseOr => op::BITOR, O::BitwiseXor => op::BITXOR,
            _ => { cc.error(loc, "this compound assignment is not compiled yet"); op::ADD }
        };
        self.code.op(code, 2, 1);
    }

    fn unary(&mut self, cc: &mut Compiler, ctx: &Ctx, u: &UnaryExpression, keep: bool) {
        use Operator as O;
        match u.operator {
            O::PreIncrement | O::PreDecrement | O::PostIncrement | O::PostDecrement => {
                let Some(place) = self.place(cc, ctx, &u.expression) else {
                    cc.error(&u.location, "this cannot be incremented");
                    if keep { self.code.op(op::PUSHUNDEFINED, 0, 1); }
                    return;
                };
                let regs = self.place_read(cc, ctx, &place);
                let post = matches!(u.operator, O::PostIncrement | O::PostDecrement);
                let step = if matches!(u.operator, O::PreIncrement | O::PostIncrement) { op::INCREMENT } else { op::DECREMENT };
                let mut t = None;
                if post {
                    self.code.op(op::CONVERT_D, 1, 1);
                    t = self.keep_value(keep);
                    self.code.op(step, 1, 1);
                } else {
                    self.code.op(step, 1, 1);
                }
                if let Place::Local(n) = &place { if let Some(ty) = self.locals.get(n).map(|l| l.ty) { self.coerce(ty); } }
                if !post { t = self.keep_value(keep); }
                self.place_write(cc, ctx, &place);
                if let Some((o, k)) = regs { self.release(o); self.release(k); }
                self.give_value(t);
                return;
            }
            O::Delete => {
                match &*u.expression {
                    Expression::Member(mb) => {
                        let n = mb.identifier.to_identifier_name().map(|x| x.0).unwrap_or_default();
                        self.expr(cc, ctx, &mb.base);
                        let m = cc.mn(ctx, &n);
                        self.code.op_u30(op::DELETEPROPERTY, &[m], 1, 1);
                    }
                    Expression::ComputedMember(mb) => {
                        self.expr(cc, ctx, &mb.base);
                        self.expr(cc, ctx, &mb.key);
                        let late = cc.late(ctx);
                        self.code.op_u30(op::DELETEPROPERTY, &[late], 2, 1);
                    }
                    _ => { cc.error(&u.location, "only a property can be deleted"); self.code.op(op::PUSHFALSE, 0, 1); }
                }
            }
            O::Negative => {
                if let Expression::NumericLiteral(n) = &*u.expression {
                    match n.parse_double(true) { Ok(v) => self.number(cc, v), Err(_) => cc.error(&n.location, "this number cannot be read") }
                } else {
                    self.expr(cc, ctx, &u.expression);
                    self.code.op(op::NEGATE, 1, 1);
                }
            }
            O::Positive => { self.expr(cc, ctx, &u.expression); self.code.op(op::CONVERT_D, 1, 1); }
            O::LogicalNot => { self.expr(cc, ctx, &u.expression); self.code.op(op::NOT, 1, 1); }
            O::BitwiseNot => { self.expr(cc, ctx, &u.expression); self.code.op(op::BITNOT, 1, 1); }
            O::Typeof => { self.expr(cc, ctx, &u.expression); self.code.op(op::TYPEOF, 1, 1); }
            O::Void => { self.expr(cc, ctx, &u.expression); self.code.op(op::POP, 1, 0); self.code.op(op::PUSHUNDEFINED, 0, 1); }
            O::NonNull => self.expr(cc, ctx, &u.expression),
            _ => { cc.error(&u.location, "this operator is not AS3"); self.code.op(op::PUSHUNDEFINED, 0, 1); }
        }
        if !keep { self.code.op(op::POP, 1, 0); }
    }

    /// an expression whose value nothing uses
    fn effect(&mut self, cc: &mut Compiler, ctx: &Ctx, e: &Expression) {
        match e {
            Expression::Assignment(a) => self.assign(cc, ctx, a, false),
            Expression::Call(c) => self.call(cc, ctx, c, false),
            Expression::Unary(u) if matches!(u.operator, Operator::PreIncrement | Operator::PreDecrement | Operator::PostIncrement | Operator::PostDecrement) => self.unary(cc, ctx, u, false),
            Expression::Sequence(s) => { self.effect(cc, ctx, &s.left); self.effect(cc, ctx, &s.right); }
            Expression::Paren(p) => self.effect(cc, ctx, &p.expression),
            _ => { self.expr(cc, ctx, e); self.code.op(op::POP, 1, 0); }
        }
    }

    // ── statements ────────────────────────────────────────────────────────

    fn statement(&mut self, cc: &mut Compiler, ctx: &Ctx, d: &Directive) {
        let label = self.pending_label.take();
        match d {
            Directive::EmptyStatement(_) | Directive::ImportDirective(_) => {}
            Directive::FunctionDefinition(_) => {} // made as the body starts
            Directive::ExpressionStatement(s) => self.effect(cc, ctx, &s.expression),
            Directive::Block(b) => for d in &b.directives { self.statement(cc, ctx, d); },
            Directive::VariableDefinition(v) => {
                for b in &v.bindings {
                    let Some((n, _)) = binding_name(b) else { cc.error(&v.location, "only a plain name can be declared here"); continue };
                    if let Some(e) = &b.initializer {
                        self.expr(cc, ctx, e);
                        if !self.locals.contains_key(&n) {
                            // a variable of the script itself, declared outside any function
                            let m = cc.mn(ctx, &n);
                            self.code.op_u30(op::FINDPROPERTY, &[m], 0, 1);
                            self.code.op(op::SWAP, 2, 2);
                            self.code.op_u30(op::SETPROPERTY, &[m], 2, 0);
                        } else {
                            self.store_local(&n);
                        }
                    }
                }
            }
            Directive::SuperStatement(s) => {
                self.code.getlocal(0);
                let k = self.args(cc, ctx, &s.arguments);
                self.code.op_u30(op::CONSTRUCTSUPER, &[k], k as i32 + 1, 0);
            }
            Directive::ReturnStatement(r) => match &r.expression {
                Some(e) if self.kind != Kind::Constructor => { self.expr(cc, ctx, e); self.code.op(op::RETURNVALUE, 1, 0); }
                _ => self.code.op(op::RETURNVOID, 0, 0),
            },
            Directive::ThrowStatement(t) => { self.expr(cc, ctx, &t.expression); self.code.op(op::THROW, 1, 0); }
            Directive::IfStatement(s) => {
                let (alt, end) = (self.code.new_label(), self.code.new_label());
                self.expr(cc, ctx, &s.test);
                self.code.branch(op::IFFALSE, alt);
                self.statement(cc, ctx, &s.consequent);
                if let Some(a) = &s.alternative {
                    self.code.branch(op::JUMP, end);
                    self.code.bind(alt);
                    self.statement(cc, ctx, a);
                    self.code.bind(end);
                } else {
                    self.code.bind(alt);
                }
            }
            Directive::WhileStatement(s) => {
                let (top, cont, brk) = (self.code.new_label(), self.code.new_label(), self.code.new_label());
                self.code.branch(op::JUMP, cont);
                self.code.bind_loop(top);
                self.loops.push(Loop { brk, cont: Some(cont), name: label });
                self.statement(cc, ctx, &s.body);
                self.loops.pop();
                self.code.bind(cont);
                self.expr(cc, ctx, &s.test);
                self.code.branch(op::IFTRUE, top);
                self.code.bind(brk);
            }
            Directive::DoStatement(s) => {
                let (top, cont, brk) = (self.code.new_label(), self.code.new_label(), self.code.new_label());
                self.code.bind_loop(top);
                self.loops.push(Loop { brk, cont: Some(cont), name: label });
                self.statement(cc, ctx, &s.body);
                self.loops.pop();
                self.code.bind(cont);
                self.expr(cc, ctx, &s.test);
                self.code.branch(op::IFTRUE, top);
                self.code.bind(brk);
            }
            Directive::ForStatement(s) => {
                match &s.init {
                    Some(ForInitializer::Expression(e)) => self.effect(cc, ctx, e),
                    Some(ForInitializer::VariableDefinition(v)) => {
                        for b in &v.bindings {
                            if let (Some((n, _)), Some(e)) = (binding_name(b), &b.initializer) { self.expr(cc, ctx, e); self.store_local(&n); }
                        }
                    }
                    None => {}
                }
                let (top, cont, test, brk) = (self.code.new_label(), self.code.new_label(), self.code.new_label(), self.code.new_label());
                self.code.branch(op::JUMP, test);
                self.code.bind_loop(top);
                self.loops.push(Loop { brk, cont: Some(cont), name: label });
                self.statement(cc, ctx, &s.body);
                self.loops.pop();
                self.code.bind(cont);
                if let Some(u) = &s.update { self.effect(cc, ctx, u); }
                self.code.bind(test);
                match &s.test {
                    Some(t) => { self.expr(cc, ctx, t); self.code.branch(op::IFTRUE, top); }
                    None => self.code.branch(op::JUMP, top),
                }
                self.code.bind(brk);
            }
            Directive::ForInStatement(s) => {
                let (obj, idx) = (self.alloc(), self.alloc());
                self.expr(cc, ctx, &s.right);
                self.code.setlocal(obj);
                self.code.push_byte(0);
                self.code.setlocal(idx);
                let (top, cont, brk) = (self.code.new_label(), self.code.new_label(), self.code.new_label());
                self.code.branch(op::JUMP, cont);
                self.code.bind_loop(top);
                self.code.getlocal(obj);
                self.code.getlocal(idx);
                self.code.op(if s.each { op::NEXTVALUE } else { op::NEXTNAME }, 2, 1);
                match &s.left {
                    ForInBinding::VariableDefinition(v) => {
                        let n = v.bindings.first().and_then(|b| binding_name(b)).map(|x| x.0).unwrap_or_default();
                        self.store_local(&n);
                    }
                    ForInBinding::Expression(e) => {
                        let t = self.alloc();
                        self.code.setlocal(t);
                        match self.place(cc, ctx, e) {
                            Some(p) => { self.code.getlocal(t); self.place_write(cc, ctx, &p); }
                            None => cc.error(&e.location(), "a loop cannot store into this"),
                        }
                        self.release(t);
                    }
                }
                self.loops.push(Loop { brk, cont: Some(cont), name: label });
                self.statement(cc, ctx, &s.body);
                self.loops.pop();
                self.code.bind(cont);
                self.code.op_u30(op::HASNEXT2, &[obj, idx], 0, 1);
                self.code.branch(op::IFTRUE, top);
                self.code.bind(brk);
                self.release(obj);
                self.release(idx);
            }
            Directive::BreakStatement(b) => {
                let target = match &b.label {
                    Some((n, _)) => self.loops.iter().rev().find(|l| l.name.as_deref() == Some(n.as_str())).map(|l| l.brk),
                    None => self.loops.iter().rev().find(|l| l.cont.is_some() || l.name.is_none()).map(|l| l.brk),
                };
                match target { Some(l) => self.code.branch(op::JUMP, l), None => cc.error(&b.location, "nothing to break out of here") }
            }
            Directive::ContinueStatement(c) => {
                let target = match &c.label {
                    Some((n, _)) => self.loops.iter().rev().find(|l| l.name.as_deref() == Some(n.as_str())).and_then(|l| l.cont),
                    None => self.loops.iter().rev().find_map(|l| l.cont),
                };
                match target { Some(l) => self.code.branch(op::JUMP, l), None => cc.error(&c.location, "no loop to continue here") }
            }
            Directive::LabeledStatement(s) => {
                let is_loop = matches!(&*s.substatement, Directive::WhileStatement(_) | Directive::DoStatement(_) | Directive::ForStatement(_) | Directive::ForInStatement(_));
                if is_loop {
                    self.pending_label = Some(s.label.0.clone());
                    self.statement(cc, ctx, &s.substatement);
                } else {
                    let brk = self.code.new_label();
                    self.loops.push(Loop { brk, cont: None, name: Some(s.label.0.clone()) });
                    self.statement(cc, ctx, &s.substatement);
                    self.loops.pop();
                    self.code.bind(brk);
                }
            }
            Directive::SwitchStatement(s) => {
                let t = self.alloc();
                self.expr(cc, ctx, &s.discriminant);
                self.code.setlocal(t);
                let brk = self.code.new_label();
                let starts: Vec<Label> = s.cases.iter().map(|_| self.code.new_label()).collect();
                let mut default = None;
                for (i, case) in s.cases.iter().enumerate() {
                    for l in &case.labels {
                        match l {
                            CaseLabel::Case((e, _)) => {
                                self.code.getlocal(t);
                                self.expr(cc, ctx, e);
                                self.code.branch(op::IFSTRICTEQ, starts[i]);
                            }
                            CaseLabel::Default(_) => default = Some(starts[i]),
                        }
                    }
                }
                self.code.branch(op::JUMP, default.unwrap_or(brk));
                self.loops.push(Loop { brk, cont: None, name: label });
                for (i, case) in s.cases.iter().enumerate() {
                    self.code.bind(starts[i]);
                    for d in &case.directives { self.statement(cc, ctx, d); }
                }
                self.loops.pop();
                self.code.bind(brk);
                self.release(t);
            }
            Directive::TryStatement(s) => self.try_statement(cc, ctx, s),
            other => cc.error(&other.location(), "this kind of statement is not compiled yet"),
        }
    }

    fn try_statement(&mut self, cc: &mut Compiler, ctx: &Ctx, s: &TryStatement) {
        if s.finally_clause.is_some() { cc.error(&s.location, "`finally` is not compiled yet"); }
        let (from, to, end) = (self.code.new_label(), self.code.new_label(), self.code.new_label());
        let depth = self.code.scope_depth() as i32;
        let base = self.code.stack_depth();
        self.code.bind(from);
        for d in &s.block.directives { self.statement(cc, ctx, d); }
        self.code.bind(to);
        self.code.branch(op::JUMP, end);
        for c in &s.catch_clauses {
            let target = self.code.new_label();
            self.code.bind(target);
            // the runtime empties the scope stack before a handler: the method's own go back on
            self.code.enter_handler(0);
            if self.pushes_this { self.code.getlocal(0); self.code.pushscope(); }
            if let Some(a) = self.activation { self.code.getlocal(a); self.code.pushscope(); }
            let _ = depth;
            let ty = match &c.parameter.type_annotation {
                Some(t) => cc.type_ref(ctx, &Some(t.clone())),
                None => 0,
            };
            let name = match &*c.parameter.destructuring {
                Expression::QualifiedIdentifier(q) => q.to_identifier_name().map(|x| x.0),
                _ => None,
            };
            match name {
                Some(n) => {
                    if !self.locals.contains_key(&n) {
                        let r = self.alloc();
                        self.locals.insert(n.clone(), Local { reg: Some(r), slot: None, ty: Ty::Any });
                    }
                    self.store_local(&n);
                }
                None => self.code.op(op::POP, 1, 0),
            }
            for d in &c.block.directives { self.statement(cc, ctx, d); }
            self.code.branch(op::JUMP, end);
            self.handlers.push((from, to, target, ty));
        }
        self.code.bind(end);
        let _ = base;
    }
}

pub fn compile(sources: &[Source]) -> Result<Abc, Vec<String>> {
    compile_with(Compiler::new(), sources).map(|cc| cc.abc)
}

/// compiles the sources beside the classes named (`pkg.Name`), which another block of the package defines
pub fn compile_beside(beside: &[String], sources: &[Source]) -> Result<Abc, Vec<String>> {
    let mut cc = Compiler::new();
    cc.beside(beside);
    compile_with(cc, sources).map(|cc| cc.abc)
}

/// compiles the sources into `base`: their code refers to the block's own pool entries, sees its
/// classes by name and those of the package's other blocks (`beside`), and a class the block already
/// has comes back in `merges`
pub fn compile_into(base: Abc, beside: &[String], sources: &[Source]) -> Result<Compiler, Vec<String>> {
    let mut cc = Compiler::new();
    cc.pool = Pool::of(&base);
    for (i, inst) in base.instances.iter().enumerate() {
        let Some(full) = base.multiname_qualified(inst.name) else { continue };
        let (pkg, name) = full.rsplit_once('.').map_or((String::new(), full.clone()), |(p, n)| (p.to_string(), n.to_string()));
        cc.known.push((pkg, name));
        cc.into.insert(full, i);
    }
    cc.beside(beside);
    cc.abc = base;
    compile_with(cc, sources)
}

/// the classes the sources declare, by full name (`pkg.Name`)
pub fn declared(sources: &[Source]) -> Result<Vec<String>, Vec<String>> {
    let mut out = vec![];
    let mut errors = vec![];
    for s in sources {
        let cu = CompilationUnit::new(Some(s.path.clone()), s.text.clone());
        let prog = ParserFacade(&cu, ParserOptions::default()).parse_program();
        for d in cu.diagnostics() { if d.is_error() { errors.push(d.format_english()); } }
        let blocks = prog.packages.iter().map(|p| (p.name.iter().map(|n| n.0.clone()).collect::<Vec<_>>().join("."), &p.block.directives));
        for (pkg, directives) in blocks.chain(std::iter::once((String::new(), &prog.directives))) {
            for d in directives.iter() {
                if let Directive::ClassDefinition(c) = &**d { out.push(if pkg.is_empty() { c.name.0.clone() } else { format!("{pkg}.{}", c.name.0) }); }
            }
        }
    }
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

fn compile_with(mut cc: Compiler, sources: &[Source]) -> Result<Compiler, Vec<String>> {
    let mut parsed = vec![];
    for s in sources {
        let cu = CompilationUnit::new(Some(s.path.clone()), s.text.clone());
        let prog = ParserFacade(&cu, ParserOptions::default()).parse_program();
        for d in cu.diagnostics() { if d.is_error() { cc.errors.push(d.format_english()); } }
        parsed.push((s.path.clone(), prog));
    }
    if !cc.errors.is_empty() { return Err(cc.errors); }
    for (_, prog) in &parsed {
        let blocks = prog.packages.iter().map(|p| (p.name.iter().map(|n| n.0.clone()).collect::<Vec<_>>().join("."), &p.block.directives));
        for (pkg, directives) in blocks.chain(std::iter::once((String::new(), &prog.directives))) {
            for d in directives.iter() {
                if let Directive::ClassDefinition(c) = &**d { cc.known.push((pkg.clone(), c.name.0.clone())); }
            }
        }
    }
    // a file whose class is built on another file's comes after it: the runtime ends, with no error,
    // on a block that defines a class before its base
    let classes_of = |prog: &Rc<Program>| -> Vec<(String, Option<String>)> {
        prog.packages.iter().flat_map(|p| p.block.directives.iter()).chain(prog.directives.iter()).filter_map(|d| match &**d {
            Directive::ClassDefinition(c) => Some((c.name.0.clone(), c.extends_clause.as_ref().and_then(|e| Compiler::type_text(e)).map(|b| b.rsplit('.').next().unwrap_or(&b).to_string()))),
            _ => None,
        }).collect()
    };
    let declared: Vec<Vec<(String, Option<String>)>> = parsed.iter().map(|(_, prog)| classes_of(prog)).collect();
    let mut placed = vec![false; parsed.len()];
    let mut order = Vec::with_capacity(parsed.len());
    fn place(i: usize, declared: &[Vec<(String, Option<String>)>], placed: &mut Vec<bool>, order: &mut Vec<usize>) {
        if placed[i] { return; }
        placed[i] = true;
        for base in declared[i].iter().filter_map(|c| c.1.as_ref()) {
            if let Some(j) = declared.iter().position(|d| d.iter().any(|c| &c.0 == base)) { place(j, declared, placed, order); }
        }
        order.push(i);
    }
    for i in 0..parsed.len() { place(i, &declared, &mut placed, &mut order); }
    for i in order { let (path, prog) = &parsed[i]; cc.program(path, prog); }
    if !cc.errors.is_empty() { return Err(cc.errors); }
    Ok(cc)
}

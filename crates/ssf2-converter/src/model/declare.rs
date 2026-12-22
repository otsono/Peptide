//! What a package declares about itself, read as the data it is.
//!
//! A package's main class registers what it contains (`register("characters", [this.getX()])`),
//! and each registration is a method that returns plain data: the fighter's stats (with the class
//! that runs it and the clip that is its art), its attacks, its projectiles, its items. Those are
//! object and array literals in the code, so they are evaluated here, not pattern-matched: the
//! same reading works for any package that declares itself the same way.

use std::collections::{BTreeMap, BTreeSet};

use super::ast::{Expr, Place, Stmt};
use super::{ClassModel, SourceModel};

/// A declared value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    /// a class, named by the declaration (`classAPI: PichuExt`)
    Class(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
    /// something a declaration computes rather than states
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

/// A fighter, as its package declares it.
#[derive(Clone, Debug)]
pub struct Fighter {
    /// the registration method (`getPichu`)
    pub getter: String,
    /// its stats: `cData`
    pub stats: Value,
    /// its attacks, by animation: `aData`
    pub attacks: Value,
    /// its projectiles, by name: `pData`
    pub projectiles: Value,
    /// its items: `iData`
    pub items: Value,
}

impl Fighter {
    /// the class that runs it
    pub fn class(&self) -> Option<&str> { self.stats.get("classAPI").and_then(|v| v.class()) }
    /// the clip that is its art
    pub fn clip(&self) -> Option<&str> { self.stats.get("linkage_id").and_then(|v| v.str()) }
}

/// Evaluate a declared expression. `env` holds the locals the method assigned before it returns.
pub fn eval(e: &Expr, env: &BTreeMap<u32, Value>) -> Value {
    match e {
        Expr::Null | Expr::Undefined => Value::Null,
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Num(n) => Value::Num(*n),
        Expr::Int(i) => Value::Num(*i as f64),
        Expr::Str(s) => Value::Str(s.clone()),
        Expr::Unary(super::ast::UnOp::Neg, x) => match eval(x, env) { Value::Num(n) => Value::Num(-n), v => v },
        Expr::Name(n) => Value::Class(n.clone()),
        Expr::Local(r) => env.get(r).cloned().unwrap_or(Value::Null),
        Expr::Coerce(_, x) | Expr::Convert(_, x) => eval(x, env),
        Expr::Array(items) => Value::Arr(items.iter().map(|x| eval(x, env)).collect()),
        Expr::Object(kv) => Value::Obj(kv.iter().map(|(k, v)| {
            let key = match eval(k, env) { Value::Str(s) => s, other => format!("{other:?}") };
            (key, eval(v, env))
        }).collect()),
        Expr::New(c, args) if args.is_empty() && matches!(&**c, Expr::Name(n) if n == "Object") => Value::Obj(vec![]),
        Expr::New(c, args) if args.is_empty() && matches!(&**c, Expr::Name(n) if n == "Array") => Value::Arr(vec![]),
        other => Value::Computed(other.to_string()),
    }
}

/// What a method with no arguments returns, evaluated: its straight-line assignments to its own
/// registers, then its return.
pub fn returned(body: &[Stmt]) -> Option<Value> {
    let mut env: BTreeMap<u32, Value> = BTreeMap::new();
    for s in body {
        match s {
            Stmt::Assign(Place::Local(r), e) => { let v = eval(e, &env); env.insert(*r, v); }
            // a list built up a push at a time (`var a = new Array(); a.push({...}); return a;`)
            Stmt::Expr(Expr::Call(callee, args)) => {
                let Expr::Member(o, m) = &**callee else { continue };
                let (Expr::Local(r), "push") = (&**o, m.as_str()) else { continue };
                let items: Vec<Value> = args.iter().map(|a| eval(a, &env)).collect();
                if let Some(Value::Arr(list)) = env.get_mut(r) { list.extend(items); }
            }
            Stmt::Return(Some(e)) => return Some(eval(e, &env)),
            _ => {}
        }
    }
    None
}

impl super::ClassModel {
    /// what an expression over the numbers its fields start as comes to
    fn number(&self, e: &Expr) -> Option<f64> {
        use super::ast::BinOp;
        match e {
            Expr::Num(n) => Some(*n),
            Expr::Int(i) => Some(*i as f64),
            Expr::Coerce(_, x) | Expr::Convert(_, x) => self.number(x),
            Expr::Name(n) => self.number(self.fields.iter().find(|f| f.name == *n)?.default.as_ref()?),
            Expr::Member(o, n) if matches!(**o, Expr::This) => self.number(self.fields.iter().find(|f| f.name == *n)?.default.as_ref()?),
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.number(a)?, self.number(b)?);
                match op { BinOp::Add => Some(a + b), BinOp::Sub => Some(a - b), BinOp::Mul => Some(a * b), BinOp::Div if b != 0.0 => Some(a / b), _ => None }
            }
            _ => None,
        }
    }
}

impl SourceModel {
    /// The package's main class: the one bound to the root timeline's symbol 0.
    pub fn main_class(&self) -> Option<&ClassModel> { self.class_of(0) }

    /// What the main class registers under a kind (`"characters"`): the registration calls its
    /// constructor makes, each resolved to the method it names.
    pub fn registered(&self, kind: &str) -> Vec<(String, Value)> {
        let Some(main) = self.main_class() else { return vec![] };
        let mut out = Vec::new();
        for s in &main.constructor.body {
            let Stmt::Expr(Expr::Call(callee, args)) = s else { continue };
            let named = matches!(&**callee, Expr::Name(n) if n == "register")
                || matches!(&**callee, Expr::Member(o, n) if n == "register" && matches!(**o, Expr::This));
            if !named || args.first() != Some(&Expr::Str(kind.into())) { continue }
            let Some(Expr::Array(items)) = args.get(1) else { continue };
            for it in items {
                let Expr::Call(g, _) = it else { continue };
                let getter = match &**g {
                    Expr::Member(o, n) if matches!(**o, Expr::This) => n.clone(),
                    Expr::Name(n) => n.clone(),
                    _ => continue,
                };
                let Some(m) = main.methods.iter().find(|m| m.name == getter) else { continue };
                if let Some(v) = returned(&m.function.body) { out.push((getter, v)); }
            }
        }
        out
    }

    /// What the main class registers under a kind as a plain value (`register("stage", Cls)`,
    /// `register("id", "name")`), evaluated: the first registration of that kind.
    pub fn declared(&self, kind: &str) -> Option<Value> {
        let main = self.main_class()?;
        main.constructor.body.iter().find_map(|s| {
            let Stmt::Expr(Expr::Call(callee, args)) = s else { return None };
            let named = matches!(&**callee, Expr::Name(n) if n == "register")
                || matches!(&**callee, Expr::Member(o, n) if n == "register" && matches!(**o, Expr::This));
            if !named || args.first() != Some(&Expr::Str(kind.into())) { return None }
            Some(eval(args.get(1)?, &BTreeMap::new()))
        })
    }

    /// The stage the package declares: the class it registers as its stage, and the clip that is
    /// the whole stage (the package format links it `stage_<id>`, by the id the package
    /// registers), as (class, clip linkage, clip symbol).
    pub fn stage(&self) -> Option<(String, String, u16)> {
        let class = self.declared("stage")?.class()?.to_string();
        let class = self.classes.get(&class).map(|c| c.name.clone())
            .or_else(|| self.classes.values().find(|c| super::super::compile::short(&c.name) == class).map(|c| c.name.clone()))?;
        let clip = format!("stage_{}", self.declared("id")?.str()?);
        let sym = self.symbol_of(&clip)?;
        Some((class, clip, sym))
    }

    /// projectile declarations with what each one's own class states of it (`getOwnStats`, and its boxes
    /// in `getAttackStats`) wherever the declaration says nothing: one can be declared by its class alone
    fn with_class_stats(&self, projectiles: Value) -> Value {
        let Value::Obj(list) = projectiles else { return projectiles };
        Value::Obj(list.into_iter().map(|(name, d)| {
            let Value::Obj(mut kv) = d else { return (name, d) };
            let class = kv.iter().find(|(k, _)| k == "classAPI").and_then(|(_, v)| v.class())
                .and_then(|c| self.classes.get(c).or_else(|| self.classes.values().find(|k| super::super::compile::short(&k.name) == super::super::compile::short(c))));
            // (by the source's names, or the converter's for them)
            for getter in ["getOwnStats", "ownStats", "getAttackStats", "attackStats"] {
                let Some(c) = class else { continue };
                let Some(m) = c.methods.iter().find(|m| m.name == getter && !m.is_static) else { continue };
                let Some(Expr::Object(stated)) = m.function.body.iter().find_map(|s| match s { Stmt::Return(Some(e)) => Some(e), _ => None }) else { continue };
                for (k, e) in stated {
                    let Expr::Str(k) = k else { continue };
                    if kv.iter().any(|(had, _)| had == k) { continue }
                    let v = match eval(e, &BTreeMap::new()) { Value::Computed(_) => match c.number(e) { Some(n) => Value::Num(n), None => continue }, v => v };
                    kv.push((k.clone(), v));
                }
            }
            (name, Value::Obj(kv))
        }).collect())
    }

    /// The fighters the package declares.
    pub fn fighters(&self) -> Vec<Fighter> {
        self.registered("characters").into_iter().map(|(getter, v)| Fighter {
            getter,
            stats: v.get("cData").cloned().unwrap_or(Value::Null),
            attacks: v.get("aData").cloned().unwrap_or(Value::Null),
            projectiles: self.with_class_stats(v.get("pData").cloned().unwrap_or(Value::Null)),
            items: v.get("iData").cloned().unwrap_or(Value::Null),
        }).collect()
    }

    /// The names the package's code writes: every string it states whole and every class it makes
    /// one of (`new Border()`), and every string it puts at the front of a name it builds
    /// (`"spark" + n`). The registrations say what the
    /// package holds and a fighter's own stats say what it is (its art, its picture, its emblem),
    /// both to whatever shows the fighter, so a name written only there is not one the code asks
    /// for.
    pub fn names_written(&self) -> (BTreeSet<String>, BTreeSet<String>) {
        let own: BTreeSet<(String, String)> = self.fighters().iter()
            .flat_map(|f| f.stats.entries().iter().filter_map(|(k, v)| Some((k.clone(), v.str()?.to_string()))).collect::<Vec<_>>())
            .collect();
        let mut whole: BTreeMap<String, i64> = BTreeMap::new();
        let mut fronts = BTreeSet::new();
        let none = BTreeMap::new();
        let mut see = |e: &Expr| match e {
            Expr::Str(s) => *whole.entry(s.clone()).or_default() += 1,
            Expr::New(c, _) => if let Expr::Name(n) | Expr::Member(_, n) = &**c { *whole.entry(n.clone()).or_default() += 1 },
            // (the fighter's stats are built again wherever a part of its declaration is handed out)
            Expr::Object(kv) => for (k, v) in kv {
                if let (Value::Str(k), Value::Str(v)) = (eval(k, &none), eval(v, &none)) {
                    if own.contains(&(k, v.clone())) { *whole.entry(v).or_default() -= 1 }
                }
            },
            Expr::Binary(super::ast::BinOp::Add, a, _) => if let Expr::Str(s) = &**a {
                if !s.is_empty() { fronts.insert(s.clone()); }
            },
            _ => {}
        };
        let main = self.main_class().map(|c| c.name.as_str());
        for c in self.classes.values() {
            for m in &c.methods { super::ast::walk_exprs(&m.function.body, &mut see) }
            if Some(c.name.as_str()) != main { super::ast::walk_exprs(&c.constructor.body, &mut see) }
            super::ast::walk_exprs(&c.static_init.body, &mut see);
            for d in c.fields.iter().filter_map(|f| f.default.as_ref()) { d.walk(&mut see) }
        }
        for sc in &self.scripts { super::ast::walk_exprs(&sc.body, &mut see) }
        (whole.into_iter().filter(|(_, n)| *n > 0).map(|(s, _)| s).collect(), fronts)
    }

    /// The package's own classes that extend `root` somewhere up their chain (a stage's class,
    /// found by what it extends rather than by any name it carries).
    pub fn descendants(&self, root: &str) -> Vec<&ClassModel> {
        self.classes.values().filter(|c| {
            super::super::compile::short(&c.name) != root
                && self.supers(&c.name).iter().any(|s| super::super::compile::short(s) == root)
        }).collect()
    }

    /// Each of the package's own classes under one of `roots`, with its kind: the class directly
    /// under the root that it reaches (an enemy, a platform). The api layer itself (the roots and
    /// the kinds directly beneath them) describes the hierarchy and is not content.
    pub fn kinds_under(&self, roots: &[&str]) -> Vec<(String, String)> {
        let short = |n: &str| super::super::compile::short(n).to_string();
        let kinds: std::collections::BTreeSet<String> = self.classes.values()
            .filter(|c| roots.contains(&short(&c.super_name).as_str())).map(|c| short(&c.name)).collect();
        let mut out = Vec::new();
        for c in self.classes.values() {
            let name = short(&c.name);
            if roots.contains(&name.as_str()) || kinds.contains(&name) { continue }
            let chain: Vec<String> = std::iter::once(c.name.clone()).chain(self.supers(&c.name)).map(|n| short(&n)).collect();
            if let Some(i) = chain.iter().position(|n| roots.contains(&n.as_str())) {
                if i >= 1 { out.push((name, chain[i - 1].clone())); }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The symbol a class is bound to.
    pub fn symbol_of(&self, class: &str) -> Option<u16> {
        self.symbols.iter().find(|(_, c)| c.as_str() == class).map(|(id, _)| *id)
    }

    /// A fighter clip's animations, as its timeline states them: each label, the frame it is on,
    /// and the clip placed there as `stance` (the animation's own clip, and its class).
    pub fn animations(&self, clip: &str) -> Vec<Animation> {
        let Some(sym) = self.symbol_of(clip) else { return vec![] };
        let Some(sprite) = self.sprites.get(&sym) else { return vec![] };
        sprite.labels.iter().map(|(frame, label)| {
            let stance = sprite.frames.get(*frame).and_then(|placed| placed.iter().find(|p| p.name.as_deref() == Some("stance")));
            Animation {
                label: label.clone(),
                frame: *frame,
                stance_symbol: stance.map(|p| p.char_id),
                stance_class: stance.and_then(|p| self.symbols.get(&p.char_id).cloned()),
            }
        }).collect()
    }
}

/// One animation of a fighter clip.
#[derive(Clone, Debug)]
pub struct Animation {
    pub label: String,
    /// the root timeline's frame the label is on (0-based)
    pub frame: usize,
    pub stance_symbol: Option<u16>,
    pub stance_class: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::ast::{BinOp, Function};
    use super::super::MethodModel;

    fn method(name: &str, body: Vec<Stmt>) -> MethodModel {
        MethodModel { name: name.into(), kind: super::super::MethodKind::Method, is_static: false,
            function: Function { params: vec![], rest: false, return_type: None, local_names: vec![], activation: vec![], body } }
    }
    fn s(v: &str) -> Expr { Expr::Str(v.into()) }
    fn call(name: &str, args: Vec<Expr>) -> Expr { Expr::Call(Box::new(Expr::Member(Box::new(Expr::This), name.into())), args) }

    #[test]
    fn a_projectile_its_class_alone_describes_is_declared_by_it() {
        let mut model = SourceModel::empty();
        let mut star = ClassModel::empty("Star");
        star.fields.push(super::super::Field { name: "FLIES".into(), is_static: false, is_const: false, type_name: None, default: Some(Expr::Int(14)) });
        star.methods.push(method("getOwnStats", vec![Stmt::Return(Some(Expr::Object(vec![
            (s("xspeed"), Expr::Int(15)), (s("width"), Expr::Int(27)),
            (s("time_max"), Expr::Binary(BinOp::Add, Box::new(Expr::Name("FLIES".into())), Box::new(Expr::Int(1)))),
        ])))]));
        star.methods.push(method("getAttackStats", vec![Stmt::Return(Some(Expr::Object(vec![(s("attack_idle"), Expr::Object(vec![(s("damage"), Expr::Int(12))]))])))]));
        model.classes.insert("Star".into(), star);
        let said = model.with_class_stats(Value::Obj(vec![("star".into(), Value::Obj(vec![("classAPI".into(), Value::Class("Star".into())), ("width".into(), Value::Num(30.0))]))]));
        let star = said.get("star").unwrap();
        let num = |k: &str| match star.get(k) { Some(Value::Num(n)) => Some(*n), _ => None };
        assert_eq!((num("xspeed"), num("time_max"), num("width")), (Some(15.0), Some(15.0), Some(30.0)));
        assert!(star.get("attack_idle").is_some());
    }

    #[test]
    fn a_name_is_written_where_the_code_asks_for_it_and_not_where_a_fighter_says_what_it_is() {
        let stats = || Expr::Object(vec![
            (s("linkage_id"), s("bolt")), (s("thumbnail"), s("bolt_face")), (s("seriesIcon"), s("crest")), (s("finalSmashCutin"), s("flash")),
        ]);
        let mut model = SourceModel::empty();
        let mut main = ClassModel::empty("Main");
        // the package registers a fighter and the clips it holds
        main.constructor.body = vec![
            Stmt::Expr(call("register", vec![s("characters"), Expr::Array(vec![call("getBolt", vec![])])])),
            Stmt::Expr(call("register", vec![s("resources"), Expr::Object(vec![(s("movieclips"), Expr::Array(vec![s("left_in_the_library")]))])])),
        ];
        main.methods.push(method("getBolt", vec![Stmt::Return(Some(Expr::Object(vec![
            (s("cData"), stats()),
            (s("aData"), Expr::Object(vec![(s("a"), Expr::Object(vec![(s("effect_id"), s("hit_star"))]))])),
        ])))]));
        let mut ext = ClassModel::empty("BoltExt");
        ext.methods.push(method("getOwnStats", vec![Stmt::Return(Some(stats()))]));
        ext.methods.push(method("frame3", vec![
            Stmt::Expr(call("attachEffect", vec![s("dash_dust")])),
            Stmt::Expr(call("show", vec![Expr::Binary(BinOp::Add, Box::new(s("score_")), Box::new(Expr::Local(1)))])),
            Stmt::Expr(call("addChild", vec![Expr::New(Box::new(Expr::Name("Border".into())), vec![])])),
            // its cut-in, asked for by its own code as well as declared
            Stmt::Expr(call("attachEffect", vec![s("flash")])),
        ]));
        model.symbols.insert(0, "Main".into());
        model.classes.insert("Main".into(), main);
        model.classes.insert("BoltExt".into(), ext);

        let (whole, fronts) = model.names_written();
        for asked in ["dash_dust", "hit_star", "Border", "flash"] { assert!(whole.contains(asked), "{asked} is asked for: {whole:?}"); }
        for stated in ["bolt_face", "crest", "bolt", "left_in_the_library"] { assert!(!whole.contains(stated), "{stated} is only declared: {whole:?}"); }
        assert_eq!(fronts, BTreeSet::from(["score_".to_string()]));
    }
}

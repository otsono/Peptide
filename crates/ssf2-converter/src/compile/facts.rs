//! What a whole project's code asks, read once before any of it is written.
//!
//! A fighter's script, its projectiles' and its items' are written one at a time, but what one may
//! leave out depends on all of them: a name nothing writes always reads the same, a method no other
//! object calls needs no publishing. Every class the project's objects may run is read, so a name
//! counted here is one some code may use, and one that is not is one none does.

use std::collections::BTreeSet;

use super::short;
use crate::model::ast::{walk_exprs, Expr, Place, Stmt};
use crate::model::ClassModel;

impl std::fmt::Display for Names {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "[{}{}]", self.named.iter().cloned().collect::<Vec<_>>().join(", "), if self.any { ", any" } else { "" })
    }
}

/// names some code uses as text, and whether any of them is worked out as it runs (it may then be
/// any name)
#[derive(Clone, Debug, Default)]
pub struct Names { pub named: BTreeSet<String>, pub any: bool }

impl Names {
    pub fn has(&self, n: &str) -> bool { self.any || self.named.contains(n) }
    fn add(&mut self, e: Option<&Expr>) {
        match e {
            Some(Expr::Str(s)) => { self.named.insert(s.clone()); }
            Some(Expr::Coerce(_, x) | Expr::Convert(_, x)) => self.add(Some(x)),
            Some(Expr::Cond(_, a, b)) => { self.add(Some(a)); self.add(Some(b)); }
            _ => self.any = true,
        }
    }
    /// the keys of a record written in place; any, for one worked out as it runs
    fn keys(&mut self, e: Option<&Expr>) {
        match e {
            Some(Expr::Object(kv)) => for (k, _) in kv { self.add(Some(k)); },
            Some(Expr::Coerce(_, x)) => self.keys(Some(x)),
            _ => self.any = true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// what is asked of an object that is not the one whose code runs: its methods called, its
    /// fields read and written
    pub calls: BTreeSet<String>,
    pub gets: BTreeSet<String>,
    pub sets: BTreeSet<String>,
    /// a fighter's variables kept by name
    pub shared_read: Names,
    pub shared_written: Names,
    /// the ones only ever set to a record written in place, or to nothing
    pub shared_records: BTreeSet<String>,
    /// a fighter's stats
    pub stats_read: Names,
    pub stats_written: Names,
    /// a box's stats
    pub boxes_read: Names,
    pub boxes_written: Names,
    /// every name a record is written with, in place or a field at a time
    pub record_keys: BTreeSet<String>,
    /// what any record is given under the names a hit is heard and seen as (`hitbox_stats.jsonc`
    /// `named`): `(stat, name)`
    pub hits_named: BTreeSet<(String, String)>,
    /// the labels code sends another object's clip to, by the class whose code does (none: worked
    /// out as it runs)
    pub jumps: BTreeSet<(String, Option<String>)>,
    /// the stats some code writes on a projectile
    pub shots_written: Names,
    /// whether any code makes an item for a fighter to hold, asks for the last projectile fired, or
    /// makes an object again from the stats another exported
    pub makes_items: bool,
    pub asks_last_shot: bool,
    pub exports_stats: bool,
    /// whether any code turns a fighter metal
    pub turns_metal: bool,
}

impl Facts {
    /// the facts of a project whose code is these classes (the API's own, which every package carries
    /// a copy of, are not the project's)
    pub fn of<'a>(runtime: &super::Runtime, classes: impl IntoIterator<Item = &'a ClassModel>) -> Facts {
        let mut f = Facts::default();
        let mut other = BTreeSet::new();
        for c in classes.into_iter().filter(|c| !runtime.provides(&c.name)) { f.read(c, &mut other); }
        if f.shared_written.any { f.shared_records.clear(); }
        f.shared_records.retain(|n| !other.contains(n));
        f
    }

    /// the name a fighter keeps and publishes a shared value under, where no code names one as it
    /// runs (they are then all in one map): its own, kept clear of the members other code asks for
    pub fn shared_name(&self, k: &str) -> Option<String> {
        if self.shared_read.any || self.shared_written.any { return None }
        let id = crate::compile::ident(k);
        Some(if self.calls.contains(k) || self.gets.contains(k) || self.sets.contains(k) { format!("{id}Shared") } else { id })
    }

    /// whether any code writes a box's stat: a record worked out as it runs has it where some record
    /// is written with it
    pub fn writes_box(&self, k: &str) -> bool { self.boxes_written.named.contains(k) || (self.boxes_written.any && self.record_keys.contains(k)) }

    /// whether any code reads a box's stat, of a box it asks or of the one an event tells of
    pub fn reads_box(&self, k: &str) -> bool { self.boxes_read.has(k) || self.gets.contains(k) }

    /// (`other`: the shared names set to anything but a record)
    fn read(&mut self, c: &ClassModel, other: &mut BTreeSet<String>) {
        let own = itself_fields(c);
        let me = |e: &Expr| match e {
            Expr::This | Expr::ScopeOf(_) => true,
            Expr::Member(t, f) => matches!(**t, Expr::This) && own.contains(f),
            Expr::Name(f) => own.contains(f),
            e => is_itself(e, c),
        };
        for body in bodies(c) {
            walk_exprs(body, &mut |e| match e {
                Expr::Call(g, a) => {
                    let (on, n) = match &**g { Expr::Member(o, n) => (Some(&**o), n), Expr::Name(n) => (None, n), _ => return };
                    if on.is_some_and(|o| !me(o)) { self.calls.insert(n.clone()); }
                    let clip = |o: &Expr| matches!(o, Expr::Call(g, _) if matches!(&**g, Expr::Member(w, s) if matches!(s.as_str(), "stanceClip" | "getStanceMC" | "getMC") && !me(w)));
                    if on.is_some_and(|o| (matches!(n.as_str(), "playFrame" | "stancePlayFrame") && !me(o)) || (matches!(n.as_str(), "gotoAndStop" | "gotoAndPlay") && clip(o))) {
                        self.jumps.insert((c.name.clone(), match a.first() { Some(Expr::Str(l)) => Some(l.clone()), _ => None }));
                    }
                    match n.as_str() {
                        "sharedVar" => self.shared_read.add(a.first()),
                        "setSharedVar" => {
                            self.shared_written.add(a.first());
                            let mut v = a.get(1);
                            while let Some(Expr::Coerce(_, x)) = v { v = Some(x); }
                            if let Some(Expr::Str(n)) = a.first() { match v {
                                Some(Expr::Object(_)) => { self.shared_records.insert(n.clone()); }
                                Some(Expr::Null | Expr::Undefined) => {}
                                _ => { other.insert(n.clone()); }
                            } }
                        }
                        "getCharacterStat" => self.stats_read.add(a.first()),
                        "updateCharacterStats" => self.stats_written.keys(a.first()),
                        "getHitboxStat" => self.boxes_read.add(a.get(1)),
                        "updateHitboxStats" => self.boxes_written.keys(a.get(1)),
                        "setMetalStatus" => self.turns_metal = true,
                        "updateProjectileStats" => self.shots_written.keys(a.first()),
                        "makePickup" | "generateItem" | "makeFighterPickup" | "generateCharacterItem" => self.makes_items = true,
                        "getCurrentProjectile" => self.asks_last_shot = true,
                        "exportStats" => self.exports_stats = true,
                        _ => {}
                    }
                }
                Expr::Object(kv) => for (k, v) in kv { if let Expr::Str(k) = k { self.record_keys.insert(k.clone()); self.named(k, v); } },
                Expr::Member(o, n) if !me(o) => { self.gets.insert(n.clone()); }
                Expr::Index(o, n) if !me(o) => if let Expr::Str(n) = &**n { self.gets.insert(n.clone()); },
                Expr::Assign(p, _) => if let Place::Member(o, n) | Place::Index(o, Expr::Str(n)) = &**p { if !me(o) { self.sets.insert(n.clone()); } },
                _ => {}
            });
            assigned(body, &mut |p, v| if let Place::Member(o, n) | Place::Index(o, Expr::Str(n)) = p { self.record_keys.insert(n.clone()); self.named(n, v); if !me(o) { self.sets.insert(n.clone()); } });
        }
    }

    fn named(&mut self, k: &str, v: &Expr) {
        if let Expr::Str(v) = v { if !v.is_empty() && crate::mappings::character_hitbox_stats().named.iter().any(|n| n.ssf2_key == k) { self.hits_named.insert((k.into(), v.clone())); } }
    }
}

/// the sounds and the effects the boxes of a package's code name their hits by, by the stat each is
/// under: `(stat, name)`
pub fn hits_named<'a>(classes: impl IntoIterator<Item = &'a ClassModel>) -> BTreeSet<(String, String)> {
    let mut f = Facts::default();
    for c in classes { for body in bodies(c) { walk_exprs(body, &mut |e| if let Expr::Object(kv) = e { for (k, v) in kv { if let Expr::Str(k) = k { f.named(k, v); } } }); } }
    f.hits_named
}

fn bodies(c: &ClassModel) -> impl Iterator<Item = &Vec<Stmt>> {
    c.methods.iter().map(|m| &m.function.body).chain([&c.constructor.body, &c.static_init.body])
}

/// every assignment that is a statement, those of the closures a body makes too
pub fn assigned(list: &[Stmt], f: &mut dyn FnMut(&Place, &Expr)) {
    super::native::walk(list, &mut |s| if let Stmt::Assign(p, v) = s { f(p, v) });
    let mut inner: Vec<&crate::model::ast::Function> = Vec::new();
    fn closures<'e>(e: &'e Expr, out: &mut Vec<&'e crate::model::ast::Function>) {
        if let Expr::Function(g) = e { out.push(g); }
        for c in e.children() { closures(c, out); }
    }
    fn over<'e>(list: &'e [Stmt], out: &mut Vec<&'e crate::model::ast::Function>) {
        for s in list { for e in s.exprs() { closures(e, out); } for b in s.blocks() { over(b, out); } }
    }
    over(list, &mut inner);
    for g in inner { assigned(&g.body, f); }
}

/// whether a value is the object a clip's code runs as: what the API answers for the clip itself.
/// a clip that asks for its projectile, item or enemy is that one's, and the fighter it asks for is
/// another object
fn is_itself(e: &Expr, c: &ClassModel) -> bool {
    match e {
        Expr::Coerce(_, x) | Expr::Convert(_, x) => is_itself(x, c),
        Expr::Binary(crate::model::ast::BinOp::As, x, _) => is_itself(x, c),
        Expr::Call(f, a) => match (&**f, a.as_slice()) {
            (Expr::Member(_, m), [x, ..]) if matches!(m.as_str(), "cast" | "cast_") => is_itself(x, c),
            (Expr::Member(k, m), [Expr::This]) if matches!(&**k, Expr::Name(n) if short(n) == "PeptideAPI") =>
                matches!(m.as_str(), "getProjectile" | "getItem" | "getEnemy") || (m == "getCharacter" && !another_objects(c)),
            _ => false,
        },
        _ => false,
    }
}

fn another_objects(c: &ClassModel) -> bool {
    let mut is = false;
    for b in bodies(c) {
        walk_exprs(b, &mut |e| if let Expr::Call(g, a) = e {
            if matches!(a.as_slice(), [Expr::This]) && matches!(&**g, Expr::Member(_, m) if matches!(m.as_str(), "getProjectile" | "getItem" | "getEnemy")) { is = true }
        });
    }
    is
}

/// the fields of a class that only ever hold the object its code runs as
fn itself_fields(c: &ClassModel) -> BTreeSet<String> {
    let (mut yes, mut no) = (BTreeSet::new(), BTreeSet::new());
    for b in bodies(c) {
        assigned(b, &mut |p, v| if let Place::Member(Expr::This, f) | Place::Name(f) = p {
            if is_itself(v, c) { yes.insert(f.clone()); } else if !matches!(v, Expr::Null | Expr::Undefined) { no.insert(f.clone()); }
        });
    }
    yes.retain(|f| !no.contains(f));
    yes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ast::Function;

    fn name(n: &str) -> Box<Expr> { Box::new(Expr::Name(n.into())) }
    fn text(s: &str) -> Expr { Expr::Str(s.into()) }
    fn on(o: Expr, m: &str, a: Vec<Expr>) -> Expr { Expr::Call(Box::new(Expr::Member(Box::new(o), m.into())), a) }
    fn mine(f: &str) -> Expr { Expr::Member(Box::new(Expr::This), f.into()) }
    fn read(body: Vec<Stmt>) -> Facts {
        let f = Function { params: vec![], rest: false, return_type: None, local_names: vec![], activation: vec![], body };
        let none = Function { body: vec![], ..f.clone() };
        let c = ClassModel { name: "clip".into(), super_name: "MovieClip".into(), block: 0, symbol: None, fields: vec![], methods: vec![],
            constructor: f, static_init: none, frame_scripts: vec![], unreadable: vec![] };
        let mut facts = Facts::default();
        facts.read(&c, &mut BTreeSet::new());
        facts
    }

    #[test]
    fn a_call_through_the_field_that_holds_the_object_itself_asks_nothing_of_another() {
        let it = on(*name("PeptideAPI"), "getCharacter", vec![Expr::This]);
        let f = read(vec![
            Stmt::Assign(Place::Member(Expr::This, "self".into()), it),
            Stmt::Expr(on(mine("self"), "hurtSelf", vec![Expr::Int(1)])),
            Stmt::Expr(on(mine("bolt"), "fade", vec![])),
            Stmt::Assign(Place::Member(mine("bolt"), "size".into()), Expr::Int(2)),
        ]);
        assert!(f.calls.contains("fade") && !f.calls.contains("hurtSelf"));
        assert!(f.sets.contains("size"));
    }

    #[test]
    fn a_name_worked_out_as_it_runs_may_be_any() {
        let f = read(vec![Stmt::Expr(on(mine("a"), "setSharedVar", vec![text("used"), Expr::Bool(true)]))]);
        assert!(f.shared_written.has("used") && !f.shared_written.has("other"));
        let f = read(vec![Stmt::Expr(on(mine("a"), "setSharedVar", vec![Expr::Local(1), Expr::Bool(true)]))]);
        assert!(f.shared_written.has("other"));
        let f = read(vec![Stmt::Expr(on(mine("a"), "updateCharacterStats", vec![Expr::Object(vec![(text("weight"), Expr::Int(3))])]))]);
        assert!(f.stats_written.has("weight") && !f.stats_written.has("stamina"));
    }
}

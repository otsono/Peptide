//! What a fighter's code asks of the attack it is in (`attackStat`, `attackWrite`, `playSoundOf`),
//! written as what the answer is: the value its attacks declare where the code only runs in ones
//! that declare the same, else the animation's metadata, else a container where its code changes it.

use std::collections::{BTreeMap, BTreeSet};

use super::Piece;
use crate::compile::attack_calls::calls;
use crate::compile;
use crate::model::declare::Value;

pub struct Attacks<'a> {
    pub attacks: &'a Value,
    pub pieces: &'a [Piece],
    /// each stat some code writes and some reads, and the attacks whose own frames write it (none
    /// named: a function of its does, in whichever attack it is)
    written: BTreeMap<String, Option<BTreeSet<String>>>,
}

/// where a piece of code runs: the attacks whose clip it is on ("" for an animation that is none)
pub type In = Option<BTreeSet<String>>;

const META: &str = "self.getAnimationStatsMetadata()";

impl<'a> Attacks<'a> {
    pub fn new(attacks: &'a Value, pieces: &'a [Piece], code: &[(In, &str)]) -> Self {
        let mut read = BTreeSet::new();
        let mut written: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
        for (at, t) in code {
            calls(t, "attackStat", &mut |a| { if let Some(k) = text(a.first()) { read.insert(k); } None });
            calls(t, "attackWrite", &mut |a| {
                if let Some(k) = text(a.first()) {
                    let e = written.entry(k).or_insert_with(|| Some(BTreeSet::new()));
                    match (e.as_mut(), at) { (Some(s), Some(l)) => s.extend(l.iter().cloned()), _ => *e = None }
                }
                None
            });
        }
        written.retain(|k, _| read.contains(k) && !SOUNDS_END.contains(&k.as_str()));
        Attacks { attacks, pieces, written }
    }

    pub fn of_clip(&self, sym: u16) -> In { Some(self.labels(|p| p.sym == sym)) }
    pub fn of_anim(&self, anim: &str) -> In { Some(self.labels(|p| p.fm_name == anim)) }
    fn labels(&self, is: impl Fn(&Piece) -> bool) -> BTreeSet<String> {
        let own = self.pieces.iter().any(|p| is(p) && !p.borrowed);
        self.pieces.iter().filter(|p| is(p) && !(own && p.borrowed)).map(|p| if self.attacks.get(&p.label).is_some() { p.label.clone() } else { String::new() }).collect()
    }

    fn declares(&self, attack: &str, k: &str) -> String {
        self.attacks.get(attack).and_then(|a| a.get(k)).and_then(super::native_fighter::plain).unwrap_or_else(|| "null".into())
    }

    fn declared(&self, k: &str, at: &In) -> Option<String> {
        let Some(at) = at else {
            // (one no attack declares is nothing anywhere)
            return (!self.attacks.entries().iter().any(|(_, a)| a.get(k).and_then(super::native_fighter::plain).is_some())).then(|| "null".into());
        };
        let all: BTreeSet<String> = at.iter().map(|a| self.declares(a, k)).collect();
        if all.len() == 1 { all.into_iter().next() } else { None }
    }

    fn read(&self, k: &str, at: &In) -> String {
        let plain = self.declared(k, at).unwrap_or_else(|| format!("{META}.{k}"));
        match (self.written.get(k), at) {
            (None, _) => plain,
            (Some(None), _) => format!("{}.get()", kept(k)),
            (Some(Some(by)), Some(at)) if at.iter().all(|a| by.contains(a)) => format!("{}.get()", kept(k)),
            (Some(Some(by)), Some(at)) if at.iter().all(|a| !by.contains(a)) => plain,
            (Some(Some(by)), _) => {
                let test: Vec<String> = by.iter().map(|a| format!("{META}.attack == {}", compile::quote(a))).collect();
                format!("({} ? {}.get() : {plain})", test.join(" || "), kept(k))
            }
        }
    }

    /// whether a sound (or voice) played there stops as its attack ends
    fn ends(&self, voice: bool, at: &In) -> bool {
        at.as_ref().is_some_and(|at| at.iter().any(|a| self.declares(a, SOUNDS_END[voice as usize]) == "true"))
    }

    /// the containers its written stats are kept in
    pub fn fields(&self) -> Vec<String> { self.written.keys().map(|k| format!("var {} = self.makeObject(null);", kept(k))).collect() }

    /// what the first frame of each attack that writes one puts them at: what it declares
    pub fn starts(&self) -> BTreeMap<String, String> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for p in self.pieces.iter().filter(|p| p.from == 1 && p.head == 0 && self.attacks.get(&p.label).is_some()) {
            for (k, by) in &self.written {
                if by.as_ref().is_some_and(|b| !b.contains(&p.label)) { continue }
                let l = format!("{}.set({});", kept(k), self.declares(&p.label, k));
                let e = out.entry(p.fm_name.clone()).or_default();
                if !e.contains(&l) { e.push(l); }
            }
        }
        out.into_iter().map(|(a, l)| (a, l.join("\n"))).collect()
    }

    pub fn resolve(&self, code: &str, at: &In) -> String {
        let numbered = crate::re!(r#"^"(attackSound|attackVoice)" \+ Std\.int\(Math\.max\(1, (.*)\)\) \+ "_id"$"#);
        let t = calls(code, "attackStat", &mut |a| {
            if let Some(k) = text(a.first()) { return Some(self.read(&k, at)) }
            let c = numbered.captures(a.first()?)?;
            let mut all: BTreeSet<u32> = BTreeSet::new();
            for (_, a) in self.attacks.entries() { for (k, _) in a.entries() { if let Some(i) = k.strip_prefix(&c[1]).and_then(|r| r.strip_suffix("_id")).and_then(|r| r.parse().ok()) { all.insert(i); } } }
            let ids: Vec<String> = (1..=all.last().copied().unwrap_or(0)).map(|i| self.read(&format!("{}{i}_id", &c[1]), at)).collect();
            let mut ids = ids;
            while ids.last().is_some_and(|l| l == "null") { ids.pop(); }
            Some(format!("[{}][{} - 1]", ids.join(", "), &c[2]))
        });
        let t = calls(&t, "attackWrite", &mut |a| {
            let k = text(a.first())?;
            let v = a.get(1)?.trim();
            if self.written.contains_key(&k) { return Some(format!("{}.set({v})", kept(&k))) }
            // (a sound that was to stop with the attack, let play on)
            if SOUNDS_END.contains(&k.as_str()) && v == "false" && at.as_ref().is_some_and(|at| at.iter().any(|x| self.declares(x, &k) == "true")) { return Some("soundsToEnd.set([])".into()) }
            Some(String::new())
        });
        // (a value kept only to be handed to the call right after it)
        calls(&t, "playSoundOf", &mut |a| {
            let id = a.first()?.trim();
            let voice = a.get(1).is_some_and(|v| v.trim() == "true");
            if id == "null" { return Some("null".into()) }
            let ends = self.ends(voice, at);
            let play = |id: &str| if ends { format!("playToEnd({id})") } else { format!("AudioClip.play(self.getResource().getContent({id}))") };
            let sure = id.starts_with('"') || (id.starts_with('[') && !id.contains("null")) || !id.contains(META);
            Some(if sure { play(id) } else { format!("({id} == null ? null : {})", play(id)) })
        })
    }
}

/// what says a sound, or a voice, stops as the attack that played it ends
const SOUNDS_END: [&str; 2] = ["cancelSoundOnEnd", "cancelVoiceOnEnd"];

fn kept(k: &str) -> String {
    let mut c = k.chars();
    format!("attack{}{}", c.next().map(|x| x.to_uppercase().to_string()).unwrap_or_default(), c.as_str())
}

fn text(a: Option<&String>) -> Option<String> {
    let t = a?.trim().strip_prefix('"')?.strip_suffix('"')?;
    (!t.contains('"')).then(|| t.to_string())
}

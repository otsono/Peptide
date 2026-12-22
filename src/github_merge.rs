//! two people's changes to one file put together. each is told from where the file was the last time
//! both had it the same (`base`): what only one side changed is taken from that side, and what both
//! changed differently is left to be chosen (`picks`).
//!
//! - an entity is put together by animation: one that only they changed is theirs, with the layers,
//!   keyframes and symbols it shows, and the same for what is not an animation (its settings).
//! - a script or any other text is put together by line.
//! - anything else is one side's or the other's whole.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// what an entity keeps outside its animations, as one thing to choose
pub const SETTINGS: &str = "";
const PARTS: [&str; 4] = ["animations", "layers", "keyframes", "symbols"];

/// one side's choice for what both changed
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick { Mine, Theirs }

/// the file put together, and what in it both changed and nobody has chosen yet (an animation's name,
/// `SETTINGS`, or the file's own path for a file that is chosen whole). with anything left to choose
/// the file is not written: `bytes` is then none.
pub struct Merged { pub bytes: Option<Vec<u8>>, pub left: Vec<String> }

pub fn file(path: &str, base: Option<&[u8]>, mine: Option<&[u8]>, theirs: Option<&[u8]>, picks: &BTreeMap<String, Pick>) -> Merged {
    let whole = || match picks.get(path) {
        Some(Pick::Mine) => Merged { bytes: mine.map(<[u8]>::to_vec), left: vec![] },
        Some(Pick::Theirs) => Merged { bytes: theirs.map(<[u8]>::to_vec), left: vec![] },
        None => Merged { bytes: None, left: vec![path.to_string()] },
    };
    let (Some(m), Some(t)) = (mine, theirs) else { return whole() };      // (one side took the file away)
    if path.ends_with(".entity") {
        let read = |b: &[u8]| serde_json::from_slice::<Value>(b).ok().filter(Value::is_object);
        if let (Some(mv), Some(tv)) = (read(m), read(t)) {
            let (out, left) = entity(base.and_then(read).as_ref(), &mv, &tv, picks);
            if !left.is_empty() { return Merged { bytes: None, left } }
            return Merged { bytes: serde_json::to_string_pretty(&out).ok().map(String::into_bytes), left };
        }
        return whole();
    }
    if let (Ok(b), Ok(m), Ok(t)) = (std::str::from_utf8(base.unwrap_or_default()), std::str::from_utf8(m), std::str::from_utf8(t)) {
        if let Ok(text) = diffy::merge(b, m, t) { return Merged { bytes: Some(text.into_bytes()), left: vec![] } }
    }
    whole()
}

/// an entity with their changes put into mine. returns it with what is left to choose. an animation is the same one on
/// each side by its id (else by its name), so one renamed there and edited here is both: only what both sides changed
/// is asked about, by the name it has here
pub fn entity(base: Option<&Value>, mine: &Value, theirs: &Value, picks: &BTreeMap<String, Pick>) -> (Value, Vec<String>) {
    let list = |e: Option<&Value>| -> Vec<Value> { e.and_then(|e| e["animations"].as_array()).into_iter().flatten().filter(|a| a["name"].is_string()).cloned().collect() };
    // (what each shows, its name apart: a rename is a change of its own)
    let shown = |e: Option<&Value>| e.map(crate::github::animations).unwrap_or_default().into_iter()
        .map(|(n, mut v)| { v.as_object_mut().map(|o| o.remove("name")); (n, v) }).collect::<BTreeMap<String, Value>>();
    let (bl, ml, tl) = (list(base), list(Some(mine)), list(Some(theirs)));
    let (bs, ms, ts) = (shown(base), shown(Some(mine)), shown(Some(theirs)));
    fn at<'a>(l: &'a [Value], s: &'a BTreeMap<String, Value>, i: Option<usize>) -> Option<(&'a str, &'a Value)> { let n = l[i?]["name"].as_str()?; Some((n, s.get(n)?)) }
    // (for each of `of`, the one of `from` it is)
    let same = |from: &[Value], of: &[Value]| -> Vec<Option<usize>> {
        let mut out: Vec<Option<usize>> = vec![None; of.len()];
        for i in 0..of.len() { out[i] = (0..from.len()).find(|j| of[i]["$id"].is_string() && from[*j]["$id"] == of[i]["$id"] && !out.contains(&Some(*j))); }
        for i in 0..of.len() {
            if out[i].is_none() { out[i] = (0..from.len()).find(|j| from[*j]["name"] == of[i]["name"] && !out.contains(&Some(*j))); }
        }
        out
    };
    let (mb, tb, tm) = (same(&bl, &ml), same(&bl, &tl), same(&ml, &tl));
    let mut all: Vec<[Option<usize>; 3]> = (0..bl.len()).map(|i| [Some(i), mb.iter().position(|x| *x == Some(i)), tb.iter().position(|x| *x == Some(i))]).collect();
    for i in (0..ml.len()).filter(|i| mb[*i].is_none()) { all.push([None, Some(i), (0..tl.len()).find(|j| tb[*j].is_none() && tm[*j] == Some(i))]); }
    for j in (0..tl.len()).filter(|j| tb[*j].is_none() && !tm[*j].is_some_and(|i| mb[i].is_none())) { all.push([None, None, Some(j)]); }
    let sides = |[b, m, t]: [Option<usize>; 3]| (at(&bl, &bs, b), at(&ml, &ms, m), at(&tl, &ts, t));
    let mut left = Vec::new();
    // which side each takes what it shows from, and which its name
    let mut takes: Vec<(Pick, Pick)> = all.iter().map(|one| {
        let (b, m, t) = sides(*one);
        if m == t || t == b { return (Pick::Mine, Pick::Mine) }
        if m == b { return (Pick::Theirs, Pick::Theirs) }
        if let (Some(b), Some(m), Some(t)) = (b, m, t) {
            let part = |same_t: bool, same_m: bool| if same_t { Some(Pick::Mine) } else if same_m { Some(Pick::Theirs) } else { None };
            if let (Some(what), Some(name)) = (part(m.1 == t.1 || t.1 == b.1, m.1 == b.1), part(m.0 == t.0 || t.0 == b.0, m.0 == b.0)) { return (what, name) }
        }
        let name = m.or(t).or(b).map(|x| x.0).unwrap_or("");
        let p = picks.get(name).copied().unwrap_or_else(|| { left.push(name.to_string()); Pick::Mine });
        (p, p)
    }).collect();
    let named = |i: usize, take: (Pick, Pick)| -> Option<&str> {
        let (_, m, t) = sides(all[i]);
        if take.0 == Pick::Mine { m } else { t }?;
        if take.1 == Pick::Mine { m } else { t }.map(|x| x.0)
    };
    // (a name they gave one that another here has: one of the two is chosen)
    for i in 0..all.len() {
        let Some(name) = named(i, takes[i]).filter(|n| takes[i].1 == Pick::Theirs && sides(all[i]).1.map(|m| m.0) != Some(*n)) else { continue };
        let others: Vec<usize> = (0..all.len()).filter(|j| *j != i && named(*j, takes[*j]) == Some(name)).collect();
        if others.is_empty() { continue }
        match picks.get(name) {
            Some(Pick::Theirs) => for j in others { takes[j] = (Pick::Theirs, Pick::Theirs); },
            Some(Pick::Mine) => takes[i] = (Pick::Mine, Pick::Mine),
            None => if !left.iter().any(|l| l == name) { left.push(name.to_string()); },
        }
    }
    let mut out = mine.clone();
    if takes.iter().any(|t| *t != (Pick::Mine, Pick::Mine)) {
        // (each in its place here, theirs alone at the end)
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| all[*i][1].unwrap_or(usize::MAX));
        let mut made: Vec<(bool, Value)> = order.into_iter().filter_map(|i| {
            let name = named(i, takes[i])?;
            let from = takes[i].0 == Pick::Theirs;
            let mut a = if from { tl[all[i][2]?].clone() } else { ml[all[i][1]?].clone() };
            a["name"] = Value::from(name);
            Some((from, a))
        }).collect();
        made.extend(mine["animations"].as_array().into_iter().flatten().filter(|a| !a["name"].is_string()).map(|a| (false, a.clone())));
        put_animations(&mut out, theirs, made);
    }
    // (what is not an animation: each setting that only they changed is theirs)
    let keys: BTreeSet<&String> = [base, Some(mine), Some(theirs)].into_iter().flatten().filter_map(Value::as_object).flat_map(|o| o.keys()).filter(|k| !PARTS.contains(&k.as_str())).collect();
    let both: Vec<&String> = keys.iter().copied().filter(|k| { let (bv, mv, tv) = (base.and_then(|b| b.get(*k)), mine.get(*k), theirs.get(*k)); mv != tv && tv != bv && mv != bv }).collect();
    let settled = match (both.is_empty(), picks.get(SETTINGS)) { (true, _) => None, (false, Some(p)) => Some(*p), (false, None) => { left.push(SETTINGS.to_string()); Some(Pick::Mine) } };
    for k in keys {
        let (bv, mv, tv) = (base.and_then(|b| b.get(k)), mine.get(k), theirs.get(k));
        if mv == tv || tv == bv || (mv != bv && settled != Some(Pick::Theirs)) { continue }
        match tv { Some(v) => out[k.as_str()] = v.clone(), None => { out.as_object_mut().map(|o| o.remove(k.as_str())); } }
    }
    (out, left)
}

/// the animations of `out` made `made`, each its own or one of `from` (true) brought with all it shows
fn put_animations(out: &mut Value, from: &Value, made: Vec<(bool, Value)>) {
    let ids = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_string)).collect() };
    // (the ids animations tie together: their layers, those layers' keyframes, and the symbols those show)
    let held = |e: &Value, all: Vec<&Value>| -> [BTreeSet<String>; 3] {
        let of = |list: &str, want: &BTreeSet<String>| -> Vec<Value> { e[list].as_array().into_iter().flatten().filter(|x| x["$id"].as_str().is_some_and(|id| want.contains(id))).cloned().collect() };
        let layers: BTreeSet<String> = all.into_iter().flat_map(|a| ids(&a["layers"])).collect();
        let keys: BTreeSet<String> = of("layers", &layers).iter().flat_map(|l| ids(&l["keyframes"])).collect();
        let syms: BTreeSet<String> = of("keyframes", &keys).iter().filter_map(|k| k["symbol"].as_str().map(str::to_string)).collect();
        [layers, keys, syms]
    };
    let was = held(out, out["animations"].as_array().into_iter().flatten().collect());
    let kept = held(out, made.iter().filter(|(theirs, _)| !theirs).map(|(_, a)| a).collect());
    let take = held(from, made.iter().filter(|(theirs, _)| *theirs).map(|(_, a)| a).collect());
    // the symbols first, then what names them: one whose id something else here still has gets an id of its own
    let mut fresh: BTreeMap<String, String> = BTreeMap::new();
    for (n, list) in ["layers", "keyframes", "symbols"].iter().enumerate().rev() {
        if let Some(l) = out[*list].as_array_mut() { l.retain(|x| x["$id"].as_str().is_none_or(|id| !was[n].contains(id) || kept[n].contains(id))); }
        else { out[*list] = Value::Array(vec![]); }
        let l = out[*list].as_array_mut().unwrap();
        let below = std::mem::take(&mut fresh);
        for x in from[*list].as_array().into_iter().flatten() {
            let Some(id) = x["$id"].as_str().filter(|id| take[n].contains(*id)) else { continue };
            let mut x = x.clone();
            for k in x.get_mut("keyframes").and_then(Value::as_array_mut).into_iter().flatten() { if let Some(to) = k.as_str().and_then(|k| below.get(k)) { *k = Value::from(to.clone()); } }
            if let Some(to) = x["symbol"].as_str().and_then(|s| below.get(s)) { x["symbol"] = Value::from(to.clone()); }
            match l.iter().find(|y| y["$id"] == id) {
                Some(y) if *y == x => {}
                Some(_) => {
                    // (made from what it is a copy of, so everyone who puts these two together makes the same one)
                    let to = (0..).map(|i| { let h = crate::github::blob_sha(format!("{id}|{i}|{x}").as_bytes()); format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32]) })
                        .find(|t| !l.iter().any(|y| y["$id"] == t.as_str())).unwrap_or_default();
                    fresh.insert(id.to_string(), to.clone()); x["$id"] = Value::from(to); l.push(x);
                }
                None => l.push(x),
            }
        }
    }
    out["animations"] = made.into_iter().map(|(theirs, mut a)| {
        if theirs { for l in a.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten() { if let Some(to) = l.as_str().and_then(|l| fresh.get(l)) { *l = Value::from(to.clone()); } } }
        a
    }).collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(name: &str, x: i64) -> Value {
        json!({
            "animations": [{ "$id": format!("a-{name}"), "name": name, "layers": [format!("l-{name}")] }],
            "layers": [{ "$id": format!("l-{name}"), "keyframes": [format!("k-{name}")] }],
            "keyframes": [{ "$id": format!("k-{name}"), "length": 1, "symbol": format!("s-{name}") }],
            "symbols": [{ "$id": format!("s-{name}"), "x": x }],
        })
    }
    fn with(mut e: Value, more: Value) -> Value {
        for list in PARTS { let add = more[list].as_array().cloned().unwrap_or_default(); e[list].as_array_mut().unwrap().extend(add); }
        e
    }

    #[test]
    fn two_animations_changed_apart_are_both_kept() {
        let base = with(one("jab", 0), one("dash", 0));
        let mine = with(one("jab", 5), one("dash", 0));
        let theirs = with(one("jab", 0), one("dash", 9));
        let (out, left) = entity(Some(&base), &mine, &theirs, &BTreeMap::new());
        assert!(left.is_empty());
        let shown = crate::github::animations(&out);
        assert_eq!(shown["jab"], crate::github::animations(&mine)["jab"]);
        assert_eq!(shown["dash"], crate::github::animations(&theirs)["dash"]);
        assert_eq!(out["symbols"].as_array().unwrap().len(), 2, "nothing is left behind or doubled");
    }

    #[test]
    fn an_animation_both_changed_is_asked_about_and_the_choice_is_kept() {
        let (base, mine, theirs) = (one("jab", 0), one("jab", 5), one("jab", 9));
        let (_, left) = entity(Some(&base), &mine, &theirs, &BTreeMap::new());
        assert_eq!(left, ["jab"]);
        let pick = |p| BTreeMap::from([("jab".to_string(), p)]);
        assert_eq!(crate::github::animations(&entity(Some(&base), &mine, &theirs, &pick(Pick::Theirs)).0)["jab"]["layers"][0]["keyframes"][0]["symbol"]["x"], 9);
        assert_eq!(crate::github::animations(&entity(Some(&base), &mine, &theirs, &pick(Pick::Mine)).0)["jab"]["layers"][0]["keyframes"][0]["symbol"]["x"], 5);
    }

    #[test]
    fn an_animation_they_made_or_took_away_is_made_or_taken_away_here() {
        let base = with(one("jab", 0), one("old", 0));
        let mine = with(one("jab", 5), one("old", 0));
        let theirs = with(one("jab", 0), one("new", 3));
        let (out, left) = entity(Some(&base), &mine, &theirs, &BTreeMap::new());
        assert!(left.is_empty());
        assert_eq!(crate::github::animations(&out).keys().collect::<Vec<_>>(), ["jab", "new"]);
        assert_eq!(out["layers"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn an_animation_renamed_on_one_side_and_edited_on_the_other_is_both() {
        let renamed = |mut e: Value| { e["animations"][0]["name"] = json!("jab2"); e };
        let x = |e: &Value, name: &str| crate::github::animations(e)[name]["layers"][0]["keyframes"][0]["symbol"]["x"].as_i64().unwrap();
        let none = BTreeMap::new();
        let base = one("jab", 0);
        // renamed there and edited here, and the other way around
        for (mine, theirs) in [(one("jab", 5), renamed(one("jab", 0))), (renamed(one("jab", 0)), one("jab", 5))] {
            let (out, left) = entity(Some(&base), &mine, &theirs, &none);
            assert!(left.is_empty());
            assert_eq!(crate::github::animations(&out).keys().collect::<Vec<_>>(), ["jab2"]);
            assert_eq!(x(&out, "jab2"), 5);
        }
        // edited on both sides and renamed here: asked about by its name here, once
        let (mine, theirs) = (renamed(one("jab", 9)), one("jab", 5));
        assert_eq!(entity(Some(&base), &mine, &theirs, &none).1, ["jab2"]);
        for (pick, name, n) in [(Pick::Mine, "jab2", 9), (Pick::Theirs, "jab", 5)] {
            let (out, left) = entity(Some(&base), &mine, &theirs, &BTreeMap::from([("jab2".to_string(), pick)]));
            assert!(left.is_empty() && crate::github::animations(&out).len() == 1);
            assert_eq!(x(&out, name), n);
        }
        // a name each side gave to another animation
        let mut new = one("jab2", 3); new["animations"][0]["$id"] = json!("new");
        let (mine, theirs) = (renamed(one("jab", 0)), with(one("jab", 0), new));
        assert_eq!(entity(Some(&base), &mine, &theirs, &none).1, ["jab2"]);
        let took = |p| entity(Some(&base), &mine, &theirs, &BTreeMap::from([("jab2".to_string(), p)])).0;
        assert_eq!(took(Pick::Mine), mine);
        assert_eq!(crate::github::animations(&took(Pick::Theirs)), crate::github::animations(&theirs));
        // (two copied by hand with one id between them are still two)
        let twins = |x: i64| { let mut e = with(one("jab", x), one("dash", 0)); let id = e["animations"][0]["$id"].clone(); e["animations"][1]["$id"] = id; e };
        let (out, left) = entity(Some(&twins(0)), &twins(0), &twins(5), &none);
        assert!(left.is_empty());
        assert_eq!((crate::github::animations(&out).len(), x(&out, "jab")), (2, 5));
    }

    #[test]
    fn a_layer_two_animations_share_is_not_changed_under_the_one_kept() {
        let sharing = |x: i64| { let mut e = one("jab", x); let mut a = e["animations"][0].clone(); a["$id"] = json!("a-dash"); a["name"] = json!("dash"); e["animations"].as_array_mut().unwrap().push(a); e };
        // (mine has dash on its own: changed here to 5, while there both show 9)
        let (base, theirs) = (sharing(0), sharing(9));
        let mut mine = with(one("jab", 0), one("dash", 5)); mine["animations"][1]["$id"] = json!("a-dash");
        mine["animations"][1]["layers"] = json!(["l-jab"]); mine["animations"][0]["layers"] = json!(["l-dash"]);
        mine["symbols"] = json!([{ "$id": "s-jab", "x": 5 }, { "$id": "s-dash", "x": 0 }]);
        let (out, left) = entity(Some(&base), &mine, &theirs, &BTreeMap::from([("dash".to_string(), Pick::Mine)]));
        assert!(left.is_empty());
        let x = |name: &str| crate::github::animations(&out)[name]["layers"][0]["keyframes"][0]["symbol"]["x"].clone();
        assert_eq!((x("jab"), x("dash")), (json!(9), json!(5)));
        for list in PARTS { let ids: Vec<&Value> = out[list].as_array().unwrap().iter().map(|v| &v["$id"]).collect(); assert_eq!(ids.len(), ids.iter().map(|v| v.to_string()).collect::<BTreeSet<_>>().len(), "every id is one thing's"); }
    }

    #[test]
    fn a_setting_only_they_changed_is_theirs() {
        let mut base = one("jab", 0); base["id"] = json!("a"); base["version"] = json!(1);
        let mut mine = base.clone(); mine["id"] = json!("mine");
        let mut theirs = base.clone(); theirs["version"] = json!(2);
        let (out, left) = entity(Some(&base), &mine, &theirs, &BTreeMap::new());
        assert!(left.is_empty());
        assert_eq!((out["id"].as_str(), out["version"].as_i64()), (Some("mine"), Some(2)));
        theirs["id"] = json!("theirs");
        assert_eq!(entity(Some(&base), &mine, &theirs, &BTreeMap::new()).1, [SETTINGS]);
    }

    #[test]
    fn a_script_is_put_together_by_line_and_a_picture_is_chosen_whole() {
        let none = BTreeMap::new();
        let m = file("a.hx", Some(b"one\ntwo\nthree\n"), Some(b"ONE\ntwo\nthree\n"), Some(b"one\ntwo\nTHREE\n"), &none);
        assert_eq!(m.bytes.as_deref(), Some(&b"ONE\ntwo\nTHREE\n"[..]));
        assert_eq!(file("a.hx", Some(b"one\n"), Some(b"mine\n"), Some(b"theirs\n"), &none).left, ["a.hx"]);
        assert_eq!(file("a.png", Some(&[0, 159]), Some(&[1, 159]), Some(&[2, 159]), &none).left, ["a.png"]);
        let pick = BTreeMap::from([("a.png".to_string(), Pick::Theirs)]);
        assert_eq!(file("a.png", Some(&[0, 159]), Some(&[1, 159]), Some(&[2, 159]), &pick).bytes, Some(vec![2, 159]));
    }
}

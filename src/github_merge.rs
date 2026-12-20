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

/// an entity with their changes put into mine. returns it with what is left to choose
pub fn entity(base: Option<&Value>, mine: &Value, theirs: &Value, picks: &BTreeMap<String, Pick>) -> (Value, Vec<String>) {
    let shown = |e: Option<&Value>| e.map(crate::github::animations).unwrap_or_default();
    let (b, m, t) = (shown(base), shown(Some(mine)), shown(Some(theirs)));
    let mut out = mine.clone();
    let mut left = Vec::new();
    let names: BTreeSet<&String> = b.keys().chain(m.keys()).chain(t.keys()).collect();
    for name in names {
        let (bv, mv, tv) = (b.get(name), m.get(name), t.get(name));
        if mv == tv || tv == bv { continue }
        if mv != bv {
            match picks.get(name.as_str()) { Some(Pick::Mine) => continue, Some(Pick::Theirs) => {}, None => { left.push(name.clone()); continue } }
        }
        put_animation(&mut out, theirs, name);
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

/// the animation `name` in `out` made what it is in `from` (gone where `from` has none), with all it shows
fn put_animation(out: &mut Value, from: &Value, name: &str) {
    let named = |e: &Value| e["animations"].as_array().and_then(|a| a.iter().position(|x| x["name"].as_str() == Some(name)));
    let ids = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_string)).collect() };
    // (the ids an animation ties together: its layers, their keyframes, and the symbols those show)
    let held = |e: &Value, a: &Value| -> [BTreeSet<String>; 3] {
        let find = |list: &str, id: &str| e[list].as_array().and_then(|l| l.iter().find(|x| x["$id"].as_str() == Some(id)));
        let layers: BTreeSet<String> = ids(&a["layers"]).into_iter().collect();
        let keys: BTreeSet<String> = layers.iter().filter_map(|l| find("layers", l)).flat_map(|l| ids(&l["keyframes"])).collect();
        let syms: BTreeSet<String> = keys.iter().filter_map(|k| find("keyframes", k)).filter_map(|k| k["symbol"].as_str().map(str::to_string)).collect();
        [layers, keys, syms]
    };
    let at = named(out);
    if let Some(i) = at {
        let gone = out["animations"].as_array_mut().map(|a| a.remove(i)).unwrap_or(Value::Null);
        let mine = held(out, &gone);
        // (what another animation here still shows stays)
        let others: Vec<Value> = out["animations"].as_array().cloned().unwrap_or_default();
        let kept = others.iter().map(|a| held(out, a)).fold([BTreeSet::new(), BTreeSet::new(), BTreeSet::new()], |mut all: [BTreeSet<String>; 3], h| { for (a, b) in all.iter_mut().zip(h) { a.extend(b); } all });
        for (n, list) in ["layers", "keyframes", "symbols"].iter().enumerate() {
            if let Some(l) = out[*list].as_array_mut() { l.retain(|x| x["$id"].as_str().is_none_or(|id| !mine[n].contains(id) || kept[n].contains(id))); }
        }
    }
    let Some(j) = named(from) else { return };
    let theirs = from["animations"][j].clone();
    let take = held(from, &theirs);
    for (n, list) in ["layers", "keyframes", "symbols"].iter().enumerate() {
        if !out[*list].is_array() { out[*list] = Value::Array(vec![]); }
        for x in from[*list].as_array().into_iter().flatten().filter(|x| x["$id"].as_str().is_some_and(|id| take[n].contains(id))) {
            let l = out[*list].as_array_mut().unwrap();
            match l.iter().position(|y| y["$id"] == x["$id"]) { Some(p) => l[p] = x.clone(), None => l.push(x.clone()) }
        }
    }
    if !out["animations"].is_array() { out["animations"] = Value::Array(vec![]); }
    let list = out["animations"].as_array_mut().unwrap();
    let to = at.unwrap_or(list.len()).min(list.len());
    list.insert(to, theirs);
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

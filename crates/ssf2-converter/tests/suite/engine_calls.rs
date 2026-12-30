//! Every call a converted fighter's code makes on an engine object is one the engine is known to
//! answer: declared in its published scripting api (`mappings/fm_api.jsonc`, and `ALSO`), or a
//! function the code itself makes. So are the calls of the skeletons it is filled from. A name it does not know takes the rest of the move
//! down with it, and says nothing while converting.

use crate::converted_parses::{code, projects};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// a script's code alone: no comments, and its texts emptied
pub fn bare(code: &str) -> String {
    let texts = regex::Regex::new(r#""(?:[^"\\]|\\.)*""#).unwrap();
    let blocks = regex::Regex::new(r"(?s)/\*.*?\*/").unwrap();
    let code = blocks.replace_all(code, "").into_owned();
    code.lines().map(|l| { let l = texts.replace_all(l, "\"\"").into_owned(); l.split("//").next().unwrap_or("").to_string() }).collect::<Vec<_>>().join("\n")
}

/// what the published api answers to beside `fm_api.jsonc`'s lists (which say what a call may be put on, and
/// leave these out), by whose they are: a skeleton's call has to be in one or the other
const ALSO: &[&[&str]] = &[
    &["angleDifference", "calculateSpeed", "calculateXVelocity", "calculateYVelocity", "getDistance", "modulo", "toDegrees", "toRadians"], // Math
    &["getHitboxStats", "syncHitboxStats"], // GameObject
    &["makeUid"], // Engine
    &["create", "lineSegmentsIntersect"], // Point, Sprite, Container
    // the language's own
    &["StringMap", "ObjectMap", "filter", "insert", "isOfType"],
    &["fromTime", "getDate", "getDay", "getFullYear", "getHours", "getMinutes", "getMonth", "getSeconds", "getTime"], // Date
    // an effect's and a custom object's, which the reference does not list
    &["destroy"],
];

pub fn known() -> BTreeSet<String> {
    let api = include_str!("../../mappings/fm_api.jsonc");
    regex::Regex::new(r#"(?m)^\s*"(\w+)",?\s*$"#).unwrap().captures_iter(api).map(|c| c[1].to_string()).chain(ALSO.iter().copied().flatten().map(|n| n.to_string())).collect()
}

/// the functions code writes for itself: one in a record, kept in a variable, or published for others
fn own(text: &str) -> impl Iterator<Item = String> + '_ {
    static OWN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\b([A-Za-z_]\w*)(?::| =) function\b|\bexports\.([A-Za-z_]\w*) = ").unwrap());
    OWN.captures_iter(text).map(|c| c.get(1).or(c.get(2)).unwrap().as_str().to_string())
}

/// the calls in a piece of code (`bare`) that nothing declares
pub fn unknown(text: &str, known: &BTreeSet<String>) -> BTreeSet<String> {
    static CALL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(\bexports|\b__source)?\.([A-Za-z_]\w*)\(").unwrap());
    // (what an object publishes for others is its own script's: `exports`; a function a record of its own code keeps is called off that record)
    let mine: BTreeSet<String> = own(text).collect();
    CALL.captures_iter(text).filter(|c| c.get(1).is_none() && !known.contains(&c[2]) && !mine.contains(&c[2])).map(|c| c[2].to_string()).collect()
}

/// the skeletons and the tables' rows, which every converted script is filled from, call only what is
/// declared too: a wrong name there is in every script at once
#[test]
fn skeleton_calls_are_the_engines() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime");
    let mut all: BTreeMap<String, String> = crate::common::files_in(&root).into_iter().filter(|(p, _)| p.ends_with(".hx")).map(|(p, b)| (p, bare(&String::from_utf8(b).unwrap()))).collect();
    fn texts(v: &serde_json::Value, out: &mut String) {
        match v { serde_json::Value::String(s) => { out.push_str(s); out.push('\n') } serde_json::Value::Array(a) => a.iter().for_each(|v| texts(v, out)), serde_json::Value::Object(o) => o.values().for_each(|v| texts(v, out)), _ => {} }
    }
    for (p, b) in crate::common::files_in(&root).into_iter().filter(|(p, _)| p.ends_with(".jsonc")) {
        let mut out = String::new();
        texts(&serde_json::from_str(&ssf2_converter::mappings::strip_jsonc(&String::from_utf8(b).unwrap())).unwrap(), &mut out);
        all.insert(p, bare(&out));
    }
    // (a record one piece makes, another asks; and a call is safe where its name was found there first)
    let held = regex::Regex::new(r"\b([A-Za-z_]\w*): |\.([A-Za-z_]\w*) (?:!= null|= )").unwrap();
    let mut known = known();
    known.extend(all.values().flat_map(|t| own(t).chain(held.captures_iter(t).map(|c| c.get(1).or(c.get(2)).unwrap().as_str().to_string()))).collect::<Vec<_>>());
    let bad: Vec<String> = all.iter().flat_map(|(p, t)| unknown(t, &known).into_iter().map(move |c| format!("{p}: {c}"))).collect();
    assert!(bad.is_empty(), "calls no table declares: {bad:?}");
}

#[test]
fn converted_calls_are_the_engines() {
    let known = known();
    for name in ["setXSpeed", "createVfx", "updateHitboxStats"] { assert!(known.contains(name), "the api's own {name} is not read"); }
    let mut calls = 0;
    for (name, p) in projects() {
        let mut all: BTreeMap<String, String> = BTreeMap::new();
        for (at, text) in code(p) {
            calls += bare(&text).matches("self.").count();
            for c in unknown(&bare(&text), &known) { all.entry(c).or_insert(at.clone()); }
        }
        assert!(all.is_empty(), "{name} calls what no table declares: {all:?}");
    }
    assert!(calls > 200, "only {calls} calls looked at");
}

#[test]
fn a_call_nothing_declares_is_seen() {
    let known = known();
    let seen = |t: &str| unknown(&bare(t), &known).into_iter().collect::<Vec<_>>();
    assert_eq!(seen("self.setXSpeed(2);\nif (a) self.frobnicate(3); // self.elsewhere()\nx = \"self.inText()\";"), ["frobnicate"]);
    // its own: published for others, or kept in a record
    assert_eq!(seen("me.exports.dance(1);\nvar r = { hop: function() { return 1; } };\nr.hop();"), Vec::<String>::new());
}

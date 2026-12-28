//! Every script a conversion writes parses, the code on each entity's frames included. The engine
//! drops a script it cannot parse whole, and a script the writer prints wrong still converts cleanly.

use crate::common::{self, Project};
use crate::crafty;
use std::collections::{BTreeMap, BTreeSet};
use test_content::script::{declared, faults, parse, Expr, Script, Takes, Value};

/// each piece of code a project carries, by where it is
pub fn code(p: &Project) -> Vec<(String, String)> { code_in(&p.files) }

pub fn code_in(files: &BTreeMap<String, Vec<u8>>) -> Vec<(String, String)> {
    let mut out = vec![];
    for (path, b) in files {
        if path.ends_with(".hx") { out.push((path.to_string(), String::from_utf8(b.clone()).unwrap())); }
        if !path.ends_with(".entity") { continue }
        for k in serde_json::from_slice::<serde_json::Value>(b).unwrap()["keyframes"].as_array().unwrap() {
            if let Some(c) = k["code"].as_str().filter(|c| !c.is_empty()) { out.push((format!("{path} {}", k["$id"]), c.to_string())); }
        }
    }
    out
}

/// every project the tests convert that has code in it
pub fn projects() -> [(&'static str, &'static Project); 4] { [("hero", common::hero()), ("trio", common::trio()), ("crafty", crafty::crafty()), ("boxer", crate::box_stats::boxer())] }

#[test]
fn converted_scripts_parse() {
    for (name, p) in projects() {
        let all = code(p);
        // (a fighter's four scripts and its AI's, its shot's four, and code on its frames)
        let (files, on_frames): (Vec<_>, Vec<_>) = all.iter().partition(|(at, _)| at.ends_with(".hx"));
        assert!(files.len() >= 9 && on_frames.len() >= 10, "{name}: {} scripts and {} frames with code", files.len(), on_frames.len());
        let bad: Vec<String> = all.iter().filter_map(|(at, text)| parse(text).err().map(|e| format!("{at}: {e}\n{text}"))).collect();
        assert!(bad.is_empty(), "{name}: {} that do not parse:\n{}", bad.len(), bad.join("\n\n"));
    }
}

/// the names the engine's own script scope has: those measured in it, and the classes its published api has beside them
pub fn engine_names() -> BTreeSet<&'static str> {
    include_str!("../../runtime/engine.names").lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
        .chain(["BlastZoneType", "BuryType", "CollisionBoxType", "Container", "FreezeType", "GrabbableAreaType", "MaskFilter", "ParallaxMode", "SolidColorShader", "StructureStats", "TumbleType"]).collect()
}

/// a stage's code, its objects' included: one with a clip of its own code and another it moves. an
/// object takes a picture its background places by its place there, or (`own`) the stage's own code
/// does, and shows a picture of its own
fn stage(own: bool) -> Vec<(String, String)> {
    let yard = test_content::Stage::yard().edit(|s| {
        s.bare = true;
        let pool = s.sources.iter_mut().find(|f| f.path == "Pool.as").unwrap();
        let take = "SSF2API.getStage().getBackground().getChildAt(1)";
        if own {
            s.members = s.members.replace("ticks++;", &format!("ticks = {take}.x;\n\t\t\tvar b:Bitmap = new Bitmap(new BitmapData(4, 4));\n\t\t\tb.x = 10;\n\t\t\tSSF2API.getStage().getBackground().addChild(b);"));
        } else { pool.text = pool.text.replace("setX(-230);", &format!("setX({take}.x);")); }
    });
    let dir = tempfile::tempdir().unwrap();
    let file = test_content::write(&dir.path().join("in"), "yard", &yard.package());
    let model = ssf2_converter::parse_stage_opts(&file, true).unwrap();
    ssf2_converter::emit_stage(&model, &dir.path().join("out")).unwrap();
    code_in(&common::files_in(&dir.path().join("out")))
}

/// what a project's code names that nothing declares, and its calls that do not fit its own functions
pub fn unfit(code: Vec<(String, String)>) -> Vec<String> {
    let engine = engine_names();
    let all: Vec<(String, Vec<Expr>)> = code.into_iter().map(|(at, text)| { let all = parse(&text).unwrap_or_else(|e| panic!("{at}: {e}\n{text}")); (at, all) }).collect();
    let scripts: Vec<BTreeMap<String, Takes>> = all.iter().filter(|(at, _)| at.ends_with("Script.hx")).map(|(_, s)| declared(s)).collect();
    all.iter().flat_map(|(at, s)| {
        let with = |own: Option<&BTreeMap<String, Takes>>| faults(s, &|n| own.and_then(|o| o.get(n).copied()).or_else(|| engine.contains(n).then_some(None)));
        // (code on a frame sees its object's script: one of the project's has all it names)
        let found = if at.ends_with(".hx") { with(None) } else { scripts.iter().map(|o| with(Some(o))).min_by_key(Vec::len).unwrap() };
        found.into_iter().map(move |f| format!("{at}: {f}"))
    }).collect()
}

#[test]
fn converted_code_names_only_what_is_there() {
    let all = projects().map(|(name, p)| (name, code(p))).into_iter().chain([("yard", stage(true))]);
    for (name, code) in all {
        assert!(code.iter().filter(|(at, _)| at.ends_with("Script.hx")).count() >= 2, "{name} has scripts");
        let bad = unfit(code);
        assert!(bad.is_empty(), "{name}: {} names or calls that do not fit:\n{}", bad.len(), bad.join("\n"));
    }
}

/// a picture a plane places is handed to whoever asks the stage for it, its own code or an object's,
/// and one the stage's code makes is drawn where it puts it
#[test]
fn a_planes_picture_goes_to_whoever_asks() {
    for own in [true, false] {
        let code = stage(own);
        let text = |end: &str| &code.iter().find(|(at, _)| at.ends_with(end)).unwrap().1;
        let engine = Script::new();
        engine.set("Std", Value::object([("isOfType".to_string(), Value::native(|a| Ok(Value::Bool(matches!((&a[0], &a[1]), (Value::Str(_), Value::Names))))))]));
        engine.set("String", Value::Names);
        engine.run("function kept(v) { var k = { v: v }; k.get = function() { return k.v; }; k.set = function(to) { k.v = to; }; return k; }
            function thing() { var t = { exports: {}, makeInt: kept, makeObject: kept, kids: [] }; t.setX = function(x) { t.x = x; }; t.setY = function(y) { t.y = y; }; t.addChild = function(c) { t.kids.push(c); }; return t; }
            var self = thing(); var stage = self; var pool = thing(); var behind = thing(); var Container = { create: thing };
            self.getBackgroundBehindContainer = function() { return behind; };").unwrap();
        engine.run(&format!("{}\nself.exports.__part = partNamed;", text("yardScript.hx"))).unwrap();
        let got = |what: &str| engine.run(what).unwrap_or_else(|e| panic!("own {own}: {e}")).num().unwrap().round();
        // (the second picture's corner is 30 across, 39 in this engine's units)
        if own { assert_eq!([got("update2(); libUpkeep(); ticks.get();"), got("behind.kids[0].x;")], [30.0, 13.0]) } else {
            engine.module("asked", &format!("var self = pool;\n{}\ninitialize2();", text("yardPoolScript.hx"))).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(got("pool.x;"), 39.0);
        }
    }
}

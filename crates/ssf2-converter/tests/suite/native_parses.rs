//! Every native skeleton and helper parses, and the rules among them do what they say. Their pieces
//! go into every converted script, and the engine drops a script it cannot parse whole, so one stray
//! brace in `runtime/native/` takes down every fighter and stage at once while converting cleanly.

use ssf2_converter::compile::{native::helper, runtime::Runtime};
use std::collections::BTreeSet;
use std::path::Path;
use test_content::script::{declared, faults, parse, Script, Takes, Value};

fn runtime() -> std::path::PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime") }

#[test]
fn native_scripts_parse() {
    let mut read = 0;
    let mut bad = Vec::new();
    for f in std::fs::read_dir(runtime().join("native")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "hx")) {
        read += 1;
        if let Err(e) = parse(&std::fs::read_to_string(&f).unwrap()) { bad.push(format!("{}: {e}", f.file_name().unwrap().to_string_lossy())) }
    }
    assert!(read >= 17, "only {read} skeletons were found");
    assert!(bad.is_empty(), "native scripts that do not parse:\n{}", bad.join("\n"));
}

/// a skeleton's pieces (`// ---- key`), each beside the names of the rest: a script is put together
/// from several, and one that names what no piece declares, or hands a function of theirs what it
/// does not take, stops the script there
#[test]
fn native_scripts_name_only_what_is_there() {
    let engine = crate::converted_parses::engine_names();
    let mut pieces = vec![];
    for (at, text) in crate::common::files_in(&runtime().join("native")) {
        let text = String::from_utf8(text).unwrap();
        for piece in text.split("\n// ---- ") {
            let all = parse(&format!("// {piece}")).unwrap_or_else(|e| panic!("{at}: {e}\n{piece}"));
            pieces.push((format!("{at} {}", piece.lines().next().unwrap_or("")), declared(&all), all));
        }
    }
    // what the converter's own code fills in: its capitalised words, and the functions it writes beside the pieces
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let rust: String = crate::common::files_in(&src).into_iter().filter(|(p, _)| ["compile/", "emit/", "forms.rs"].iter().any(|d| p.starts_with(d))).map(|(_, b)| b).map(|b| String::from_utf8(b).unwrap()).collect();
    let words = |r: &str| -> BTreeSet<String> { regex::Regex::new(r).unwrap().captures_iter(&rust).map(|c| c[1].to_string()).collect() };
    let filled = words(r#"(?:replace\(|[(\[|] ?)"(?:\w+\()?([A-Z][A-Z_]+)[")]"#);
    let written: BTreeSet<String> = [r"\b(?:function|var) ([A-Za-z_]\w*)", r#"contains_key\("(\w+)"\)"#, r#"let name = "(\w+)""#].iter().flat_map(|r| words(r)).collect();
    let outside = |n: &str| -> Option<Takes> {
        // (a form's functions are the fighter's under the form's name)
        let n = n.strip_prefix("PREFIX").filter(|n| n.starts_with(|c: char| c.is_lowercase())).unwrap_or(n);
        // (what a name takes is known where every piece that declares it agrees)
        let mut takes = pieces.iter().filter_map(|(_, d, _)| d.get(n).copied());
        if let Some(first) = takes.next() { return Some(if takes.all(|t| t == first) { first } else { None }) }
        (engine.contains(n) || filled.contains(n) || written.contains(n)).then_some(None)
    };
    let mut bad: Vec<String> = pieces.iter().flat_map(|(at, _, all)| faults(all, &outside).into_iter().map(move |f| format!("{at}: {f}"))).collect();
    // and the rows that call them, with a value where each argument goes
    let rows: serde_json::Value = serde_json::from_str(&ssf2_converter::mappings::strip_jsonc(include_str!("../../runtime/native_calls.jsonc"))).unwrap();
    let (left_off, given) = (regex::Regex::new(r"\{,\w+\}").unwrap(), regex::Regex::new(r"\{\w+(=[^{}]*)?\}").unwrap());
    for (name, row) in rows.as_object().unwrap() {
        let Some(code) = row["code"].as_str().or(row.as_str()).filter(|c| !c.is_empty()) else { continue };
        let code = given.replace_all(&left_off.replace_all(code, ", null"), "self").into_owned() + ";";
        match parse(&code) { Ok(all) => bad.extend(faults(&all, &outside).into_iter().map(|f| format!("native_calls.jsonc {name}: {f}"))), Err(e) => bad.push(format!("native_calls.jsonc {name}: {e}: {code}")) }
    }
    assert!(bad.is_empty(), "native scripts that do not fit together:\n{}", bad.join("\n"));
}

/// the rules run on a stand-in fighter (`native_rules/`): each block of `runtime/native/`, its words
/// filled, is a module of its own that `Checks.hx` calls
#[test]
fn native_rules_behave() {
    let runtime = Runtime::load(&runtime());
    let number = |w: &'static str| (w, "1".to_string());
    let copy = [number("SIZE"), number("SPEED"), ("COPY_MOVES", "[\"b\"]".into()), ("SWALLOW", "null".into()), ("SPIT_IT", "stanceJump(null)".into()), ("SPIT_AT", "1".into()), ("SPIT_NEXT", "fullNext.set(\"spitting\")".into()), ("SUCKING", "null".into()),
        ("SUCKING_FIELD", "full".into()), ("POWER_FIELD", "full".into()), ("COPY_START", "self.toState(CState.SPECIAL_NEUTRAL)".into()), ("STRIKE_FRAMES", "[]".into()), ("HATS", "[]".into())];
    let link = [number("SIZE"), number("SPEED"), number("ACCEL")];
    let stat = [("KEPT", "heavyArmorStat".to_string()), ("DECLARED", "4".into())];
    type Rule<'a> = (&'a str, &'a str, &'a str, &'a str, &'a [(&'a str, String)]);
    let rules: [Rule; 9] = [
        ("ThrowBoxes", "fighter_rules", "throw_boxes", "", &[]), ("AirBoxes", "fighter_rules", "air_boxes", "", &[]), ("PoisonBoxes", "fighter_rules", "poison_boxes", "", &[]),
        ("MoveListeners", "fighter_rules", "move_listeners", "", &[]), ("FrameLinks", "fighter_rules", "frame_links", "", &[]),
        ("Autolink", "fighter_rules", "autolink", "", &link), ("CopyPower", "fighter_rules", "copy_power", "", &copy),
        ("GrantFinal", "utils", "grantFinal", "", &[]), ("OwnerStat", "helpers", "owner_stat", "ownerStat", &stat)];
    let engine = Script::new();
    for names in ["CState", "CStateGroup", "EntityEvent", "GameObjectEvent", "CollisionBoxType", "EntityType"] { engine.set(names, Value::Names) }
    engine.run(include_str!("native_rules/Mock.hx")).unwrap();
    for (module, file, key, name, words) in rules {
        let mut text = helper(&runtime, file, key, name, words, &[]).unwrap();
        // (less the drawing of a power's move, which nothing here asks for)
        if module == "CopyPower" { text = text.split("\nvar POWER_POSES").next().unwrap_or(&text).to_string() + "\nfunction borrowedFrame() {}\nfunction stanceJump(to) {}\nfunction ejectFoes(c, inside) {}\n"; }
        engine.module(module, &text).unwrap_or_else(|e| panic!("{module}: {e}"));
    }
    engine.run(include_str!("native_rules/Checks.hx")).unwrap();
    for check in ["thrown", "groundedByAnAirBox", "poisoned", "copiedMove", "storedAnew", "rehearsed", "choosing", "granted", "ownerStat"] {
        engine.call(check, &[]).unwrap_or_else(|e| panic!("{check}: {e}"));
    }
    assert_eq!(engine.run("failed.join(\"\\n\");").unwrap().text(), "", "native rules that do not behave");
    assert_eq!(engine.run("checked;").unwrap().text(), "33", "every check was made");
}

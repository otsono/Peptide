//! real fighters and stages converted whole, and the same asked of them as of the made-up ones

use crate::common::{files_in, Project};
use crate::converted_parses::{code_in, unfit};
use crate::engine_calls::{bare, known, unknown};
use crate::files::{each, temp, Files, Said};
use crate::read::STAGES;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const FIGHTERS: [(&str, &str); 7] = [("sandbag", "Sandbag"), ("mario", "Mario"), ("samus", "Samus"), ("link", "Link"), ("pikachu", "Pikachu"), ("fox", "Fox"), ("rayman", "Rayman")];

/// what a stage's conversion is known to leave out
const LEFT: [(&str, &str); 2] = [("butterbuilding", "getItemSpawnBoundsList: where items fall"), ("crystalsmash", "listens for enemyWind, which nothing here raises")];

/// what a converted script's own helpers are filled from
const NATIVE: [&str; 4] = [include_str!("../../../ssf2-converter/runtime/native/stage_boot.hx"), include_str!("../../../ssf2-converter/runtime/native/object_rules.hx"), include_str!("../../../ssf2-converter/runtime/native/floor.hx"), include_str!("../../../ssf2-converter/runtime/native/utils.hx")];

/// everything the game's files have by name: read once, and only when something is missing
fn lent(files: &Files) -> &'static BTreeSet<String> {
    static NAMES: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| names_in(files))
}
fn names_in(files: &Files) -> BTreeSet<String> {
    let (all, wrong) = crate::files::each_file(&[files.all(), vec![files.movie()]].concat(), |p, _| crate::read::movie(&crate::files::unpacked(p), |m| {
        m.tags.iter().filter_map(|t| match t { swf::Tag::SymbolClass(l) => Some(l), _ => None }).flatten().map(|l| l.class_name.to_str_lossy(swf::UTF_8).into_owned()).collect::<Vec<_>>()
    }));
    // (a name missed here would excuse a sound that is left out)
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    all.into_iter().flatten().collect()
}

/// its scripts parse, name only what is there, call only what `known` has, and ask for nothing by id that is missing
fn sound(game: &Files, files: &BTreeMap<String, Vec<u8>>, library: &Path, known: Option<&BTreeSet<String>>, wrong: &mut Vec<String>) -> usize {
    let code = code_in(files);
    assert!(!code.is_empty() && library.join("scripts").is_dir(), "no scripts in {}", library.display());
    let bad: Vec<String> = code.par_iter().flat_map_iter(|(at, text)| match test_content::script::parse(text) {
        Err(e) => vec![format!("{at} does not parse: {e}")],
        Ok(_) => known.map(|k| unknown(&bare(text), k)).into_iter().flatten()
            // (one found there first is safe)
            .filter(|c| !text.contains(&format!(".{c} != null"))).map(|c| format!("{at} calls {c}, which no table declares")).collect(),
    }).collect();
    let n = code.len();
    if bad.is_empty() {
        // (an argument more than a function takes is dropped, as an event is by a listener that takes none)
        let more = regex::Regex::new(r"is handed (\d+) arguments and takes \d+ to (\d+)$").unwrap();
        // (a class by its package, and a helper this content has no use for: it is left out, and whoever would call it asks first)
        let texts: BTreeMap<String, String> = code.iter().cloned().collect();
        wrong.extend(unfit(code).into_iter().filter(|w| {
            if more.captures(w).is_some_and(|c| c[1].parse::<u32>().unwrap() > c[2].parse().unwrap()) { return false }
            let (Some((at, _)), Some((_, name))) = (w.split_once(": in "), w.split_once("nothing is named ")) else { return true };
            let helper = NATIVE.iter().any(|t| t.contains(&format!("function {name}(")) || t.contains(&format!("var {name} ")));
            let word = regex::Regex::new(&format!(r"\b{name}\b")).unwrap();
            !texts[at].lines().filter(|l| word.is_match(l)).all(|l| l.contains(&format!("haxe.ds.{name}")) || helper && (l.contains("if (") || l.contains("false ? ")))
        }));
    }
    wrong.extend(bad);
    // (a sound or a picture is asked for by what the file beside it says it is, which the audit does not open)
    wrong.extend(files.keys().filter(|p| [".wav", ".png"].iter().any(|x| p.ends_with(x)))
        .filter(|p| !files.get(&format!("{p}.meta")).and_then(|m| serde_json::from_slice::<serde_json::Value>(m).ok()).is_some_and(|m| m["guid"].is_string() && m["id"].is_string())).map(|p| format!("{p} has nothing beside it that says what it is")));
    // (a sound no file of the game's has is silent there too)
    wrong.extend(ssf2_converter::content_audit::audit(library).into_iter().filter(|d| {
        let played = files.iter().any(|(at, b)| at.ends_with(&d.asked_by) && String::from_utf8_lossy(b).replace("\\\"", "\"").contains(&format!("AudioClip.play(self.getResource().getContent(\"{}\"))", d.id)));
        !played || lent(game).contains(&d.id)
    }).map(|d| format!("{} asks for {}, which is not there", d.asked_by, d.id)));
    n
}

pub fn fighters(files: &Files) -> Said {
    let known = known();
    let (mut wrong, mut scripts) = (vec![], 0);
    // (a conversion is one at a time in a process)
    let asked = files.asked(&FIGHTERS, |f| f.0);
    for &(id, name) in &asked {
        let mut bad = vec![];
        let ran = crate::files::caught(|| {
            let dir = temp();
            let mut opts = ssf2_converter::ConvertOptions::new(files.ssf(id));
            opts.output = dir.path().join("out");
            opts.game = Some(files.app.clone());
            let out = opts.output.clone();
            let summary = ssf2_converter::run_conversion(opts).unwrap_or_else(|e| panic!("it does not convert: {e:#}"));
            let p = Project { files: files_in(&out), summary };
            // (a stat it declares that nothing here takes, and a sound none of the game's files has, are all it may leave out)
            bad.extend(crate::native_fighters::gaps(&p, id).into_iter().filter(|g| {
                !g.starts_with("declares ") && g.strip_prefix("the sound ").and_then(|g| g.strip_suffix(" it plays: no package carries it")).is_none_or(|s| lent(files).contains(s))
            }).map(|g| format!("it leaves out {g}")));
            let text = crate::native_fighters::script(&p, id, name);
            for part in ["function throwBoxConnected(", "\tself.addEventListener(GameObjectEvent.HITBOX_CONNECTED, throwBoxConnected, { persistent: true });", "stats.metadata.bypassGrabbed == true", "stats.disabled = true;"] {
                if !text.contains(part) { bad.push(format!("its script has no `{part}`")) }
            }
            crate::guid_uniqueness::check(&p, 500);
            let from = p.json(&format!("{id}/conversion_log.json"))["ssf2_source"].clone();
            if from["package_id"] != id || from["source_method"] != format!("Main::get{name}") || from["package_guid"].as_str().is_none_or(str::is_empty) || !from["parent_normal_stats_id"].is_null() { bad.push(format!("its log says it came from {from}")) }
            scripts += sound(files, &p.files, &out.join(id).join("library"), Some(&known), &mut bad);
        });
        bad.extend(ran.err());
        wrong.extend(bad.into_iter().map(|w| format!("{id}: {w}")));
    }
    Said { counts: format!("{} fighters converted, {scripts} scripts", asked.len()), wrong }
}

pub fn stages(files: &Files) -> Said {
    // (they lie in one folder, so one says where each borrows from)
    let mut opts = ssf2_converter::ConvertOptions::new(files.ssf(&format!("stages/{}", STAGES[0])));
    opts.game = Some(files.app.clone());
    ssf2_converter::shared_packages::note_options(&opts);
    let asked = files.asked(&STAGES, |s| s);
    let (scripts, wrong) = each(&asked, |s| s.to_string(), |s, wrong| {
        let dir = temp();
        let model = ssf2_converter::parse_stage_opts(&files.ssf(&format!("stages/{s}")), true).unwrap_or_else(|e| panic!("it does not read: {e:#}"));
        ssf2_converter::emit_stage(&model, dir.path()).unwrap_or_else(|e| panic!("it does not convert: {e:#}"));
        let all = files_in(dir.path());
        let report: serde_json::Value = all.iter().find(|(p, _)| p.ends_with("port_report.json")).map(|(_, b)| serde_json::from_slice(b).unwrap()).expect("its report");
        let each_of = |k: &str| report[k].as_object().expect("a report of each").values().flat_map(|o| o["gaps"].as_array().expect("its gaps").clone()).collect::<Vec<_>>();
        let left = [report["gaps"].as_array().expect("its gaps").clone(), each_of("objects"), each_of("projectiles")].concat();
        wrong.extend(left.iter().map(|g| g.as_str().unwrap()).filter(|g| !g.starts_with("declares ") && !LEFT.contains(&(*s, *g))).map(|g| format!("it leaves out {g}")));
        let library = all.keys().find_map(|p| p.strip_suffix("library/manifest.json")).expect("its manifest").to_string();
        sound(files, &all, &dir.path().join(library).join("library"), None, wrong)
    });
    Said { counts: format!("{} stages converted, {} scripts", asked.len(), scripts.iter().sum::<usize>()), wrong }
}

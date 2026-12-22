//! Every call a converted fighter's code makes on an engine object is one the engine is known to
//! answer: declared in its published scripting api (`mappings/fm_api.jsonc`), or used by the runtime
//! tables and skeletons, which run in it already. A name it does not know takes the rest of the move
//! down with it, and says nothing while converting. Skips cleanly without the corpus.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        if p.is_dir() { files(&p, out) } else { out.push(p) }
    }
}

/// a script's code alone: no comments, and its texts emptied
fn bare(code: &str) -> String {
    let texts = regex::Regex::new(r#""(?:[^"\\]|\\.)*""#).unwrap();
    let blocks = regex::Regex::new(r"(?s)/\*.*?\*/").unwrap();
    let code = blocks.replace_all(code, "").into_owned();
    code.lines().map(|l| { let l = texts.replace_all(l, "\"\"").into_owned(); l.split("//").next().unwrap_or("").to_string() }).collect::<Vec<_>>().join("\n")
}

fn known() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let api = std::fs::read_to_string(root.join("mappings/fm_api.jsonc")).unwrap();
    let mut out: BTreeSet<String> = regex::Regex::new(r#"(?m)^\s*"(\w+)",?\s*$"#).unwrap().captures_iter(&api).map(|c| c[1].to_string()).collect();
    let call = regex::Regex::new(r"\.([A-Za-z_]\w*)\(").unwrap();
    let mut runtime = Vec::new();
    files(&root.join("runtime"), &mut runtime);
    for p in runtime {
        let Ok(t) = std::fs::read_to_string(&p) else { continue };
        out.extend(call.captures_iter(&t).map(|c| c[1].to_string()));
    }
    out
}

fn calls_known(name: &str) {
    let Some(dir) = common::shared_conversion(name) else { return };
    let known = known();
    let mut paths = Vec::new();
    files(&dir.join(name).join("library"), &mut paths);
    let call = regex::Regex::new(r"(\bexports|\b__source)?\.([A-Za-z_]\w*)\(").unwrap();
    // (what an object publishes for others is its own script's: `exports`; a function a record of its own code keeps is called off that record)
    let own = regex::Regex::new(r"\b([A-Za-z_]\w*)(?::| =) function\b").unwrap();
    let mut unknown: BTreeMap<String, String> = BTreeMap::new();
    for p in paths {
        let text = match p.extension().and_then(|e| e.to_str()) {
            Some("hx") => std::fs::read_to_string(&p).unwrap(),
            Some("entity") => {
                let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
                v["keyframes"].as_array().into_iter().flatten().filter_map(|k| k["code"].as_str()).collect::<Vec<_>>().join("\n")
            }
            _ => continue,
        };
        let text = bare(&text);
        let mine: BTreeSet<&str> = own.captures_iter(&text).map(|c| c.get(1).unwrap().as_str()).collect();
        for c in call.captures_iter(&text) {
            if c.get(1).is_some() || known.contains(&c[2]) || mine.contains(&c[2]) { continue }
            unknown.entry(c[2].to_string()).or_insert_with(|| p.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    assert!(unknown.is_empty(), "{name} calls what no table declares: {unknown:?}");
}

#[test]
fn sandbags_calls_are_the_engines() { calls_known("sandbag") }

#[test]
fn marios_calls_are_the_engines() { calls_known("mario") }

#[test]
fn pikachus_calls_are_the_engines() { calls_known("pikachu") }

//! A fighter is written as plain Fraymakers code: its own class runs as the fighter, its clips'
//! frame scripts are its functions, and the rules the source's engine plays every fighter by are
//! `runtime/native/fighter_rules.hx`. These fighters leave no statement of their code out. Skips
//! cleanly without the corpus.

mod common;

fn native(name: &str) {
    let Some(dir) = common::shared_conversion(name) else { return };
    let out = dir.join(name);
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("port_report.json")).unwrap()).unwrap();
    let left_out: Vec<&str> = report["gaps"].as_array().into_iter().flatten()
        .chain(report["projectile_gaps"].as_object().into_iter().flat_map(|o| o.values()).flat_map(|v| v.as_array().into_iter().flatten()))
        .filter_map(|v| v.as_str()).filter(|g| g.starts_with("not ported:")).collect();
    assert!(left_out.is_empty(), "{name} leaves statements out: {left_out:?}");
    let scripts = out.join("library/scripts");
    let script = std::fs::read_dir(&scripts).unwrap().flatten().map(|e| e.path().join("Script.hx")).find(|p| p.exists()).unwrap();
    let text = std::fs::read_to_string(&script).unwrap();
    for runtime in ["PeptideRuntime", "AS3.", "DATA.", "Fighters.", "Attacks."] {
        assert!(!text.contains(runtime), "{name}'s script names {runtime}, which nothing defines");
    }
    // the source's own say over a hit: a throw's box and the foe held, told as a box connects
    for part in ["function throwBoxConnected(e)", "\tself.addEventListener(GameObjectEvent.HITBOX_CONNECTED, throwBoxConnected, { persistent: true });",
                 "stats.metadata.bypassGrabbed == true", "stats.disabled = true;"] {
        assert!(text.contains(part), "{name}'s script has no `{part}`");
    }
    // and everything it listens with from its start is there to be told
    let start = text.lines().skip_while(|l| *l != "function initialize() {").take_while(|l| *l != "}");
    for l in start.filter(|l| l.trim_start().starts_with("self.addEventListener(")) {
        let told = l.split(", ").nth(1).unwrap_or("").trim_end_matches(");");
        assert!(told.starts_with("function(") || text.contains(&format!("function {told}(")), "{name} listens with `{told}`, which it does not have");
    }
}

#[test]
fn sandbag_is_plain_fraymakers_code() { native("sandbag") }

#[test]
fn mario_is_plain_fraymakers_code() { native("mario") }

#[test]
fn samus_is_plain_fraymakers_code() { native("samus") }

#[test]
fn link_is_plain_fraymakers_code() { native("link") }

#[test]
fn pikachu_is_plain_fraymakers_code() { native("pikachu") }

#[test]
fn fox_is_plain_fraymakers_code() { native("fox") }

#[test]
fn rayman_is_plain_fraymakers_code() { native("rayman") }

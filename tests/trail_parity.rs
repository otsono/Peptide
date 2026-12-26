//! the trail plugin's two halves draw the same: the Fraymakers half (run in node the way the editor
//! runs it) and the SSF2 half (compiled by as3c, run on SSF2's own AIR runtime) are put on the same
//! scripted fighter, every mode, and what each lays down is compared frame by frame: the points
//! along the trail, their side of the fighter, the fade and the anchor. what is drawn over those points
//! is each half's own (rows of pictures there, triangles here), so only that something shows is held
//! to. skips when node or SSF2 is not there to run them.
#![cfg(target_os = "macos")]

use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn compare(fm: &str, ssf2: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let (mut mode, mut frame) = (String::new(), 0);
    let (a, b): (Vec<&str>, Vec<&str>) = (fm.lines().collect(), ssf2.lines().collect());
    if a.len() != b.len() { problems.push(format!("{} lines from Fraymakers, {} from SSF2", a.len(), b.len())); }
    for (x, y) in a.iter().zip(&b) {
        if x.starts_with("MODE") || x.starts_with("LOG") || x.is_empty() {
            if x != y { problems.push(format!("{x} | {y}")); }
            if let Some(m) = x.strip_prefix("MODE ") { mode = m.to_string(); frame = 0; }
            continue;
        }
        frame += 1;
        let (p, q): (Value, Value) = (serde_json::from_str(x).unwrap(), serde_json::from_str(y).unwrap_or(Value::Null));
        if (&p["pl"], &p["tail"]) != (&q["pl"], &q["tail"]) {
            problems.push(format!("{mode} frame {frame}: points laid {} {} vs {} {}", p["pl"], p["tail"], q["pl"], q["tail"]));
            continue;
        }
        let nums = |v: &Value| -> Vec<Vec<Option<f64>>> { v.as_array().into_iter().flatten().map(|r| r.as_array().into_iter().flatten().map(Value::as_f64).collect()).collect() };
        for (u, v) in nums(&p["pts"]).iter().zip(nums(&q["pts"]).iter()) {
            if u.iter().zip(v).any(|(m, n)| matches!((m, n), (Some(m), Some(n)) if (m - n).abs() > 1e-6 * m.abs().max(1.0))) {
                problems.push(format!("{mode} frame {frame}: point {u:?} vs {v:?}"));
                break;
            }
        }
        // how faded it is, how far it has turned, and where its anchor is
        let set = |v: &Value| -> Vec<Option<f64>> { v["set"].as_array().into_iter().flatten().map(Value::as_f64).collect() };
        let (s, z) = (set(&p), set(&q));
        if s.len() != z.len() || s.iter().zip(&z).any(|(m, n)| (m.unwrap_or(f64::NAN) - n.unwrap_or(f64::NAN)).abs() > 1e-6) {
            problems.push(format!("{mode} frame {frame}: {s:?} vs {z:?}"));
        }
        if p["drawn"] != q["drawn"] { problems.push(format!("{mode} frame {frame}: drawn {} vs {}", p["drawn"], q["drawn"])); }
    }
    problems
}

#[test]
fn both_halves_draw_the_same() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plugin = root.join("plugins/trail");
    let Ok(fm) = Command::new("node").arg(root.join("tests/trail_parity/fm.js")).arg(root.join("src/ui/app.js"))
        .arg(plugin.join("fraymakers/scripts/TrailController.hx")).arg(plugin.join("fraymakers/scripts/Trail.hx")).output() else {
        eprintln!("skipped: no node to run the Fraymakers half in");
        return;
    };
    assert!(fm.status.success(), "the Fraymakers half did not run: {}", String::from_utf8_lossy(&fm.stderr));
    let mut sources = vec![as3c::Source { path: "Probe.as".into(), text: std::fs::read_to_string(root.join("tests/trail_parity/Probe.as")).unwrap() }];
    for name in ["Trail", "TrailController", "TrailPicture", "TrailPieces"] {
        let path = plugin.join(format!("ssf2/peptide/trail/{name}.as"));
        sources.push(as3c::Source { path: path.display().to_string(), text: std::fs::read_to_string(&path).unwrap() });
    }
    let Some(ran) = as3c::air::run_sources(&sources, &["Probe".to_string()]) else {
        eprintln!("skipped: no SSF2 app to run the SSF2 half in");
        return;
    };
    let ssf2 = ran.expect("the SSF2 half did not run").remove(0).expect("the SSF2 half threw");
    // a look saved by the project is its mode with the settings it keeps, not the mode as it is
    let drawn = |mode: &str| ssf2.split(&format!("MODE {mode}\n")).nth(1).unwrap().split("MODE ").next().unwrap().to_string();
    assert!(drawn("MINE").ends_with("LOG \n") && drawn("MINE") != drawn("SWORD_TRAIL_BOLD"), "{}", drawn("MINE"));
    // a box that never moves on its owner is laid as the owner moves: a comet on a projectile
    let laid: Value = serde_json::from_str(drawn("CARRIED").lines().nth(11).unwrap()).unwrap();
    assert!(laid["pl"].as_i64().unwrap() > 11 && laid["drawn"] == true, "a comet carried along drew nothing: {laid}");
    let problems = compare(&String::from_utf8_lossy(&fm.stdout), &ssf2);
    assert!(problems.is_empty(), "the halves draw differently:\n{}", problems.join("\n"));
}

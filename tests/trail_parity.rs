//! the trail plugin's two halves draw the same: the Fraymakers half (run in node the way the editor
//! runs it) and the SSF2 half (compiled by as3c, run on SSF2's own AIR runtime) are put on the same
//! scripted fighter, every mode, and what each lays down is compared frame by frame: the points
//! along the trail exactly, the pictures within what Flash keeps of a picture's place (twentieths of
//! a pixel, 1/256 of opacity). skips when node or SSF2 is not there to run them.
#![cfg(target_os = "macos")]

use serde_json::Value;
use std::path::Path;
use std::process::Command;

// the most each picture value may differ by, after (layer, slot): x, y, scaleX, scaleY, rotation, alpha
const PICTURE_SLACK: [f64; 6] = [0.051, 0.051, 2e-4, 2e-4, 0.02, 1.0 / 255.0 + 1e-6];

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
        let (ps, qs) = (nums(&p["spr"]), nums(&q["spr"]));
        if ps.len() != qs.len() { problems.push(format!("{mode} frame {frame}: {} pictures shown vs {}", ps.len(), qs.len())); continue; }
        for (u, v) in ps.iter().zip(&qs) {
            let at = |r: &Vec<Option<f64>>, i: usize| r.get(i).copied().flatten().unwrap_or(f64::NAN);
            let mut off = u[..2] != v[..2];
            for (i, slack) in PICTURE_SLACK.iter().enumerate() {
                let d = if i == 4 { ((at(u, 6) - at(v, 6) + 540.0) % 360.0 - 180.0).abs() } else { (at(u, i + 2) - at(v, i + 2)).abs() };
                if d.is_nan() || d > *slack { off = true; }
            }
            if off { problems.push(format!("{mode} frame {frame}: picture {u:?} vs {v:?}")); break; }
        }
    }
    problems
}

#[test]
fn both_halves_draw_the_same() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plugin = root.join("plugins/trail");
    let Ok(fm) = Command::new("node").arg(root.join("tests/trail_parity/fm.js")).arg(root.join("src/peptide_ui.html"))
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
    let problems = compare(&String::from_utf8_lossy(&fm.stdout), &ssf2);
    assert!(problems.is_empty(), "the halves draw differently:\n{}", problems.join("\n"));
}

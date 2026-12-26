//! the trail plugin's two halves draw the same: the Fraymakers half (run in node the way the editor
//! runs it) and the SSF2 half (compiled by as3c, run on the test machine of `test_content`) are put on
//! the same scripted fighter, every mode, and what each lays down is compared frame by frame: the points
//! along the trail, their side of the fighter, the fade and the anchor, and once a mode its settings and
//! each layer's place, width, colours and strength. how a layer is put over those points is each half's own
//! (rows of pictures there, triangles here), so only that something shows is held to. `cargo run --release -p as3c --example air -- trail` runs the SSF2 half on the player itself.

use serde_json::Value;
use std::path::Path;
use test_content::{avm, node};

/// every value the two halves say otherwise. a width (of the box, or in pixels), colour or strength along a layer has room: each half
/// keeps a list of them, at places of its own (up to 0.008, 1.1 of 255 and 0.049 apart as they are)
fn apart(at: &str, p: &Value, q: &Value, out: &mut Vec<String>) {
    match (p, q) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => for (n, (x, y)) in a.iter().zip(b).enumerate() { apart(&format!("{at}.{n}"), x, y, out); },
        (Value::Object(a), Value::Object(b)) => for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) { apart(&format!("{at}.{k}"), &p[k], &q[k], out); },
        (Value::Array(a), Value::Array(b)) => out.push(format!("{at}: {} of them vs {}", a.len(), b.len())),
        _ => {
            let room = if at.contains(".widths.") { 0.01 } else if at.contains(".colors.") { 1.5 } else if at.contains(".strength.") { 0.05 } else { 1e-6 };
            let same = match (p.as_f64(), q.as_f64()) { (Some(m), Some(n)) => (m - n).abs() <= room, _ => p == q };
            if !same { out.push(format!("{at}: {p} vs {q}")); }
        }
    }
}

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
        if let Some(x) = x.strip_prefix("LOOK ") {
            apart(&mode, &serde_json::from_str(x).unwrap(), &serde_json::from_str(y.strip_prefix("LOOK ").unwrap_or("null")).unwrap(), &mut problems);
            continue;
        }
        frame += 1;
        let (p, q): (Value, Value) = (serde_json::from_str(x).unwrap(), serde_json::from_str(y).unwrap_or(Value::Null));
        if (&p["pl"], &p["tail"]) != (&q["pl"], &q["tail"]) {
            problems.push(format!("{mode} frame {frame}: points laid {} {} vs {} {}", p["pl"], p["tail"], q["pl"], q["tail"]));
            continue;
        }
        let nums = |v: &Value| -> Vec<Vec<Option<f64>>> { v.as_array().into_iter().flatten().map(|r| r.as_array().into_iter().flatten().map(Value::as_f64).collect()).collect() };
        let (s, z) = (nums(&p["pts"]), nums(&q["pts"]));
        if s.len() != z.len() { problems.push(format!("{mode} frame {frame}: {} points vs {}", s.len(), z.len())); }
        for (u, v) in s.iter().zip(&z) {
            if u.len() != v.len() || u.iter().zip(v).any(|(m, n)| match (m, n) { (Some(m), Some(n)) => (m - n).abs() > 1e-6 * m.abs().max(1.0), _ => m != n }) {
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
        // a lunge's image and a stab's blade are placed by each half itself: it takes up the same room (a slice there reaches a pixel over the next)
        let (s, z) = (nums(&serde_json::json!([p["spans"]])), nums(&serde_json::json!([q["spans"]])));
        if s != z && (s[0].len() != z[0].len() || s[0].iter().zip(&z[0]).any(|(m, n)| (m.unwrap_or(f64::NAN) - n.unwrap_or(f64::NAN)).abs() > 1.5)) { problems.push(format!("{mode} frame {frame}: fills {s:?} vs {z:?}")); }
        if p["drawn"] != q["drawn"] { problems.push(format!("{mode} frame {frame}: drawn {} vs {}", p["drawn"], q["drawn"])); }
    }
    problems
}

#[test]
fn both_halves_draw_the_same() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plugin = root.join("plugins/trail");
    let fm = node::run([root.join("tests/suite/trail_parity/fm.js"), root.join("src/ui/app.js"), plugin.join("fraymakers/scripts/TrailController.hx"), plugin.join("fraymakers/scripts/Trail.hx")]);
    let mut sources: Vec<_> = ["Probe.as", "Seen.as"].map(|n| as3c::Source { path: n.into(), text: std::fs::read_to_string(root.join("tests/suite/trail_parity").join(n)).unwrap() }).into();
    for name in ["Trail", "TrailController", "TrailPicture", "TrailPieces"] {
        let path = plugin.join(format!("ssf2/peptide/trail/{name}.as"));
        sources.push(as3c::Source { path: path.display().to_string(), text: std::fs::read_to_string(&path).unwrap() });
    }
    let block = as3c::compile_bytes(&sources).unwrap_or_else(|e| panic!("the SSF2 half does not compile:\n{}", e.join("\n")));
    // (the modes have nothing to do with one another: each machine runs its share of them)
    let of = std::thread::available_parallelism().map_or(4, |n| n.get()).min(9);
    let parts: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = (0..of).map(|at| s.spawn({ let block = &block; move || avm::with(|vm| {
            vm.load(block).expect("the SSF2 half did not load");
            let said = vm.call_static("Probe", "part", &[avm::Value::Int(at as i32), avm::Value::Int(of as i32)]).expect("the SSF2 half threw");
            vm.text(&said).unwrap()
        }) })).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let modes: Vec<Vec<&str>> = parts.iter().map(|p| p.split("MODE ").skip(1).collect()).collect();
    let ssf2: String = (0..modes.iter().map(Vec::len).sum()).map(|n| format!("MODE {}", modes[n % of][n / of])).collect();
    // a look saved by the project is its mode with the settings it keeps, not the mode as it is
    let drawn = |mode: &str| ssf2.split(&format!("MODE {mode}\n")).nth(1).unwrap().split("MODE ").next().unwrap().to_string();
    assert!(drawn("MINE").ends_with("LOG \n") && drawn("MINE") != drawn("SWORD_TRAIL_BOLD"), "{}", drawn("MINE"));
    // `trailDefaults` gives a move with no mode of its own all of a look: a recipe, and its settings over those of the look it names
    assert_eq!(drawn("ALLCUSTOM"), drawn("CUSTOM"));
    assert!(drawn("ALLMINE").ends_with("LOG \n") && drawn("ALLMINE") != drawn("MINE"), "{}", drawn("ALLMINE"));
    // a box that never moves on its owner is laid as the owner moves: a comet on a projectile
    let laid: Value = serde_json::from_str(drawn("CARRIED").lines().nth(11).unwrap()).unwrap();
    assert!(laid["pl"].as_i64().unwrap() > 11 && laid["drawn"] == true, "a comet carried along drew nothing: {laid}");
    // a colour too dark to see over a stage is brought up
    let look: Value = serde_json::from_str(drawn("CARRIED").lines().find_map(|l| l.strip_prefix("LOOK ")).unwrap()).unwrap();
    assert_eq!(look["layers"][0]["colors"][0].to_string(), "[37,37,191]");
    // a blade's point is the end away from the hand, however the stab began (kept in the fighter's own facing: 1 is ahead)
    for n in 1..12 {
        let aimed: Value = serde_json::from_str(drawn("STABBED").lines().nth(n).unwrap()).unwrap();
        assert!(aimed["set"][5].as_f64().unwrap() >= 0.0, "frame {}: the blade points back at the hand: {aimed}", n + 1);
    }
    // each thrust of a flurry lights the blade again, and once the last is over it goes out
    let lit = |n: usize| serde_json::from_str::<Value>(drawn("AGAIN").lines().nth(n).unwrap()).unwrap()["set"][7].as_f64().unwrap();
    assert!([1, 5, 8].iter().all(|n| lit(*n) > 1.0) && lit(4) < 1.0 && lit(11) < 0.6, "{:?}", (0..12).map(lit).collect::<Vec<_>>());
    assert!(drawn("STABBED").lines().nth(4).unwrap().contains("spans"), "the stab drew no blade");
    let problems = compare(&fm, &ssf2);
    assert!(problems.is_empty(), "the halves draw differently:\n{}", problems.join("\n"));
}

/// a change in the panel reaches the moves it is for and no others, whichever version of the trail's script the project has
#[test]
fn a_change_for_all_moves_leaves_the_others_as_they_were() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for script in ["plugins/trail/fraymakers/scripts/TrailController.hx", "plugins/trail/past/3/TrailController.hx"] {
        node::run([root.join("tests/suite/trail_parity/edits.js"), root.into(), root.join(script), "250".into(), "1".into()]);
    }
}

//! the cases of this crate's tests that run code, on the player itself in place of the test machine: that the
//! strings they want are what it gives. needs a Mac with the SSF2 app.
//!   cargo run --release -p as3c --example air [-- runs|transplant|kinds|packages|written|stats|trail|pictures|morphs|sounds ...]

mod common;
mod pictures;
mod player;
mod sounds;
#[path = "../../tests/suite/runs.rs"]
mod runs;
#[path = "../../tests/suite/stats_write.rs"]
mod stats_write;
#[path = "../../tests/suite/transplant.rs"]
mod transplant;
#[path = "../../tests/suite/transplant_kinds.rs"]
mod transplant_kinds;
#[path = "../../tests/suite/transplant_packages.rs"]
mod transplant_packages;

/// how far the numbers of two values are apart at most, none where they differ in anything else
fn apart(a: &serde_json::Value, b: &serde_json::Value) -> Option<f64> {
    use serde_json::Value::*;
    match (a, b) {
        (Number(a), Number(b)) => Some((a.as_f64()? - b.as_f64()?).abs()),
        (Array(a), Array(b)) if a.len() == b.len() => a.iter().zip(b).try_fold(0.0f64, |m, (a, b)| Some(m.max(apart(a, b)?))),
        // (a picture's colours, which the player keeps no more exactly than a pixel shows them, and not at all where
        // it shows none)
        (Object(a), Object(b)) if a.len() == b.len() && a.contains_key("colors") && a.contains_key("strength") => {
            let (mut a, mut b) = (a.clone(), b.clone());
            let (one, two) = (a.remove("colors")?, b.remove("colors")?);
            for ((x, y), s) in one.as_array()?.iter().zip(two.as_array()?).zip(a["strength"].as_array()?) {
                if s.as_f64()? > 0.0 && apart(x, y)? * s.as_f64()? > 1.5 { return None; }
            }
            apart(&Object(a), &Object(b))
        }
        (Object(a), Object(b)) if a.contains_key("colors") && !a.contains_key("strength") && a.len() == b.len() => {
            let (mut a, mut b) = (a.clone(), b.clone());
            if apart(&a.remove("colors")?, &b.remove("colors")?)? > 2.0 { return None; }
            apart(&Object(a), &Object(b))
        }
        (Object(a), Object(b)) if a.len() == b.len() => a.iter().try_fold(0.0f64, |m, (k, a)| Some(m.max(apart(a, b.get(k)?)?))),
        _ => (a == b).then_some(0.0),
    }
}

/// the trail's SSF2 half gives the test machine's numbers
fn trail() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sources: Vec<as3c::Source> = ["tests/suite/trail_parity/Probe.as", "tests/suite/trail_parity/Seen.as", "plugins/trail/ssf2/peptide/trail/Trail.as", "plugins/trail/ssf2/peptide/trail/TrailController.as", "plugins/trail/ssf2/peptide/trail/TrailPicture.as", "plugins/trail/ssf2/peptide/trail/TrailPieces.as"]
        .map(|p| as3c::Source { path: p.into(), text: std::fs::read_to_string(root.join(p)).unwrap() }).into();
    let block = as3c::compile_bytes(&sources).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let (there, here) = (common::run(&block, &["Probe".into()]), test_content::avm::run(&block, &["Probe".into()]).unwrap());
    let (there, here) = (there[0].as_ref().unwrap(), here[0].as_ref().unwrap());
    let mut far = 0.0f64;
    for (n, (a, b)) in there.lines().zip(here.lines()).enumerate() {
        // (an object's fields come in no set order)
        let read = |l: &str| serde_json::from_str::<serde_json::Value>(l.strip_prefix("LOOK ").unwrap_or(l)).unwrap_or_else(|_| l.into());
        far = far.max(apart(&read(a), &read(b)).unwrap_or_else(|| panic!("line {}:\n{a}\n{b}", n + 1)));
    }
    assert_eq!(there.lines().count(), here.lines().count());
    // (the player keeps what is on the stage at whole twentieths of a pixel, the test machine where it was put)
    println!("trail numbers at most {far:e} apart");
    assert!(far <= 0.025 + 1e-9);
}

fn main() {
    let cases: [(&str, fn()); 10] = [("runs", runs::check), ("transplant", transplant::check), ("kinds", transplant_kinds::check), ("packages", transplant_packages::changes), ("written", transplant_packages::written), ("stats", stats_write::check), ("trail", trail), ("pictures", pictures::check), ("morphs", pictures::morphing), ("sounds", sounds::check)];
    let asked: Vec<String> = std::env::args().skip(1).collect();
    if let Some(a) = asked.iter().find(|a| !cases.iter().any(|c| c.0 == *a)) { panic!("no {a}: {}", cases.map(|c| c.0).join(", ")); }
    for (name, case) in cases {
        if asked.is_empty() || asked.iter().any(|a| a == name) { case(); println!("{name}: ok"); }
    }
}

//! the checks on SSF2's own files: every package of a folder of them and of the installed game read, written,
//! run and patched, and a fixed few converted, imported and published. nothing is skipped: without the files or
//! the game it stops. needs a Mac with the SSF2 app.
//!   cargo run --release -p as3c --example real [-- reader tags ...]
//! a fighter's or stage's name converts that one alone. `--profile quick` in place of `--release` while fixing

mod app;
mod by_hand;
mod files;
mod played;
mod read;
mod whole;

// the test app, and what the test suites ask of a conversion, asked here of real ones
#[path = "../air/common.rs"]
#[allow(dead_code, unused_imports)]
mod air;
#[path = "../air/player.rs"]
#[allow(dead_code, unused_imports)]
mod player;
#[path = "../../../ssf2-converter/tests/suite/common/mod.rs"]
mod project;
/// (both suites call their own `common`)
#[allow(unused_imports)]
mod common { pub use crate::{air::*, project::*}; }
#[path = "../../../ssf2-converter/tests/suite/box_stats.rs"]
#[allow(dead_code, unused_imports)]
mod box_stats;
#[path = "../../../ssf2-converter/tests/suite/converted_parses.rs"]
#[allow(dead_code, unused_imports)]
mod converted_parses;
#[path = "../../../ssf2-converter/tests/suite/crafty.rs"]
#[allow(dead_code, unused_imports)]
mod crafty;
#[path = "../../../ssf2-converter/tests/suite/engine_calls.rs"]
#[allow(dead_code, unused_imports)]
mod engine_calls;
#[path = "../../../ssf2-converter/tests/suite/guid_uniqueness.rs"]
#[allow(dead_code, unused_imports)]
mod guid_uniqueness;
#[path = "../../../ssf2-converter/tests/suite/native_fighters.rs"]
#[allow(dead_code, unused_imports)]
mod native_fighters;
#[path = "../../../ssf2-converter/tests/suite/source_model.rs"]
#[allow(dead_code, unused_imports)]
mod source_model;
#[path = "../../tests/suite/transplant_packages.rs"]
#[allow(dead_code, unused_imports)]
mod transplant_packages;
#[path = "../../tests/suite/written_source.rs"]
#[allow(dead_code, unused_imports)]
mod written_source;

use files::{caught, Files, Said};
use std::time::Instant;

type Check = (&'static str, fn(&Files) -> Said);
const READ: [Check; 10] = [
    ("reader", read::reader), ("blocks", read::blocks), ("tags", read::tags), ("model", read::model), ("fighters", read::fighters),
    ("source", read::source), ("values", read::values), ("clips", read::clips), ("items", read::items), ("stages", read::stages),
];
const WHOLE: [Check; 2] = [("converted", whole::fighters), ("stage-ports", whole::stages)];
const APP: [Check; 7] = [("shared", app::shared), ("stage", app::stage), ("names", app::names), ("scripts", app::scripts), ("colours", app::colours), ("music", app::music), ("patch", app::patch)];
const PLAYED: [Check; 2] = [("changed", played::changed), ("written", played::written)];

fn main() {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    let stop = |why: String| -> ! { eprintln!("real: {why}"); std::process::exit(1) };
    let names: Vec<&str> = [&READ[..], &WHOLE, &APP, &PLAYED].concat().iter().map(|c| c.0).collect();
    // (what `converted` and `stage-ports` convert, each asked for by its own name too)
    let one = |a: &str| if whole::FIGHTERS.iter().any(|f| f.0 == a) { Some("converted") } else { read::STAGES.contains(&a).then_some("stage-ports") };
    if let Some(a) = asked.iter().find(|a| !names.contains(&a.as_str()) && one(a).is_none()) {
        stop(format!("no check {a}: {}, or one of {}", names.join(", "), whole::FIGHTERS.iter().map(|f| f.0).chain(read::STAGES).collect::<Vec<_>>().join(", ")))
    }
    let mut files = Files::find().unwrap_or_else(|e| stop(e));
    files.only = asked.iter().filter(|a| one(a).is_some()).cloned().collect();
    rayon::ThreadPoolBuilder::new().num_threads(6).build_global().unwrap();
    std::panic::set_hook(Box::new(|_| {}));
    let all = Instant::now();
    let run = |some: &[Check]| -> Vec<String> { some.iter().filter(|c| asked.is_empty() || asked.iter().any(|a| a == c.0 || one(a) == Some(c.0))).flat_map(|(name, check)| {
        let from = Instant::now();
        let said = caught(|| check(&files)).unwrap_or_else(|e| Said { counts: "stopped".into(), wrong: vec![e] });
        println!("{:<6} {name:<12} {:>6.1}s  {}{}", if said.wrong.is_empty() { "ok" } else { "FAILED" }, from.elapsed().as_secs_f64(), said.counts,
            if said.wrong.is_empty() { String::new() } else { format!(", {} wrong", said.wrong.len()) });
        said.wrong.into_iter().map(|w| format!("{name}: {w}")).collect::<Vec<_>>()
    }).collect() };
    // (the app is built as the first checks run: compiling it is most of a first run)
    if APP.iter().any(|c| asked.is_empty() || asked.iter().any(|a| a == c.0)) {
        std::thread::spawn(move || { if caught(app::app).is_ok() { println!("       the app is built after {:.0}s", all.elapsed().as_secs_f64()) } });
    }
    let mut wrong = run(&READ);
    // (conversions are one at a time here and the app has processes of its own: beside each other)
    wrong.extend(std::thread::scope(|s| { let whole = s.spawn(|| run(&WHOLE)); let app = run(&APP); [whole.join().unwrap(), app].concat() }));
    wrong.extend(run(&PLAYED));
    println!("{:.0}s in all", all.elapsed().as_secs_f64());
    if !wrong.is_empty() {
        // (one fault can be in every package there is)
        let mut told = std::collections::BTreeMap::<&str, usize>::new();
        for w in &wrong {
            let n = told.entry(w.split(':').next().unwrap()).or_default();
            *n += 1;
            if *n <= 10 { println!("\n{}", w.chars().take(4000).collect::<String>()); }
        }
        stop(format!("{} wrong{}", wrong.len(), if told.values().any(|n| *n > 10) { ", the first ten of each check above" } else { "" }));
    }
}

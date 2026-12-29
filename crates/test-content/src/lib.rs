//! made-up SSF2 packages for the tests, built from nothing by Peptide's own compiler and package
//! writer. everything in them is ours, so any test runs from the repository alone.
//!
//! a test takes one of the ready-made ones (`Fighter::hero`, `Stage::yard`, `misc`, `music`) and changes what it is
//! about, or lays out its own `Parts` and hands them to `package`. all of it is bytes in memory;
//! `write` puts a package in a folder for the calls that want a file.

pub mod avm;
pub mod node;
pub mod blocks;
mod fighter;
pub mod media;
pub mod script;
mod shared;
mod stage;

pub use fighter::{fighters, fighters_with, turn, Fighter, Move, Shot};
pub use shared::{costumes, misc, music, tone, Costume, HERO_COLORS};
pub use stage::{Edges, Stage};
pub use ssf2_converter::package_build::{container, Clip, Parts, Place, What};
pub use as3c::Source;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// what the shell had set for Peptide, taken out of the environment before a program with this crate in
/// it starts: no test finds an installed game, other tables or a debugging switch there, whichever runs
/// first. (`PEPTIDE_RECORD_*` stays: it is how a recording is asked for)
static SHELL: OnceLock<BTreeMap<String, OsString>> = OnceLock::new();

extern "C" fn take_shell() {
    let ours = |n: &str| (n.starts_with("PEPTIDE_") && !n.starts_with("PEPTIDE_RECORD_")) || n.starts_with("FRAY_") || n == "DUMP_PARITY";
    let set: BTreeMap<String, OsString> = std::env::vars_os().filter_map(|(n, v)| Some((n.into_string().ok()?, v))).filter(|(n, _)| ours(n)).collect();
    // (nothing else runs yet, so nothing can be reading the environment)
    for name in set.keys() { std::env::remove_var(name); }
    let _ = SHELL.set(set);
}

// run by the system's loader ahead of `main`, where each system looks for such a function
#[used]
#[cfg_attr(target_vendor = "apple", link_section = "__DATA,__mod_init_func")]
#[cfg_attr(windows, link_section = ".CRT$XCU")]
#[cfg_attr(not(any(windows, target_vendor = "apple")), link_section = ".init_array")]
static BEFORE_MAIN: extern "C" fn() = take_shell;

/// what the shell had set, by name, for an example run by hand
pub fn shell() -> &'static BTreeMap<String, OsString> { SHELL.get().expect("the environment is cleared before main") }

/// the matrix that leaves a thing where it is
pub const STILL: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// the layer packages are built on: its compiled block, and the classes in it
pub struct Api { pub block: Vec<u8>, pub classes: Vec<String> }

pub fn api() -> &'static Api {
    static API: OnceLock<Api> = OnceLock::new();
    shell(); // (every package is built on this, so a system that skips the clearing fails here)
    API.get_or_init(|| {
        let sources = api_sources();
        let classes = sources.iter().map(|s| s.path.trim_end_matches(".as").to_string()).collect();
        Api { block: as3c::compile_bytes(&sources).unwrap_or_else(|e| panic!("the test api does not compile: {}", e.join("\n"))), classes }
    })
}

/// the layer's own source, a file per class
pub fn api_sources() -> Vec<Source> {
    include_str!("../as/api.as").split("\n----\n").map(|text| {
        let at = text.find(" class ").expect("a class in each part") + 7;
        let name = text[at..].split_whitespace().next().unwrap();
        Source { path: format!("{name}.as"), text: text.to_string() }
    }).collect()
}

/// source named by the class it declares
pub fn source(class: &str, text: impl Into<String>) -> Source { Source { path: format!("{class}.as"), text: text.into() } }

/// `sources` compiled on top of the layer, into `parts`, as a movie
pub fn swf(mut parts: Parts, sources: &[Source]) -> Vec<u8> {
    let api = api();
    parts.code = as3c::compile_beside(&api.classes, sources).unwrap_or_else(|e| panic!("the test package does not compile: {}", e.join("\n")));
    parts.base.insert(0, api.block.clone());
    parts.painted = true;
    ssf2_converter::package_build::swf(&parts, 10, 30.0).expect("the test package is written")
}

/// as `swf`, in the container a `.ssf` file is
pub fn package(parts: Parts, sources: &[Source]) -> Vec<u8> { ssf2_converter::package_build::container(&swf(parts, sources)) }

/// a package written as `<dir>/<name>.ssf`
pub fn write(dir: &Path, name: &str, package: &[u8]) -> PathBuf {
    std::fs::create_dir_all(dir).expect("the folder is made");
    let path = dir.join(format!("{name}.ssf"));
    std::fs::write(&path, package).expect("the package is written");
    path
}

/// a filled rectangle at a depth: left, top, right, bottom
pub fn rect(depth: u16, at: [f64; 4], rgb: [u8; 3]) -> Place {
    Place { depth, what: What::Rect(at, [rgb[0], rgb[1], rgb[2], 255]), matrix: STILL, name: None, alpha: 1.0 }
}

/// clip `index` of a package placed at a depth, at (x, y), under a name
pub fn placed(depth: u16, index: usize, x: f64, y: f64, name: &str) -> Place {
    Place { depth, what: What::Clip(index), matrix: [1.0, 0.0, 0.0, 1.0, x, y], name: (!name.is_empty()).then(|| name.to_string()), alpha: 1.0 }
}

/// picture `key` of a package placed at a depth, its top-left at (x, y)
pub fn picture(depth: u16, key: &str, x: f64, y: f64) -> Place {
    Place { depth, what: What::Picture(key.to_string()), matrix: [1.0, 0.0, 0.0, 1.0, x, y], name: None, alpha: 1.0 }
}

/// a picture of one colour with a lighter top row, so which way up it is can be told
pub fn flat(w: u32, h: u32, rgb: [u8; 3]) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |_, y| {
        let lift = if y == 0 { 40 } else { 0 };
        image::Rgba([rgb[0].saturating_add(lift), rgb[1].saturating_add(lift), rgb[2].saturating_add(lift), 255])
    })
}

/// the class of a clip with code on its frames (from 0), as a package's own timeline classes are
pub fn timeline(class: &str, members: &str, code: &[(usize, String)]) -> Source {
    let (package, short) = class.rsplit_once('.').unwrap_or(("", class));
    let frames = code.iter().map(|(f, _)| format!("{f}, frame{}", f + 1)).collect::<Vec<_>>().join(", ");
    let bodies: String = code.iter().map(|(f, b)| format!("\n\t\tinternal function frame{}():* {{\n\t\t\t{}\n\t\t}}\n", f + 1, b.replace('\n', "\n\t\t\t"))).collect();
    let script = if code.is_empty() { String::new() } else { format!("\n\t\t\taddFrameScript({frames});") };
    source(short, format!("package {package} {{\n\timport flash.display.MovieClip;\n\n\tpublic dynamic class {short} extends MovieClip {{\n\t\tpublic var self:*;\n{members}\n\t\tpublic function {short}() {{\n\t\t\tsuper();{script}\n\t\t}}\n{bodies}\t}}\n}}\n"))
}

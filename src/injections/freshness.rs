//! keeps the injections that come with Peptide up to date with what they do.
//!
//! a built-in injection is a manifest, sometimes a script, and the native parts it names. the
//! manifest and script are kept in the injections repository (its `built-in/` folder), where
//! the marketplace reads them; `injections/built-in` here is a copy `tools/sync-built-in.sh`
//! takes, and the native parts are the patcher's code. when any of those changes, what a person
//! gets from switching it on has changed, so its version has to go up. these tests fail until:
//!
//! 1. `version` is raised in the injection's `injection.jsonc` in the injections repository
//! 2. `tools/sync-built-in.sh` has brought it here
//! 3. `PEPTIDE_RECORD_INJECTIONS=1 cargo test built_in_injections` has recorded it
//!
//! the record (`built_in.lock`, next to this file) holds each one's version and a fingerprint
//! of everything it is made of.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::native_parts;

/// the patcher's source, where a native part's work is
fn patcher() -> &'static str {
    // a checkout may hand the source over with CRLF line ends; the code is the same either way
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    // both games' patchers: a function of the second is `pub fn` in its own file, read here as `fn`
    TEXT.get_or_init(|| [include_str!("../patch/mod.rs"), include_str!("../patch/lookup.rs"), include_str!("../patch/connect.rs"),
        include_str!("../patch/inject.rs"), include_str!("../patch/rollback.rs"),
        include_str!("../ssf2.rs"), include_str!("../../crates/ssf2-converter/src/abc_inject.rs")]
        .join("\n").replace("\r\n", "\n").replace("\npub(crate) fn ", "\nfn ").replace("\npub(crate) const ", "\nconst ").replace("\npub fn ", "\nfn "))
}

/// where each native part's work starts in the patcher. everything those functions call that
/// is named `inject_*`, and every constant of the patcher they name, counts as the part.
const PART_SOURCES: &[(&str, &[&str])] = &[
    (native_parts::ROLLBACK_IMPROVEMENTS, &["inject_rollback_improvements"]),
    (native_parts::ROLLBACK_AUDIO, &["inject_rollback_audio"]),
    (native_parts::ROLLBACK_RESEND, &["inject_rollback_resend_part"]),
    (native_parts::ROLLBACK_ACKS, &["inject_rollback_acks"]),
    (native_parts::ROLLBACK_TIME_SYNC, &["inject_rollback_time_sync"]),
    (native_parts::DRAW_OBJECTS_BETWEEN_TICKS, &["inject_smooth_motion"]),
    (native_parts::FPS_LIMITER_FIX, &["inject_fps_limiter_fix"]),
    (native_parts::ENGINE_SLOWDOWN_FIXES, &["inject_engine_slowdown_fixes"]),
    (native_parts::MORE_HSCRIPT_ERRORS, &["inject_logging_override", "inject_console_display_override", "inject_console_batched_layout", "inject_named_call_error"]),
];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn recording() -> bool {
    std::env::var("PEPTIDE_RECORD_INJECTIONS").is_ok_and(|v| v == "1")
}

/// a top-level function of the patcher, from its `fn` line to its closing brace
fn function_source(name: &str) -> Option<&'static str> {
    let start = patcher().find(&format!("\nfn {name}("))? + 1;
    let end = patcher()[start..].find("\n}\n")? + start + 2;
    Some(&patcher()[start..end])
}

/// a top-level constant of the patcher, its whole line
fn constant_source(name: &str) -> Option<&'static str> {
    let start = patcher().find(&format!("\nconst {name}:"))? + 1;
    let end = patcher()[start..].find('\n')? + start;
    Some(&patcher()[start..end])
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|word| !word.is_empty())
}

/// the code of a part: its functions, the `inject_*` ones they call, and the constants they name
fn part_source(starts: &[&str]) -> String {
    let (mut seen, mut todo): (BTreeSet<&str>, Vec<&str>) = (BTreeSet::new(), starts.to_vec());
    let mut constants = BTreeSet::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name) { continue }
        let body = function_source(name).unwrap_or_else(|| panic!("the patcher has no function {name}: PART_SOURCES is out of date"));
        for word in words(body) {
            if word.starts_with("inject_") && function_source(word).is_some() {
                todo.push(word);
            } else if word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') {
                if let Some(line) = constant_source(word) { constants.insert(line); }
            }
        }
    }
    let mut all = String::new();
    for name in seen { all.push_str(function_source(name).unwrap()); all.push('\n'); }
    for line in constants { all.push_str(line); all.push('\n'); }
    all
}

/// code with its comments and spacing taken out, so only a change to what it does counts
fn code_only(text: &str) -> String {
    text.lines()
        .map(|line| line.split("//").next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// FNV-1a, written out so the fingerprint is the same on every toolchain
fn fingerprint(parts: &[String]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0)) {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

struct BuiltIn {
    id: String,
    version: String,
    fingerprint: String,
}

fn manifest_of(folder: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(folder.join("injection.jsonc")).expect("a built-in injection has a manifest");
    let plain: String = text.lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    serde_json::from_str(&plain).expect("a built-in manifest reads as json once its comment lines are gone")
}

fn built_ins() -> Vec<BuiltIn> {
    let dir = repo().join("injections/built-in");
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&dir).expect("injections/built-in").flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    folders.iter().map(|folder| {
        let manifest = manifest_of(folder);
        let text = |key: &str| manifest[key].as_str().unwrap_or("").to_string();
        // what it is made of: the manifest without its version, its other files, its parts' code
        let mut unversioned = manifest.clone();
        unversioned.as_object_mut().unwrap().remove("version");
        let mut made_of = vec![unversioned.to_string()];
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path())
            .filter(|p| p.is_file() && p.file_name().is_some_and(|n| n != "injection.jsonc")).collect();
        files.sort();
        for file in files {
            made_of.push(file.file_name().unwrap().to_string_lossy().into_owned());
            made_of.push(String::from_utf8_lossy(&std::fs::read(&file).unwrap()).replace("\r\n", "\n"));
        }
        for part in manifest["native"].as_array().into_iter().flatten().filter_map(|p| p.as_str()) {
            let starts = PART_SOURCES.iter().find(|(name, _)| *name == part)
                .unwrap_or_else(|| panic!("{}: native part {part} has no entry in PART_SOURCES (src/injections/freshness.rs)", text("id"))).1;
            made_of.push(code_only(&part_source(starts)));
        }
        BuiltIn { id: text("id"), version: text("version"), fingerprint: fingerprint(&made_of) }
    }).collect()
}

fn newer(version: &str, than: &str) -> bool {
    let numbers = |v: &str| v.split('.').map(|n| n.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    numbers(version) > numbers(than)
}

#[test]
fn built_in_injections_raise_their_version_when_what_they_do_changes() {
    let lock = repo().join("src/injections/built_in.lock");
    let recorded = std::fs::read_to_string(&lock).unwrap_or_default();
    let recorded_of = |id: &str| recorded.lines().filter(|l| !l.starts_with('#')).find_map(|line| {
        let mut cells = line.split_whitespace();
        (cells.next() == Some(id)).then(|| (cells.next().unwrap_or("").to_string(), cells.next().unwrap_or("").to_string()))
    });
    let now = built_ins();
    let mut wrong = Vec::new();
    for own in &now {
        match recorded_of(&own.id) {
            Some((version, print)) if version == own.version && print == own.fingerprint => {}
            Some((version, print)) if print != own.fingerprint && !newer(&own.version, &version) => wrong.push(format!(
                "{} does something different than its version {version} did (its manifest, its script or a native part it names changed): raise \"version\" in built-in/{}/injection.jsonc in the injections repository, then tools/sync-built-in.sh", own.id, own.id)),
            Some((version, _)) if !newer(&own.version, &version) => wrong.push(format!("{}: version {} is not newer than the recorded {version}", own.id, own.version)),
            _ if recording() => {}
            _ => wrong.push(format!("{} {} is not recorded: run PEPTIDE_RECORD_INJECTIONS=1 cargo test built_in_injections", own.id, own.version)),
        }
    }
    assert!(wrong.is_empty(), "\n{}\n", wrong.join("\n"));
    if recording() {
        let mut text = String::from("# each built-in injection's version and a fingerprint of what it is made of.\n# written by PEPTIDE_RECORD_INJECTIONS=1 cargo test built_in_injections (src/injections/freshness.rs)\n");
        for own in &now { text.push_str(&format!("{} {} {}\n", own.id, own.version, own.fingerprint)); }
        std::fs::write(&lock, text).unwrap();
    }
}

/// every file under a folder, by its path from the folder
fn files_under(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut todo = vec![folder.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') { continue }
            if path.is_dir() { todo.push(path); continue }
            let name = path.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/");
            found.push((name, std::fs::read(&path).unwrap_or_default()));
        }
    }
    found.sort();
    found
}

/// with the injections repository checked out next to this one (or named by
/// `PEPTIDE_INJECTIONS_REPO`), the copy here is what it holds. without it there is nothing to
/// compare with, and a release takes its copy from the repository itself.
#[test]
fn built_in_injections_are_the_injections_repository_s() {
    let theirs = std::env::var("PEPTIDE_INJECTIONS_REPO").map(PathBuf::from).unwrap_or_else(|_| repo().join("../Peptide-Injections")).join("built-in");
    if !theirs.is_dir() {
        eprintln!("skipped: no injections repository at {}", theirs.display());
        return;
    }
    let (ours, theirs) = (files_under(&repo().join("injections/built-in")), files_under(&theirs));
    let differing: Vec<&str> = ours.iter().filter(|file| !theirs.contains(file)).chain(theirs.iter().filter(|file| !ours.contains(file)))
        .map(|(name, _)| name.as_str()).collect::<BTreeSet<_>>().into_iter().collect();
    assert!(differing.is_empty(), "injections/built-in is not what the injections repository's built-in/ holds ({}): edit it there, then run tools/sync-built-in.sh", differing.join(", "));
}

#[test]
fn a_change_to_a_part_changes_its_fingerprint_and_a_comment_does_not() {
    let code = part_source(&["inject_rollback_resend_part"]);
    assert!(code.contains("fn inject_rollback_resend(") && code.contains("const RESEND_TICKS:"), "a part is its functions, the ones they call and their constants");
    let commented = code.replace("\nfn inject_rollback_resend(", "\n// a note\n\nfn inject_rollback_resend(");
    assert_eq!(code_only(&code), code_only(&commented));
    assert_ne!(code_only(&code), code_only(&code.replace("const RESEND_TICKS: i32 = 10;", "const RESEND_TICKS: i32 = 11;")));
}

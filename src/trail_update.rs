//! a project's copy of the trail (`plugins/trail/fraymakers`) brought up to the version built in, as the project is
//! opened. the trail's scripts say their version on a line of their own; a copy with none is version 1. each version
//! before this one is kept as it was in `plugins/trail/past/<version>/`, so what was changed in a project's copy since
//! can be told and put into the new one, line by line. where both changed the same lines nothing is written, and the
//! project's issues list says so and offers the new version whole. what is replaced goes to the project's trash.

use crate::trail_view::staged::Plan;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// the version of the trail built in. raised with every change to its Fraymakers files (the tests here say how)
pub const VERSION: u32 = 4;
const STAMP: &str = "// trail version ";
const SCRIPTS: [&str; 2] = ["TrailController.hx", "Trail.hx"];

/// settings version 2 counted in frames, boxes and how solid: since RESCALED_IN 1 is as the mode was drawn
const RESCALED: [&str; 3] = ["length", "size", "opacity"];
const RESCALED_IN: u32 = 3;

/// one of the trail's scripts in a project that is older than the one built in
struct Old {
    /// (nowhere for a text that is not a file's)
    path: PathBuf,
    /// the new version's text, as the file is written
    new: String,
    /// the same with the project's own changes in it: none where both changed the same lines
    merged: Option<String>,
    /// what the project's trails set that the new version doesn't take
    gone: Vec<String>,
}

impl Old {
    /// whether it is left until asked for
    fn waits(&self) -> bool { self.merged.is_none() || !self.gone.is_empty() }
    /// whether it is the settings script, not the drawer
    fn settings(&self) -> bool { self.new.contains("function modeChanges(") }
}

fn lines_lf(bytes: &[u8]) -> String { String::from_utf8_lossy(bytes).replace("\r\n", "\n") }

/// one of the scripts as version `n` had it
fn at(n: u32, name: &str) -> String {
    let from = if n < VERSION { format!("trail/past/{n}/{name}") } else { format!("trail/fraymakers/scripts/{name}") };
    lines_lf(crate::plugins::file(&from).unwrap_or_default())
}

fn version_of(text: &str) -> u32 {
    text.lines().find_map(|l| l.trim_start().strip_prefix(STAMP))
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(1)
}

/// whether `text` is a copy of `original`, whatever it is called and however it was tuned: it opens with the same line,
/// or has most of its longer lines
fn is_copy(text: &str, original: &str) -> bool {
    if text.lines().next() == original.lines().next() { return true; }
    let long = |t: &str| t.lines().map(|l| l.trim().to_string()).filter(|l| l.len() > 20).collect::<HashSet<_>>();
    let (has, of) = (long(text), long(original));
    of.intersection(&has).count() * 2 > of.len()
}

fn functions(text: &str) -> Vec<&str> { text.lines().filter_map(|l| l.trim_start().strip_prefix("function ")?.split('(').next()).collect() }

/// `mine` with what changed from `base` to `new` put in. none where both changed the same lines, or where the two
/// together would state a function twice
fn together(base: &str, mine: &str, new: &str) -> Option<String> {
    if mine == base { return Some(new.to_string()); }
    let text = diffy::merge(base, mine, new).ok()?;
    let names = functions(&text);
    let twice = names.len() != names.iter().collect::<HashSet<_>>().len();
    (version_of(&text) == VERSION && !twice).then_some(text)
}

fn older(dir: &Path) -> Vec<Old> {
    // (a format that takes no trail kit has no copy of it)
    if crate::native_project::require(dir, "trailKit").is_err() { return Vec::new(); }
    let mut scripts = Vec::new();
    crate::trail_view::walk(&dir.join("library"), "hx", &mut scripts);
    let old: Vec<Old> = scripts.into_iter().filter_map(|path| {
        Some(Old { path: path.clone(), ..updated(&std::fs::read_to_string(&path).ok()?)? })
    }).collect();
    if old.is_empty() { return old; }
    let rescaled = old.iter().any(|o| std::fs::read_to_string(&o.path).is_ok_and(|t| version_of(&t) < RESCALED_IN));
    let (_, gone) = gone(dir, &at(VERSION, "TrailController.hx"), rescaled);
    old.into_iter().map(|o| Old { gone: gone.clone(), ..o }).collect()
}

/// what the project's lists of trails set that `controller`, this version's settings script, doesn't take as an earlier
/// version did: a mode or setting it doesn't have, a number outside its range, and in the project of a copy from before
/// they were rescaled (`older`) one of the RESCALED. with the first script that sets any
fn gone(dir: &Path, controller: &str, older: bool) -> (PathBuf, Vec<String>) {
    let kit = crate::trail_view::TrailKit::read(controller);
    let was: HashSet<String> = (1..VERSION).flat_map(|n| {
        let k = crate::trail_view::TrailKit::read(&at(n, "TrailController.hx")); k.modes.into_keys().chain(k.names)
    }).collect();
    let bare = |v: &str| v.trim_matches(['"', '\'']).to_string();
    let get = |of: &[(String, String)], key: &str| of.iter().find(|(k, _)| k == key).map(|(_, v)| bare(v));
    let (mut first, mut out) = (PathBuf::new(), Vec::<String>::new());
    let mut scripts = Vec::new();
    crate::trail_view::walk(&dir.join("library"), "hx", &mut scripts);
    for path in scripts {
        let Some(code) = std::fs::read_to_string(&path).ok().map(|t| crate::trail_view::strip_comments(&t)) else { continue };
        if code.contains("function modeChanges(") { continue; }
        let trails: Vec<_> = crate::trail_view::list_after(&code, "exports.trails").unwrap_or_default().iter().map(|e| crate::trail_view::fields(e)).collect();
        let all = crate::trail_view::object_after(&code, "exports.trailDefaults").map(|d| crate::trail_view::fields(&d)).unwrap_or_default();
        let mut need = |name: &str| if was.contains(name) && !out.iter().any(|o| o == name) {
            if out.is_empty() { first = path.clone(); }
            out.push(name.to_string());
        };
        let beyond = |key: &str, value: &str| older && RESCALED.contains(&key) || kit.settings.get(key).is_some_and(|s| {
            let n = crate::trail_view::hex_or_number(value);
            n.zip(s["least"].as_f64()).is_some_and(|(n, least)| n < least) || n.zip(s["most"].as_f64()).is_some_and(|(n, most)| n > most)
        });
        for (key, value) in &all {
            // (a move's own: no version read these here)
            if ["move", "frontBox", "backBox", "frames"].contains(&key.as_str()) { continue; }
            if key == "mode" { if !kit.modes.contains_key(&bare(value)) { need(&bare(value)); } }
            else if !kit.defaults.contains(key) || beyond(key, value) { need(key); }
        }
        for own in &trails {
            let mode = get(own, "mode").or_else(|| get(&all, "mode"));
            if let Some(m) = &mode { if !kit.modes.contains_key(m) { need(m); } }
            for (key, value) in own {
                if key != "mode" && (!kit.names.contains(key) || beyond(key, value)) { need(key); }
            }
        }
    }
    (first, out)
}

/// what an older copy of one of the scripts becomes. none for any other text
fn updated(raw: &str) -> Option<Old> {
    let version = version_of(raw);
    if version >= VERSION { return None; }
    let (mark, body) = raw.strip_prefix('\u{feff}').map_or(("", raw), |b| ("\u{feff}", b));
    let mine = body.replace("\r\n", "\n");
    let (name, base) = SCRIPTS.iter().map(|n| (*n, at(version, n))).find(|(_, base)| is_copy(&mine, base))?;
    // (written with the line ends the file has)
    let written = |t: String| format!("{mark}{}", if raw.contains("\r\n") { t.replace('\n', "\r\n") } else { t });
    let new = at(VERSION, name);
    Some(Old { path: PathBuf::new(), merged: together(&base, &mine, &new).map(&written), new: written(new), gone: Vec::new() })
}

/// brings a project's copy of the trail up to date, all of it or none. whether anything was written
pub fn update(dir: &Path) -> Result<bool, String> {
    let _saving = crate::gui::SAVE_LOCK.lock();
    let old = older(dir);
    if old.is_empty() || old.iter().any(Old::waits) { return Ok(false); }
    let mut plan = Plan::default();
    for o in old { plan.write(o.path, o.merged.unwrap_or(o.new)); }
    added(dir, &mut plan);
    plan.commit(dir, "Update Trail")?;
    Ok(true)
}

/// the new version into every old script that takes it with its changes kept, and whole over `script` and what goes with
/// it if they don't: the settings script and the drawer work together only at one version. how many scripts `plan` writes
pub fn replace(dir: &Path, script: &Path, plan: &mut Plan) -> usize {
    let mut n = 0;
    let old = older(dir);
    let Some(settings) = old.iter().find(|o| o.path == script).map(Old::settings) else { return 0 };
    for o in old {
        let whole = o.path == script || o.settings() != settings;
        let text = if o.merged.is_none() && whole { Some(o.new) } else { o.merged };
        if let Some(text) = text { plan.write(o.path, text); n += 1; }
    }
    if n > 0 { added(dir, plan); }
    n
}

/// `text` as this version has it, where it is a copy of one of the trail's scripts
pub fn stock(text: &str) -> Option<String> {
    let mine = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    SCRIPTS.iter().map(|s| at(VERSION, s)).find(|new| is_copy(&mine, new))
}

/// the files a version since the first brought with it, where the project has none of the name
fn added(dir: &Path, plan: &mut Plan) {
    for (p, bytes) in crate::plugins::files_under("trail/fraymakers/").filter(|(p, _)| p.contains("/trail_fire")) {
        let to = dir.join("library").join(p.trim_start_matches("trail/fraymakers/"));
        if !to.exists() { plan.write(to, bytes); }
    }
}

/// whether `mine` is `was` with nothing done to it but an update
pub fn only_updated(was: &[u8], mine: &[u8]) -> bool {
    let (Ok(was), Ok(mine)) = (std::str::from_utf8(was), std::str::from_utf8(mine)) else { return false };
    updated(was).and_then(|o| o.merged).is_some_and(|t| t == mine)
}

/// the scripts an update has to leave, and in a project that is given the built-in trail as it is published, what its
/// trails set that does nothing there: for the project's issues list
pub fn issues(dir: &Path) -> Vec<crate::project_check::Problem> {
    let name = |p: &Path| p.strip_prefix(dir).unwrap_or(p).display().to_string().replace('\\', "/");
    if crate::native_project::require(dir, "trailKit").is_err() {
        let kit = lines_lf(crate::plugins::file("trail/ssf2/peptide/trail/TrailController.as").unwrap_or_default());
        let (script, gone) = gone(dir, &kit, false);
        if gone.is_empty() { return Vec::new(); }
        return vec![crate::project_check::Problem { level: "warning", fix: None, file: name(&script), line: None,
            message: format!("Your trails use {}, which the trail handles differently now, so they might look different.", gone.join(", ")) }];
    }
    let old = older(dir);
    let mut told: Vec<Vec<String>> = Vec::new();
    old.iter().filter(|o| o.waits()).filter_map(|o| {
        let file = name(&o.path);
        let with: Vec<String> = old.iter().filter(|p| p.merged.is_none() && p.settings() != o.settings()).map(|p| name(&p.path)).collect();
        // (scripts that are replaced together are one problem, not one each)
        let all: Vec<String> = with.iter().cloned().chain([file.clone()]).collect();
        if told.iter().any(|t| all.iter().all(|f| t.contains(f))) { return None }
        told.push(all);
        let mut message = format!("There's a newer version of this script (version {VERSION})");
        message.push_str(if o.merged.is_none() { ", but it clashes with your edits." } else { "." });
        if !o.gone.is_empty() { message.push_str(&format!(" Your trails use {}, which it handles differently, so they might look different.", o.gone.join(", "))); }
        if !with.is_empty() { message.push_str(&format!(" Replacing it also replaces {}.", with.iter().map(|w| w.rsplit('/').next().unwrap_or(w)).collect::<Vec<_>>().join(", "))); }
        if o.merged.is_none() || !with.is_empty() { message.push_str(&format!(" Your old {} will go to {}.", if with.is_empty() { "copy" } else { "copies" }, crate::trail_view::staged::TRASH)); }
        Some(crate::project_check::Problem { level: "warning", fix: Some(serde_json::json!({ "op": "trail", "path": file })), file, line: None, message })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a project with the trail as version 1 had it, its controller changed by `tune`
    fn project(name: &str, tune: impl Fn(String) -> String) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("peptide-trail-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let scripts = dir.join("library/scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        // (a name of the project's own: the copy is known by what it holds)
        std::fs::write(scripts.join("MyTrail.hx"), tune(at(1, "TrailController.hx"))).unwrap();
        std::fs::write(scripts.join("Trail.hx"), at(1, "Trail.hx")).unwrap();
        std::fs::write(scripts.join("Script.hx"), "function initialize() {\n}\n").unwrap();
        dir
    }
    fn read(dir: &Path, name: &str) -> String { std::fs::read_to_string(dir.join("library/scripts").join(name)).unwrap() }
    // (lines every version has, changed)
    const TUNED: [&str; 2] = ["function update() { }", "function update() { Engine.log(\"up\"); }"];

    #[test]
    fn an_old_copy_is_brought_up_to_date_once() {
        let dir = project("plain", |t| t);
        assert_eq!(update(&dir), Ok(true));
        assert_eq!((read(&dir, "MyTrail.hx"), read(&dir, "Trail.hx")), (at(VERSION, "TrailController.hx"), at(VERSION, "Trail.hx")));
        assert_eq!(read(&dir, "Script.hx"), "function initialize() {\n}\n");
        // what was there can be put back from the trash, and there is nothing left to do
        let list = crate::trail_view::trash_list(&dir);
        assert_eq!(list[0]["label"], "Update Trail");
        assert_eq!(update(&dir), Ok(false));
        assert_eq!(crate::trail_view::trash_list(&dir).as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tuned_copy_keeps_its_changes_and_its_line_ends() {
        let dir = project("tuned", |t| format!("\u{feff}{}", t.replace(TUNED[0], TUNED[1]).replace('\n', "\r\n")));
        assert_eq!(update(&dir), Ok(true));
        let want = at(VERSION, "TrailController.hx").replace(TUNED[0], TUNED[1]).replace('\n', "\r\n");
        assert_eq!(read(&dir, "MyTrail.hx"), format!("\u{feff}{want}"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changes_the_update_overlaps_are_left_until_asked() {
        // (every line the new version changed, changed here too)
        let base = at(1, "TrailController.hx");
        let new: HashSet<String> = at(VERSION, "TrailController.hx").lines().map(str::to_string).collect();
        let dir = project("overlap", |t| t.lines().enumerate().map(|(i, l)| if i == 0 || new.contains(l) { format!("{l}\n") } else { format!("{l} // mine\n") }).collect::<String>().replacen('\n', "\n// mine\n", 1));
        let before = read(&dir, "MyTrail.hx");
        assert_ne!(before, base);
        assert_eq!(update(&dir), Ok(false));
        // neither script is written
        assert_eq!((read(&dir, "MyTrail.hx"), read(&dir, "Trail.hx")), (before, at(1, "Trail.hx")));
        let said = issues(&dir);
        assert_eq!(said.iter().map(|p| p.file.as_str()).collect::<Vec<_>>(), ["library/scripts/MyTrail.hx"]);
        crate::trail_view::library_op(&dir.join("p.fraytools"), said[0].fix.as_ref().unwrap()).unwrap();
        assert_eq!((read(&dir, "MyTrail.hx"), read(&dir, "Trail.hx")), (at(VERSION, "TrailController.hx"), at(VERSION, "Trail.hx")));
        assert!(issues(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_is_known_however_it_was_changed() {
        let new = at(VERSION, "TrailController.hx");
        assert_eq!(stock(&format!("\u{feff}{}\r\nfunction broken( {{", new.replace('\n', "\r\n"))), Some(new));
        assert_eq!(stock("function initialize() {\n}\n"), None);
    }

    /// what a project brings in its own trash reaches nothing outside the project
    #[test]
    #[cfg(unix)]
    fn a_trash_that_came_with_a_project_reaches_nothing_outside_it() {
        let dir = project("trash", |t| t);
        let away = dir.with_extension("away");
        std::fs::create_dir_all(away.join("2023")).unwrap();
        std::fs::write(away.join("secret"), "secret").unwrap();
        // an undo that asks for a file from outside
        let bin = dir.join(".peptide-trash/1.000");
        std::fs::create_dir_all(&bin).unwrap();
        let after = crate::trail_view::staged::hash(read(&dir, "Script.hx").as_bytes());
        std::fs::write(bin.join("journal.json"), serde_json::json!({ "label": "x", "writes": [{ "path": "library/scripts/Script.hx", "after": after, "before": away.join("secret") }] }).to_string()).unwrap();
        let said = crate::trail_view::staged::undo(&dir, "1.000");
        assert!(said.as_ref().is_err_and(|e| e.contains("before/library")), "{said:?}");
        assert!(!read(&dir, "Script.hx").contains("secret"));
        // nor one that keeps its files behind a link
        std::fs::create_dir_all(bin.join("before/library/scripts")).unwrap();
        std::os::unix::fs::symlink(away.join("secret"), bin.join("before/library/scripts/Script.hx")).unwrap();
        assert!(crate::trail_view::staged::undo(&dir, "1.000").is_err_and(|e| e.contains("link")));
        assert!(!read(&dir, "Script.hx").contains("secret"));
        // a trash that is another folder: nothing in that one is cleared
        std::fs::remove_dir_all(dir.join(".peptide-trash")).unwrap();
        std::os::unix::fs::symlink(&away, dir.join(".peptide-trash")).unwrap();
        assert_eq!(update(&dir), Ok(true));
        assert!(away.join("2023").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&away);
    }

    /// the project's trails, and what they are said to need: nothing where the update goes ahead
    fn needs(dir: &Path, name: &str, list: &str) -> Vec<String> {
        std::fs::write(dir.join("library/scripts").join(name), format!("function initialize() {{\n\t{list}\n}}\n")).unwrap();
        gone(dir, &at(VERSION, "TrailController.hx"), true).1
    }

    #[test]
    fn trails_set_with_what_is_gone_wait_until_asked() {
        // (the settings script tuned where the update can keep it)
        let dir = project("gone", |t| t.replace(TUNED[0], TUNED[1]));
        needs(&dir, "Script.hx", "self.exports.trails = [{ move: \"a\", mode: \"SWORD_TRAIL\", minWidth: 0.2 }];");
        assert_eq!(update(&dir), Ok(false));
        let said = issues(&dir);
        assert!(said[0].message.contains("Your trails use minWidth"), "{}", said[0].message);
        // one click brings both scripts up together, with what was tuned
        crate::trail_view::library_op(&dir.join("p.fraytools"), said[0].fix.as_ref().unwrap()).unwrap();
        assert_eq!((read(&dir, "MyTrail.hx"), read(&dir, "Trail.hx")), (at(VERSION, "TrailController.hx").replace(TUNED[0], TUNED[1]), at(VERSION, "Trail.hx")));
        assert!(issues(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_project_s_trails_need_is_told_from_what_never_mattered() {
        let dir = project("needs", |t| t);
        let one = |own: &str| needs(&dir, "Script.hx", &format!("self.exports.trails = [{{ move: \"a\", {own} }}];"));
        let none: Vec<String> = Vec::new();
        // a part of a recipe still works on a move's line, and a name no version had is the game's log's to tell
        assert_eq!(one("mode: \"SWORD_TRAIL\", overshoot: 0, colour: 1"), none);
        assert_eq!(one("mode: \"ATTACK_TRAIL_LUNGE\", glowSize: 0.9, color: 0xFF0000"), none);
        // a length was in frames, and is now a share of the mode's own
        assert_eq!(one("mode: \"SWORD_TRAIL\", length: 1, opacity: 0.5"), ["length", "opacity"]);
        assert_eq!(one("mode: \"CUSTOM_TRAIL\""), ["CUSTOM_TRAIL"]);
        assert_eq!(one("glowSize: 1"), none);
        // the defaults: a box there was never read, a part of a recipe was
        let with = |all: &str| needs(&dir, "Script.hx", &format!("self.exports.trailDefaults = {{ {all} }};\n\tself.exports.trails = [{{ move: \"a\" }}];"));
        assert_eq!(with("mode: \"SWORD_TRAIL\", backBox: CollisionBoxType.CUSTOMA, fadeFrames: 7"), none);
        assert_eq!(with("mode: \"SWORD_TRAIL\", glowColor: 0xFF0000, streaks: 1, innerColor: 0x00FF00"), none);
        assert_eq!(with("mode: \"SWORD_TRAIL\", overshoot: 0.5"), ["overshoot"]);
        // every script that lists trails is read, not the first alone
        with("fadeFrames: 7");
        assert_eq!(needs(&dir, "Second.hx", "self.exports.trails = [{ move: \"b\", mode: \"CUSTOM_TRAIL\" }];"), ["CUSTOM_TRAIL"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_size_set_since_the_rescale_is_kept() {
        let dir = project("rescaled", |t| t);
        for (file, name) in [("MyTrail.hx", "TrailController.hx"), ("Trail.hx", "Trail.hx")] { std::fs::write(dir.join("library/scripts").join(file), at(RESCALED_IN, name)).unwrap(); }
        std::fs::write(dir.join("library/scripts/Script.hx"), "self.exports.trails = [{ move: \"a\", mode: \"SWORD_TRAIL\", size: 1.2 }];").unwrap();
        assert_eq!(update(&dir), Ok(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_replaced_whole_takes_the_other_one_with_it() {
        let clash = |t: String| t.lines().enumerate().map(|(i, l)| if i == 0 { format!("{l}\n") } else { format!("{l} // mine\n") }).collect::<String>();
        let dir = project("pair", clash);
        std::fs::write(dir.join("library/scripts/Trail.hx"), clash(at(1, "Trail.hx"))).unwrap();
        let said = issues(&dir);
        // (one problem, as the two go together)
        assert_eq!(said.len(), 1);
        assert!(said[0].message.contains("also replaces Trail.hx") || said[0].message.contains("also replaces MyTrail.hx"), "{}", said[0].message);
        crate::trail_view::library_op(&dir.join("p.fraytools"), said[0].fix.as_ref().unwrap()).unwrap();
        assert_eq!((read(&dir, "MyTrail.hx"), read(&dir, "Trail.hx")), (at(VERSION, "TrailController.hx"), at(VERSION, "Trail.hx")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replacing_one_script_leaves_another_that_overlaps() {
        let clash = |t: String| t.replace("length: pick(asked.length, mode.length, 12),", "length: pick(asked.length, mode.length, 13),");
        let dir = project("two", clash);
        let other = dir.join("library/scripts/Other.hx");
        std::fs::write(&other, clash(at(1, "TrailController.hx"))).unwrap();
        assert_eq!(issues(&dir).len(), 2);
        let fix = issues(&dir).into_iter().find(|p| p.file.ends_with("MyTrail.hx")).unwrap().fix.unwrap();
        crate::trail_view::library_op(&dir.join("p.fraytools"), &fix).unwrap();
        assert_eq!(read(&dir, "MyTrail.hx"), at(VERSION, "TrailController.hx"));
        assert_eq!(read(&dir, "Other.hx"), clash(at(1, "TrailController.hx")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_update_alone_is_not_a_change_of_ones_own() {
        let tuned = at(1, "TrailController.hx").replace(TUNED[0], TUNED[1]).replace('\n', "\r\n");
        let made = updated(&tuned).unwrap().merged.unwrap();
        assert!(only_updated(tuned.as_bytes(), made.as_bytes()));
        assert!(!only_updated(tuned.as_bytes(), made.replace(TUNED[1], TUNED[0]).as_bytes()));
        assert!(!only_updated(tuned.as_bytes(), tuned.as_bytes()) && !only_updated(b"var a = 1;", b"var a = 2;"));
    }

    #[test]
    fn a_newer_copy_and_a_project_with_none_are_left() {
        let newer = |t: String| format!("{STAMP}{}\n{t}", VERSION + 1);
        let dir = project("newer", newer);
        std::fs::remove_file(dir.join("library/scripts/Trail.hx")).unwrap();
        assert_eq!(update(&dir), Ok(false));
        assert_eq!(read(&dir, "MyTrail.hx"), newer(at(1, "TrailController.hx")));
        // (another script of the same name, which is not the trail)
        std::fs::write(dir.join("library/scripts/MyTrail.hx"), "function modeChanges(mode) {\n\treturn {};\n}\n").unwrap();
        assert_eq!(update(&dir), Ok(false));
        assert!(issues(&dir).is_empty() && !dir.join(crate::trail_view::staged::TRASH).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn print_of(parts: &[&[u8]]) -> String {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        for p in parts { h.update(p); h.update([0]); }
        h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    /// what the trail is changes only with its version. `src/trail_versions.lock` has a fingerprint of each version; when
    /// this fails after a change to `plugins/trail/fraymakers`:
    ///
    /// 1. keep both scripts, as they were, in `plugins/trail/past/<the version they were>/`
    /// 2. raise `VERSION` here and the version line in both halves' scripts
    /// 3. `PEPTIDE_RECORD_TRAIL=1 cargo test trail_versions` records it (and fails: the run after it checks)
    ///
    /// an update carries the scripts and what `added` lists: any other changed picture, `.entity` or `.meta` fails here until it is carried too
    #[test]
    fn trail_versions_are_what_was_recorded() {
        let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/trail_versions.lock");
        let recorded = std::fs::read_to_string(&lock).unwrap();
        let mut now_recorded = Vec::new();
        for half in ["trail/fraymakers/scripts/TrailController.hx", "trail/fraymakers/scripts/Trail.hx", "trail/ssf2/peptide/trail/TrailController.as", "trail/ssf2/peptide/trail/Trail.as"] {
            let text = lines_lf(crate::plugins::file(half).unwrap());
            assert!(text.contains(STAMP) && version_of(&text) == VERSION, "{half} does not say it is version {VERSION}");
        }
        // everything that is not one of the two scripts
        let pieces: Vec<Vec<u8>> = crate::plugins::files_under("trail/fraymakers/").filter(|(p, _)| !p.ends_with(".hx") && !p.contains("/trail_fire"))
            .flat_map(|(p, b)| [p.as_bytes().to_vec(), if p.ends_with(".png") { b.to_vec() } else { lines_lf(b).into_bytes() }]).collect();
        let pieces = print_of(&pieces.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let line = |n: u32| format!("{n} {pieces} {}", SCRIPTS.map(|s| print_of(&[at(n, s).as_bytes()])).join(" "));
        for n in 1..=VERSION {
            let was = recorded.lines().find(|l| l.split(' ').next() == Some(&n.to_string()));
            if was.is_none() && std::env::var("PEPTIDE_RECORD_TRAIL").is_ok_and(|v| v == "1") {
                let mut all = std::fs::read_to_string(&lock).unwrap_or_default();
                all.push_str(&format!("{}\n", line(n)));
                std::fs::write(&lock, all).unwrap();
                now_recorded.push(n);
                continue;
            }
            assert_eq!(was, Some(line(n).as_str()), "version {n} of the trail is not what was recorded (what to do is said above this test)");
        }
        assert!(now_recorded.is_empty(), "recorded version {now_recorded:?}: run it once more without PEPTIDE_RECORD_TRAIL");
    }
}

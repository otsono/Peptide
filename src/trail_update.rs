//! a project's copy of the trail (`plugins/trail/fraymakers`) brought up to the version built in, as the project is
//! opened. the trail's scripts say their version on a line of their own; a copy with none is version 1. each version
//! before this one is kept as it was in `plugins/trail/past/<version>/`, so what was changed in a project's copy since
//! can be told and put into the new one, line by line. where both changed the same lines nothing is written, and the
//! project's issues list says so and offers the new version whole. what is replaced goes to the project's trash.

use crate::trail_view::staged::Plan;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// the version of the trail built in. raised with every change to its Fraymakers files (the tests here say how)
pub const VERSION: u32 = 2;
const STAMP: &str = "// trail version ";
const SCRIPTS: [&str; 2] = ["TrailController.hx", "Trail.hx"];

/// one of the trail's scripts in a project that is older than the one built in
struct Old {
    /// (nowhere for a text that is not a file's)
    path: PathBuf,
    /// the new version's text, as the file is written
    new: String,
    /// the same with the project's own changes in it: none where both changed the same lines
    merged: Option<String>,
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

/// whether `text` is a copy of `original`, whatever it is called and however it was tuned: it has most of its longer lines
fn is_copy(text: &str, original: &str) -> bool {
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
    scripts.into_iter().filter_map(|path| {
        Some(Old { path: path.clone(), ..updated(&std::fs::read_to_string(&path).ok()?)? })
    }).collect()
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
    Some(Old { path: PathBuf::new(), merged: together(&base, &mine, &new).map(&written), new: written(new) })
}

/// brings a project's copy of the trail up to date, all of it or none. whether anything was written
pub fn update(dir: &Path) -> Result<bool, String> {
    let _saving = crate::gui::SAVE_LOCK.lock();
    let old = older(dir);
    if old.is_empty() || old.iter().any(|o| o.merged.is_none()) { return Ok(false); }
    let mut plan = Plan::default();
    for o in old { plan.write(o.path, o.merged.unwrap_or(o.new)); }
    plan.commit(dir, "Update Trail")?;
    Ok(true)
}

/// the new version whole over `script`, and into the other scripts that take it with their changes kept. how many
/// scripts `plan` writes
pub fn replace(dir: &Path, script: &Path, plan: &mut Plan) -> usize {
    let mut n = 0;
    for o in older(dir) {
        let text = if o.merged.is_none() && o.path == script { Some(o.new) } else { o.merged };
        if let Some(text) = text { plan.write(o.path, text); n += 1; }
    }
    n
}

/// whether `mine` is `was` with nothing done to it but an update
pub fn only_updated(was: &[u8], mine: &[u8]) -> bool {
    let (Ok(was), Ok(mine)) = (std::str::from_utf8(was), std::str::from_utf8(mine)) else { return false };
    updated(was).and_then(|o| o.merged).is_some_and(|t| t == mine)
}

/// the scripts an update has to leave, for the project's issues list
pub fn issues(dir: &Path) -> Vec<crate::project_check::Problem> {
    older(dir).into_iter().filter(|o| o.merged.is_none()).map(|o| {
        let file = o.path.strip_prefix(dir).unwrap_or(&o.path).display().to_string().replace('\\', "/");
        crate::project_check::Problem {
            level: "warning",
            fix: Some(serde_json::json!({ "op": "trail", "path": file })),
            file,
            line: None,
            message: format!("This trail script is out of date, and your changes overlap version {VERSION}. Replacing it keeps yours in {}.", crate::trail_view::staged::TRASH),
        }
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
    const LENGTH: &str = "length: pick(asked.length, mode.length, 12),";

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
        let dir = project("tuned", |t| format!("\u{feff}{}", t.replace(LENGTH, "length: pick(asked.length, mode.length, 20),").replace('\n', "\r\n")));
        assert_eq!(update(&dir), Ok(true));
        let want = at(VERSION, "TrailController.hx").replace(LENGTH, "length: pick(asked.length, mode.length, 20),").replace('\n', "\r\n");
        assert_eq!(read(&dir, "MyTrail.hx"), format!("\u{feff}{want}"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changes_the_update_overlaps_are_left_until_asked() {
        // (every line the new version changed, changed here too)
        let base = at(1, "TrailController.hx");
        let new: HashSet<String> = at(VERSION, "TrailController.hx").lines().map(str::to_string).collect();
        let dir = project("overlap", |t| t.lines().map(|l| if new.contains(l) { format!("{l}\n") } else { format!("{l} // mine\n") }).collect::<String>().replacen('\n', "\n// mine\n", 1));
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
    fn replacing_one_script_leaves_another_that_overlaps() {
        let clash = |t: String| t.replace("checkEntry(asked, settings);", "checkEntry(asked, settings); // mine");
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
        let tuned = at(1, "TrailController.hx").replace(LENGTH, "length: pick(asked.length, mode.length, 20),").replace('\n', "\r\n");
        let made = updated(&tuned).unwrap().merged.unwrap();
        assert!(only_updated(tuned.as_bytes(), made.as_bytes()));
        assert!(!only_updated(tuned.as_bytes(), made.replace("20),", "21),").as_bytes()));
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
    /// 3. `PEPTIDE_RECORD_TRAIL=1 cargo test trail_versions` records it
    ///
    /// an update carries scripts only: a changed picture, `.entity` or `.meta` fails here until this file carries it too
    #[test]
    fn trail_versions_are_what_was_recorded() {
        let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/trail_versions.lock");
        let recorded = std::fs::read_to_string(&lock).unwrap_or_default();
        for half in ["trail/fraymakers/scripts/TrailController.hx", "trail/fraymakers/scripts/Trail.hx", "trail/ssf2/peptide/trail/TrailController.as", "trail/ssf2/peptide/trail/Trail.as"] {
            let text = lines_lf(crate::plugins::file(half).unwrap());
            assert!(text.contains(STAMP) && version_of(&text) == VERSION, "{half} does not say it is version {VERSION}");
        }
        // everything that is not one of the two scripts
        let pieces: Vec<Vec<u8>> = crate::plugins::files_under("trail/fraymakers/").filter(|(p, _)| !p.ends_with(".hx"))
            .flat_map(|(p, b)| [p.as_bytes().to_vec(), if p.ends_with(".png") { b.to_vec() } else { lines_lf(b).into_bytes() }]).collect();
        let pieces = print_of(&pieces.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let line = |n: u32| format!("{n} {pieces} {}", SCRIPTS.map(|s| print_of(&[at(n, s).as_bytes()])).join(" "));
        for n in 1..=VERSION {
            let was = recorded.lines().find(|l| l.split(' ').next() == Some(&n.to_string()));
            if was.is_none() && std::env::var("PEPTIDE_RECORD_TRAIL").is_ok_and(|v| v == "1") {
                let mut all = std::fs::read_to_string(&lock).unwrap_or_default();
                all.push_str(&format!("{}\n", line(n)));
                std::fs::write(&lock, all).unwrap();
                continue;
            }
            assert_eq!(was, Some(line(n).as_str()), "version {n} of the trail is not what was recorded (what to do is said above this test)");
        }
    }
}

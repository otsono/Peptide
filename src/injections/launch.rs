//! which injections are installed, which are switched on, and what a launch does with them:
//! the scripts and hook rows it gives the game, and the words and panels it gives Peptide.

use std::path::PathBuf;

use super::manifest::{built_in_dir, find, images_script, sounds_script, too_old_for, valid_id, wrapped};
use super::native_parts;
use super::overrides::{translate, Override};
use super::{injections_dir, read, read_jsonc, AddedCommand, Injection, Panel};

/// every injection there is: the ones that come with Peptide, then the injections folder's, by
/// id. one that does not read cleanly is said so and left out.
pub fn installed() -> Vec<Injection> {
    let mut out = Vec::new();
    for (dir, comes_with_peptide) in [(built_in_dir(), true), (Some(injections_dir()), false)] {
        let Some(entries) = dir.and_then(|dir| std::fs::read_dir(dir).ok()) else { continue };
        for e in entries.flatten() {
            // a folder whose name starts with a dot is Peptide's own (converted sounds)
            if !e.path().is_dir() || e.file_name().to_string_lossy().starts_with('.') { continue }
            match read(&e.path()) {
                // an id Peptide's own has is Peptide's own: a folder of the same name is not listed twice
                Ok(s) if out.iter().any(|have: &Injection| have.id == s.id) => {}
                Ok(s) => out.push(Injection { built_in: comes_with_peptide, ..s }),
                Err(why) => eprintln!("peptide: injection {} left out: {why}", e.file_name().to_string_lossy()),
            }
        }
    }
    // Peptide's own first, then the installed ones by id
    out.sort_by(|a, b| b.built_in.cmp(&a.built_in).then(a.id.cmp(&b.id)));
    out
}

/// The ids the Injections menu has on (the app's launches run these; a command-line session names
/// its own with `--inject`).
pub fn chosen() -> Vec<String> {
    // before the menu has ever been used: the ones that say they start on
    let Ok(kept) = std::fs::read_to_string(chosen_file()) else {
        return installed().into_iter().filter(|s| s.on_by_default).map(|s| s.id).collect();
    };
    kept
        .split(',').map(str::trim).filter(|s| valid_id(s)).map(String::from).collect()
}

/// Keep the Injections menu's choice, and make it this process's launches' list.
pub fn choose(ids: &str) {
    let ids: Vec<&str> = ids.split(',').map(str::trim).filter(|s| valid_id(s)).collect();
    let line = ids.join(",");
    let file = chosen_file();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&file, &line);
    native_parts::set_from(&found(&ids), false);
    if line.is_empty() {
        std::env::remove_var("PEPTIDE_INJECTIONS");
    } else {
        std::env::set_var("PEPTIDE_INJECTIONS", line);
    }
}

fn found(ids: &[&str]) -> Vec<Injection> {
    ids.iter().filter_map(|id| find(id).ok()).collect()
}

/// Where the Injections menu's choice is kept between runs of the app: the ids that are on, one line.
fn chosen_file() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("peptide").join("injections-on.txt")
}

/// A session's `--inject a,b`: the list this launch runs.
pub fn launch_with(ids: &str) {
    let list: Vec<&str> = ids.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    native_parts::set_from(&found(&list), true);
    std::env::set_var("PEPTIDE_INJECTIONS", list.join(","));
}

/// One more injection for this launch, after the ones already named: what a session's own
/// flag for one of Peptide's injections does (`--rollback` is `--inject better-rollback`).
pub fn launch_also(id: &str) {
    let already = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    let mut list: Vec<&str> = already.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if !list.contains(&id) {
        list.push(id);
    }
    launch_with(&list.join(","));
}

/// the injections this launch runs on `engine`: the ids of `PEPTIDE_INJECTIONS`, in the order given
pub fn enabled(engine: &str) -> Vec<Injection> {
    let want = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    let mut out = Vec::new();
    for id in want.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !valid_id(id) {
            eprintln!("peptide: injection {id:?} is not an injection id");
            continue;
        }
        match find(id) {
            // one made for a newer Peptide is not run: `too_new` says so where it will be seen
            Ok(s) if too_old_for(&s.needs_peptide).is_some() => {}
            Ok(s) if s.engines.iter().any(|e| e == engine) => out.push(s),
            Ok(s) => eprintln!("peptide: injection {} does not run on {engine}", s.id),
            Err(why) => eprintln!("peptide: injection {id} left out: {why}"),
        }
    }
    out
}

/// The injections this launch names that need a newer Peptide than this one, and why each is
/// not run.
pub fn too_new() -> Vec<String> {
    let ids = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    ids.split(',').map(str::trim).filter(|id| valid_id(id))
        .filter_map(|id| find(id).ok())
        .filter_map(|injection| too_old_for(&injection.needs_peptide).map(|why| format!("{} {why}", injection.id)))
        .collect()
}

/// The injections this launch runs, whichever engine they are for: what they add to Peptide
/// does not depend on the game.
fn running() -> Vec<Injection> {
    let ids = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    ids.split(',').map(str::trim)
        .filter(|id| valid_id(id))
        .filter_map(|id| find(id).ok())
        .collect()
}

/// Whether this launch puts hook points into the game: only when it runs an injection with a
/// script or hook rows of its own, or was asked
/// to (`PEPTIDE_HOOKS=1`, a session's `--hooks`). Otherwise the game's own functions are left
/// exactly as they are, so a launch with nothing switched on plays as an unpatched game does.
pub fn hooks_on() -> bool {
    let asked_for = std::env::var("PEPTIDE_HOOKS").is_ok_and(|v| v == "1");
    // an injection that only names native parts listens at no hook
    let runs_a_script = running().iter().any(|injection| !injection.scripts.is_empty() || !injection.hooks.is_null());
    asked_for || runs_a_script
}

/// the hook rows of `hooks.jsonc` for `engine`, and after them the rows this launch's injections add
pub fn hook_rows(engine: &str) -> Result<Vec<serde_json::Value>, String> {
    let table = read_jsonc(&crate::read_asset("hooks.jsonc")).map_err(|e| format!("hooks.jsonc: {e}"))?;
    let rows_of = |v: &serde_json::Value| v.get(engine).and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let mut rows = rows_of(&table);
    for s in enabled(engine) {
        rows.extend(rows_of(&s.hooks));
    }
    Ok(rows)
}

/// One injection's scripts as the interpreter of `engine` is given them: classes rewritten
/// (`overrides.rs`), each in a scope of its own. A script that cannot be read becomes one line
/// that says why, so the rest still load.
pub fn scripts_for(injection: &Injection, engine: &str) -> Vec<(String, String)> {
    // its pictures first, so its scripts can draw them as they load
    let pictures = images_script(injection).map(|script| ("images".to_string(), script));
    let sounds = sounds_script(injection, engine).map(|script| ("sounds".to_string(), script));
    pictures.into_iter().chain(sounds).chain(injection.scripts.iter().map(|(name, text)| {
        let ready = match translate(text, engine) {
            Ok(translated) => wrapped(injection, &translated.script),
            Err(why) => format!("__injectionError = {:?};", format!("{} ({name}): {why}", injection.id)),
        };
        (name.clone(), ready)
    })).collect()
}

/// Every class of the game this launch's injections import on `engine`, by full name.
pub fn imports(engine: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for injection in enabled(engine) {
        for (_, text) in &injection.scripts {
            if let Ok(translated) = translate(text, engine) {
                all.extend(translated.imports);
            }
        }
    }
    all.sort();
    all.dedup();
    all
}

/// Overrides a patch had to leave out, and why: kept so the session that loads the scripts can
/// say it where a script's own errors are said (`__injectionError`).
static LEFT_OUT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn override_left_out(why: String) {
    eprintln!("{why}");
    LEFT_OUT.lock().unwrap().push(why);
}

pub fn overrides_left_out() -> Vec<String> {
    LEFT_OUT.lock().unwrap().clone()
}

/// Every function of the game this launch's injections override on `engine`.
pub fn overrides(engine: &str) -> Vec<Override> {
    let mut all: Vec<Override> = Vec::new();
    for injection in enabled(engine) {
        for (name, text) in &injection.scripts {
            match translate(text, engine) {
                Ok(translated) => all.extend(translated.overrides),
                Err(why) => eprintln!("injection {} ({name}): {why}", injection.id),
            }
        }
    }
    // two injections overriding one function share its one override point
    all.dedup_by_key(|o| o.key());
    all
}

/// The script a typed line runs, if its first word is a command one of this launch's injections
/// adds. `$1`, `$2`... are the words after it and `$*` all of them.
pub fn expand_command(word: &str, typed_after: &[&str]) -> Option<String> {
    let command = running().into_iter().flat_map(|injection| injection.commands).find(|c| c.name == word)?;
    let mut script = command.run.replace("$*", &typed_after.join(" "));
    // highest number first, so $1 does not eat the start of $10
    for (index, typed) in typed_after.iter().enumerate().rev() {
        script = script.replace(&format!("${}", index + 1), typed);
    }
    Some(script)
}

/// Every command this launch's injections add, for `help`.
pub fn added_commands() -> Vec<AddedCommand> {
    running().into_iter().flat_map(|injection| injection.commands).collect()
}

/// The code this launch's injections run in Peptide itself: (injection id, script).
pub fn peptide_scripts() -> Vec<(String, String)> {
    running().into_iter().filter_map(|injection| Some((injection.id, injection.peptide_script?))).collect()
}

/// Every panel this launch's injections add to the app.
pub fn panels() -> Vec<Panel> {
    running().into_iter().flat_map(|injection| injection.panels).collect()
}

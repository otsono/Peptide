//! which injections are installed, which are switched on, and what a launch does with them:
//! the scripts and hook rows it gives the game, and the words and panels it gives Peptide.

use std::path::PathBuf;

use super::built_in::{built_in, built_in_injection, set_built_ins, BUILT_IN};
use super::manifest::valid_id;
use super::{injections_dir, read, read_jsonc, AddedCommand, Injection, Panel};

/// every injection in the injections folder that reads cleanly, by id. one that does not is said so.
pub fn installed() -> Vec<Injection> {
    let mut out: Vec<Injection> = BUILT_IN.iter().map(built_in_injection).collect();
    let Ok(entries) = std::fs::read_dir(injections_dir()) else { return out };
    for e in entries.flatten() {
        if !e.path().is_dir() { continue }
        match read(&e.path()) {
            Ok(s) => out.push(s),
            Err(why) => eprintln!("peptide: injection {} left out: {why}", e.file_name().to_string_lossy()),
        }
    }
    // Peptide's own first, then the installed ones by id
    out.sort_by(|a, b| b.built_in.cmp(&a.built_in).then(a.id.cmp(&b.id)));
    out
}

/// The ids the Injections menu has on (the app's launches run these; a command-line session names
/// its own with `--injection`).
pub fn chosen() -> Vec<String> {
    // before the menu has ever been used: the built-in ones that start on
    let Ok(kept) = std::fs::read_to_string(chosen_file()) else {
        return BUILT_IN.iter().filter(|b| b.default_on).map(|b| b.id.to_string()).collect();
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
    set_built_ins(&ids, false);
    if line.is_empty() {
        std::env::remove_var("PEPTIDE_INJECTIONS");
    } else {
        std::env::set_var("PEPTIDE_INJECTIONS", line);
    }
}

/// Where the Injections menu's choice is kept between runs of the app: the ids that are on, one line.
fn chosen_file() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("peptide").join("injections-on.txt")
}

/// A session's `--inject a,b`: the list this launch runs. Built-in ones switch their setting on.
pub fn launch_with(ids: &str) {
    let list: Vec<&str> = ids.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    set_built_ins(&list, true);
    std::env::set_var("PEPTIDE_INJECTIONS", list.join(","));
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
        // a built-in one has nothing to load: its setting is read by the patcher itself
        if built_in(id).is_some() {
            continue;
        }
        match read(&injections_dir().join(id)) {
            Ok(s) if s.engines.iter().any(|e| e == engine) => out.push(s),
            Ok(s) => eprintln!("peptide: injection {} does not run on {engine}", s.id),
            Err(why) => eprintln!("peptide: injection {id} left out: {why}"),
        }
    }
    out
}

/// The injections this launch runs, whichever engine they are for: what they add to Peptide
/// does not depend on the game.
fn running() -> Vec<Injection> {
    let ids = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    ids.split(',').map(str::trim)
        .filter(|id| valid_id(id) && built_in(id).is_none())
        .filter_map(|id| read(&injections_dir().join(id)).ok())
        .collect()
}

/// Whether this launch puts hook points into the game: only when it runs an injection, or was asked
/// to (`PEPTIDE_HOOKS=1`, a session's `--hooks`). Otherwise the game's own functions are left
/// exactly as they are, so a launch with nothing switched on plays as an unpatched game does.
pub fn hooks_on() -> bool {
    // a built-in injection is Peptide's own patch and listens at no hook
    let asked_for = std::env::var("PEPTIDE_HOOKS").is_ok_and(|v| v == "1");
    let runs_a_script = std::env::var("PEPTIDE_INJECTIONS")
        .is_ok_and(|ids| ids.split(',').map(str::trim).any(|id| !id.is_empty() && built_in(id).is_none()));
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

/// Every panel this launch's injections add to the app.
pub fn panels() -> Vec<Panel> {
    running().into_iter().flat_map(|injection| injection.panels).collect()
}

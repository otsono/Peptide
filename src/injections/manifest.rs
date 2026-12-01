//! an injection's folder: the manifest (`injection.jsonc`) and the scripts it names.

use std::path::{Path, PathBuf};

use super::built_in::{built_in, built_in_injection};

pub struct Injection {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub category: String,
    pub description: String,
    pub engines: Vec<String>,
    pub changes_match: bool,
    pub scripts: Vec<(String, String)>,
    pub(super) hooks: serde_json::Value,
    /// what it adds to Peptide itself: words for the debugger, panels for the app
    pub commands: Vec<AddedCommand>,
    pub panels: Vec<Panel>,
    /// one of Peptide's own (`BUILT_IN`): no folder, no scripts, a setting the patcher reads
    pub built_in: bool,
}

/// A word an injection adds to the debugger. Typing it runs `run` in the game.
#[derive(Clone)]
pub struct AddedCommand {
    pub name: String,
    pub help: String,
    pub run: String,
}

/// A panel an injection adds to the app: it shows the latest thing told on `listen`.
#[derive(Clone)]
pub struct Panel {
    pub title: String,
    pub listen: String,
}

/// `$PEPTIDE_INJECTIONS_DIR`, else `injections` beside Peptide's config.
pub fn injections_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PEPTIDE_INJECTIONS_DIR") {
        return PathBuf::from(d);
    }
    dirs::config_dir().unwrap_or_default().join("peptide").join("injections")
}

pub fn read(dir: &Path) -> Result<Injection, String> {
    // a built-in injection is found by its id, wherever it is looked for
    if let Some(b) = dir.file_name().and_then(|n| n.to_str()).and_then(built_in) {
        return Ok(built_in_injection(b));
    }
    let text = std::fs::read_to_string(dir.join("injection.jsonc")).map_err(|e| format!("no injection.jsonc ({e})"))?;
    let v = read_jsonc(&text).map_err(|e| format!("injection.jsonc: {e}"))?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let list = |k: &str| -> Vec<String> {
        let Some(items) = v.get(k).and_then(|x| x.as_array()) else { return Vec::new() };
        items.iter().filter_map(|x| x.as_str().map(String::from)).collect()
    };
    let id = s("id");
    if !valid_id(&id) {
        return Err(format!("id {id:?} is not letters, digits, - and _"));
    }
    if built_in(&id).is_some() {
        return Err(format!("{id} is the id of an injection built into Peptide"));
    }
    let mut scripts = Vec::new();
    for name in list("scripts") {
        // a script is a file of the injection's own folder, nothing reached by a path
        if name.contains("..") || name.contains('/') || name.contains('\\') {
            return Err(format!("script {name:?} is not a file of the injection's folder"));
        }
        let text = std::fs::read_to_string(dir.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        scripts.push((name, text));
    }
    let engines = list("engines");
    if engines.is_empty() {
        return Err("engines is empty: an injection names the engines it runs on".into());
    }
    Ok(Injection {
        name: if s("name").is_empty() { id.clone() } else { s("name") },
        id,
        version: s("version"),
        author: s("author"),
        category: if s("category").is_empty() { "Other".into() } else { s("category") },
        description: s("description"),
        engines,
        changes_match: v.get("changes_match").and_then(|x| x.as_bool()).unwrap_or(false),
        scripts,
        hooks: v.get("hooks").cloned().unwrap_or(serde_json::Value::Null),
        commands: added_commands_of(&v)?,
        panels: panels_of(&v),
        built_in: false,
    })
}

/// an id is a folder name and goes into script text: letters, digits, `-` and `_` only
pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// a file with `//` comment lines, read as json
pub fn read_jsonc(text: &str) -> Result<serde_json::Value, String> {
    let body: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

/// The rows of one list in the manifest's "peptide" part.
fn peptide_rows(manifest: &serde_json::Value, list: &str) -> Vec<serde_json::Value> {
    manifest.get("peptide").and_then(|p| p.get(list)).and_then(|x| x.as_array()).cloned().unwrap_or_default()
}

fn text_of(row: &serde_json::Value, key: &str) -> String {
    row.get(key).and_then(|x| x.as_str()).unwrap_or("").trim().to_string()
}

fn added_commands_of(manifest: &serde_json::Value) -> Result<Vec<AddedCommand>, String> {
    let mut commands = Vec::new();
    for row in peptide_rows(manifest, "commands") {
        let command = AddedCommand {
            name: text_of(&row, "name"),
            help: text_of(&row, "help"),
            run: text_of(&row, "run"),
        };
        // a command is one typed word
        if command.name.is_empty() || !command.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("command name {:?} is not one word of letters, digits, - and _", command.name));
        }
        if command.run.is_empty() {
            return Err(format!("command {} runs nothing", command.name));
        }
        commands.push(command);
    }
    Ok(commands)
}

fn panels_of(manifest: &serde_json::Value) -> Vec<Panel> {
    peptide_rows(manifest, "panels").iter()
        .map(|row| Panel { title: text_of(row, "title"), listen: text_of(row, "listen") })
        .filter(|panel| !panel.listen.is_empty())
        .collect()
}

/// one script of an injection as the text the interpreter is given: in a scope of its own, so what
/// it declares with `var` stays its own, with `INJECTION` naming it
pub fn wrapped(injection: &Injection, text: &str) -> String {
    format!("INJECTION = \"{}\";\n(function() {{\n{}\n}})();\n\"{} loaded\";", injection.id, text, injection.id)
}

/// How an engine's id is written for a person to read.
pub fn engine_name(id: &str) -> &str {
    match id {
        "fraymakers" => "Fraymakers",
        "ssf2" => "SSF2",
        other => other,
    }
}

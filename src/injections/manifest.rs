//! an injection's folder: the manifest (`injection.jsonc`) and the scripts it names.

use std::path::{Path, PathBuf};


/// whether an injection can be on in an online match against someone who does not have it
/// (the manifest's `online_safe`)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnlineSafe {
    /// `true`: fine against anyone
    Yes,
    /// `"fallback"`: fine against anyone, and only does its work when every player has it
    Fallback,
    /// `false`: a match falls out of step unless every player has it, so matchmaking is off
    No,
}

impl OnlineSafe {
    /// `online_safe` as a manifest or the index gives it. a manifest that only has the older
    /// `changes_match` reads as its opposite, and one with neither is not safe online.
    pub fn of(v: &serde_json::Value) -> Result<Self, String> {
        match v.get("online_safe") {
            Some(serde_json::Value::Bool(true)) => Ok(Self::Yes),
            Some(serde_json::Value::Bool(false)) => Ok(Self::No),
            Some(serde_json::Value::String(s)) if s == "fallback" => Ok(Self::Fallback),
            Some(other) => Err(format!("online_safe is {other}: it is true, false or \"fallback\"")),
            None => Ok(match v.get("changes_match").and_then(|x| x.as_bool()) {
                Some(false) => Self::Yes,
                _ => Self::No,
            }),
        }
    }

    /// how a manifest writes it
    pub fn json(self) -> serde_json::Value {
        match self {
            Self::Yes => true.into(),
            Self::Fallback => "fallback".into(),
            Self::No => false.into(),
        }
    }
}

pub struct Injection {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub category: String,
    pub description: String,
    pub engines: Vec<String>,
    pub online_safe: OnlineSafe,
    pub scripts: Vec<(String, String)>,
    /// the pictures it draws with (`draw.image`): each a PNG file of its folder, by name, and
    /// where that file is
    pub images: Vec<(String, PathBuf)>,
    /// the sounds it plays (`Peptide.playSound`): each a file of its folder, by name, and where
    /// that file is
    pub sounds: Vec<(String, PathBuf)>,
    /// the parts of its work it asks Peptide's own patcher to do (`native_parts.rs`)
    pub native: Vec<String>,
    pub(super) hooks: serde_json::Value,
    /// what it adds to Peptide itself: words for the debugger, panels for the app
    pub commands: Vec<AddedCommand>,
    pub panels: Vec<Panel>,
    /// its own code that runs in Peptide, not the game (the manifest's `"peptide": { "script" }`):
    /// script in the language the games run, given `peptide.on`, `peptide.run` and whatever the web platform offers
    pub peptide_script: Option<String>,
    /// it comes with Peptide (`injections/built-in`), not from the injections folder
    pub built_in: bool,
    /// on before the Injections menu has ever been used
    pub on_by_default: bool,
    /// the oldest Peptide it runs on, if it says (`"needs_peptide": "0.10.0"`)
    pub needs_peptide: String,
}

impl Injection {
    /// what it brings, in a few words each, for a list of injections to show
    pub fn adds(&self) -> Vec<String> {
        let mut adds: Vec<String> = self.commands.iter().map(|command| format!("command: {}", command.name)).collect();
        if !self.panels.is_empty() { adds.push("panel in Peptide".into()); }
        if self.peptide_script.is_some() { adds.push("code in Peptide".into()); }
        if !self.images.is_empty() { adds.push("pictures".into()); }
        if !self.sounds.is_empty() { adds.push("sounds".into()); }
        adds
    }

    /// the files of its folder it names, besides the manifest
    pub fn file_names(&self) -> Vec<String> {
        self.scripts.iter().map(|(name, _)| name)
            .chain(self.images.iter().map(|(name, _)| name))
            .chain(self.sounds.iter().map(|(name, _)| name))
            .cloned().collect()
    }
}

/// a description may hold a little markdown (`**bold**`, `*italic*`, `` `code` ``, a new line,
/// and a `> [!WARNING]` line). this is the same text for somewhere that draws none of it.
pub fn plain_description(description: &str) -> String {
    description.lines().map(str::trim).filter(|line| !line.is_empty()).map(|line| {
        let line = match line.strip_prefix("> [!WARNING]") {
            Some(warning) => format!("Warning: {}", warning.trim()),
            None => line.to_string(),
        };
        line.replace("**", "").replace(['*', '`'], "")
    }).collect::<Vec<_>>().join(" ")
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

/// the kinds of sound file an injection can carry
pub const SOUND_KINDS: &[&str] = &[".wav", ".ogg", ".mp3"];

/// the kind of sound file each game is handed when the injection's own is not one it plays as
/// it is: a sound of another kind is converted once and kept beside the injections. `.pcm` is
/// bare samples (`sound_extractor::write_float_pcm`), which is what SSF2 can be handed besides
/// an MP3.
fn kind_made_for(engine: &str) -> &'static str {
    match engine {
        "ssf2" => ".pcm",
        _ => ".wav",
    }
}

/// whether `engine` plays a sound file of this name as it is
fn played_as_it_is(engine: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    match engine {
        "ssf2" => name.ends_with(".mp3"),
        _ => name.ends_with(".wav"),
    }
}

/// The file of a sound for `engine`: the injection's own if that game plays its kind, else a
/// converted copy, made now if it is missing or older than the injection's file.
fn sound_file_for(injection: &Injection, name: &str, file: &Path, engine: &str) -> Result<PathBuf, String> {
    if played_as_it_is(engine, name) {
        return Ok(file.to_path_buf());
    }
    let wanted = kind_made_for(engine);
    let converted = injections_dir().join(".sounds").join(&injection.id).join(format!("{name}{wanted}"));
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if converted.exists() && modified(&converted) >= modified(file) {
        return Ok(converted);
    }
    std::fs::create_dir_all(converted.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    let sound = ssf2_converter::sound_extractor::decode_file(file)
        .map_err(|e| format!("{name} could not be converted: {e:#}"))?;
    let written = match wanted {
        ".pcm" => ssf2_converter::sound_extractor::write_float_pcm(&sound, &converted),
        _ => ssf2_converter::sound_extractor::write_wav(&sound, &converted),
    };
    written.map_err(|e| format!("{name} could not be converted: {e:#}"))?;
    Ok(converted)
}

/// An injection's sounds as the script that hands them to the game, the way its pictures are
/// (`images_script`): read as the injection loads, never during a match. A sound that cannot
/// be made ready is said in the same script.
pub fn sounds_script(injection: &Injection, engine: &str) -> Option<String> {
    if injection.sounds.is_empty() {
        return None;
    }
    let lines: Vec<String> = injection.sounds.iter().map(|(name, file)| {
        match sound_file_for(injection, name, file, engine) {
            Ok(ready) => format!("__addSound({:?}, {:?});", format!("{}/{name}", injection.id), ready.display().to_string()),
            Err(why) => format!("__injectionError = {:?};", format!("{}: {why}", injection.id)),
        }
    }).collect();
    Some(lines.join("\n"))
}

/// this Peptide's version
pub const THIS_PEPTIDE: &str = env!("CARGO_PKG_VERSION");

/// "1.2.0" is newer than "1.1.9": versions compared number by number.
pub fn is_newer(theirs: &str, ours: &str) -> bool {
    let numbers = |version: &str| -> Vec<u64> { version.split('.').map(|part| part.trim().parse().unwrap_or(0)).collect() };
    let (theirs, ours) = (numbers(theirs), numbers(ours));
    for i in 0..theirs.len().max(ours.len()) {
        let (a, b) = (theirs.get(i).copied().unwrap_or(0), ours.get(i).copied().unwrap_or(0));
        if a != b {
            return a > b;
        }
    }
    false
}

/// Why this Peptide is too old for something that needs `needed`, if it is. An injection that
/// uses a call this Peptide does not have would otherwise fail in the game with an error that
/// says nothing of the cause.
pub fn too_old_for(needed: &str) -> Option<String> {
    is_newer(needed, THIS_PEPTIDE).then(|| format!("needs Peptide {needed} or newer (this is {THIS_PEPTIDE}): update Peptide first"))
}

/// An injection's pictures as the script that hands them to the game: where each file is, kept
/// under the injection's id and the file's name (`commands.hsx`, `__addImage`). The game reads
/// the file itself, then and there, which is as the injection loads: before a match, never
/// during one.
pub fn images_script(injection: &Injection) -> Option<String> {
    if injection.images.is_empty() {
        return None;
    }
    let lines: Vec<String> = injection.images.iter().map(|(name, file)| {
        format!("__addImage({:?}, {:?});", format!("{}/{name}", injection.id), file.display().to_string())
    }).collect();
    Some(lines.join("\n"))
}

/// Where the injections that come with Peptide are: beside its other files.
pub fn built_in_dir() -> Option<PathBuf> {
    crate::asset_dir("injections/built-in")
}

/// Whether an id is one of the injections that come with Peptide.
pub fn is_built_in(id: &str) -> bool {
    valid_id(id) && built_in_dir().is_some_and(|dir| dir.join(id).join("injection.jsonc").exists())
}

/// The injection of this id: one that comes with Peptide, or else one from the injections folder.
pub fn find(id: &str) -> Result<Injection, String> {
    match built_in_dir().map(|dir| dir.join(id)).filter(|dir| dir.join("injection.jsonc").exists()) {
        Some(dir) => read(&dir).map(|injection| Injection { built_in: true, ..injection }),
        None => read(&injections_dir().join(id)),
    }
}

pub fn read(dir: &Path) -> Result<Injection, String> {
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
    let mut scripts = Vec::new();
    for name in list("scripts") {
        // a script is a file of the injection's own folder, nothing reached by a path
        if name.contains("..") || name.contains('/') || name.contains('\\') {
            return Err(format!("script {name:?} is not a file of the injection's folder"));
        }
        let text = std::fs::read_to_string(dir.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        scripts.push((name, text));
    }
    let mut images = Vec::new();
    for name in list("images") {
        if name.contains("..") || name.contains('/') || name.contains('\\') {
            return Err(format!("image {name:?} is not a file of the injection's folder"));
        }
        if !name.to_lowercase().ends_with(".png") {
            return Err(format!("image {name:?} is not a PNG"));
        }
        let file = dir.join(&name).canonicalize().map_err(|e| format!("{name}: {e}"))?;
        images.push((name, file));
    }
    let mut sounds = Vec::new();
    for name in list("sounds") {
        if name.contains("..") || name.contains('/') || name.contains('\\') {
            return Err(format!("sound {name:?} is not a file of the injection's folder"));
        }
        if !SOUND_KINDS.iter().any(|kind| name.to_lowercase().ends_with(kind)) {
            return Err(format!("sound {name:?} is not one of {}", SOUND_KINDS.join(", ")));
        }
        let file = dir.join(&name).canonicalize().map_err(|e| format!("{name}: {e}"))?;
        sounds.push((name, file));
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
        online_safe: OnlineSafe::of(&v)?,
        scripts,
        images,
        sounds,
        native: list("native"),
        hooks: v.get("hooks").cloned().unwrap_or(serde_json::Value::Null),
        commands: added_commands_of(&v)?,
        panels: panels_of(&v),
        peptide_script: peptide_script_of(&v, dir)?,
        built_in: false,
        on_by_default: v.get("on_by_default").and_then(|x| x.as_bool()).unwrap_or(false),
        needs_peptide: s("needs_peptide"),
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

/// The injection's Peptide-side script, if its manifest names one: a file of its own folder.
fn peptide_script_of(manifest: &serde_json::Value, dir: &Path) -> Result<Option<String>, String> {
    let Some(name) = manifest.get("peptide").and_then(|p| p.get("script")).and_then(|x| x.as_str()) else {
        return Ok(None);
    };
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err(format!("script {name:?} is not a file of the injection's folder"));
    }
    std::fs::read_to_string(dir.join(name)).map(Some).map_err(|e| format!("{name}: {e}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_reads_plainly_where_no_markdown_is_drawn() {
        let plain = plain_description("Draws **more** frames with `vsync` off.\n> [!WARNING] May cause *motion sickness*.");
        assert_eq!(plain, "Draws more frames with vsync off. Warning: May cause motion sickness.");
    }
}

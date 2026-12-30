//! Does every content id the emitted scripts ask for actually exist?
//!
//! `getContent(id)` does NOT validate: the engine builds `private::<resource>.<id>` from whatever
//! it is handed, so an id nothing emitted is a DANGLING reference rather than an error. What the
//! engine then draws is the resource's first animation -- for a character, `revival`, which is how
//! a converted move came to draw the bag on its blue revival platform mid-attack.
//!
//! Nothing checked this, which is why that survived. This walks a finished package the way the
//! engine would: collect every id the scripts ask for, collect everything the package ships
//! (manifest content, entities, sprites, audio), and report the difference. Cheap, and it turns a
//! class of silent visual fault into a line in the conversion log.

use std::collections::BTreeSet;
use std::path::Path;

/// One unresolvable reference: the id asked for, and the file that asks.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DanglingRef {
    pub id: String,
    pub asked_by: String,
}

/// Every content id a package SHIPS: manifest entries plus the assets on disk.
pub fn shipped_ids(lib: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    // Content declared in the manifest -- structures live only here, with no file of their own.
    if let Ok(txt) = std::fs::read_to_string(lib.join("manifest.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            if let Some(items) = v.get("content").and_then(|c| c.as_array()) {
                out.extend(items.iter().filter_map(|c| c.get("id")?.as_str().map(String::from)));
            }
        }
    }
    for sub in ["entities", "sprites", "audio", "sounds"] {
        collect_assets(&lib.join(sub), &mut out);
    }
    out
}

fn collect_assets(dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() { collect_assets(&path, out); continue; }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        for ext in [".entity", ".png", ".wav"] {
            if let Some(stem) = name.strip_suffix(ext) { out.insert(stem.to_string()); }
        }
    }
}

/// Content ids the package's scripts ask for but do not ship.
pub fn audit(lib: &Path) -> Vec<DanglingRef> {
    let shipped = shipped_ids(lib);
    let mut out = Vec::new();
    let mut sources: Vec<std::path::PathBuf> = Vec::new();
    collect_scripts(&lib.join("scripts"), &mut sources);
    collect_scripts(&lib.join("entities"), &mut sources);
    for path in sources {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for id in content_ids(&text) {
            if shipped.contains(&id) { continue; }
            let asked_by = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
            let d = DanglingRef { id, asked_by };
            if !out.contains(&d) { out.push(d); }
        }
    }
    out.sort();
    out
}

fn collect_scripts(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() { collect_scripts(&path, out); continue; }
        match path.extension().and_then(|x| x.to_str()) {
            Some("hx") | Some("entity") => out.push(path),
            _ => {}
        }
    }
}

/// The ids inside `getContent("…")`, ignoring any inside a comment.
///
/// A frame script lives inside an `.entity` as a JSON string, so it reaches here with its quotes
/// escaped and its newlines written out as two characters rather than being newlines. Read as it
/// stands, the whole file is one line whose first `//` hides everything after it, and not one of
/// the asks inside it is a `getContent("` at all. So the text is put back the way the script was
/// written before anything is looked for in it.
pub fn content_ids(text: &str) -> Vec<String> {
    let unescaped;
    let text = if text.contains("\\\"") || text.contains("\\n") {
        unescaped = text.replace("\\n", "\n").replace("\\\"", "\"");
        unescaped.as_str()
    } else { text };
    let mut out = Vec::new();
    for line in text.lines() {
        let code = match line.find("//") { Some(i) => &line[..i], None => line };
        let mut rest = code;
        while let Some(i) = rest.find("getContent(\"") {
            rest = &rest[i + "getContent(\"".len()..];
            if let Some(j) = rest.find('"') {
                // (one the script adds to is worked out as it runs)
                let id = &rest[..j];
                rest = &rest[j + 1..];
                if !rest.trim_start().starts_with('+') { out.push(id.to_string()); }
            } else { break; }
        }
    }
    out
}

/// The audit of a finished package said for a person, a line for each id, but for those already
/// `told` of. Asked once everything is written: any earlier it reads a half-built package.
pub fn unshipped(lib: &Path, told: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for d in audit(lib) { if !told(&d.id) { by.entry(d.id).or_default().push(d.asked_by); } }
    by.into_iter().map(|(id, files)| {
        let line = match files.as_slice() {
            [one] => format!("{one} asks for {id}, which isn't in the project"),
            more => format!("{} and {} more ask for {id}, which isn't in the project", more[0], more.len() - 1),
        };
        log::warn!("{line}");
        line
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ask_inside_a_frame_script_is_still_an_ask() {
        // how a frame script reaches here: one JSON line, quotes escaped, newlines written out
        let entity = r#"{"code": "// a note\nvar p = match.createProjectile(self.getResource().getContent(\"bulletProjectile\"), self);\n"}"#;
        assert_eq!(content_ids(entity), vec!["bulletProjectile".to_string()],
            "an ask written into an entity was not seen");
    }

    #[test]
    fn a_note_still_hides_what_follows_it_on_its_own_line() {
        let src = "// self.getResource().getContent(\"gone\")\nvar a = self.getResource().getContent(\"here\");";
        assert_eq!(content_ids(src), vec!["here".to_string()],
            "a note was read as an ask, or the real ask was missed");
    }

    #[test]
    fn a_plain_script_reads_the_same_as_it_always_did() {
        let src = "var a = self.getResource().getContent(\"one\");\nvar b = self.getResource().getContent(\"two\");";
        assert_eq!(content_ids(src), vec!["one".to_string(), "two".to_string()]);
    }
}

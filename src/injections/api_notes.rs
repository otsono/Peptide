//! keeps `injections/API.md` honest: every name an injection can use has to be in it.
//!
//! the notes are what people writing injections read, and they are published with each
//! release. a name added to the script files or the manifest without a line in the notes fails
//! here, so the notes cannot fall behind the code without somebody noticing.

use std::path::Path;

fn read(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// the names of the members of the object written after `opens`, up to the line `closes`:
/// each on a line of its own as `name: ...`
fn members(text: &str, opens: &str, closes: &str) -> Vec<String> {
    let from = text.find(opens).unwrap_or_else(|| panic!("no {opens:?}")) + opens.len();
    let block = &text[from..from + text[from..].find(closes).unwrap_or_else(|| panic!("{opens:?} is never closed"))];
    let depth_of_members = block.lines().filter_map(indent_of_member).min().unwrap_or(0);
    block.lines()
        .filter(|line| indent_of_member(line) == Some(depth_of_members))
        .map(|line| line.trim().split(':').next().unwrap_or("").to_string())
        .collect()
}

/// how far a line is indented, if it is `name: ...`
fn indent_of_member(line: &str) -> Option<usize> {
    let name = line.trim().split(':').next()?;
    let is_member = line.trim().contains(':') && !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    is_member.then(|| line.len() - line.trim_start().len())
}

/// the manifest fields `manifest.rs` reads, by the calls it reads them with
fn manifest_fields() -> Vec<String> {
    let source = read("src/injections/manifest.rs");
    let mut fields = Vec::new();
    for reader in ["list(\"", "v.get(\"", "s(\"", "p.get(\"", "text_of(row, \""] {
        for found in source.split(reader).skip(1) {
            // a field's name is lower case words: anything else is some other text in quotes
            if let Some(name) = found.split('"').next().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
                fields.push(name.to_string());
            }
        }
    }
    fields.sort();
    fields.dedup();
    fields
}

/// what a manifest can hold that is Peptide's own business and stays out of the public notes
const NOT_IN_THE_NOTES: &[&str] = &["native", "hooks", "on_by_default", "peptide", "script"];

fn missing(notes: &str, wanted: impl IntoIterator<Item = String>) -> Vec<String> {
    wanted.into_iter().filter(|name| !notes.contains(name.as_str())).collect()
}

#[test]
fn the_api_notes_name_everything_an_injection_can_use() {
    let notes = read("injections/API.md");
    let game_side = read("commands.hsx");
    let peptide_side = read("src/peptide_side/frame.js");

    let mut wanted: Vec<String> = Vec::new();
    wanted.extend(members(&game_side, "\nPeptideEvent = {", "\n};").into_iter().map(|event| format!("`{event}`")));
    wanted.extend(members(&game_side, "\nPeptide = {", "\n};").into_iter().map(|call| format!("Peptide.{call}(")));
    wanted.extend(members(&game_side, "\ndraw = {", "\n};").into_iter().map(|call| format!("draw.{call}(")));
    wanted.extend(members(&peptide_side, "var Peptide = (function () {", "\n})();").into_iter()
        .filter(|name| name != "kind")
        .map(|call| format!("Peptide.{call}(")));
    wanted.extend(super::wrappers::names().into_iter().map(|call| format!("Peptide.{call}(")));
    wanted.extend(["OPEN", "MESSAGE", "CLOSE"].iter().map(|event| format!("ConnectionEvent.{event}")));
    wanted.extend(["isOpen()", "close()", "send(value)", "Json.parse", "Json.stringify"].iter().map(|s| s.to_string()));
    wanted.extend(manifest_fields().into_iter()
        .filter(|field| !NOT_IN_THE_NOTES.contains(&field.as_str()))
        .map(|field| format!("`{field}`")));

    let left_out = missing(&notes, wanted);
    assert!(left_out.is_empty(), "injections/API.md does not mention: {left_out:?}");
}

#[test]
fn the_api_notes_say_nothing_of_native_parts() {
    // what Peptide's own patches do is not for the public notes
    let notes = read("injections/API.md");
    assert!(!notes.contains("\"native\""), "injections/API.md mentions native parts");
}

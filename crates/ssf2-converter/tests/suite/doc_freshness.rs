//! the documents say what the code does now: a word for something that is gone (a function, a flag, an output path)
//! fails here. add a row when you delete something people see.

use super::conventions::{contains_word, patcher_class_names, read, ENGINE_SYMBOL_NEEDLES, TRACKED_DOCS};

/// (what is gone, what to say instead)
const GONE: &[(&str, &str)] = &[
    ("extract_costume_data_from_apply_palette", "costumes are read by scan_all_costume_methods and decode_costume_objects"),
    ("extract_largest_numeric_object", "there is no such function"),
    ("extract_frame_actions", "there is no such function"),
    ("extract_character_bundle", "extract_character does it itself"),
    ("Scan ABC for `XxxExt` classes", "characters are found by walking Main's constructor"),
    ("scans `*Ext` classes with marker methods", "characters are found by walking Main's constructor"),
    ("--legacy-inline", "there is no such flag"),
    ("extract_costumes binary", "costumes are read inside the converter"),
    ("entities/Character.entity", "the entity is named for its fighter: library/entities/<Pascal>.entity"),
    ("scripts/Character/", "the folder is named for its fighter: library/scripts/<Pascal>/"),
];

/// each line of `body` where `wrong` holds, as the failure names it
fn hits(doc: &str, body: &str, wrong: impl Fn(&str) -> bool) -> Vec<String> {
    body.lines().enumerate().filter(|(_, l)| wrong(l)).map(|(n, l)| format!("      {doc}:{}: {}", n + 1, l.trim())).collect()
}

#[test]
fn no_stale_terms_in_tracked_docs() {
    let mut bad = Vec::new();
    for doc in TRACKED_DOCS {
        let body = read(doc);
        for (needle, instead) in GONE {
            let found = hits(doc, &body, |l| l.contains(needle));
            if !found.is_empty() { bad.push(format!("  {needle:?} is gone ({instead}):\n{}", found.join("\n"))); }
        }
    }
    assert!(bad.is_empty(), "\ndocuments that describe what is not there any more:\n{}\n", bad.join("\n"));
}

// ───────────────────────────────────────────────────────────────────────────
// Compliance trip-wire: no engine-internal symbol names in the tracked docs.
//
// The tracked docs must not name specific non-hscript engine classes / functions / fields, nor
// document an engine's internal symbol map (see AGENT_CONTEXT.md "engine-side knowledge is not in
// this repo", NOTICE.md, CONTRIBUTING.md). It is fine to document what Peptide does, the patcher
// architecture/workflow, and the public *hscript* scripting API (CState.JAB, match.getCharacters(),
// ...), so those are NOT needles here.
//
// If one trips, the fix is to take the engine-internal reference out of the doc (and keep it in the
// gitignored docs/ scratch space), NOT to add it to an allow-list. The list is shared with the
// code-comment trip-wire, in conventions.rs.
#[test]
fn no_engine_internals_in_tracked_docs() {
    let derived = patcher_class_names();
    let mut bad = Vec::new();
    for doc in TRACKED_DOCS {
        let body = read(doc);
        for needle in ENGINE_SYMBOL_NEEDLES.iter().copied().chain(derived.iter().map(String::as_str)) {
            let found = hits(doc, &body, |l| contains_word(l, needle));
            if !found.is_empty() { bad.push(format!("  {needle:?}:\n{}", found.join("\n"))); }
        }
    }
    assert!(
        bad.is_empty(),
        "\nCompliance trip-wire: tracked docs name engine internals:\n{}\n\n\
         Take the reference out of the doc and keep it in the gitignored docs/ scratch space \
         (e.g. docs/ENGINE_INTERNALS.local.md). See AGENT_CONTEXT.md \"engine-side knowledge is \
         not in this repo\".\n",
        bad.join("\n")
    );
}

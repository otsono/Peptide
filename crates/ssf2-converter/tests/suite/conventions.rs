//! Lightweight convention guards: turn "the doc said so" into "the test won't let
//! you". each enforces a rule we'd otherwise only catch in review.

use std::path::{Path, PathBuf};

/// CARGO_MANIFEST_DIR = <repo>/crates/ssf2-converter; two up is the repo root.
pub fn repo_root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf() }

/// a file these checks read. one that is gone is a failure, never a file with nothing wrong in it
pub fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel} cannot be checked: {e}"))
}

/// every document people are handed: those at the top of the repository and what `.gitignore` lets through from
/// `docs/` (`every_tracked_doc_is_checked`), and the two beside what they describe
pub const TRACKED_DOCS: &[&str] = &[
    "CLAUDE.md",
    "README.md",
    "DEVELOPMENT.md",
    "AGENT_CONTEXT.md",
    "TESTING.md",
    "CONTRIBUTING.md",
    "NOTICE.md",
    "docs/PEPTIDE_GUIDE.md",
    "docs/PEPTIDE_DESIGN.md",
    "docs/STATUS.md",
    "docs/PORTING_STAGES.md",
    "docs/PORTING_CHARACTERS.md",
    "docs/SSF2_PACKAGE_FORMAT.md",
    "docs/CONVERTER_DESIGN.md",
    "injections/API.md",
    "plugins/trail/README.md",
    "crates/as3c/README.md",
];

#[test]
fn every_tracked_doc_is_checked() {
    let ignore = read(".gitignore");
    let let_through: Vec<&str> = ignore.lines().filter_map(|l| l.strip_prefix('!')).filter(|l| l.starts_with("docs/") && l.ends_with(".md")).collect();
    assert!(!let_through.is_empty(), ".gitignore lets no document through");
    // (one kept to this machine is named in `.gitignore`, or ends in `.local.md`)
    let top: Vec<String> = std::fs::read_dir(repo_root()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".md") && !n.ends_with(".local.md") && !ignore.lines().any(|l| l.trim_start_matches('/') == n)).collect();
    let missing: Vec<&str> = let_through.into_iter().chain(top.iter().map(String::as_str)).filter(|d| !TRACKED_DOCS.contains(d)).collect();
    assert!(missing.is_empty(), "tracked documents these checks do not read: {missing:?}");
    for doc in TRACKED_DOCS { assert!(!read(doc).trim().is_empty(), "{doc} is empty"); }
}

/// Single source of truth for the engine-internal symbol tokens that must not
/// leak into the tracked repo, for BOTH engines. Two trip-wires share it so a
/// new symbol updates both at once:
///   - `doc_freshness.rs :: no_engine_internals_in_tracked_docs` scans Markdown.
///   - `no_engine_internals_in_code_comments` below scans `.rs` comments.
///
/// These are distinctive non-hscript engine/bundle symbols with no legitimate
/// place in a doc or a comment (outside the patcher source that IS the symbol
/// map's home: `src/patch/`/`src/manifest.rs`/`src/bin/` for Fraymakers,
/// `abc_inject.rs` for the SSF2 AVM2 injector).
///
/// The SSF2 entries are the RUNNING-ENGINE internals RE'd from SSF2.swf (the live
/// match/menu object graph). SSF2 INPUT-SIDE symbols -- the `.ssf`/SWF format and
/// the character modding API the converter reads -- are intentionally NOT here;
/// that side is ours to name. See AGENT_CONTEXT.md "engine-side knowledge is not
/// in this repo" and CONTRIBUTING.md "special case".
pub const ENGINE_SYMBOL_NEEDLES: &[&str] = &[
    // Fraymakers (HashLink)
    "fraymakers.Main",
    "Main.onLoaded",
    "MatchController",
    "PXFResource",
    "getPXF", // covers getPXFResource + getPXFSpriteEntity
    "spawnPlayer",
    "cacheSpriteEntityData",
    "characterPxfContentMap",
    "ThreadTaskManager",
    "set_DataAsPxf",
    "fetchThreaded",
    "poolHash",
    "importManifest",
    "calculateAbsolutePivotPosition",
    "Tildebugger",
    "hxd.System",
    "launchScreen",
    "loadingScreenFactory",
    "FraymakersClassFactory",
    "queueRequiredResources",
    // SSF2 running-engine internals (RE'd from SSF2.swf)
    "GameController",
    "MenuController",
    "ResourceManager",
    "showInitialMenu",
    "disposeAllMenus",
    "disclaimerMenu",
    "loadingMenu",
    "queueResources",
    // the Fraymakers match's internal object list
    "currentMatch",
];

/// whether `needle` is in `text` as a whole name (not inside a longer identifier)
pub fn contains_word(text: &str, needle: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    text.match_indices(needle).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(ident) && !text[at + needle.len()..].chars().next().is_some_and(ident)
    })
}

/// The engine classes the patcher itself resolves by qualified name (its `"pxf.…"` /
/// `"fraymakers.…"` string literals), read from the patcher source at test time so no new
/// name is written down here. Only compound names (two capitalised humps) that the engine's
/// script scope does not already expose (`runtime/engine.names`) count: `Character` or
/// `Match` are the scripting api, `MatchController` is not.
pub fn patcher_class_names() -> Vec<String> {
    let public: Vec<String> = read("crates/ssf2-converter/runtime/engine.names").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect();
    assert!(!public.is_empty(), "engine.names names nothing");
    // classes the published scripting api hands to scripts too (or, `ControlsObject`, that
    // SSF2's content api names the same), so naming them is naming the api
    let public: Vec<String> = public.into_iter()
        .chain(["ParallaxMode", "DisplayObject", "ContainerApi", "ControlsObject"].map(String::from)).collect();
    let mut sources = vec![read("src/main.rs"), read("src/manifest.rs")];
    visit_rs(&repo_root().join("src/patch"), &mut |_, body| sources.push(body));
    let mut names: Vec<String> = Vec::new();
    for body in &sources {
        for lit in body.split('"').skip(1).step_by(2) {
            if !(lit.starts_with("pxf.") || lit.starts_with("fraymakers.")) || lit.contains(char::is_whitespace) { continue; }
            let class = lit.rsplit('.').next().unwrap_or("").trim_start_matches('$');
            let humps = class.chars().filter(char::is_ascii_uppercase).count();
            let compound = class.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && class.chars().nth(1).is_some_and(|c| c.is_ascii_lowercase()) && humps >= 2;
            if compound && !public.iter().any(|p| p == class) && !names.iter().any(|n| n == class) {
                names.push(class.to_string());
            }
        }
    }
    // (few or none means the patcher's names are written some other way now, and this reads none of them)
    assert!(names.len() >= 20, "only {} class names were read from the patcher", names.len());
    names
}

/// Docs use `--`, never em-dashes (`—`). em-dashes inside ``` code fences are
/// literal and exempt. (matches the house writing style; see the user-voice rule.)
#[test]
fn no_em_dashes_in_doc_prose() {
    let mut bad = Vec::new();
    for doc in TRACKED_DOCS {
        let body = read(doc);
        let mut in_fence = false;
        for (i, line) in body.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                in_fence = !in_fence;
                continue;
            }
            if !in_fence && line.contains('—') {
                bad.push(format!("  {}:{}  {}", doc, i + 1, line.trim()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "\nem-dash(es) in doc prose -- use \"--\" instead:\n{}\n",
        bad.join("\n")
    );
}

/// "ONE command vocabulary, TWO engines" (AGENT_CONTEXT.md): a host-facing
/// feature must behave identically on Fraymakers and SSF2 via the `DebugTarget`
/// seam, never an `if engine == ...` branch in feature/command logic. the only
/// allowed per-engine branches are the transport shell (the GUI html picks which
/// socket to talk to), which this scan skips by only reading `.rs`, and the app's
/// one factory that picks the target its console is attached to (`attached`).
#[test]
fn no_per_engine_branching_in_rust() {
    let mut hits = Vec::new();
    let mut engine_reads = Vec::new();
    visit_rs(&repo_root().join("src"), &mut |path, body| {
        for (i, line) in body.lines().enumerate() {
            let l = line.trim();
            if l.starts_with("//") {
                continue;
            }
            if l.contains("== \"fraymakers\"")
                || l.contains("== \"ssf2\"")
                || l.contains(".engine() ==")
                || l.contains("engine_is_ssf2")
            {
                hits.push(format!("  {}:{}  {}", path, i + 1, l));
            }
            if l.contains("GUI_ENGINE.load") {
                engine_reads.push(format!("  {}:{}  {}", path, i + 1, l));
            }
        }
    });
    if engine_reads.len() > 1 {
        hits.extend(engine_reads);
    }
    assert!(
        hits.is_empty(),
        "\nper-engine branch in feature logic. define it once through the DebugTarget \
         seam (a trait method + the helper in commands.hsx AND ssf2_target), not an \
         `if engine == ...`. see AGENT_CONTEXT.md \"ONE command vocabulary, TWO engines\":\n{}\n",
        hits.join("\n")
    );
}

// ───────────────────────────────────────────────────────────────────────────
// Compliance trip-wire #2: no engine-internal symbol names (or RE'd engine
// code-line refs) in `.rs` COMMENTS, for either engine -- Fraymakers
// (HashLink) and SSF2 (the AVM2 engine RE'd from SSF2.swf).
//
// This is the comment-side companion to `doc_freshness.rs ::
// no_engine_internals_in_tracked_docs`. At Team Fray's request the Fraymakers
// symbol map and RE methodology stay out of the tracked repo; the SSF2 engine
// internals are kept out on the same footing (the SSF2 engine is McLeodGaming's,
// and its internals are not ours to document). That reaches into code comments:
// a comment must not name a non-hscript engine class / function / field, nor
// cite an engine code line (`name@12345`).
//
// SSF2 INPUT-SIDE symbols are fine -- the `.ssf`/SWF format, the SSF2 character
// modding API the converter reads, etc. The ban is on RUNNING-ENGINE internals
// (the live match/menu object graph), not the input the converter parses.
//
// Scope note (deliberately narrow): this is the ONLY doc rule that carries over
// to comments. The house voice / current-state-only / lowercase rules are for
// docs, not comments. And we only scan COMMENTS, never code -- the patcher
// legitimately names engine symbols in string literals to resolve them
// (`find_fn("spawnPlayer")`) and in user-facing diagnostics, which is fine.
//
// EXEMPT: the source that *is* the documented home of a symbol map. Fraymakers:
// the MANIFEST table (`src/manifest.rs`), the patch/dispatch shape (`connect_edit`
// in `src/patch/connect.rs`), and the RE tooling under `src/bin/`. SSF2: the AVM2 injector
// (`abc_inject.rs`), which is where the SSF2 engine symbols are resolved+patched.
// See AGENT_CONTEXT.md "engine-side knowledge is not in this repo" and
// CONTRIBUTING.md "special case".

/// True if `path` is the documented home of an engine symbol map (exempt). `src/patch/` is
/// not: only its `connect_edit` is (`connect_edit_lines`).
fn is_symbol_map_home(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p.ends_with("/src/manifest.rs")
        || p.contains("/src/bin/")
        || p.ends_with("/src/abc_inject.rs")
}

/// The 0-based lines `connect_edit` spans in `src/patch/connect.rs`, its doc comment included:
/// from the comment above `fn connect_edit(` to the next top-level item. empty for any other file.
fn connect_edit_lines(path: &str, body: &str) -> std::ops::Range<usize> {
    if !path.replace('\\', "/").ends_with("/src/patch/connect.rs") {
        return 0..0;
    }
    let lines: Vec<&str> = body.lines().collect();
    let Some(start) = lines.iter().position(|l| l.trim_start_matches("pub(crate) ").starts_with("fn connect_edit(")) else { return 0..0 };
    let mut first = start;
    while first > 0 && lines[first - 1].starts_with("///") {
        first -= 1;
    }
    let end = lines.iter().enumerate().skip(start + 1)
        .find(|(_, l)| l.starts_with("fn ") || l.starts_with("pub fn ") || l.starts_with("pub(crate) fn ") || l.starts_with("///") || l.starts_with("#["))
        .map_or(lines.len(), |(i, _)| i);
    first..end
}

/// `name@12345` style engine code-line reference inside `text` (a comment).
/// Matches an `@` immediately followed by 3+ ASCII digits.
fn cites_engine_code_line(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'@' {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j - (i + 1) >= 3 {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Reconstruct, line by line, only the characters that lived inside a `//` line
/// comment or `/* */` block comment. Code -- including string/char literals --
/// is dropped, so a help string or error diagnostic that names an engine symbol
/// is never flagged; only prose comments are. Handles `"..."`, raw strings
/// (`r#"..."#`), and char literals (distinguished from lifetimes).
fn comment_lines(body: &str) -> Vec<String> { code_and_comments(body).1 }

/// the code of each line with what its strings hold taken out, and the comments of each line
fn code_and_comments(body: &str) -> (Vec<String>, Vec<String>) {
    let mut code: Vec<String> = vec![String::new()];
    let c: Vec<char> = body.chars().collect();
    let n = c.len();
    let mut out: Vec<String> = vec![String::new()];
    let mut line = 0usize;
    let mut i = 0usize;
    while i < n {
        let ch = c[i];
        if ch == '\n' {
            out.push(String::new()); code.push(String::new());
            line += 1;
            i += 1;
            continue;
        }
        // line comment
        if ch == '/' && i + 1 < n && c[i + 1] == '/' {
            i += 2;
            while i < n && c[i] != '\n' {
                out[line].push(c[i]);
                i += 1;
            }
            continue;
        }
        // block comment
        if ch == '/' && i + 1 < n && c[i + 1] == '*' {
            i += 2;
            while i < n {
                if c[i] == '\n' {
                    out.push(String::new()); code.push(String::new());
                    line += 1;
                    i += 1;
                    continue;
                }
                if c[i] == '*' && i + 1 < n && c[i + 1] == '/' {
                    i += 2;
                    break;
                }
                out[line].push(c[i]);
                i += 1;
            }
            continue;
        }
        // raw string r"..." / r#"..."# (also br"...")
        if ch == 'r' && i + 1 < n && (c[i + 1] == '"' || c[i + 1] == '#') {
            let mut j = i + 1;
            let mut hashes = 0;
            while j < n && c[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j < n && c[j] == '"' {
                i = j + 1;
                code[line].push_str("\"\"");
                loop {
                    if i >= n {
                        break;
                    }
                    if c[i] == '\n' {
                        out.push(String::new()); code.push(String::new());
                        line += 1;
                        i += 1;
                        continue;
                    }
                    if c[i] == '"' {
                        let mut k = i + 1;
                        let mut h = 0;
                        while k < n && h < hashes && c[k] == '#' {
                            h += 1;
                            k += 1;
                        }
                        if h == hashes {
                            i = k;
                            break;
                        }
                    }
                    i += 1;
                }
                continue;
            }
        }
        // normal string "..."
        if ch == '"' {
            i += 1;
            code[line].push_str("\"\"");
            while i < n {
                if c[i] == '\\' {
                    // (a string carried on to the next line)
                    if c.get(i + 1) == Some(&'\n') { out.push(String::new()); code.push(String::new()); line += 1; }
                    i += 2;
                    continue;
                }
                if c[i] == '\n' {
                    out.push(String::new()); code.push(String::new());
                    line += 1;
                    i += 1;
                    continue;
                }
                if c[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        // char literal '...' vs lifetime/label
        if ch == '\'' {
            let is_escape = i + 1 < n && c[i + 1] == '\\';
            let is_simple = i + 2 < n && c[i + 2] == '\'';
            if is_escape || is_simple {
                i += 1;
                while i < n {
                    if c[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if c[i] == '\'' {
                        i += 1;
                        break;
                    }
                    if c[i] == '\n' {
                        out.push(String::new()); code.push(String::new());
                        line += 1;
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
        }
        code[line].push(ch);
        i += 1;
    }
    (code, out)
}

#[test]
fn no_engine_internals_in_code_comments() {
    let mut hits = Vec::new();
    let derived = patcher_class_names();
    let mut scan = |path: String, body: String| {
        if is_symbol_map_home(&path) {
            return;
        }
        let home = connect_edit_lines(&path, &body);
        for (idx, comment) in comment_lines(&body).iter().enumerate() {
            if comment.is_empty() || home.contains(&idx) {
                continue;
            }
            let mut why: Vec<&str> = ENGINE_SYMBOL_NEEDLES
                .iter()
                .copied()
                .chain(derived.iter().map(String::as_str))
                .filter(|needle| contains_word(comment, needle))
                .collect();
            if cites_engine_code_line(comment) {
                why.push("engine code-line ref (name@NNNNN)");
            }
            if !why.is_empty() {
                hits.push(format!(
                    "  {}:{}  [{}]  {}",
                    path,
                    idx + 1,
                    why.join(", "),
                    comment.trim()
                ));
            }
        }
    };
    visit_rs(&repo_root().join("src"), &mut scan);
    visit_rs(&repo_root().join("crates/ssf2-converter/src"), &mut scan);
    // the console's own hscript: its comments are read the same way
    scan("commands.hsx".into(), read("commands.hsx"));

    assert!(
        hits.is_empty(),
        "\n{} code comment(s) name a Fraymakers engine internal or cite an \
         engine code line:\n{}\n\n\
         Describe the behavior, not the engine symbol. The symbol map lives only in the \
         patcher source (src/manifest.rs, connect_edit in src/patch/connect.rs, src/bin/ RE tools); \
         everywhere else, comment around it. See AGENT_CONTEXT.md \"engine-side knowledge is \
         not in this repo\" -> \"code comments, specifically\".\n",
        hits.len(),
        hits.join("\n")
    );
}

/// every `.rs` file under `dir`, which has some
fn visit_rs(dir: &Path, f: &mut impl FnMut(String, String)) {
    fn walk(dir: &Path, seen: &mut usize, f: &mut impl FnMut(String, String)) {
        for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{} cannot be checked: {e}", dir.display())) {
            let p = entry.unwrap().path();
            if p.is_dir() {
                walk(&p, seen, f);
            } else if p.extension().is_some_and(|x| x == "rs") {
                *seen += 1;
                f(p.display().to_string(), std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    let mut seen = 0;
    walk(dir, &mut seen, f);
    assert!(seen > 0, "no source under {}", dir.display());
}

/// The words a name in a package is matched against are the format's own: boxes, boundaries, ledges, the planes
/// of a stage, and the animation names our own emitter gives. what an object IS comes from what its class extends
/// and what its code does (CLAUDE.md, first rule), so a word that is not here is a content keyword coming back:
/// read the source, do not add it. a word nothing matches any more is taken off the list.
#[test]
fn names_are_matched_against_the_formats_words_alone() {
    const WORDS: &[&str] = &[
        // boxes and boundaries
        "absorbbox", "attack_box", "attackbox", "boundary", "box", "cambox", "camboundary", "catchbox", "collision", "collisionbox", "collison", "collisonbox",
        "counterbox", "custombox", "deathboundary", "grab", "grabbox", "hand", "hatbox", "hitbox", "hurtbox", "item_box", "itembox", "ledgebox", "ledgegrab", "plockbox",
        "reflectbox", "reversebox", "shieldattackbox", "shieldbox", "shieldprojectilebox", "touchbox",
        // a stage's ground, ledges and planes
        "_bg", "_fg", "background", "cambg", "foreground", "ledge_mc", "ledge_mc_left", "ledge_mc_right", "light_source", "mask", "platform", "shadowmask",
        "stage_", "terrain_mc", "terrainmc",
        // names the format or its editor gives by itself, and our emitter's own
        "else", "entrance", "id_", "idle", "instance", "intro", "rest",
    ];
    let matched = regex::Regex::new(r#"\.(?:contains|starts_with|ends_with)\("([a-z_]{3,})"\)"#).unwrap();
    let mut found = std::collections::BTreeSet::new();
    for file in ["stage_parser", "stage_abc", "stage_emit", "projectile_gen", "image_extractor", "sprite_parser", "entity_gen"] {
        let src = read(&format!("crates/ssf2-converter/src/{file}.rs"));
        let code = src.split("\n#[cfg(test)]\nmod ").next().unwrap();
        for line in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
            found.extend(matched.captures_iter(line).map(|c| c[1].to_string()));
        }
    }
    let new: Vec<_> = found.iter().filter(|w| !WORDS.contains(&w.as_str())).collect();
    assert!(new.is_empty(), "names in a package matched against words that are not the format's: {new:?}");
    let gone: Vec<_> = WORDS.iter().filter(|w| !found.contains(**w)).collect();
    assert!(gone.is_empty(), "words nothing matches any more, to take off the list: {gone:?}");
}

/// A mapping's replacement text often carries a note, and that note is dropped into
/// the middle of emitted code. Later passes read that code by looking for the marks that
/// separate one piece of it from the next -- a `;` between statements, a `,` between the
/// fields of an object. A note carrying either ends a piece that has not ended: megaman's
/// sword effect lost every field after the one whose note held a comma. Notes say the
/// same thing without them.
#[test]
fn a_mapping_note_never_carries_a_separator() {
    let src = std::fs::read_to_string(
        concat!(env!("CARGO_MANIFEST_DIR"), "/mappings/commands.jsonc")
    ).expect("commands.jsonc");
    let (mut bad, mut notes) = (Vec::new(), 0);
    for (n, line) in src.lines().enumerate() {
        // only the emitted text matters: `to` / `replacement` values, not the
        // jsonc `//` commentary around them
        let Some(v) = line.split_once("\"to\":").or_else(|| line.split_once("\"replacement\":"))
        else { continue };
        let mut rest = v.1;
        while let Some(open) = rest.find("/*") {
            let after = &rest[open + 2..];
            let Some(close) = after.find("*/") else { break };
            notes += 1;
            if after[..close].contains(';') || after[..close].contains(',') {
                bad.push(format!("  commands.jsonc:{}: {}", n + 1, line.trim()));
            }
            rest = &after[close + 2..];
        }
    }
    assert!(notes > 0, "no replacement in commands.jsonc carries a note: this reads it some other way than it is written");
    assert!(
        bad.is_empty(),
        "a note inside emitted code carries a `;` or a `,`, which ends a piece of code \
         that has not ended:\n{}\n\nsay it without them.",
        bad.join("\n")
    );
}


/// The writer translates the source's own code; the code every object shares lives in
/// `runtime/native/*.hx`. So no string in the converter's Rust defines a named Haxe function:
/// behaviour a person would edit never hides in a Rust string (see docs/CONVERTER_DESIGN.md).
/// a test module's strings are the scripts it checks with, so those are passed over.
#[test]
fn no_shared_code_in_the_writers_strings() {
    let root = repo_root().join("crates/ssf2-converter/src");
    let mut bad = Vec::new();
    for dir in ["model", "compile", "emit"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            let p = entry.path();
            if p.extension().is_none_or(|x| x != "rs") { continue }
            let text = std::fs::read_to_string(&p).unwrap();
            let (mut before, mut testing) = ("", false);
            for (i, line) in text.lines().enumerate() {
                if before == "#[cfg(test)]" && line.starts_with("mod ") && line.ends_with('{') { testing = true; }
                before = line;
                if testing { testing = line != "}"; continue }
                let t = line.trim_start();
                if t.starts_with("//") { continue }
                if let Some(pos) = line.find("\"function ") {
                    let after = &line[pos + 10..];
                    if after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                        bad.push(format!("{}:{}: {}", p.display(), i + 1, t));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "named Haxe functions in the writer's strings:\n{}", bad.join("\n"));
}

/// UI text names the command, it doesn't explain it (CLAUDE.md "UI text is a name"). so in the
/// editor page every fixed tooltip is at most five words and every fixed menu label is Title
/// Case. text built at runtime (a name, a count) is not checked.
#[test]
fn editor_text_names_its_commands() {
    let ui_dir = repo_root().join("src/ui");
    let mut files: Vec<_> = std::fs::read_dir(&ui_dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    files.sort();
    let page: String = files.iter().map(|p| std::fs::read_to_string(p).unwrap() + "\n").collect();
    let small = ["a", "an", "and", "as", "at", "by", "for", "from", "in", "into", "of", "on", "or", "per", "the", "to", "with", "hscript"];
    let mut bad = Vec::new();
    let tip = regex::Regex::new(r#"\btitle=(?:"([^"]*)"|'([^']*)')"#).unwrap();
    let label = regex::Regex::new(r#"\blabel:\s*"([^"]+)""#).unwrap();
    assert!(tip.is_match(&page) && label.is_match(&page), "no tooltip or menu label was read");
    for c in tip.captures_iter(&page) {
        let v = c.get(1).or(c.get(2)).unwrap().as_str();
        if v.contains('+') || v.contains("${") { continue }
        if v.split_whitespace().count() > 5 { bad.push(format!("tooltip over five words: {v}")) }
    }
    let word = regex::Regex::new(r"[A-Za-z][\w']*").unwrap();
    for c in label.captures_iter(&page) {
        let v = &c[1];
        if word.find_iter(v).any(|w| w.as_str().starts_with(|ch: char| ch.is_ascii_lowercase()) && !small.contains(&w.as_str())) {
            bad.push(format!("menu label not in Title Case: {v}"));
        }
    }
    assert!(bad.is_empty(), "editor text that explains instead of naming:\n{}", bad.join("\n"));
}

/// Peptide's in-engine scripts are read into the running stage's own interpreter, so a name one of
/// them sets is the stage's name too: none is a name a converted script or a plugin has at its top.
#[test]
fn peptides_own_names_are_not_the_contents() {
    let read = |p: &Path| {
        let body = std::fs::read_to_string(p).unwrap();
        body.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n")
    };
    let set = regex::Regex::new(r"(?m)(?:^|[^\w.])([A-Za-z_]\w*)\s*=(?:[^=]|$)").unwrap();
    let held = regex::Regex::new(r"\bvar\s+(\w+)").unwrap();
    let top = regex::Regex::new(r"(?m)^(?:var|function)\s+(\w+)").unwrap();
    let names = |re: &regex::Regex, s: &str| re.captures_iter(s).map(|c| c[1].to_string()).collect::<std::collections::BTreeSet<_>>();
    let mut ours = std::collections::BTreeSet::new();
    for f in ["commands.hsx", "src/live_take.hsx"] {
        let s = read(&repo_root().join(f));
        ours.extend(names(&set, &s).difference(&names(&held, &s)).cloned());
    }
    assert!(ours.contains("followPlayer"), "the names were not read: {ours:?}");
    let mut bad = Vec::new();
    for dir in ["crates/ssf2-converter/runtime/native", "plugins/trail/fraymakers/scripts"] {
        let files: Vec<_> = std::fs::read_dir(repo_root().join(dir)).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "hx")).collect();
        assert!(!files.is_empty(), "no scripts in {dir}");
        for p in files {
            bad.extend(names(&top, &read(&p)).intersection(&ours).map(|n| format!("{}: {n}", p.display())));
        }
    }
    assert!(bad.is_empty(), "names Peptide's own scripts would overwrite in a running stage:\n{}", bad.join("\n"));
}

// ───────────────────────────────────────────────────────────────────────────
// a test runs, and passes, from a checkout alone: it reads no game, no corpus and no shell, and one
// that cannot check what it is for fails (TESTING.md "the tests")

/// one thing a test may not do: (what is wrong, how it is known in a line of a test's source). the first `OUTSIDE` of
/// them are open to a test a person runs by hand (`#[ignore = "manual: <why>"]`)
const NOT_IN_A_TEST: &[(&str, &str)] = &[
    ("reads SSF2's own packages", r"SSF2_SSFS_DIR|ssf2-ssfs|\bssfs_dir\b"),
    ("names an installed game's place", r"/Applications/|steamapps/common|\bgame_data\(\)|\bhome_dir\(\)"),
    ("runs the installed game's runtime", r"\bair::"),
    ("starts a program a machine may not have", r"\bCommand::new\("),
    ("prints that it was skipped", r#"print(?:ln)?!\([^"]*"[^"]*(?i:\bskip|\bnot installed|\bno corpus|\bnot found|\bnot there|\bnot present)"#),
    ("changes the whole process's environment", r"\benv::(?:set|remove)_var\("),
    ("is switched off for some systems as a whole file", r"^#!\[cfg\("),
];

const OUTSIDE: usize = 4;

/// what is wrong with a stretch of test source, as (line, what)
fn wrong_in_tests(text: &str) -> Vec<(usize, String)> {
    let rules: Vec<(&str, regex::Regex)> = NOT_IN_A_TEST.iter().map(|(what, re)| (*what, regex::Regex::new(re).unwrap())).collect();
    let shell = regex::Regex::new(r"\benv::vars?(?:_os)?\((.*)").unwrap();
    let ignored = regex::Regex::new(r"#\[(?:cfg_attr\(.*)?ignore\b").unwrap();
    let manual = regex::Regex::new(r#"ignore\s*=\s*"manual: \S+ \S+"#).unwrap();
    // (leaving with nothing, in a test or in a helper that hands nothing back: what it was to check goes unchecked)
    let leaves = regex::Regex::new(r"\breturn\s*(?:;|\}|,|$)").unwrap();
    let mut wrong = Vec::new();
    // the indent of the test or helper being read, once its `fn` line is passed
    let (mut attribute, mut inside): (bool, Option<usize>) = (false, None);
    let helper = regex::Regex::new(r"^(?:pub(?:\([a-z]+\))? )?fn \w+.*\) \{$").unwrap();
    let mut by_hand = false;
    for ((i, line), bare) in text.lines().enumerate().zip(code_and_comments(text).0) {
        let (code, indent) = (bare.trim(), bare.len() - bare.trim_start().len());
        if line.trim_start().starts_with("//") { continue }
        // (recording what a test then holds to is asked for by name, and fails that run)
        by_hand |= manual.is_match(line);
        if !by_hand && shell.captures_iter(line).any(|c| !c[1].starts_with("\"PEPTIDE_RECORD_")) { wrong.push((i + 1, "reads the shell's environment".into())); }
        for (what, re) in &rules[if by_hand { OUTSIDE } else { 0 }..] { if re.is_match(line) { wrong.push((i + 1, what.to_string())); } }
        if ignored.is_match(line) && !manual.is_match(line) { wrong.push((i + 1, "is ignored without `manual: <why>`".into())); }
        if code.starts_with("#[test]") { attribute = true; }
        // (a test written on one line ends on it)
        if attribute && code.contains("fn ") { (attribute, inside) = (false, (!code.ends_with('}')).then_some(indent)); }
        if inside.is_none() && helper.is_match(code) && !code.contains("->") { inside = Some(indent); }
        if inside.is_some() && leaves.is_match(&bare) { wrong.push((i + 1, "leaves early, and counts as passed".into())); }
        if inside == Some(indent) && code.starts_with('}') { (inside, by_hand) = (None, false); }
    }
    wrong
}

/// the test source of the whole repository: every file under a `tests` folder, and the `#[cfg(test)]` modules of
/// the rest, each as (file, the line it starts at, its text)
fn test_sources() -> Vec<(String, usize, String)> {
    let root = repo_root();
    let mut crates = vec![root.clone()];
    crates.extend(std::fs::read_dir(root.join("crates")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.join("Cargo.toml").is_file()));
    let mut out = Vec::new();
    for krate in crates {
        if krate.join("tests").is_dir() { visit_rs(&krate.join("tests"), &mut |p, body| out.push((p, 1, body))); }
        // (the parser keeps its files at the top of its crate)
        let source = Some(krate.join("src")).filter(|d| d.is_dir()).unwrap_or(krate);
        visit_rs(&source, &mut |p, body| {
            let lines: Vec<&str> = body.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if line.trim_start() != "#[cfg(test)]" { continue }
                let Some(next) = (i + 1..lines.len()).find(|j| !lines[*j].trim_start().starts_with("#[")) else { continue };
                let Some(name) = lines[next].trim_start().trim_start_matches("pub(crate) ").trim_start_matches("pub ").strip_prefix("mod ") else { continue };
                if let Some(name) = name.strip_suffix(';') {
                    // a module of its own file, beside this one or in the folder this file is the root of (with none,
                    // its crate's tests do not build)
                    let at = Path::new(&p);
                    let folder = match at.file_stem().unwrap().to_str().unwrap() { "mod" | "lib" | "main" => at.parent().unwrap().to_path_buf(), stem => at.with_file_name(stem) };
                    let file = [folder.join(format!("{name}.rs")), folder.join(name).join("mod.rs")].into_iter().find(|f| f.is_file());
                    if let Some(file) = file { out.push((file.display().to_string(), 1, std::fs::read_to_string(&file).unwrap())); }
                    continue;
                }
                let indent = &lines[next][..lines[next].len() - lines[next].trim_start().len()];
                let end = (next + 1..lines.len()).find(|j| lines[*j] == format!("{indent}}}")).unwrap_or(next);
                out.push((p.clone(), next + 1, lines[next..=end].join("\n")));
            }
        });
    }
    out
}

#[test]
fn tests_need_nothing_but_the_checkout_and_never_pass_unchecked() {
    // what may stay, and why: (file, a piece of the line, the reason)
    const MAY: &[(&str, &str, &str)] = &[
        ("src/platform.rs", "/bin/sh", "every unix has it, and the test is about ending processes"),
        ("src/gui/mod.rs", "/bin/sh", "the same: a game that stays after it said it quits"),
        ("tests/suite/command_line.rs", "CARGO_BIN_EXE_as3c", "the program the test is about, built along with it"),
    ];
    let (root, sources) = (repo_root().display().to_string(), test_sources());
    let tests: usize = sources.iter().map(|(.., t)| t.matches("#[test]").count()).sum();
    assert!(tests > 500, "only {tests} tests were read");
    let mut bad = Vec::new();
    let mut used = vec![false; MAY.len()];
    // (this file spells out what it looks for)
    for (file, first, text) in sources.iter().filter(|(f, ..)| !f.ends_with("suite/conventions.rs") && !f.ends_with("suite\\conventions.rs")) {
        let lines: Vec<&str> = text.lines().collect();
        for (n, what) in wrong_in_tests(text) {
            let may = MAY.iter().position(|(f, piece, _)| file.replace('\\', "/").ends_with(f) && lines[n - 1].contains(piece));
            if let Some(i) = may { used[i] = true; continue }
            bad.push(format!("  {}:{}  {what}:  {}", file.trim_start_matches(&root).trim_start_matches(['/', '\\']), first + n - 1, lines[n - 1].trim()));
        }
    }
    bad.sort();
    assert!(bad.is_empty(), "{} places where a test needs more than the checkout, or passes unchecked:\n{}\n\nmake the content (crates/test-content), or let the test fail", bad.len(), bad.join("\n"));
    assert!(used.iter().all(|u| *u), "an exception nothing needs any more: {used:?}");
}

/// the check above sees each thing it is for, and leaves what a test may do
#[test]
fn a_test_that_would_pass_unchecked_is_seen() {
    let test = |line: &str| format!("#[test]\nfn t() {{\n    {line}\n}}\n");
    for (line, what) in [
        (r#"let dir = std::env::var("SSF2_SSFS_DIR");"#, "reads SSF2's own"),
        (r#"let dir = root.join("../ssf2-ssfs");"#, "reads SSF2's own"),
        (r#"let app = Path::new("/Applications/SSF2.app");"#, "installed game's"),
        (r#"eprintln!("skipped: no game to run it in");"#, "was skipped"),
        (r#"println!("{name}: haxe is not installed");"#, "was skipped"),
        (r#"let only = std::env::var("PEPTIDE_ONLY");"#, "shell's environment"),
        ("let Some(ran) = as3c::air::run(&sources, &[]) else { panic!() };", "installed game's runtime"),
        (r#"let out = std::process::Command::new("node").output();"#, "starts a program"),
        ("let all = std::env::vars();", "shell's environment"),
        (r#"std::env::set_var("PEPTIDE_X", "1");"#, "whole process's"),
        ("let Some(x) = found else { return };", "leaves early"),
        ("if !there { return; }", "leaves early"),
    ] {
        let said = wrong_in_tests(&test(line));
        assert!(said.iter().any(|(n, w)| *n == 3 && w.contains(what)), "{line}: {said:?}");
    }
    for ignore in ["#[ignore]", r#"#[ignore = "needs the corpus"]"#, r#"#[ignore = "manual"]"#] {
        assert!(wrong_in_tests(&format!("{ignore}\n{}", test("a();")))[0].1.contains("ignored"), "{ignore}");
    }
    assert!(wrong_in_tests("#![cfg(target_os = \"macos\")]\n")[0].1.contains("whole file"));
    for fine in ["let f = |x| { return x };", r#"let r = std::env::var("PEPTIDE_RECORD_TRAIL");"#, r#"let t = std::env::temp_dir();"#, r#"let e = std::env::var_os("PEPTIDE_RECORD_INJECTIONS");"#, "// skip: return;",
        r#"let script = "if (a) { return; }";"#, "let script = r\"\nfunction f() {\n    return;\n}\";", "let script = \"a \\\n    return;\";"] {
        assert_eq!(wrong_in_tests(&test(fine)), [], "{fine}");
    }
    // a helper that gives up is as unchecked as the test calling it; one that answers with a value is not
    let help = |sign: &str| format!("fn native(name: &str){sign} {{\n    let Some(dir) = made(name) else {{ return }};\n}}\n\n{}", test("native(\"a\");"));
    assert_eq!(wrong_in_tests(&help("")), [(2, "leaves early, and counts as passed".to_string())]);
    assert_eq!(wrong_in_tests(&help(" -> Option<u8>")), []);
    // one run by hand may ask for what it needs, and says it when it is not there; the next test may not
    let by_hand = |line: &str| format!("#[ignore = \"manual: asks the network\"]\n{}{}", test(line), test(r#"let a = env::var("A");"#));
    assert_eq!(wrong_in_tests(&by_hand(r#"let dir = std::env::var("DIR").expect("DIR names a folder");"#)).iter().map(|w| w.0).collect::<Vec<_>>(), [8]);
    assert_eq!(wrong_in_tests(&by_hand("let Some(a) = b else { return };")).iter().map(|w| w.0).collect::<Vec<_>>(), [4, 8]);
    assert_eq!(wrong_in_tests("#[ignore = \"manual: opens a window to look at\"]\n#[test]\nfn t() {}\n\nfn helper() -> () {\n    return;\n}\n"), []);
}

/// a crate's integration tests are one program, `tests/suite/main.rs`: a file beside `suite` would be a program of
/// its own, and one `main.rs` does not name would never be built
#[test]
fn every_test_file_is_in_its_suite() {
    let root = repo_root();
    let mut wrong = Vec::new();
    let mut suites = vec![root.join("tests")];
    suites.extend(std::fs::read_dir(root.join("crates")).unwrap().map(|e| e.unwrap().path().join("tests")).filter(|p| p.is_dir()));
    assert!(suites.len() >= 3, "{suites:?}");
    for tests in suites {
        for entry in std::fs::read_dir(&tests).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().is_some_and(|x| x == "rs") || (p.is_dir() && p.join("main.rs").is_file() && !p.ends_with("suite")) { wrong.push(format!("{} is a program of its own", p.display())); }
        }
        // (`mod x;` at the start of a line: one in a comment, or switched off, is not in)
        let main = std::fs::read_to_string(tests.join("suite/main.rs")).unwrap();
        let lines: Vec<&str> = main.lines().collect();
        let listed = |name: &str| lines.iter().position(|l| *l == format!("mod {name};")).is_some_and(|i| i == 0 || !lines[i - 1].starts_with("#["));
        for entry in std::fs::read_dir(tests.join("suite")).unwrap() {
            let p = entry.unwrap().path();
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            let module = p.extension().is_some_and(|x| x == "rs") && name != "main" || p.join("mod.rs").is_file();
            if module && !listed(&name) { wrong.push(format!("{} is not in its suite's main.rs", p.display())); }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

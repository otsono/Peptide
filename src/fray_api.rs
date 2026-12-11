//! the published Fraymakers scripting api, for the code editor's completion and its checks. nothing
//! is carried here: it is fetched from the community reference each time the editor opens and kept
//! in Peptide's own folder (see "the community reference" below), save the few members the official
//! templates use that the reference does not list yet (`fray_api_missing.jsonc`).
//!
//! `parse` turns type definitions' declarations into a table:
//! `{ types: { Name: { ext: [names], m: [{ n, k: "f" | "v", st, s, t, a: [least, most], d }] } }, vars: { name: type } }`
//! (`k` a function or a value, `st` asked of the class itself, `s` as declared, `t` what it gives,
//! `a` how many arguments it takes, `d` what its comment says).

use serde_json::{json, Map, Value};
use std::path::Path;

/// where a bracket opened at `open` closes (strings and comments looked past), or the text's end.
fn close_of(s: &[u8], open: usize) -> usize {
    let (mut depth, mut i) = (0i32, open);
    while i < s.len() {
        match s[i] {
            b'/' if s.get(i + 1) == Some(&b'*') => { i += 2; while i + 1 < s.len() && !(s[i] == b'*' && s[i + 1] == b'/') { i += 1; } i += 1; }
            b'/' if s.get(i + 1) == Some(&b'/') => { while i < s.len() && s[i] != b'\n' { i += 1; } }
            q @ (b'"' | b'\'') => { i += 1; while i < s.len() && s[i] != q { if s[i] == b'\\' { i += 1; } i += 1; } }
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => { depth -= 1; if depth == 0 { return i; } }
            _ => {}
        }
        i += 1;
    }
    s.len()
}

/// `text` cut at each `sep` that is outside every bracket, comments left in place.
fn split_top(text: &str, sep: u8) -> Vec<&str> {
    let s = text.as_bytes();
    let (mut parts, mut last, mut i, mut depth) = (Vec::new(), 0, 0, 0i32);
    while i < s.len() {
        match s[i] {
            b'/' if s.get(i + 1) == Some(&b'*') => { i += 2; while i + 1 < s.len() && !(s[i] == b'*' && s[i + 1] == b'/') { i += 1; } i += 1; }
            b'/' if s.get(i + 1) == Some(&b'/') => { while i < s.len() && s[i] != b'\n' { i += 1; } }
            b'{' | b'(' | b'[' | b'<' => depth += 1,
            b'>' if i > 0 && s[i - 1] == b'=' => {}       // (an arrow, not a closing angle)
            b'}' | b')' | b']' | b'>' => depth -= 1,
            c if c == sep && depth == 0 => { parts.push(&text[last..i]); last = i + 1; }
            _ => {}
        }
        i += 1;
    }
    if last < text.len() { parts.push(&text[last..]); }
    parts
}

/// a comment block's words: its stars and slashes gone, lines joined.
fn doc_of(comment: &str) -> String {
    let lines: Vec<String> = comment.trim_start_matches("/**").trim_end_matches("*/").lines()
        .map(|l| l.trim().trim_start_matches('*').trim().to_string()).filter(|l| !l.is_empty()).collect();
    lines.join("\n")
}

/// one member as declared (its comment in front of it, if it has one) as a row of the table.
fn member(raw: &str) -> Option<Value> {
    let (mut doc, mut rest) = (String::new(), raw.trim());
    loop {
        if rest.starts_with("/*") { let end = rest.find("*/")? + 2; if rest.starts_with("/**") { doc = doc_of(&rest[..end]); } rest = rest[end..].trim(); }
        else if rest.starts_with("//") { rest = rest.split_once('\n').map(|x| x.1).unwrap_or("").trim(); }
        else { break; }
    }
    let mut is_static = false;
    loop {
        let word = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
        match word {
            "static" => is_static = true,
            "protected" | "private" => return None,
            "readonly" | "public" => {}
            _ => break,
        }
        rest = rest[word.len()..].trim_start();
    }
    let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$').collect();
    if name.is_empty() || name == "constructor" { return None; }
    let after = rest[name.len()..].trim_start();
    let sig = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    let after = after.strip_prefix('?').unwrap_or(after).trim_start();
    if after.starts_with('(') {
        let close = close_of(after.as_bytes(), 0);
        let args: Vec<&str> = split_top(&after[1..close.min(after.len())], b',').into_iter().map(str::trim).filter(|a| !a.is_empty()).collect();
        let rest_arg = args.iter().any(|a| a.starts_with("..."));
        let least = args.iter().filter(|a| !a.starts_with("...") && !a.split(':').next().unwrap_or("").trim_end().ends_with('?') && !a.replace("=>", "").contains('=')).count();
        let gives = after.get(close + 1..).unwrap_or("").trim().trim_start_matches(':').trim();
        let most = if rest_arg { Value::Null } else { json!(args.len()) };
        Some(json!({ "n": name, "k": "f", "st": is_static, "s": sig, "t": gives, "a": [least, most], "d": doc }))
    } else {
        Some(json!({ "n": name, "k": "v", "st": is_static, "s": sig, "t": after.trim_start_matches(':').trim(), "d": doc }))
    }
}

/// a plain type name out of `Name`, `Name<...>` or `Name[]`, if that is what the text is.
fn plain(text: &str) -> Option<String> {
    let name: String = text.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

/// the declarations of one definitions file, added to `types` and `vars`. two declarations of a
/// name are one type: its members are put together.
pub fn parse(dts: &str, types: &mut Map<String, Value>, vars: &mut Map<String, Value>) {
    let s = dts.as_bytes();
    let mut at = 0;
    while let Some(found) = dts[at..].find("declare ") {
        let start = at + found;
        at = start + 8;
        if start > 0 && !matches!(s[start - 1], b'\n' | b' ' | b'\t' | b'/') { continue; }
        let head_end = dts[at..].find(['{', '=', ';']).map(|i| at + i).unwrap_or(dts.len());
        let head: Vec<&str> = dts[at..head_end].split_whitespace().collect();
        let Some(&kind) = head.first() else { continue };
        if kind == "var" || kind == "const" || kind == "let" {
            let line = dts[at + kind.len()..].split(';').next().unwrap_or("");
            if let Some((name, ty)) = line.split_once(':') { vars.insert(name.trim().to_string(), json!(ty.trim())); }
            continue;
        }
        if !matches!(kind, "class" | "interface" | "type") { continue; }
        let Some(name) = head.get(1).and_then(|n| plain(n)) else { continue };
        let mut ext: Vec<String> = Vec::new();
        if let Some(i) = head.iter().position(|w| *w == "extends") {
            ext.extend(head[i + 1..].iter().filter(|w| **w != "implements").filter_map(|w| plain(w.trim_end_matches(','))));
        }
        // a type is `= { ... }`, or `= Other & { ... }`: the names before its body are what it adds to
        let mut open = head_end;
        if s.get(head_end) == Some(&b'=') {
            let stop = dts[head_end..].find(['{', ';']).map(|i| head_end + i).unwrap_or(dts.len());
            if s.get(stop) != Some(&b'{') { at = stop; continue; }
            ext.extend(dts[head_end + 1..stop].split('&').filter_map(plain));
            open = stop;
        }
        if s.get(open) != Some(&b'{') { continue; }
        let close = close_of(s, open);
        let members: Vec<Value> = split_top(&dts[open + 1..close.min(dts.len())], b';').into_iter().filter_map(member).collect();
        let entry = types.entry(name).or_insert_with(|| json!({ "ext": [], "m": [] }));
        for e in ext { if !entry["ext"].as_array().is_some_and(|a| a.iter().any(|x| x == &json!(e))) { entry["ext"].as_array_mut().unwrap().push(json!(e)); } }
        entry["m"].as_array_mut().unwrap().extend(members);
        at = close;
    }
}

// ── the community reference ────────────────────────────────────────────────────────────────────
// github.com/shifterbit/fraymakers-api-docs is built from three things: the official class pages,
// the official type definitions (both pinned as submodules), and its own notes on members the
// official text says nothing about. the same three are fetched here at the versions it pins, put
// together into the table, and kept in Peptide's own folder. every time the editor opens the
// repository is asked what it holds now; a change replaces the kept copy, and with no network
// the kept copy is used as it is.

const DOCS_REPO: &str = "shifterbit/fraymakers-api-docs";

fn cache_dir() -> std::path::PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir).join(".peptide").join("cache").join("fray-api")
}

/// a url's bytes, by the system's `curl` (https only), given up on after a short while.
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") { return Err(format!("{url} is not an https address")); }
    let out = crate::platform::no_console(std::process::Command::new("curl").args(["-fsSL", "--max-time", "20", "--proto", "=https", "-A", "peptide", url]))
        .output().map_err(|e| format!("curl did not run ({e})"))?;
    if !out.status.success() { return Err(format!("could not fetch {url}: {}", String::from_utf8_lossy(&out.stderr).trim())); }
    Ok(out.stdout)
}

/// the files of a gzipped tar archive whose path holds `under`, as (path, text).
pub fn archive_files(bytes: &[u8], under: &str) -> Result<Vec<(String, String)>, String> {
    Ok(archive_bytes(bytes, under)?.into_iter().map(|(p, b)| (p, String::from_utf8_lossy(&b).replace("\r\n", "\n"))).collect())
}

/// the files of a gzipped tar archive whose path holds `under`, as (path, bytes).
pub fn archive_bytes(bytes: &[u8], under: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    use std::io::Read;
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut tar).map_err(|e| format!("not a gzip archive ({e})"))?;
    let field = |b: &[u8]| String::from_utf8_lossy(b).trim_end_matches('\0').trim().to_string();
    let (mut out, mut at) = (Vec::new(), 0);
    while at + 512 <= tar.len() {
        let head = &tar[at..at + 512];
        if head.iter().all(|b| *b == 0) { break; }
        let size = usize::from_str_radix(&field(&head[124..136]), 8).unwrap_or(0);
        let (name, prefix) = (field(&head[..100]), field(&head[345..500]));
        let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let body = at + 512;
        if matches!(head[156], b'0' | 0) && path.contains(under) && body + size <= tar.len() {
            out.push((path, tar[body..body + size].to_vec()));
        }
        at = body + size.div_ceil(512) * 512;
    }
    Ok(out)
}

/// how many arguments a written list of them takes: [least, most] (most is null for any number).
fn arity(inner: &str) -> Value {
    let args: Vec<&str> = split_top(inner, b',').into_iter().map(str::trim).filter(|a| !a.is_empty()).collect();
    let least = args.iter().filter(|a| !a.starts_with("...") && !a.starts_with('?') && !a.split(':').next().unwrap_or("").trim_end().ends_with('?')
        && !a.replace("=>", "").contains('=')).count();
    if args.iter().any(|a| a.starts_with("...")) { json!([least, null]) } else { json!([least, args.len()]) }
}

/// the members one class page lists: its tables under "Static Functions", "Instance Variables" and
/// the like, each row a member.
pub fn page_members(page: &str) -> Vec<Value> {
    let (mut out, mut section) = (Vec::new(), String::new());
    for line in page.lines() {
        if let Some(title) = line.strip_prefix("## ") { section = title.trim().to_lowercase(); continue; }
        let (is_static, is_fn) = (section.starts_with("static"), section.ends_with("functions"));
        if !(is_fn || section.ends_with("variables")) || !line.starts_with('|') { continue; }
        let cells: Vec<String> = line.trim().trim_matches('|').split(" | ").map(|c| c.trim().replace("\\|", "|")).collect();
        let Some(first) = cells.first() else { continue };
        if first.starts_with("---") || first.ends_with(" Name") { continue; }
        let text = |c: Option<&String>| c.map(|d| d.replace("<br>", "\n").replace("**", "")).unwrap_or_default();
        if is_fn {
            let Some(open) = first.find('(') else { continue };
            let close = close_of(first.as_bytes(), open);
            let gives = first.get(close + 1..).unwrap_or("").trim().trim_start_matches(':').trim();
            out.push(json!({ "n": first[..open].trim(), "k": "f", "st": is_static, "s": first, "t": gives,
                "a": arity(first.get(open + 1..close.min(first.len())).unwrap_or("")), "d": text(cells.get(1)) }));
        } else {
            let ty = cells.get(1).cloned().unwrap_or_default();
            out.push(json!({ "n": first, "k": "v", "st": is_static, "s": format!("{first}: {ty}"), "t": ty, "d": text(cells.get(3)) }));
        }
    }
    out
}

/// is `name` a member of `ty` or of anything it builds on?
fn known(types: &Map<String, Value>, ty: &str, name: &str, depth: usize) -> Option<Value> {
    let t = types.get(ty)?;
    if let Some(m) = t["m"].as_array().and_then(|m| m.iter().find(|m| m["n"] == name)) { return Some(m.clone()); }
    if depth > 12 { return None; }
    t["ext"].as_array()?.iter().filter_map(|e| e.as_str()).find_map(|e| known(types, e, name, depth + 1))
}

/// a class page put into the table: a member the definitions lack is added, and what the page says
/// about one they have is kept where they say nothing.
pub fn add_page(types: &mut Map<String, Value>, class: &str, page: &str) {
    for m in page_members(page) {
        let name = m["n"].as_str().unwrap_or("").to_string();
        let own = types.get(class).and_then(|t| t["m"].as_array()).and_then(|l| l.iter().position(|x| x["n"] == name.as_str()));
        match own {
            Some(i) => { let slot = &mut types[class]["m"][i]; if slot["d"].as_str().unwrap_or("").is_empty() { slot["d"] = m["d"].clone(); } }
            None if known(types, class, &name, 0).is_some() => {}
            None => types.entry(class.to_string()).or_insert_with(|| json!({ "ext": [], "m": [] }))["m"].as_array_mut().unwrap().push(m),
        }
    }
}

/// the repository's own notes on a class (`{ staticFunctions: { name: text }, instanceVariables: .. }`),
/// added to what the table says of each member named.
pub fn add_notes(types: &mut Map<String, Value>, class: &str, notes: &Value) {
    for (group, is_static, is_fn) in [("staticFunctions", true, true), ("staticVariables", true, false), ("instanceFunctions", false, true), ("instanceVariables", false, false)] {
        for (name, text) in notes[group].as_object().into_iter().flatten() {
            let Some(text) = text.as_str() else { continue };
            let own = types.get(class).and_then(|t| t["m"].as_array()).and_then(|l| l.iter().position(|x| x["n"] == name.as_str()));
            let mut member = match own {
                Some(i) => types[class]["m"][i].clone(),
                None => known(types, class, name, 0).unwrap_or_else(|| if is_fn { json!({ "n": name, "k": "f", "st": is_static, "s": format!("{name}(...)"), "t": "", "a": [0, null], "d": "" }) }
                    else { json!({ "n": name, "k": "v", "st": is_static, "s": name, "t": "", "d": "" }) }),
            };
            let had = member["d"].as_str().unwrap_or("").to_string();
            member["d"] = json!(if had.is_empty() { text.to_string() } else { format!("{had}\n\n{text}") });
            let list = types.entry(class.to_string()).or_insert_with(|| json!({ "ext": [], "m": [] }))["m"].as_array_mut().unwrap();
            match own { Some(i) => list[i] = member, None => list.push(member) }
        }
    }
}

/// the table from the three sources, as archives' files: definitions, class pages, notes.
pub fn merged(defs: &[(String, String)], pages: &[(String, String)], notes: &[(String, String)]) -> (Map<String, Value>, Map<String, Value>) {
    let (mut types, mut vars) = (Map::new(), Map::new());
    for (_, text) in defs { parse(text, &mut types, &mut vars); }
    let stem = |p: &str| Path::new(p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for (path, text) in pages { add_page(&mut types, &stem(path), text); }
    // (a note is about a class the other two know: a file named for none of them is not one)
    for (path, text) in notes { if let (true, Ok(v)) = (types.contains_key(&stem(path)), serde_json::from_str::<Value>(text)) { add_notes(&mut types, &stem(path), &v); } }
    (types, vars)
}

/// ask the repository what it holds; if that differs from the kept copy, fetch and keep the new one.
fn refresh() -> Result<String, String> {
    let dir = cache_dir();
    let tree: Value = serde_json::from_slice(&fetch(&format!("https://api.github.com/repos/{DOCS_REPO}/git/trees/HEAD?recursive=1"))?).map_err(|e| e.to_string())?;
    let key = tree["sha"].as_str().ok_or("the repository's listing has no id")?.to_string();
    let kept = dir.join("table.json");
    if std::fs::read_to_string(dir.join("key")).ok().as_deref() == Some(key.as_str()) { if let Ok(t) = std::fs::read_to_string(&kept) { return Ok(t); } }
    // the two sources it pins, by the address its own list of them gives and the version its tree holds
    let modules = String::from_utf8_lossy(&fetch(&format!("https://raw.githubusercontent.com/{DOCS_REPO}/{key}/.gitmodules"))?).to_string();
    let pinned = |path: &str| -> Result<(String, String), String> {
        let sha = tree["tree"].as_array().into_iter().flatten().find(|e| e["path"] == path && e["type"] == "commit").and_then(|e| e["sha"].as_str())
            .ok_or(format!("the repository pins no `{path}`"))?;
        let after = modules.split(&format!("path = {path}")).nth(1).ok_or(format!("no address is given for `{path}`"))?;
        let url = after.lines().find_map(|l| l.trim().strip_prefix("url = ")).ok_or(format!("no address is given for `{path}`"))?;
        let repo = url.trim().trim_end_matches(".git").strip_prefix("https://github.com/").ok_or(format!("`{path}` is not kept on github"))?;
        Ok((repo.to_string(), sha.to_string()))
    };
    let archive = |repo: &str, at: &str| fetch(&format!("https://codeload.github.com/{repo}/tar.gz/{at}"));
    let (defs_repo, defs_at) = pinned("api-types-plugin")?;
    let (pages_repo, pages_at) = pinned("fraymakers-api-docs")?;
    let defs = archive_files(&archive(&defs_repo, &defs_at)?, "/typedefs/")?;
    let pages: Vec<_> = archive_files(&archive(&pages_repo, &pages_at)?, "/docs/classes/")?.into_iter().filter(|(p, _)| p.ends_with(".md")).collect();
    let notes: Vec<_> = archive_files(&archive(DOCS_REPO, &key)?, "/docs/overrides/")?.into_iter().filter(|(p, _)| p.ends_with(".json")).collect();
    if defs.is_empty() || pages.is_empty() { return Err("the repository's sources came back empty".into()); }
    let (types, vars) = merged(&defs.into_iter().filter(|(p, _)| p.ends_with(".d.ts")).collect::<Vec<_>>(), &pages, &notes);
    let table = json!({ "from": format!("github.com/{DOCS_REPO} @ {}", &key[..7.min(key.len())]), "types": types, "vars": vars }).to_string();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(&kept, &table).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("key"), &key).map_err(|e| e.to_string())?;
    Ok(table)
}

/// the table as json text: the community reference as it is now, else the copy kept from last time,
/// else why there is none.
pub fn table_json() -> Result<String, String> {
    let why = match refresh() { Ok(table) => return Ok(with_missing(&table, false)), Err(e) => e };
    if let Ok(text) = std::fs::read_to_string(cache_dir().join("table.json")) {
        if serde_json::from_str::<Value>(&text).is_ok() { return Ok(with_missing(&text, true)); }
    }
    Err(format!("no api to complete from: {why}"))
}

/// a table with the members of `fray_api_missing.jsonc` its reference does not have yet (on a class
/// it has), and, for a kept copy, saying so.
fn with_missing(table: &str, kept: bool) -> String {
    let Ok(mut v) = serde_json::from_str::<Value>(table) else { return table.to_string() };
    if kept { v["from"] = json!(format!("{} (kept copy: the repository could not be reached)", v["from"].as_str().unwrap_or(""))); }
    let missing: Value = serde_json::from_str(&ssf2_converter::mappings::strip_jsonc(include_str!("fray_api_missing.jsonc"))).unwrap_or_default();
    if let Some(types) = v["types"].as_object_mut() {
        for (class, groups) in missing.as_object().into_iter().flatten() {
            if !types.contains_key(class) { continue }
            let mut notes = json!({});
            for (group, members) in groups.as_object().into_iter().flatten() {
                for (name, text) in members.as_object().into_iter().flatten() {
                    if known(types, class, name, 0).is_none() { notes[group][name] = text.clone(); }
                }
            }
            add_notes(types, class, &notes);
        }
    }
    v.to_string()
}

/// `peptide fray-api [out.json]`: the table, to a file or the terminal.
pub fn cli(args: &[String]) -> Result<(), String> {
    let text = table_json()?;
    match args.first() {
        Some(out) => std::fs::write(out, &text).map_err(|e| e.to_string()),
        None => { println!("{text}"); Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn members_the_reference_lacks_are_added_once() {
        let table = json!({ "from": "x", "vars": {}, "types": {
            "Common": { "ext": [], "m": [{ "n": "playFrameIfTrue", "k": "f", "st": false, "s": "playFrameIfTrue(frame:number):void", "t": "void", "a": [1, 1], "d": "its own" }] },
            "SpecialAngle": { "ext": [], "m": [] } } }).to_string();
        let v: Value = serde_json::from_str(&with_missing(&table, true)).unwrap();
        let member = |c: &str, n: &str| v["types"][c]["m"].as_array().unwrap().iter().find(|m| m["n"] == n).cloned();
        assert_eq!(member("Common", "startJabComboCheck").map(|m| (m["k"].clone(), m["st"].clone())), Some((json!("f"), json!(false))));
        assert_eq!(member("SpecialAngle", "AUTOLINK_STRONG").map(|m| (m["k"].clone(), m["st"].clone())), Some((json!("v"), json!(true))));
        assert_eq!(member("Common", "playFrameIfTrue").unwrap()["d"], "its own", "a member the reference has is left as it says");
        assert!(v["from"].as_str().unwrap().contains("kept copy"));
    }

    const SAMPLE: &str = "declare type Int = number;\n\
        /** a thing */\ndeclare class Thing extends Base {\n\tprotected constructor();\n\t/**\n\t * Moves it.\n\t * @param x how far\n\t */\n\
        \tmove(x: number, y?: number): void;\n\tstatic readonly KIND: number;\n\tstatic make(...parts: Thing[]): Thing;\n\
        \tonDone(callback: (a: number, b: number) => void, options?: {persistent?: boolean}): number;\n}\n\
        declare type State = TState & {\n\tSTAND: number;\n}\ndeclare interface Thing {\n\textra(): Thing[];\n}\ndeclare var State:State;\n";

    #[test]
    fn pages_and_notes_add_to_the_definitions() {
        let (mut types, mut vars) = (Map::new(), Map::new());
        parse("declare class TPoint {\n\tclone(): TPoint;\n}\ndeclare class Point extends TPoint {\n\tdispose(): void;\n\tstatic create(x: number, y?: number): Point;\n}\n", &mut types, &mut vars);
        let page = "---\ntitle: Point\n---\n\n## Static Functions\n\n| Function Name | Description |\n| --- | --- |\n| create(x?:Float, y?:Float):Point |  |\n\n\
            ## Instance Variables\n\n| Field Name | Type | Initial Value | Description |\n| --- | --- | --- | --- |\n| x | Float | `n/a` |  |\n\n\
            ## Instance Functions\n\n| Function Name | Description |\n| --- | --- |\n| clone():TPoint | A copy<br>Parameters:<br>- **a** - b |\n| scale(x:Float, list:Array<Float>):Void |  |\n";
        add_page(&mut types, "Point", page);
        let names: Vec<&str> = types["Point"]["m"].as_array().unwrap().iter().map(|m| m["n"].as_str().unwrap()).collect();
        assert_eq!(names, ["dispose", "create", "x", "scale"]);      // (clone is TPoint's already; x and scale are news)
        assert_eq!(types["Point"]["m"][2], json!({ "n": "x", "k": "v", "st": false, "s": "x: Float", "t": "Float", "d": "" }));
        assert_eq!(types["Point"]["m"][3]["a"], json!([2, 2]));
        add_notes(&mut types, "Point", &json!({ "instanceVariables": { "x": "The x-position" }, "instanceFunctions": { "clone": "Mind the copy.", "dispose": "Dispose them!" } }));
        let by = |n: &str| types["Point"]["m"].as_array().unwrap().iter().find(|m| m["n"] == n).unwrap().clone();
        assert_eq!(by("x")["d"], "The x-position");
        assert_eq!(by("dispose")["d"], "Dispose them!");
        assert_eq!(by("clone")["d"], "Mind the copy.");               // (an inherited member's note is kept on the class it was written for)
    }

    #[test]
    fn an_archive_gives_up_the_files_asked_for() {
        use std::io::Write;
        let mut tar = Vec::new();
        for (name, body) in [("repo-abc/docs/classes/Point.md", "## A\n"), ("repo-abc/README.md", "hello")] {
            let mut head = [0u8; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            head[156] = b'0';
            tar.extend_from_slice(&head); tar.extend_from_slice(body.as_bytes()); tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend_from_slice(&[0u8; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        let files = archive_files(&gz.finish().unwrap(), "/docs/classes/").unwrap();
        assert_eq!(files, vec![("repo-abc/docs/classes/Point.md".to_string(), "## A\n".to_string())]);
    }

    #[test]
    fn declarations_become_a_table() {
        let (mut types, mut vars) = (Map::new(), Map::new());
        parse(SAMPLE, &mut types, &mut vars);
        assert_eq!(vars["State"], "State");
        assert_eq!(types["State"]["ext"], json!(["TState"]));
        assert_eq!(types["State"]["m"][0]["n"], "STAND");
        let thing = &types["Thing"];
        assert_eq!(thing["ext"], json!(["Base"]));
        let by = |n: &str| thing["m"].as_array().unwrap().iter().find(|m| m["n"] == n).unwrap().clone();
        assert!(thing["m"].as_array().unwrap().iter().all(|m| m["n"] != "constructor"));
        assert_eq!(by("move")["a"], json!([1, 2]));
        assert_eq!(by("move")["t"], "void");
        assert_eq!(by("move")["d"], "Moves it.\n@param x how far");
        assert_eq!(by("KIND")["k"], "v");
        assert_eq!(by("KIND")["st"], true);
        assert_eq!(by("make")["a"], json!([0, null]));
        assert_eq!(by("make")["t"], "Thing");
        assert_eq!(by("onDone")["a"], json!([1, 2]));
        assert_eq!(by("onDone")["t"], "number");
        assert_eq!(by("extra")["t"], "Thing[]");      // (the second declaration of the name joined the first)
    }
}

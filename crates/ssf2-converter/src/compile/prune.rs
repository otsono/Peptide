//! a written script carries only the runtime it reaches: a function (or a plain value) of the
//! runtime's that nothing it keeps names is taken out once the whole project is written. what is
//! kept starts from everything in the script that is not the runtime's own (its translated code,
//! the hooks the engine calls) and the code on every frame of the project's entities, and grows by
//! whatever a kept function names.

use std::collections::BTreeSet;
use std::path::Path;

use super::runtime::Runtime;

/// the functions the engine (or the harness, inside a running match) calls by name: never taken out
const ROOTS: &[&str] = &["initialize", "update", "onTeardown", "onKill", "__selfCheck", "__verifyDump"];

/// one top-level piece of a script: a function or a `var` line with the comment lines right above
/// it, or anything else between them
struct Unit {
    name: Option<String>,
    text: String,
}

/// every runtime script under `library/scripts`, with what it does not reach taken out
pub fn prune_unreached(library: &Path, rt: &Runtime) {
    let (functions, values) = runtime_names(rt);
    let frame_code = frame_code(&library.join("entities"));
    let mut scripts = Vec::new();
    collect(&library.join("scripts"), &mut scripts);
    for path in scripts {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let pruned = prune(&text, &functions, &values, &frame_code);
        if pruned != text { let _ = std::fs::write(&path, pruned); }
    }
}

/// the runtime's top-level functions, and its plain values (a `var` whose value makes nothing happen)
fn runtime_names(rt: &Runtime) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut functions = BTreeSet::new();
    let mut values = BTreeSet::new();
    for text in rt.native_files.values() {
        for line in text.lines() {
            if let Some(n) = line.strip_prefix("function ").map(ident) { functions.insert(n); }
            if let Some(n) = plain_var(line) { values.insert(n); }
        }
    }
    functions.retain(|n| !n.is_empty() && !ROOTS.contains(&n.as_str()));
    (functions, values)
}

/// the name a top-level `var` line declares, when its value is one that does nothing as it is made
fn plain_var(line: &str) -> Option<String> {
    let rest = line.strip_prefix("var ")?;
    let name = ident(rest);
    let value = rest[name.len()..].trim_start().strip_prefix('=')?.trim().strip_suffix(';')?.trim();
    let made = value.starts_with("self.make") && value.matches('(').count() == 1 && value.ends_with(')');
    let literal = matches!(value, "null" | "true" | "false" | "[]" | "{}") || value.parse::<f64>().is_ok()
        || (value.starts_with('"') && value.ends_with('"') && !value[1..value.len() - 1].contains('"'));
    (!name.is_empty() && (made || literal)).then_some(name)
}

fn ident(s: &str) -> String {
    s.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect()
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() { collect(&p, out) } else if p.extension().is_some_and(|x| x == "hx") { out.push(p) }
    }
}

/// the code on every frame of every entity (each `code` it carries, wherever it sits)
fn frame_code(entities: &Path) -> String {
    fn walk(v: &serde_json::Value, out: &mut String) {
        match v {
            serde_json::Value::Object(m) => for (k, v) in m {
                if k == "code" { if let Some(s) = v.as_str() { out.push_str(s); out.push('\n'); } }
                walk(v, out);
            },
            serde_json::Value::Array(a) => for v in a { walk(v, out) },
            _ => {}
        }
    }
    let mut out = String::new();
    let Ok(rd) = std::fs::read_dir(entities) else { return out };
    for e in rd.flatten() {
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) { walk(&v, &mut out) }
    }
    out
}

fn prune(text: &str, functions: &BTreeSet<String>, values: &BTreeSet<String>, frame_code: &str) -> String {
    let units = units(text);
    let prunable = |u: &Unit| u.name.as_ref().is_some_and(|n| functions.contains(n) || values.contains(n));
    let mut named: BTreeSet<String> = names_in(frame_code);
    for u in units.iter().filter(|u| !prunable(u)) { named.extend(names_in(&u.text)); }
    let mut kept = vec![false; units.len()];
    loop {
        let mut grew = false;
        for (i, u) in units.iter().enumerate() {
            if kept[i] || !prunable(u) || !named.contains(u.name.as_deref().unwrap_or("")) { continue }
            kept[i] = true;
            grew = true;
            named.extend(names_in(&u.text));
        }
        if !grew { break }
    }
    let mut out = String::new();
    for (i, u) in units.iter().enumerate() {
        if prunable(u) && !kept[i] { continue }
        out.push_str(&u.text);
    }
    // (a run of blank lines left where pieces were taken out is one)
    let mut tidy = String::new();
    let mut blanks = 0;
    for line in out.split_inclusive('\n') {
        blanks = if line.trim().is_empty() { blanks + 1 } else { 0 };
        if blanks < 2 { tidy.push_str(line) }
    }
    tidy
}

/// the names a piece of code mentions: every identifier outside its comments that is not a field
/// read off something (`.name`); a name inside a string counts, so a function named in one stays
fn names_in(code: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') { while i < b.len() && b[i] != b'\n' { i += 1 } continue }
        if c == b'/' && b.get(i + 1) == Some(&b'*') { i += 2; while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1 } i += 2; continue }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1 }
            let after_dot = start > 0 && b[start - 1] == b'.';
            if !after_dot { out.insert(code[start..i].to_string()); }
            continue
        }
        i += 1;
    }
    out
}

/// the script cut at its top level: each function or `var` line (with the comment lines right above
/// it), and what lies between
fn units(text: &str) -> Vec<Unit> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out: Vec<Unit> = Vec::new();
    let mut other = String::new();
    let mut i = 0;
    let mut depth: i32 = 0;
    while i < lines.len() {
        let line = lines[i];
        let starts = depth == 0 && (line.starts_with("function ") || line.starts_with("var "));
        if !starts {
            depth += brace_change(line);
            other.push_str(line);
            i += 1;
            continue
        }
        // (the comment lines right above it go with it)
        let mut lead = String::new();
        let kept_other: Vec<&str> = other.split_inclusive('\n').collect();
        let mut cut = kept_other.len();
        while cut > 0 && kept_other[cut - 1].starts_with("//") { cut -= 1 }
        for l in &kept_other[cut..] { lead.push_str(l) }
        let before: String = kept_other[..cut].concat();
        if !before.is_empty() { out.push(Unit { name: None, text: before }) }
        other.clear();
        let name = ident(line.strip_prefix("function ").or_else(|| line.strip_prefix("var ")).unwrap_or(""));
        let mut body = lead;
        let mut d = 0;
        loop {
            let l = lines[i];
            d += brace_change(l);
            body.push_str(l);
            i += 1;
            if d <= 0 || i >= lines.len() { break }
        }
        out.push(Unit { name: Some(name), text: body });
    }
    if !other.is_empty() { out.push(Unit { name: None, text: other }) }
    out
}

/// how far a line opens (or closes) braces, its strings, regular expressions and comments aside
fn brace_change(line: &str) -> i32 {
    let b = line.as_bytes();
    let mut d = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => break,
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1 }
                i += 2;
                continue
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q { if b[i] == b'\\' { i += 1 } i += 1 }
            }
            b'~' if b.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < b.len() && b[i] != b'/' { if b[i] == b'\\' { i += 1 } i += 1 }
            }
            b'{' => d += 1,
            b'}' => d -= 1,
            _ => {}
        }
        i += 1;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_is_reached_and_drops_the_rest() {
        let functions: BTreeSet<String> = ["used", "unused", "chained", "named"].iter().map(|s| s.to_string()).collect();
        let values: BTreeSet<String> = ["kept", "dropped"].iter().map(|s| s.to_string()).collect();
        let text = "var kept = self.makeInt(0);\n// a value nothing reads\nvar dropped = self.makeInt(0);\n\n// the one its code calls\nfunction used() {\n\tif (true) { chained(\"}\"); }\n}\n// nothing calls it\nfunction unused() {\n\treturn 1;\n}\nfunction chained(s) { kept.set(1); }\nfunction named() {}\nfunction own() {\n\tused();\n\tx.unused();\n}\n";
        let out = prune(text, &functions, &values, "named();");
        let kept = |n: &str| units(&out).iter().any(|u| u.name.as_deref() == Some(n));
        assert!(kept("used") && kept("chained") && kept("kept"), "{out}");
        assert!(kept("named"), "a function its frames call stays");
        assert!(!kept("unused") && !out.contains("nothing calls it"), "{out}");
        assert!(!kept("dropped") && !out.contains("a value nothing reads"), "{out}");
        assert!(kept("own"));
    }

    #[test]
    fn a_value_that_does_something_is_not_plain() {
        assert_eq!(plain_var("var a = self.makeObject(null);").as_deref(), Some("a"));
        assert_eq!(plain_var("var b = [];").as_deref(), Some("b"));
        assert_eq!(plain_var("var c = self.makeObject(foo());"), None);
        assert_eq!(plain_var("var d = { x: f() };"), None);
    }
}

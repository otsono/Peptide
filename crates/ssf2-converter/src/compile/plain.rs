//! What the last pass (`tidy`) does so a script reads as one written for this engine: a value that
//! never outlives the code that sets it is a local, a timer that only counts is a counter, a function
//! written twice is written once, a numbered name is one that says whose it is.

use std::collections::{BTreeMap, BTreeSet};

use super::attack_calls::split_args;
use super::tidy::{closes, mask, quiet};

/// whether what is at `i` is a field of what is before it (a count's `0...x` is not)
pub(super) fn field(b: &[u8], i: usize) -> bool { i > 0 && b[i - 1] == b'.' && !(i > 2 && b[i - 2] == b'.' && b[i - 3] == b'.') }

fn word(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' }

/// where a name is used in masked code: not a field of something, nor a record's key
pub(super) fn uses(m: &str, name: &str) -> Vec<usize> {
    let b = m.as_bytes();
    m.match_indices(name).map(|(i, _)| i).filter(|&i| {
        if i > 0 && word(b[i - 1]) || field(b, i) || b.get(i + name.len()).is_some_and(|c| word(*c)) { return false }
        !(m[i + name.len()..].trim_start().starts_with(':') && m[..i].trim_end().ends_with(['{', ',']))
    }).collect()
}

fn renamed(code: &str, names: &BTreeMap<String, String>) -> String {
    if names.is_empty() { return code.to_string() }
    let m = mask(code);
    let b = m.as_bytes();
    let mut out = String::new();
    let mut at = 0;
    for w in crate::re!(r"[A-Za-z_]\w*").find_iter(&m) {
        let Some(to) = names.get(w.as_str()) else { continue };
        if field(b, w.start()) { continue }
        if m[w.end()..].trim_start().starts_with(':') && m[..w.start()].trim_end().ends_with(['{', ',']) { continue }
        out.push_str(&code[at..w.start()]);
        out.push_str(to);
        at = w.end();
    }
    out.push_str(&code[at..]);
    out
}

fn words(code: &str) -> BTreeSet<String> { crate::re!(r"[A-Za-z_]\w*").find_iter(&mask(code)).map(|w| w.as_str().to_string()).collect() }

/// the names a piece of code uses of its own: no field's, no record's key
pub(super) fn idents(code: &str) -> BTreeSet<String> {
    let m = mask(code);
    crate::re!(r"[A-Za-z_]\w*").find_iter(&m).filter(|w| !field(m.as_bytes(), w.start()) && !(m[w.end()..].trim_start().starts_with(':') && m[..w.start()].trim_end().ends_with(['{', ',']))).map(|w| w.as_str().to_string()).collect()
}

/// a script's functions: the name, where its text starts and ends (a function's own lines)
pub(crate) fn functions(script: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut open: Option<(String, usize)> = None;
    for l in script.split_inclusive('\n') {
        if open.is_none() {
            if let Some(r) = l.strip_prefix("function ") {
                let n: String = r.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if l.trim_end().ends_with('}') { out.push((n, at, at + l.len())); } else { open = Some((n, at)); }
            }
        } else if l.starts_with('}') {
            if let Some((n, s)) = open.take() { out.push((n, s, at + l.len())); }
        }
        at += l.len();
    }
    out
}

fn containers(script: &str) -> Vec<(String, String, String)> {
    crate::re!(r"(?m)^var (\w+) = self\.make(\w+)\((.*)\);$").captures_iter(script).map(|c| (c[1].to_string(), c[2].to_string(), c[3].to_string())).collect()
}

/// what a script's functions do, with all they call
pub struct Calls<'a>(BTreeMap<String, (&'a str, BTreeSet<String>)>);
impl<'a> Calls<'a> {
    pub fn of(script: &'a str) -> Calls<'a> { Calls(functions(script).into_iter().map(|(n, a, b)| (n, (&script[a..b], idents(&script[a..b])))).collect()) }
    /// whether any function a piece of code calls does a thing
    fn any(&self, code: &str, does: &dyn Fn(&str) -> bool) -> bool {
        let mut seen: BTreeSet<&String> = BTreeSet::new();
        let first = idents(code);
        let mut todo: Vec<&String> = first.iter().collect();
        while let Some(n) = todo.pop() {
            let Some((text, names)) = self.0.get(n).filter(|_| seen.insert(n)) else { continue };
            if does(text) { return true }
            todo.extend(names);
        }
        false
    }
}

/// whether a line opens what a test decides: an `if` or an `else`, not a loop or a function
fn tested(line: &str) -> bool {
    let l = line.trim_start_matches('\t');
    let l = l.strip_prefix("} else ").unwrap_or(l);
    l == "{" || l.starts_with("if (") && l.ends_with(" {") && closes(mask(l).as_bytes(), 3).is_some_and(|k| k + 3 == l.len())
}

/// whether what stands before a value or after it binds to a part of it first
fn bound(before: &str, after: &str) -> bool {
    let after = after.trim_start_matches(' ');
    before.trim_end_matches(' ').ends_with(['*', '/', '%', '=', '<', '>']) && !before.ends_with(" = ") || ["==", "!=", "<", ">", "*", "/", "%", "+", "-"].iter().any(|o| after.starts_with(o))
}

/// each statement of one kind written the shorter way
pub fn text(code: &str, calls: &Calls) -> String {
    let mut c = crate::re!(r"(^|[(,=] ?|[+-] )\(Random\.getFloat\(0, 1\) \* 2147483647\) % (\d+(?:\.\d+)?)\b").replace_all(code, "${1}Random.getFloat(0, $2)").into_owned();
    c = crate::re!(r"self\.flipX\(self\.flipX\((-?[\d.]+)\)\)").replace_all(&c, "$1").into_owned();
    c = crate::re!(r"(^|[(!]|&& |\|\| |\? |= |return )([\w.]+(?:\((?:[^()]|\([^()]*\))*\))?(?:\.\w+\(\))*) / 0\.65 (==|!=|<|>|<=|>=) 0\b([^.])").replace_all(&c, "$1$2 $3 0$4").into_owned();
    // (the source's name for the animation a fighter plays is in the animation's metadata)
    c = super::attack_calls::calls(&c, "ownerLabel", &mut |a| (a.len() == 1).then(|| format!("{}.getAnimationStatsMetadata().label", a[0])));
    c = c.replace("if (true == true) ", "if (1 == 1) ");
    c = crate::re!(r"(?m)if \((1 == 1|false == true)\) ([^;{}\n]*;) else ([^;{}\n]*;)( \}|$)").replace_all(&c, |x: &regex::Captures| if x[2].starts_with("if (") { x[0].to_string() } else { format!("{}{}", &x[if &x[1] == "1 == 1" { 2 } else { 3 }], &x[4]) }).into_owned();
    c = live(&alike(&c));
    c = guarded(&c);
    c = truthy(&c);
    c = crate::re!(r"(?m)^(\t*)if \(((?:[^\n]*) && )?([\w.]+\([^\n]*\))\) \{\n\t*\}$").replace_all(&c, |x: &regex::Captures| {
        // (a test whose last part is the doing of it)
        let call = &x[3];
        let cond = x.get(2).map(|m| m.as_str().trim_end_matches(" && ")).unwrap_or("");
        let m = mask(call);
        let whole = m.find('(').and_then(|k| closes(m.as_bytes(), k)).is_some_and(|k| k + 1 == m.len());
        let level = |s: &str| { let m = mask(s); let mut d = 0i32; let mut or = false; for c in m.bytes() { match c { b'(' => d += 1, b')' => d -= 1, b'|' | b'?' if d == 0 => or = true, _ => {} } if d < 0 { return false } } d == 0 && !or };
        if !whole || quiet(call) || !level(cond) { return x[0].to_string() }
        if cond.is_empty() { format!("{}{call};", &x[1]) } else { format!("{}if ({cond}) {call};", &x[1]) }
    }).into_owned();
    c = crate::re!(r"(?m)^(\t*)(\w+)\.set\(null\);\n\t*(\w+)\.set\((.*)\);$").replace_all(&c, |x: &regex::Captures| {
        if x[2] != x[3] || !uses(&mask(&x[4]), &x[2]).is_empty() || calls.any(&x[4], &|t| !uses(&mask(t), &x[2]).is_empty()) { return x[0].to_string() }
        format!("{}{}.set({});", &x[1], &x[2], &x[4])
    }).into_owned();
    c = crate::re!(r"(?m)^(\t*if \(.*?) && (\w+)Listening\.get\(\)(.*\) \{\n\t*(?:self\.removeEventListener\(|formUnlisten\([\w.()]+, )[\w.]+, )(\w+)\);((?:\n\t*\w+Listening\.set\(false\);)?\n\t*\})$").replace_all(&c, |x: &regex::Captures| {
        // (taking off a listener that is not on does nothing)
        if x[2] != x[4] || x[1].contains("!(") { x[0].to_string() } else { format!("{}{}{});{}", &x[1], &x[3], &x[4], &x[5]) }
    }).into_owned();
    c = c.replace(" ? true : false)", ")").replace(" ? true : false;", ";").replace("(-1 * -", "(").replace("(-1 * ", "(-");
    c = crate::re!(r"self\.setDamage\(self\.getDamage\(\) \+ ([\w.]+)\);").replace_all(&c, "self.addDamage($1);").into_owned();
    c = crate::re!(r"\(\((\w+\.get\(\)|\w+)\) ").replace_all(&c, "($1 ").into_owned();
    // (a function that ends here anyway)
    c = crate::re!(r"(?m)^\t\treturn;\n((?:\t\} else \{\n(?:\t\t[^\n]*\n)*)?\t\}\n\}$)").replace_all(&c, |x: &regex::Captures| {
        // (not out of a loop, nor over what comes after)
        let at = x.get(0).map(|m| m.start()).unwrap_or(0);
        // (one that does nothing else is told apart by it)
        if x[1].starts_with("\t} else {") && !c[..at].lines().next_back().is_some_and(|l| l.starts_with("\t\t")) { return x[0].to_string() }
        let mut before = c[..at].lines().rev().filter(|l| !l.starts_with("\t\t") && !l.is_empty());
        let ends = before.next().is_some_and(tested) && before.find(|l| !l.starts_with('\t')).is_some_and(|l| l.starts_with("function "));
        if ends { x[1].to_string() } else { x[0].to_string() }
    }).into_owned();
    c = crate::re!(r"(?m)^(\t+)if \((.*)\) \{\n\t+return true;\n\t+\} else \{\n\t+return false;\n\t+\}$").replace_all(&c, "${1}return $2;").into_owned();
    // (a value set to what it was just found to be)
    c = crate::re!(r"(?m)^\t*if \((\w+)\.get\(\) == ([\w.-]+)\) \{\n\t*(\w+)\.set\(([\w.-]+)\);\n\t*\}$\n?").replace_all(&c, |x: &regex::Captures| if x[1] == x[3] && x[2] == x[4] { String::new() } else { x[0].to_string() }).into_owned();
    c = records(&bare(&c));
    counted(&loops(&chains(&swapped(&turned(&c))), calls))
}

/// a list its code fills with one field of each of a list of records, written out
fn records(code: &str) -> String {
    let fill = crate::re!(r"(?m)^(\t*)var (\w+) = \[(\{[^\n]*\})\];\n(?:\t*var (\w+) = (\w+);\n)?\t*for \((\w+) in 0\.\.\.(\w+)\.length\) \{\n\t*var (\w+) = (\w+)\[(\w+)\];\n\t*(\w+)\.get\(\)\.push\((\w+)\.(\w+)\);\n\t*\}$");
    fill.replace_all(code, |c: &regex::Captures| {
        let list = c.get(4).map(|m| m.as_str()).unwrap_or(&c[2]);
        if c.get(5).is_some_and(|m| m.as_str() != &c[2]) || &c[7] != list || &c[9] != list || c[6] != c[10] || c[8] != c[12] { return c[0].to_string() }
        // (nothing reads that list after)
        let past = &code[c.get(0).map(|m| m.end()).unwrap_or(0)..];
        let past = mask(&past[..past.find("\n}").unwrap_or(past.len())]);
        if !uses(&past, &c[2]).is_empty() || !uses(&past, list).is_empty() { return c[0].to_string() }
        let one = crate::dyn_re(&format!(r#"\b{}: ("[^"]*"|-?[\d.]+)(?:,| ?\}})"#, &c[13]));
        let all: Vec<&str> = one.captures_iter(&c[3]).map(|x| x.get(1).map(|m| m.as_str()).unwrap_or("")).collect();
        if all.len() != mask(&c[3]).matches('{').count() { return c[0].to_string() }
        format!("{0}{1}.set({1}.get().concat([{2}]));", &c[1], &c[11], all.join(", "))
    }).into_owned()
}

/// a value in brackets of its own, without them
fn bare(code: &str) -> String {
    let mut out = code.to_string();
    let mut from = 0;
    while let Some(i) = [out[from..].find("((").map(|k| k + from + 1), out[from..].find("return (").map(|k| k + from + 7), out[from..].find("= (").map(|k| k + from + 2)].into_iter().flatten().min() {
        from = i;
        let m = mask(&out[i..]);
        let (Some(end), first) = (closes(m.as_bytes(), 0), m.starts_with('(')) else { from = i + 1; continue };
        let double = i > 0 && out.as_bytes()[i - 1] == b'(' && m.as_bytes().get(end + 1) == Some(&b')');
        let whole = (out[..i].ends_with("return ") || out[..i].ends_with(" = ")) && m.as_bytes().get(end + 1) == Some(&b';');
        if !first || !(double || whole) || m[..end].contains("function") { from = i + 1; continue }
        out.replace_range(i + end..i + end + 1, "");
        out.replace_range(i..i + 1, "");
    }
    out
}

/// what is not less, as what is more
fn turned(code: &str) -> String {
    let mut out = code.to_string();
    let mut from = 0;
    while let Some(i) = out[from..].find("!(").map(|i| i + from) {
        from = i + 1;
        let m = mask(&out[i..]);
        let Some(end) = closes(m.as_bytes(), 1) else { continue };
        let (inner, mi) = (out[i + 2..i + end].to_string(), m[2..end].to_string());
        if mi.contains("&&") || mi.contains("||") || mi.contains('?') || mi.contains("function") || bound(&out[..i], &out[i + end + 1..]) { continue }
        if inner.starts_with("!(") && closes(mi.as_bytes(), 1).is_some_and(|k| k + 1 == mi.len()) { out.replace_range(i..i + end + 1, &inner[2..inner.len() - 1]); from = i.saturating_sub(1); continue }
        let mut depth = 0i32;
        let mut at = Vec::new();
        for (k, c) in mi.bytes().enumerate() { match c { b'(' | b'[' | b'{' => depth += 1, b')' | b']' | b'}' => depth -= 1, b' ' if depth == 0 => { for op in [" == ", " != ", " < ", " > ", " <= ", " >= "] { if mi[k..].starts_with(op) { at.push((k, op)); } } } _ => {} } }
        let [(k, op)] = at.as_slice() else { continue };
        let with = match *op { " == " => " != ", " != " => " == ", " < " => " >= ", " > " => " <= ", " <= " => " > ", _ => " < " };
        let text = format!("{}{with}{}", &inner[..*k], &inner[k + op.len()..]);
        out.replace_range(i..i + end + 1, &text);
    }
    out
}

/// a test of what is not so with something else to do, the other way round
fn swapped(code: &str) -> String {
    let mut lines: Vec<String> = code.lines().map(String::from).collect();
    for i in 0..lines.len() {
        let own = lines[i].trim_start_matches('\t').to_string();
        let tabs = lines[i][..lines[i].len() - own.len()].to_string();
        let Some(cond) = own.strip_prefix("if (!").and_then(|r| r.strip_suffix(") {")) else { continue };
        let mc = mask(cond);
        let inner = if mc.starts_with('(') && closes(mc.as_bytes(), 0).is_some_and(|k| k + 1 == mc.len()) { cond[1..cond.len() - 1].to_string() } else if mc.contains([' ', '!']) { continue } else { cond.to_string() };
        let Some(other) = (i + 1..lines.len()).find(|k| lines[*k].starts_with(&format!("{tabs}}}"))).filter(|k| lines[*k] == format!("{tabs}}} else {{")) else { continue };
        let Some(end) = (other + 1..lines.len()).find(|k| lines[*k].starts_with(&format!("{tabs}}}"))).filter(|k| lines[*k] == format!("{tabs}}}")) else { continue };
        let now: Vec<String> = std::iter::once(format!("{tabs}if ({inner}) {{")).chain(lines[other + 1..end].iter().cloned()).chain([lines[other].clone()]).chain(lines[i + 1..other].iter().cloned()).collect();
        lines.splice(i..end, now);
    }
    let mut out = lines.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

/// an else with nothing in it but a test, as one chain
fn chains(code: &str) -> String {
    let mut lines: Vec<String> = code.lines().map(String::from).collect();
    let mut i = 0;
    while i + 1 < lines.len() {
        let Some(tabs) = lines[i].strip_suffix("} else {").filter(|t| t.bytes().all(|c| c == b'\t')).map(String::from) else { i += 1; continue };
        let inner = format!("{tabs}\t");
        let end = (i + 1..lines.len()).find(|k| lines[*k].starts_with(&format!("{tabs}}}")));
        let Some(end) = end.filter(|e| lines[*e] == format!("{tabs}}}") && lines[i + 1].starts_with(&format!("{inner}if (")) && lines[i + 1].ends_with('{') && lines[e - 1] == format!("{inner}}}")) else { i += 1; continue };
        let one = lines[i + 2..end].iter().all(|l| l.starts_with(&format!("{inner}\t")) || l.starts_with(&format!("{inner}}}")) || l.is_empty());
        let closed = lines[i + 2..end].iter().filter(|l| **l == format!("{inner}}}")).count() == 1;
        if !one || !closed { i += 1; continue }
        lines[i] = format!("{tabs}}} else {}", &lines[i + 1][inner.len()..]);
        lines.remove(end);
        lines.remove(i + 1);
        for l in lines[i + 1..end - 1].iter_mut() { if l.starts_with('\t') { l.remove(0); } }
    }
    let mut out = lines.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

/// the cases of one switch that make the same thing of their own name, as one
fn alike(code: &str) -> String {
    let case = crate::re!(r#"^(\t+)case ("[^"]*"): (return new VfxStats\(.*;)$"#);
    let lines: Vec<&str> = code.lines().collect();
    if lines.iter().filter(|l| case.is_match(l)).count() < 3 { return code.to_string() }
    let head = crate::re!(r"^\t*switch \((\w+)\) \{$");
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        out.push(lines[i].to_string());
        i += 1;
        let Some(on) = head.captures(lines[i - 1]).map(|c| c[1].to_string()) else { continue };
        let mut groups: Vec<(String, String, Vec<String>)> = Vec::new();
        while let Some(c) = lines.get(i).and_then(|l| case.captures(l)) {
            let body = c[3].replace(&format!("getContent({})", &c[2]), &format!("getContent({on})"));
            match groups.iter_mut().find(|g| g.1 == body) { Some(g) => g.2.push(c[2].to_string()), None => groups.push((c[1].to_string(), body, vec![c[2].to_string()])) }
            i += 1;
        }
        for (tabs, body, names) in groups { out.push(format!("{tabs}case {}: {body}", names.join(", "))); }
    }
    let mut out = out.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

/// an effect asked about twice over: there, and not gone
fn live(code: &str) -> String {
    let mut out = code.to_string();
    let mut from = 0;
    while let Some(i) = out[from..].find("!(").map(|i| i + from) {
        from = i + 2;
        let m = mask(&out[i..]);
        let Some(end) = closes(m.as_bytes(), 1).map(|k| i + k) else { continue };
        let inner = &out[i + 2..end];
        let Some((x, _)) = inner.split_once(" == null || (") else { continue };
        if inner != format!("{x} == null || ({x} == null || {x}.isDisposed() ? null : {x}) == null") { continue }
        let with = format!("{x} != null && !{x}.isDisposed()");
        out.replace_range(i..end + 1, &with);
    }
    out
}

/// a test right inside the same test
fn guarded(code: &str) -> String {
    let open = crate::re!(r"^(\t*)if \((.*)\) \{$");
    let mut lines: Vec<String> = code.lines().map(String::from).collect();
    for i in 0..lines.len().saturating_sub(1) {
        let Some(c) = open.captures(&lines[i]).map(|c| c[2].to_string()).filter(|c| quiet(c) && !c.contains("Random.")) else { continue };
        let tail = lines[i + 1].trim_start_matches('\t').to_string();
        if let Some(rest) = tail.strip_prefix(&format!("if ({c}) ")).filter(|r| *r != "{") {
            let tabs = lines[i + 1].len() - tail.len();
            // (what it does otherwise never comes)
            let end = match mask(rest).find(" else ") { Some(_) if rest.starts_with("if (") => continue, Some(k) => k, None => rest.len() };
            lines[i + 1] = format!("{}{}", "\t".repeat(tabs), &rest[..end]);
        }
    }
    let mut out = lines.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

/// a button asked whether it is anything, as what it is: held or not; and what is not there
fn truthy(code: &str) -> String {
    // (a button is held or it is not)
    let out = crate::re!(r"(\w+(?:\.get\(\))?\.(?:LEFT|RIGHT|UP|DOWN|ATTACK|SPECIAL|JUMP|SHIELD|GRAB|EMOTE|DASH)) != null && ([\w.()]+) != false && ([\w.()]+) != 0\b").replace_all(code, |c: &regex::Captures| if c[1] == c[2] && c[1] == c[3] { c[1].to_string() } else { c[0].to_string() }).into_owned();
    crate::re!(r"!\(((?:\w|\.|\(\))+) != null\)").replace_all(&out, "$1 == null").into_owned()
}

/// a count over a list, as the loop it is
fn loops(code: &str, calls: &Calls) -> String {
    let start = crate::re!(r"^(\t*)var (\w+) = 0;$");
    let test = crate::re!(r"^(\t*)while \((\w+) < ([\w.()]+)\) \{$");
    let mut lines: Vec<String> = code.lines().map(String::from).collect();
    let mut i = 0;
    while i + 1 < lines.len() {
        let (Some(s), Some(t)) = (start.captures(&lines[i]).map(|c| (c[1].to_string(), c[2].to_string())), test.captures(&lines[i + 1]).map(|c| (c[1].to_string(), c[2].to_string(), c[3].to_string()))) else { i += 1; continue };
        i += 1;
        if s.0 != t.0 || s.1 != t.1 || !(t.2.ends_with(".length") || t.2.parse::<u32>().is_ok()) { continue }
        let Some(end) = (i + 1..lines.len()).find(|k| lines[*k] == format!("{}}}", t.0)) else { continue };
        let step = &lines[end - 1];
        if ![format!("{}\t{} += 1;", t.0, t.1), format!("{}\t{}++;", t.0, t.1)].contains(step) { continue }
        let body = lines[i + 1..end - 1].join("\n");
        let mb = mask(&body);
        let list = t.2.trim_end_matches(".length");
        if mb.contains("continue") || uses(&mb, &t.1).iter().any(|k| crate::re!(r"^\s*(\+\+|--|[-+*/]?=[^=])").is_match(&mb[k + t.1.len()..])) { continue }
        // (nor its list made longer or shorter, by what it calls either: it is counted once)
        let grows = crate::re!(r"\.(?:push|splice|remove|shift|pop|unshift|insert|resize)\(");
        let kept = list.trim_end_matches(".get()");
        if crate::dyn_re(&format!(r"\b{0}(?:\.get\(\))?(?:\.(?:push|splice|remove|shift|pop|unshift|insert|resize|set)\(| = )", regex::escape(kept))).is_match(&mb) { continue }
        if t.2 != list && calls.any(&body, &|t| { let m = mask(t); (kept == list || !uses(&m, kept).is_empty()) && (grows.is_match(&m) || m.contains(&format!("{kept}.set("))) }) { continue }
        // (a function it hands on reads the count as it is then)
        if mb.find("function(").is_some_and(|k| uses(&mb, &t.1).iter().any(|u| *u > k)) { continue }
        // (nothing after it reads where it stopped)
        let rest_end = (end + 1..lines.len()).find(|k| !lines[*k].is_empty() && lines[*k].len() - lines[*k].trim_start_matches('\t').len() < t.0.len()).unwrap_or(lines.len());
        if !uses(&mask(&lines[end + 1..rest_end].join("\n")), &t.1).is_empty() { continue }
        lines[i] = format!("{}for ({} in 0...{}) {{", t.0, t.1, t.2);
        lines.remove(end - 1);
        lines.remove(i - 1);
    }
    let mut out = lines.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

/// a counted timer's own end, told a line at a time
fn counted(code: &str) -> String {
    crate::re!(r"(?m)^(\t*)(\w+)\.set\(self\.addTimer\((\d+), (\d+), function\(\) \{ (\w+Left)\.set\((\w+Left)\.get\(\) - 1\); if \((\w+Left)\.get\(\) == 0\) (\w+)\.set\(-1\); ([^{}]*;) \}(.*)$")
        .replace_all(code, |c: &regex::Captures| if c[5] != c[6] || c[5] != c[7] { c[0].to_string() } else { format!("{0}{1}.set(self.addTimer({2}, {3}, function() {{\n{0}\t{4}.dec();\n{0}\tif ({4}.get() == 0) {5}.set(-1);\n{0}\t{6}\n{0}}}{7}", &c[1], &c[2], &c[3], &c[4], &c[5], &c[8], &c[9], &c[10]) }).into_owned()
}

/// a whole number stepped by one
pub fn steps(script: &mut String, frames: &mut [String]) {
    let whole: BTreeSet<String> = containers(script).into_iter().filter(|c| c.1 == "Int").map(|c| c.0).collect();
    let step = crate::re!(r"\b(\w+)\.set\((?:Std\.int\()?(\w+)\.get\(\) ([+-]) \(?(-?)1\)?\)?\);");
    for t in std::iter::once(script).chain(frames.iter_mut()) {
        *t = step.replace_all(t, |c: &regex::Captures| {
            let text = &c[0];
            if c[1] != c[2] || !whole.contains(&c[1]) || text.matches('(').count() != text.matches(')').count() { return text.to_string() }
            format!("{}.{}();", &c[1], if (&c[3] == "+") != (&c[4] == "-") { "inc" } else { "dec" })
        }).into_owned();
    }
}

/// a piece of code values live and die in: a function, a frame's code, or one frame of a move's code
struct Unit { text: usize, from: usize, to: usize, base: usize, name: String }

fn units(script: &str, frames: &[String]) -> Vec<Unit> {
    let mut out = Vec::new();
    for (name, from, to) in functions(script) {
        if name.ends_with("moveCode") {
            let mut cut: Vec<usize> = script[from..to].match_indices("\n\t\t\tcase \"").map(|(i, _)| from + i + 1).collect();
            cut.push(to);
            for w in cut.windows(2) { out.push(Unit { text: 0, from: w[0], to: w[1], base: 4, name: name.clone() }); }
            continue
        }
        out.push(Unit { text: 0, from, to, base: 1, name });
    }
    for (i, f) in frames.iter().enumerate() { out.push(Unit { text: i + 1, from: 0, to: f.len(), base: 0, name: String::new() }); }
    out
}

/// a container every piece of code that reads it sets first: a local of each
pub fn values(script: &mut String, frames: &mut [String]) {
    let made = containers(script);
    let masks: Vec<String> = std::iter::once(mask(script)).chain(frames.iter().map(|f| mask(f))).collect();
    let all = units(script, frames);
    let token = crate::re!(r"[A-Za-z_]\w*");
    let named: Vec<BTreeSet<&str>> = all.iter().map(|u| token.find_iter(&masks[u.text][u.from..u.to]).map(|w| w.as_str()).collect()).collect();
    let fns: BTreeMap<&str, usize> = all.iter().enumerate().filter(|(_, u)| !u.name.is_empty() && !u.name.ends_with("moveCode")).map(|(i, u)| (u.name.as_str(), i)).collect();
    let reach = |i: usize| -> BTreeSet<usize> {
        let mut seen = BTreeSet::new();
        let mut todo = vec![i];
        while let Some(k) = todo.pop() { for n in &named[k] { if let Some(&j) = fns.get(n) { if seen.insert(j) { todo.push(j); } } } }
        if fns.get(all[i].name.as_str()) == Some(&i) && !named[i].iter().any(|n| *n != all[i].name && fns.get(n).is_some_and(|j| named[*j].contains(all[i].name.as_str()))) { seen.remove(&i); }
        seen
    };
    let mut inside = vec![0usize; masks.len()];
    let mut locals: Vec<(String, Vec<usize>)> = Vec::new();
    let mut edits: Vec<(usize, usize, usize, String)> = Vec::new();
    let t_of = |u: &Unit| -> &str { if u.text == 0 { &*script } else { &frames[u.text - 1] } };
    for (name, _, first) in &made {
        if first.contains("self.") { continue }
        let at: Vec<usize> = (0..all.len()).filter(|i| named[*i].contains(name.as_str())).collect();
        // (nothing outside them but its making)
        inside.iter_mut().for_each(|n| *n = 0);
        let mut ok = !at.is_empty();
        let mut readers = Vec::new();
        let mut drops: Vec<(usize, usize, usize, String)> = Vec::new();
        for &i in &at {
            let u = &all[i];
            let m = &masks[u.text][u.from..u.to];
            let us = uses(m, name);
            inside[u.text] += us.len();
            let Some(&k) = us.first() else { continue };
            let form = |k: usize| { let r = &m[k + name.len()..]; [".get()", ".set(", ".inc()", ".dec()"].iter().position(|f| r.starts_with(f)) };
            // (a local of the same name there is its own)
            if u.base == 1 && us.iter().all(|k| form(*k).is_none()) && (m.contains(&format!("var {name} ")) || crate::dyn_re(&format!(r"^function \w+\([^)]*\b{name}\b")).is_match(m)) { continue }
            if us.iter().any(|k| form(*k).is_none()) { ok = false; break }
            if us.iter().all(|k| form(*k) == Some(1)) {
                // (only given a value there: the giving goes, or what is done to give it stays)
                for k in &us {
                    let line = m[..*k].rfind('\n').map(|x| x + 1).unwrap_or(0);
                    let Some((a, end)) = split_args(&t_of(u)[u.from..u.to], k + name.len() + 5) else { ok = false; break };
                    let alone = m[line..*k].bytes().all(|c| c == b'\t') && m[end..].starts_with(';') && m[end + 1..].split('\n').next().is_some_and(|r| r.trim().is_empty());
                    let [v] = a.as_slice() else { ok = false; break };
                    let call = v.ends_with(')') && { let mv = mask(v); mv.find('(').and_then(|x| closes(mv.as_bytes(), x)).is_some_and(|x| x + 1 == mv.len()) } && !v.starts_with(['(', '!']) && !v.starts_with("new ");
                    if !alone || !(quiet(v) || call) { ok = false; break }
                    let stop = (end + 2).min(m.len());
                    drops.push(if quiet(v) { (u.text, u.from + line, u.from + stop, String::new()) } else { (u.text, u.from + k, u.from + end, v.clone()) });
                }
                if !ok { break }
                continue
            }
            // (its first use sets it, whatever comes before)
            let line = m[..k].rfind('\n').map(|x| x + 1).unwrap_or(0);
            let args = split_args(m, k + name.len() + 5);
            let opens = form(k) == Some(1) && m[line..k] == "\t".repeat(u.base) && args.as_ref().is_some_and(|(a, end)| a.len() == 1 && uses(&a[0], name).is_empty() && m.as_bytes().get(*end) == Some(&b';'));
            if !opens || m.contains(&format!("var {name} ")) || uses(m.lines().next().unwrap_or(""), name).len() > usize::from(line == 0 && u.base == 0) && u.text == 0 { ok = false; break }
            // (a function it hands on that reads it runs later)
            if m[k..].find("function(").is_some_and(|x| us.iter().any(|u| *u > k + x)) { ok = false; break }
            if reach(i).iter().any(|j| *j != i && named[*j].contains(name.as_str())) { ok = false; break }
            readers.push(i);
        }
        if !ok || readers.is_empty() { continue }
        if uses(&masks[0], name).len() != inside[0] + 1 { continue }
        edits.extend(drops);
        locals.push((name.clone(), readers));
    }
    drop(named);
    for (name, _) in &locals {
        let head = format!("var {name} = self.make");
        let at = if script.starts_with(&head) { Some(0) } else { script.find(&format!("\n{head}")).map(|k| k + 1) };
        if let Some(k) = at { let end = script[k..].find('\n').map(|e| k + e + 1).unwrap_or(script.len()); edits.push((0, k, end, String::new())); }
    }
    for (name, readers) in &locals {
        for &i in readers {
            let u = &all[i];
            let m = &masks[u.text][u.from..u.to];
            for (n, k) in uses(m, name).into_iter().enumerate() {
                let (s, e) = (u.from + k, u.from + k + name.len());
                let r = &m[k + name.len()..];
                if r.starts_with(".get()") { edits.push((u.text, s, e + 6, name.clone())); }
                else if r.starts_with(".inc()") { edits.push((u.text, s, e + 6, format!("{name}++"))); }
                else if r.starts_with(".dec()") { edits.push((u.text, s, e + 6, format!("{name}--"))); }
                else if let Some((_, end)) = split_args(m, k + name.len() + 5) {
                    edits.push((u.text, s, e + 5, format!("{}{name} = ", if n == 0 { "var " } else { "" })));
                    edits.push((u.text, u.from + end - 1, u.from + end, String::new()));
                }
            }
        }
    }
    edits.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
    // (one inside a line that goes, with it)
    let gone: Vec<(usize, usize, usize)> = edits.iter().filter(|e| e.3.is_empty() && e.2 - e.1 > 1).map(|e| (e.0, e.1, e.2)).collect();
    let within: Vec<bool> = edits.iter().map(|e| gone.iter().any(|g| g.0 == e.0 && g.1 <= e.1 && e.2 <= g.2 && (g.1, g.2) != (e.1, e.2))).collect();
    let mut end = (usize::MAX, usize::MAX);
    for ((t, from, to, with), inside) in edits.into_iter().zip(within) {
        if inside { continue }
        let to = if end.0 == t { to.min(end.1) } else { to };
        end = (t, from);
        let code = if t == 0 { &mut *script } else { &mut frames[t - 1] };
        code.replace_range(from..to, &with);
    }
}

/// a frame counter written as the source's own class of one: a count, and what it is asked against
pub fn frame_timers(script: &mut String, frames: &mut [String]) {
    let head = crate::re!(r"(?m)^function (\w+)_new\(\?frames\) \{ (\w+)_length\.set\(frames == null \? 0 : Std\.int\(frames\)\); (\w+)_elapsed\.set\(0\); \}\n");
    let names: Vec<String> = head.captures_iter(script).filter(|c| c[1] == c[2] && c[1] == c[3]).map(|c| c[1].to_string()).collect();
    for p in names {
        let own = crate::dyn_re(&format!(r"(?m)^(?:function {p}_(?:new|tick|reset|get_completed|set_elapsedFrames)\([^\n]*\}}|var {p}_(?:length|elapsed) = [^\n]*)\n"));
        let bare = own.replace_all(script, "").into_owned();
        let masks: Vec<String> = std::iter::once(mask(&bare)).chain(frames.iter().map(|f| mask(f))).collect();
        let every = crate::dyn_re(&format!(r"\b{p}(?:_\w+)?\b[^;]{{0,12}}"));
        let known = crate::dyn_re(&format!(r"^{p}_(?:new\((\d+)\)|tick\(\)|reset\(\)|get_completed\(\)|isMade\b)"));
        let mut length: BTreeSet<String> = BTreeSet::new();
        let ok = masks.iter().all(|t| every.find_iter(t).all(|u| known.captures(u.as_str()).is_some_and(|c| { if let Some(n) = c.get(1) { length.insert(n.as_str().to_string()); } true })));
        let (true, 1, Some(n)) = (ok, length.len(), length.first().cloned()) else { continue };
        let fix = |t: &str| t.replace(&format!("!{p}_get_completed()"), &format!("{p}.get() < {n}")).replace(&format!("{p}_new({n})"), &format!("{p}.set(0)")).replace(&format!("{p}_tick()"), &format!("{p}.inc()")).replace(&format!("{p}_reset()"), &format!("{p}.set(0)")).replace(&format!("{p}_get_completed()"), &format!("{p}.get() >= {n}"));
        *script = fix(&bare);
        let at = script.find("\nvar ").map(|k| k + 1).unwrap_or(0);
        script.insert_str(at, &format!("var {p} = self.makeInt(0);\n"));
        for f in frames.iter_mut() { *f = fix(f); }
    }
}

pub(super) const ROOTS: &[&str] = &["initialize", "update", "onTeardown", "onKill", "onStale", "inputUpdateHook", "hurtInterrupt", "handleLinkFrames", "afterPushState", "afterPopState", "afterFlushStates", "moveCode", "actAs"];

/// a function written more than once, once
pub fn merged(script: &mut String, frames: &mut [String]) {
    loop {
        let mut first: BTreeMap<String, String> = BTreeMap::new();
        let mut to: BTreeMap<String, String> = BTreeMap::new();
        let mut gone: Vec<(usize, usize)> = Vec::new();
        // (what each listens to, and `?` for one handed on some other way than to a timer: a listener
        // is taken off by which function it is)
        let heard = |n: &str| -> BTreeSet<String> {
            let by = crate::dyn_re(&format!(r"(?:(?:EventListener|listenInMove|onFloor)\(|(?:formListen|formUnlisten)\([^,\n]+, )([\w.]+), {n}\b|(addTimer)\([^,()]+, [^,()]+, {n}\b|(self\.exports)\.\w+ = {n};"));
            let mut out = BTreeSet::new();
            for t in std::iter::once(script.as_str()).chain(frames.iter().map(|f| f.as_str())).filter(|t| t.contains(n)) {
                let m = mask(t);
                let told: Vec<(usize, Option<String>)> = by.captures_iter(&m).map(|c| (c.get(0).map(|x| x.end()).unwrap_or(0), c.get(1).map(|e| e.as_str().to_string()))).collect();
                for k in uses(&m, n).into_iter().filter(|k| !m[k + n.len()..].starts_with('(')) {
                    match told.iter().find(|(end, _)| (k + n.len()..=k + n.len() + 1).contains(end)) { Some((_, e)) => out.extend(e.clone()), None => { out.insert("?".into()); } }
                }
            }
            out
        };
        let mut on: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (n, from, end) in functions(script) {
            if ROOTS.contains(&n.as_str()) { continue }
            let t = &script[from..end];
            let own = renamed(&t["function ".len()..], &[(n.clone(), "NAME".to_string())].into());
            // (one that does nothing is no one's twin)
            if !own.contains(';') { continue }
            match first.get(&own) { Some(f) => {
                let (a, b) = (on.entry(f.clone()).or_insert_with(|| heard(f)), heard(&n));
                if !a.is_empty() && !b.is_empty() && (a.contains("?") || b.contains("?") || !a.is_disjoint(&b)) { continue }
                a.extend(b);
                to.insert(n, f.clone());
                gone.push((from, end));
            } None => { first.insert(own, n); } }
        }
        if to.is_empty() { return }
        for (from, end) in gone.into_iter().rev() {
            // (with the comment over it)
            let mut s = from;
            while let Some(p) = script[..s].strip_suffix('\n').map(|x| x.rfind('\n').map(|k| k + 1).unwrap_or(0)).filter(|p| script[*p..].starts_with("// ") && !script[*p..].starts_with("// ----")) { s = p; }
            script.replace_range(s..end, "");
        }
        *script = renamed(script, &to);
        for f in frames.iter_mut() { *f = renamed(f, &to); }
    }
}

/// the second form of a fighter: what it does and keeps as the first does, the first's
pub fn forms(script: &mut String, frames: &mut [String]) {
    let Some(p) = crate::re!(r"(?m)^function (\w+?__)update\(\)").captures(script).map(|c| c[1].to_string()) else { return };
    let index = crate::re!(r"\b(formListen|formUnlisten|formTimer|formAttack)\([01], ");
    let same = |t: &str| index.replace_all(&t.replace(&p, ""), "$1(form.get(), ").into_owned();
    let fs: BTreeMap<String, String> = functions(script).into_iter().map(|(n, a, b)| (n, script[a..b].to_string())).collect();
    let vars: BTreeMap<String, String> = crate::re!(r"(?m)^var (\w+) = ([^\n]*(?:[^\[\n]|\[\n(?:\t[^\n]*\n)*\];))$").captures_iter(script).map(|c| (c[1].to_string(), c[2].to_string())).collect();
    let mut one: BTreeSet<String> = fs.iter().filter(|(n, _)| !ROOTS.contains(&n.as_str())).filter(|(n, t)| fs.get(&format!("{p}{n}")).is_some_and(|o| same(o) == same(t))).map(|(n, _)| n.clone()).collect();
    one.extend(vars.iter().filter(|(n, v)| *n != "frames" && vars.get(&format!("{p}{n}")).is_some_and(|o| same(o) == same(v))).map(|(n, _)| n.clone()));
    let pairs: BTreeSet<String> = fs.keys().chain(vars.keys()).filter(|n| fs.contains_key(&format!("{p}{n}")) || vars.contains_key(&format!("{p}{n}"))).cloned().collect();
    loop {
        let out: Vec<String> = one.iter().filter(|n| fs.get(*n).is_some_and(|t| {
            // (an argument of its own by such a name is not the script's)
            let head = words(t.lines().next().unwrap_or(""));
            words(t).iter().any(|w| pairs.contains(w) && !one.contains(w) && !head.contains(w))
        })).cloned().collect();
        if out.is_empty() { break }
        for n in out { one.remove(&n); }
    }
    if one.is_empty() { return }
    for (n, a, b) in functions(script).into_iter().rev() {
        let Some(base) = n.strip_prefix(&p) else { if one.contains(&n) { let t = index.replace_all(&script[a..b], "$1(form.get(), ").into_owned(); script.replace_range(a..b, &t); } continue };
        if one.contains(base) { script.replace_range(a..b, ""); }
    }
    for n in one.iter().filter(|n| vars.contains_key(*n)) {
        if let Some(v) = vars.get(&format!("{p}{n}")) { *script = script.replacen(&format!("var {p}{n} = {v}\n"), "", 1); }
    }
    let to: BTreeMap<String, String> = one.iter().map(|n| (format!("{p}{n}"), n.clone())).collect();
    *script = renamed(script, &to);
    for f in frames.iter_mut() { *f = renamed(f, &to); }
}

/// what its class sets up as it is made, and what runs once, in the function that runs it
pub fn inlined(script: &mut String, frames: &mut [String]) {
    // (a value it only starts at is what it starts at)
    let set = crate::re!(r"^\t(\w+)\.set\((.*)\);$");
    let made = std::iter::once(&*script).chain(frames.iter()).map(|t| uses(&mask(t), "construct").len()).sum::<usize>();
    if let Some((_, a, b)) = functions(script).into_iter().find(|f| f.0 == "construct" && made <= 2) {
        let text = script[a..b].to_string();
        let mut kept = Vec::new();
        for l in text.lines() {
            let start = set.captures(l).filter(|c| crate::re!(r#"^(\[\]|-?[\d.]+|true|false|"[^"]*")$"#).is_match(&c[2]) && text.matches(&format!("{}.", &c[1])).count() == 1)
                .map(|c| (crate::dyn_re(&format!(r"(?m)^(var {} = self\.make\w+)\([^()]*\);$", &c[1])), c[2].to_string()));
            match start.filter(|(re, _)| re.is_match(script)) { Some((re, v)) => *script = re.replace(script, |c: &regex::Captures| format!("{}({v});", &c[1])).into_owned(), None => kept.push(l) }
        }
        *script = script.replacen(&text, &(kept.join("\n") + "\n"), 1);
    }
    let bare = crate::re!(r"^function \w+\((?:\?\w+(?:, \?\w+)*)?\) \{\n");
    loop {
        let fs = functions(script);
        let m = mask(script);
        let found = fs.iter().find_map(|(n, a, b)| {
            if ROOTS.contains(&n.as_str()) || frames.iter().any(|f| !uses(&mask(f), n).is_empty()) { return None }
            let text = &script[*a..*b];
            let head = bare.find(text)?.end();
            let body = text[head..].strip_suffix("}\n")?;
            let short = body.lines().count() <= 2;
            if !(short || matches!(n.as_str(), "construct" | "initialize2" | "update2" | "initialize__2" | "update__2")) { return None }
            let mb = mask(body);
            // (nothing is handed to it: an argument it reads stays one)
            if crate::re!(r"\?(\w+)").captures_iter(&text[..head]).any(|c| !uses(&mb, &c[1]).is_empty()) { return None }
            if mb.contains("return") || crate::re!(r"\barg\d").is_match(&mb) { return None }
            let us: Vec<usize> = uses(&m, n).into_iter().filter(|k| k + 1 < *a || *k > *b).collect();
            let [k] = us.as_slice() else { return None };
            let call = format!("{n}();");
            let line = script[..*k].rfind('\n').map(|x| x + 1).unwrap_or(0);
            let tabs = &script[line..*k];
            if !script[*k..].starts_with(&call) || !tabs.chars().all(|c| c == '\t') || tabs.is_empty() || !script[k + call.len()..].starts_with('\n') { return None }
            // (its locals are no one else's there)
            let host = fs.iter().find(|(h, x, y)| h != n && *x < *k && *k < *y)?;
            let there = words(&script[host.1..host.2]);
            if crate::re!(r"\bvar (\w+)|for \((\w+) in").captures_iter(&mb).any(|c| c.get(1).or(c.get(2)).is_some_and(|v| there.contains(v.as_str()))) { return None }
            let extra = "\t".repeat(tabs.len() - 1);
            let text: String = body.lines().map(|l| if l.is_empty() { "\n".to_string() } else { format!("{extra}{l}\n") }).collect();
            Some((line, k + call.len() + 1, text, *a, *b))
        });
        let Some((from, to, text, a, b)) = found else { break };
        if a < from { script.replace_range(from..to, &text); script.replace_range(a..b, ""); } else { script.replace_range(a..b, ""); script.replace_range(from..to, &text); }
    }
}

/// a function's arguments by what they are: none it never reads, a listener's its event
pub fn arguments(script: &mut String, frames: &mut [String]) {
    let head = crate::re!(r"^function (\w+)\(([^)]*)\) \{");
    for (n, ..) in functions(script) {
        let Some((_, a, b)) = functions(script).into_iter().find(|f| f.0 == n) else { continue };
        let text = script[a..b].to_string();
        let Some(h) = head.captures(&text).filter(|h| h[2].contains("arg")) else { continue };
        let params: Vec<String> = h[2].split(',').map(|p| p.trim().trim_start_matches('?').to_string()).collect();
        let body = mask(&text[h[0].len()..]);
        let used: Vec<bool> = params.iter().map(|p| !uses(&body, p).is_empty()).collect();
        let named = words(&text);
        // (how it is called, everywhere)
        let mut calls: Vec<Vec<String>> = Vec::new();
        let mut handed = false;
        for (i, t) in std::iter::once(script.as_str()).chain(frames.iter().map(|f| f.as_str())).enumerate() {
            let m = mask(t);
            for k in uses(&m, &n) {
                if i == 0 && k == a + "function ".len() { continue }
                match t[k + n.len()..].starts_with('(').then(|| split_args(t, k + n.len() + 1)).flatten() { Some((x, _)) => calls.push(x), None => handed = true }
            }
        }
        let named: BTreeSet<String> = named.into_iter().filter(|w| !uses(&body, w).is_empty()).collect();
        let keep = used.iter().rposition(|u| *u).map(|k| k + 1).unwrap_or(0);
        let mut to: BTreeMap<String, String> = BTreeMap::new();
        for (i, p) in params.iter().enumerate().filter(|(_, p)| p.starts_with("arg")) {
            let given: BTreeSet<String> = calls.iter().filter_map(|c| c.get(i)).filter_map(|x| crate::re!(r"^([a-z]\w*)(?:\.get\(\))?$").captures(x).map(|c| c[1].to_string())).filter(|x| !matches!(x.as_str(), "true" | "false" | "null" | "self")).collect();
            let listens = crate::dyn_re(&format!(r"(?:EventListener|listenInMove|formListen)\((?:[^,\n]+, )?[\w.]+, {n}\b"));
            let heard = handed && std::iter::once(script.as_str()).chain(frames.iter().map(|f| f.as_str())).any(|t| listens.is_match(t));
            let name = if heard && i == 0 && (body.contains(&format!("{p}.data")) || !used[i] || calls.iter().all(|c| c.is_empty())) { "event".to_string() }
                else if given.len() == 1 { given.first().cloned().unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_').to_string() } else { continue };
            if name.is_empty() || name.starts_with("arg") || crate::re!(r"^v\d*$").is_match(&name) || named.contains(&name) || to.values().any(|v| *v == name) { continue }
            to.insert(p.clone(), name);
        }
        let cut = !handed && keep < params.len() && calls.iter().all(|c| c.iter().skip(keep).all(|x| quiet(x)));
        let left = if cut { keep } else { params.len() };
        let line: Vec<String> = params[..left].iter().map(|p| format!("?{}", to.get(p).unwrap_or(p))).collect();
        let now = format!("function {n}({}) {{{}", line.join(", "), renamed(&text[h[0].len()..], &to));
        if now != text { script.replace_range(a..b, &now); }
        if cut && calls.iter().any(|c| c.len() > keep) {
            let short = |t: &str| super::attack_calls::calls(t, &n, &mut |x| (x.len() > keep).then(|| format!("{n}({})", x[..keep].join(", "))));
            *script = short(script);
            for f in frames.iter_mut() { *f = short(f); }
        }
    }
}

/// what a value read off the engine is called, by what is asked
fn called(v: &str) -> Option<String> {
    let c = crate::re!(r"^(?:[\w.\[\]]|\(\))*?\.?(create|get|is)([A-Z]\w*)\([^()]*\)$").captures(v)?;
    let what = &c[2];
    let n = match (&c[1], what) {
        ("create", "Vfx") => "effect".to_string(),
        ("create", "Projectile") => "shot".to_string(),
        ("create", _) => return None,
        (_, "HeldControls") => "held".into(),
        (_, "PressedControls") => "pressed".into(),
        (_, "Characters") => "fighters".into(),
        (_, "AllGrabbedFoes") => "foes".into(),
        (_, "GrabbedFoe") => "foe".into(),
        (_, "Int" | "Float" | "Content") => return None,
        _ => { let mut k = what.chars(); k.next()?.to_lowercase().collect::<String>() + k.as_str() }
    };
    Some(n)
}

/// a local the source keeps no name for (`v2`), by what it is given
pub fn local_names(code: &str, taken: &BTreeSet<String>) -> String {
    let decl = crate::re!(r"(?m)^\t*var (v\d+) = (.*);$");
    let count = crate::re!(r"for \((v\d+) in 0\.\.\.");
    let one = |t: &str| -> String {
        let m = mask(t);
        let mut have: BTreeSet<String> = words(t).into_iter().filter(|w| !uses(&m, w).is_empty()).collect();
        let mut to: BTreeMap<String, String> = BTreeMap::new();
        for c in count.captures_iter(t) {
            if to.contains_key(&c[1]) { continue }
            if let Some(n) = ["i", "j", "k"].iter().find(|n| !have.contains(**n)) { to.insert(c[1].to_string(), n.to_string()); have.insert(n.to_string()); }
        }
        for c in crate::re!(r"var ((\w+?)__\d+)\b").captures_iter(t) { let free = std::iter::once(c[2].to_string()).chain((2..9).map(|k| format!("{}{k}", &c[2]))).find(|n| !have.contains(n) && !taken.contains(n)); if let Some(n) = free.filter(|_| !to.contains_key(&c[1])) { have.insert(n.clone()); to.insert(c[1].to_string(), n); } }
        for c in decl.captures_iter(t) {
            if to.contains_key(&c[1]) { continue }
            let Some(n) = called(&c[2]).filter(|n| !have.contains(n) && !taken.contains(n)) else { continue };
            have.insert(n.clone());
            to.insert(c[1].to_string(), n);
        }
        // (what it hands back, by the function's own last word)
        let back: BTreeSet<&str> = crate::re!(r"return (\w+);").captures_iter(t).map(|c| c.get(1).map(|m| m.as_str()).unwrap_or("")).collect();
        if let (1, Some(v), Some(n)) = (back.len(), back.first(), t.strip_prefix("function ").and_then(|r| r.split('(').next())) {
            let last = n.trim_end_matches(|c: char| c.is_ascii_digit()).rsplit('_').next().unwrap_or("");
            let from = last.rfind(|c: char| c.is_uppercase()).unwrap_or(0);
            let n = last[from..].to_lowercase();
            if crate::re!(r"^v\d+$").is_match(v) && !to.contains_key(*v) && from > 0 && n.len() > 2 && !have.contains(&n) && !taken.contains(&n) && !n.ends_with("data") { to.insert(v.to_string(), n); }
        }
        renamed(t, &to)
    };
    let fs = functions(code);
    if fs.is_empty() { return one(code) }
    let mut out = code.to_string();
    for (_, a, b) in fs.into_iter().rev() { let t = one(&out[a..b]); out.replace_range(a..b, &t); }
    out
}

/// a name the writer numbered (`rotate__2`), by the move whose animations run it, or bare where the
/// name is free again
pub fn names(script: &mut String, frames: &mut [String], anims: &[String], engine: &BTreeSet<String>) {
    let numbered = crate::re!(r"^(\w+?)__(\d+)(Timer|TimerLeft)?$");
    let mut have: BTreeSet<String> = idents(script);
    for f in frames.iter() { have.extend(idents(f)); }
    have.extend(engine.iter().cloned());
    let fs = functions(script);
    let in_frames: Vec<BTreeSet<String>> = frames.iter().map(|f| words(f)).collect();
    let bodies: BTreeMap<String, BTreeSet<String>> = fs.iter().map(|(n, a, b)| (n.clone(), words(&script[*a..*b]))).collect();
    let top: Vec<String> = crate::re!(r"(?m)^(?:function|var) (\w+)").captures_iter(script).map(|c| c[1].to_string()).collect();
    let mut to: BTreeMap<String, String> = BTreeMap::new();
    for n in &top {
        let Some(c) = numbered.captures(n).filter(|c| c.get(3).is_none()) else { continue };
        let base = c[1].to_string();
        let mut options = vec![match base.as_str() { "initialize" => "characterInitialize".into(), "update" => "characterUpdate".into(), _ => base.clone() }];
        // (what the animations that reach it have in common)
        let mut who: BTreeSet<&str> = [n.as_str()].into();
        loop { let more: Vec<&str> = bodies.iter().filter(|(k, w)| !who.contains(k.as_str()) && who.iter().any(|x| w.contains(*x))).map(|(k, _)| k.as_str()).collect(); if more.is_empty() { break } who.extend(more); }
        if !who.contains("update") && !who.contains("initialize") {
            let on: BTreeSet<&str> = in_frames.iter().zip(anims).filter(|(w, _)| who.iter().any(|x| w.contains(*x))).map(|(_, a)| a.as_str()).collect();
            let mut parts: Option<Vec<&str>> = None;
            for a in on { let p: Vec<&str> = a.split('_').filter(|x| !x.is_empty()).collect(); parts = Some(match parts { None => p, Some(q) => q.iter().zip(&p).take_while(|(x, y)| x == y).map(|(x, _)| *x).collect() }); }
            let camel: String = parts.unwrap_or_default().iter().enumerate().map(|(i, x)| if i == 0 { x.to_string() } else { let mut k = x.chars(); k.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default() + k.as_str() }).collect();
            if !camel.is_empty() { options.push(format!("{camel}_{base}")); }
        }
        options.extend((2..99).map(|k| format!("{base}{k}")));
        let Some(now) = options.into_iter().find(|o| !have.contains(o)) else { continue };
        have.insert(now.clone());
        to.insert(n.clone(), now);
    }
    // (its timer goes by its name)
    for n in &top {
        let Some(base) = ["Timer", "TimerLeft"].iter().find_map(|s| n.strip_suffix(s).map(|b| (b, *s))) else { continue };
        if let Some(f) = to.get(base.0).map(|f| format!("{f}{}", base.1)).filter(|f| !have.contains(f)) { have.insert(f.clone()); to.insert(n.clone(), f); }
    }
    for n in &top {
        if to.contains_key(n) { continue }
        let Some((k, v)) = to.iter().find(|(k, _)| k.contains("__") && n.strip_prefix(k.as_str()).is_some_and(|r| r.starts_with(|c: char| c.is_uppercase()))).map(|(k, v)| (k.clone(), v.clone())) else { continue };
        let now = format!("{v}{}", &n[k.len()..]);
        if have.insert(now.clone()) { to.insert(n.clone(), now); }
    }
    for n in &top { if !to.contains_key(n) && n.contains("__") { if let Some(c) = numbered.captures(n) { let k = format!("{}{}{}", &c[1], &c[2], c.get(3).map(|m| m.as_str()).unwrap_or("")); if have.insert(k.clone()) { to.insert(n.clone(), k); } } } }
    *script = renamed(script, &to);
    for f in frames.iter_mut() { *f = renamed(f, &to); }
}

/// a script in the order one is written in: its values, what the engine runs, the rest
pub fn ordered(script: &str) -> String {
    let mut values = String::new();
    let mut rest = String::new();
    let mut head = String::new();
    let mut open = false;
    let mut started = false;
    let lines: Vec<&str> = script.split_inclusive('\n').collect();
    for l in &lines {
        if !started && (l.starts_with("//") || l.trim().is_empty()) { head.push_str(l); continue }
        started = true;
        if l.starts_with("function ") && !l.trim_end().ends_with('}') { open = true; }
        if !open && l.starts_with("var ") && l.trim_end().ends_with(';') { values.push_str(l); } else { rest.push_str(l); }
        if open && l.starts_with('}') { open = false; }
    }
    let mut first = String::new();
    for n in ["update", "initialize"] {
        if let Some((_, a, b)) = functions(&rest).into_iter().find(|f| f.0 == n) { first = format!("{}\n{first}", &rest[a..b]); rest.replace_range(a..b, ""); }
    }
    // (a heading with nothing under it)
    let rest = crate::re!(r"(?m)^// ---- [^\n]*\n(\s*(?:// ----|\z))").replace_all(&rest, "$1").into_owned();
    let all = format!("{head}{values}\n{first}{}", rest.trim_start_matches('\n'));
    crate::re!(r"\n{3,}").replace_all(&all, "\n\n").trim_end().to_string() + "\n"
}

/// what a fighter asks of itself as if of another: its own function; and a sound it keeps stopped as
/// the sound it is
pub fn own_calls(script: &mut String, frames: &mut [String]) {
    let shared: BTreeMap<String, String> = crate::re!(r"(?m)^\tself\.exports\.(\w+) = (\w+);$").captures_iter(script).map(|c| (c[1].to_string(), c[2].to_string())).filter(|(_, f)| functions(script).iter().any(|x| x.0 == *f)).collect();
    let me = crate::re!(r"(?m)^\t*var (__t\d+) = self;\n");
    let ask = crate::re!(r"(?m)^(\t*)\(self != null && !self\.isDisposed\(\) && self\.exports\.(\w+) != null \? self\.exports\.(\w+)\((.*)\) : null\);$");
    for t in std::iter::once(&mut *script).chain(frames.iter_mut()) {
        while let Some((whole, n)) = me.captures(t).map(|c| (c[0].to_string(), c[1].to_string())) {
            if t.matches(&whole).count() != 1 || t.matches(&format!("var {n} =")).count() != 1 { break }
            *t = renamed(&t.replacen(&whole, "", 1), &[(n, "self".to_string())].into());
        }
        *t = ask.replace_all(t, |c: &regex::Captures| match shared.get(&c[2]).filter(|_| c[2] == c[3]) { Some(f) => format!("{}{f}({});", &c[1], &c[4]), None => c[0].to_string() }).into_owned();
    }
    let kept = crate::re!(r" && !Std\.isOfType\((\w+)\.get\(\), Float\)");
    let names: BTreeSet<String> = std::iter::once(&*script).chain(frames.iter()).flat_map(|t| kept.captures_iter(t).map(|c| c[1].to_string()).collect::<Vec<_>>()).collect();
    for n in names {
        let given = std::iter::once(&*script).chain(frames.iter()).all(|t| {
            let m = mask(t);
            uses(&m, &n).into_iter().filter(|k| m[k + n.len()..].starts_with(".set(")).all(|k| split_args(t, k + n.len() + 5).is_some_and(|(a, _)| a.len() == 1 && (a[0] == "null" || a[0].starts_with("AudioClip.play(") || a[0].starts_with("playToEnd("))))
        });
        if !given || !containers(script).iter().any(|c| c.0 == n && c.2 == "null") { continue }
        let gone = format!(" && !Std.isOfType({n}.get(), Float)");
        for t in std::iter::once(&mut *script).chain(frames.iter_mut()) { *t = t.replace(&gone, ""); }
    }
}

/// two fighters put one over the other, where nothing asks who is over whom: the engine's own; and a
/// listener that does nothing, not one
pub fn called_off(script: &mut String, frames: &mut [String]) {
    let empty: Vec<String> = crate::re!(r"(?m)^function (\w+)\([^)]*\) \{\s*\}$").captures_iter(script).map(|c| c[1].to_string()).filter(|n| !ROOTS.contains(&n.as_str())).collect();
    for n in empty {
        let line = crate::dyn_re(&format!(r"(?m)^\t*(?:(?:self\.(?:add|remove)EventListener|listenInMove)\([\w.]+, {n}(?:, \{{[^}}\n]*\}})?\)|formListen\([^,\n]+, [\w.]+, {n}(?:, \{{[^}}\n]*\}})?\)|formUnlisten\([^,\n]+, [\w.]+, {n}\));\n?"));
        for t in std::iter::once(&mut *script).chain(frames.iter_mut()) { *t = line.replace_all(t, "").into_owned(); }
    }
    // (what listens in its move put away as it leaves it, where nothing does)
    if !std::iter::once(&*script).chain(frames.iter()).any(|t| t.matches("listenInMove(").count() > functions(t).iter().filter(|f| f.0 == "listenInMove").count()) {
        if let Some((_, a, b)) = functions(script).into_iter().find(|f| f.0 == "dropMoveListeners") { script.replace_range(a..b, ""); *script = script.replace("\tdropMoveListeners();\n", ""); }
    }
    // (nor is an attack ever turned off to come back)
    let fs = functions(script);
    if !fs.iter().any(|f| f.0 == "allowAttack") {
        if let Some((_, a, b)) = fs.into_iter().find(|f| f.0 == "actionsBack") {
            script.replace_range(a..b, "");
            *script = crate::re!(r"(?m)^\t+(?:self\.addEventListener|formListen)\([^\n]*, actionsBack, [^\n]*\);\n").replace_all(script, "").into_owned();
        }
    }
    let defs = ["drawOrder", "drawOrderIndex", "drawOrderSwap"];
    let bodies: Vec<(usize, usize)> = functions(script).into_iter().filter(|f| defs.contains(&f.0.as_str())).map(|f| (f.1, f.2)).collect();
    if bodies.is_empty() { return }
    let mut rest = script.clone();
    for (a, b) in bodies.iter().rev() { rest.replace_range(*a..*b, ""); }
    let asks = |t: &str| t.contains("drawOrder(") || t.contains("drawOrderIndex(");
    if asks(&rest) || frames.iter().any(|f| asks(f)) { return }
    let swap = crate::re!(r"(?m)^(\t*)drawOrderSwap\(self, ([^,;\n]+)\);$");
    let with = |t: &str| swap.replace_all(t, "${1}if (${2} != null) self.swapDepths(${2});").into_owned();
    *script = with(&rest);
    for f in frames.iter_mut() { *f = with(f); }
    if std::iter::once(&*script).chain(frames.iter()).any(|t| t.contains("drawOrderSwap(")) { script.push_str("\nfunction drawOrderSwap(a, b) {\n\tif (a != null && b != null) a.swapDepths(b);\n}\n"); }
}

/// A shot or an item made out of a power it holds may be none (the fighter that power came from has no
/// such one): what is asked of whatever its code keeps one in is asked only while there is one.
pub fn power_shots(script: &mut String, frames: &mut [String]) {
    if !script.contains("powerShot(power.get()") { return }
    let fired = crate::re!(r"\b(?:powerShot|fire|fireStats|generateItem)\(|\blastProjectile\.get\(\)$");
    let set = crate::re!(r"(?m)^\t*(?:(\w+)\.set\((.*)\)|var (\w+) = (.*));$");
    let mut held: BTreeSet<String> = BTreeSet::new();
    // (what one piece of code keeps one in: the containers, with its own locals)
    let keeps = |t: &str, held: &BTreeSet<String>| {
        let mut all = held.clone();
        for c in set.captures_iter(t) {
            let (to, v) = match c.get(1) { Some(n) => (format!("{}.get()", n.as_str()), &c[2]), None => (c[3].to_string(), &c[4]) };
            if fired.is_match(v) || all.contains(v) { all.insert(to); }
        }
        all
    };
    loop {
        let had = held.len();
        let fs = functions(script);
        for t in fs.iter().map(|(_, a, b)| &script[*a..*b]).chain(frames.iter().map(String::as_str)) { held.extend(keeps(t, &held).into_iter().filter(|h| h.ends_with(".get()"))); }
        if held.len() == had { break }
    }
    for (_, a, b) in functions(script).into_iter().rev() { let t = while_there(&script[a..b], &keeps(&script[a..b], &held)); script.replace_range(a..b, &t); }
    for f in frames.iter_mut() { *f = while_there(f, &keeps(f, &held)); }
}

/// one piece of code with each thing asked of what `held` names asked only where that is not none
fn while_there(code: &str, held: &BTreeSet<String>) -> String {
    let asked: Vec<(&String, std::sync::Arc<regex::Regex>)> = held.iter().filter(|h| code.contains(h.as_str())).map(|h| (h, crate::dyn_re(&format!(r"(?:^|[^\w.]){}(?:\.| == null| != null)", regex::escape(h))))).collect();
    if asked.is_empty() { return code.to_string() }
    let mut out: Vec<String> = Vec::new();
    // (what is known to be there, and how far in the block that says so is)
    let mut known: Vec<(usize, &String)> = Vec::new();
    // (the last line, where it was put behind a test of its own: that test, and what it tests)
    let mut last: Option<(String, usize)> = None;
    for l in code.lines() {
        let t = l.trim_start_matches('\t');
        let at = l.len() - t.len();
        if t.starts_with('}') { known.retain(|(d, _)| *d < at); }
        // (the other side of a test for none)
        if t == "} else {" {
            let open = out.iter().rev().find(|o| o.len() - o.trim_start_matches('\t').len() == at && o.ends_with('{'));
            for (h, _) in &asked { if open.is_some_and(|o| o.trim_start().starts_with(&format!("if ({h} == null)")) || o.trim_start().starts_with(&format!("if ({h} == null ||"))) { known.push((at, h)); } }
        }
        let first = |re: &regex::Regex| re.find(t).filter(|m| m.as_str().ends_with('.')).is_some();
        let need: Vec<&String> = asked.iter().filter(|(h, re)| first(re) && !known.iter().any(|(_, k)| k == h)).map(|(h, _)| *h).collect();
        let test = need.iter().map(|h| format!("{h} != null")).collect::<Vec<_>>().join(" && ");
        let tabs = "\t".repeat(at);
        let head = ["if (", "} else if (", "while (", "switch ("].into_iter().find(|h| t.starts_with(h)).filter(|_| t.ends_with(" {"));
        let mut line = l.to_string();
        let mut own = None;
        if !need.is_empty() {
            line = match head {
                Some("switch (") => format!("{tabs}switch ({} ? null : {}) {{", test.replace(" != null", " == null").replace("&&", "||"), &t[8..t.len() - 3]),
                Some(h) => {
                    let c = &t[h.len()..t.len() - 3];
                    format!("{tabs}{h}{test} && {}) {{", if mask(c).contains("||") || mask(c).contains(" ? ") { format!("({c})") } else { c.to_string() })
                }
                None => match crate::re!(r"^(var \w+ =|return) (.*;)$").captures(t) {
                    Some(c) => format!("{tabs}{} {} ? null : {}", &c[1], test.replace(" != null", " == null").replace("&&", "||"), &c[2]),
                    None => {
                        own = Some(test.clone());
                        match last.take().filter(|(was, d)| *was == test && *d == at) {
                            // (one test for the lines in a row that need it)
                            Some(_) => {
                                let had = out.pop().unwrap_or_default();
                                if had == format!("{tabs}}}") { out.push(format!("\t{l}")); }
                                else { out.push(format!("{tabs}if ({test}) {{")); let first = &had[at + test.len() + 6..]; out.push(format!("{tabs}\t{}", first.strip_prefix("{ ").and_then(|x| x.strip_suffix(" }")).unwrap_or(first))); out.push(format!("\t{l}")); }
                                format!("{tabs}}}")
                            }
                            None => match closes(mask(t).as_bytes(), 3).filter(|_| t.starts_with("if (") && !t.contains(" else ")) {
                                Some(k) => { own = None; let c = &t[4..k]; format!("{tabs}if ({test} && {}{}", if mask(c).contains("||") { format!("({c})") } else { c.to_string() }, &t[k..]) }
                                None => format!("{tabs}if ({test}) {t}"),
                            },
                        }
                    }
                },
            };
        }
        // (two statements on one line are one behind the test)
        if own.is_some() && line.starts_with(&format!("{tabs}if (")) && mask(t).trim_end_matches(';').contains(';') { let body = line[at + test.len() + 6..].to_string(); line = format!("{tabs}if ({test}) {{ {body} }}"); }
        if head == Some("if (") || head == Some("} else if (") || head == Some("while (") {
            let c = mask(&line);
            for (h, _) in &asked { if !c.contains("||") && c.contains(&format!("{h} != null")) || need.contains(h) { known.push((at, h)); } }
        }
        // (one given anew may be none again)
        for (h, _) in &asked { if let Some(n) = h.strip_suffix(".get()") { if t.contains(&format!("{n}.set(")) { known.retain(|(_, k)| k != h); own = None; } } }
        last = own.map(|o| (o, at));
        out.push(line);
    }
    let mut text = out.join("\n");
    if code.ends_with('\n') { text.push('\n'); }
    text
}

/// a local nothing reads
pub fn dead(code: &str) -> String {
    let decl = crate::re!(r"^\t+var (\w+) = (.*);$");
    let one = |t: &str| -> String {
        let mut t = t.to_string();
        loop {
            let m = mask(&t);
            let gone = t.lines().position(|l| decl.captures(l).is_some_and(|c| (quiet(&c[2]) || &c[2] == "nearestLedge()") && uses(&m, &c[1]).len() == 1));
            let Some(k) = gone else { break };
            t = t.split_inclusive('\n').enumerate().filter(|(i, _)| *i != k).map(|(_, l)| l).collect();
        }
        t
    };
    let mut out = code.to_string();
    for (_, a, b) in functions(code).into_iter().rev() { let t = one(&out[a..b]); if t != out[a..b] { out.replace_range(a..b, &t); } }
    out
}

/// a fighter's own say over what is written to its boxes, told it in this engine's words
pub fn box_stats(script: &mut String, frames: &mut [String]) {
    let last = "\tboxWrite(self, Std.int(Math.max(0, arg0 - 1)), arg1);\n}\n";
    let Some((_, a, b)) = functions(script).into_iter().find(|f| f.0 == "updateHitboxStats") else { return };
    let text = script[a..b].to_string();
    let Some((head, body)) = text.strip_suffix(last).and_then(|t| t.split_once(" {\n")).filter(|(h, _)| h.ends_with("(?arg0, ?arg1)")) else { return };
    let same = |k: &str| matches!(super::native::hitbox_field(k), Ok((f, None)) if f == k);
    if !uses(&mask(body), "arg0").is_empty() || crate::re!(r"\barg1\b(?:\.(\w+))?").captures_iter(body).any(|c| !c.get(1).is_some_and(|k| same(k.as_str()))) { return }
    let hb = crate::mappings::character_hitbox_stats();
    let shields = script.contains("s.shieldDamageMultiplier =");
    let pair = crate::re!(r"^(\w+): (.*)$");
    let written = |x: &[String]| -> Option<String> {
        let [i, r] = x else { return None };
        let i = i.parse::<u32>().ok()?.max(1) - 1;
        let (items, _) = split_args(&format!("{})", r.strip_prefix('{')?.strip_suffix('}')?), 0)?;
        let (mut set, mut meta) = (Vec::new(), Vec::new());
        for it in &items {
            let c = pair.captures(it.trim())?;
            let (k, v) = (&c[1], c[2].to_string());
            // (one that buries, keeps a foe from acting, names a sound or an effect, or moves what a
            // shield takes, is left to the rule that works it out)
            if hb.nothing(k) { continue }
            if hb.named.iter().any(|n| n.ssf2_key == *k) || hb.stun.iter().any(|s| s.ssf2_key == *k) || hb.flags.iter().any(|f| f.ssf2_key == *k && hb.flags.iter().filter(|g| g.fm_field == f.fm_field).count() > 1) { return None }
            if hb.bury.as_ref().is_some_and(|b| b.ssf2_key == *k) || k == "shieldDamage" || k == "damage" && shields { return None }
            if k == "weightKB" { if v.parse::<f64>().is_ok_and(|n| n <= 0.0) { continue } return None }
            if crate::emit::native_fighter::BOX_RULES.contains(&k) { meta.push(format!("{k}: {v}")); }
            if let Some(f) = hb.flags.iter().find(|f| f.ssf2_key == *k) {
                let on = match v.as_str() { "true" => true, "false" => false, _ => return None };
                if on == f.when { set.push(format!("{}: {}", f.fm_field, f.value)); } else if let Some(o) = &f.otherwise { set.push(format!("{}: {o}", f.fm_field)); }
                continue
            }
            let Ok((field, scale)) = super::native::hitbox_field(k) else { continue };
            set.push(match (scale, v.parse::<f64>()) { (None, _) => format!("{field}: {v}"), (Some(s), Ok(n)) => format!("{field}: {}", super::native::number((n * s * 1e4).round() / 1e4)), (Some(s), _) => format!("{field}: ({v}) * {}", super::native::number(s)) });
        }
        Some(format!("{}updateHitboxStats({i}, {{ {} }})", if meta.is_empty() { String::new() } else { format!("if (self.getHitboxStats({i}) != null) self.getHitboxStats({i}).updateMetadata({{ {} }});\n", meta.join(", ")) }, set.join(", ")))
    };
    let mut ok = true;
    let mut count = 0;
    for t in std::iter::once(&script.replacen(&text, "", 1)).chain(frames.iter()) {
        let m = mask(t);
        for k in uses(&m, "updateHitboxStats") {
            count += 1;
            let line = m[..k].rfind('\n').map(|x| x + 1).unwrap_or(0);
            let alone = m[line..k].bytes().all(|c| c == b'\t');
            let a = split_args(t, k + "updateHitboxStats(".len()).and_then(|(a, _)| written(&a));
            ok &= a.is_some_and(|w| alone || !w.contains('\n'));
        }
    }
    if !ok || count == 0 { return }
    let mine = format!("{head} {{\n{body}\tself.updateHitboxStats(arg0, arg1);\n}}\n").replace("arg0", "box").replace("arg1", "stats");
    let turn = |t: &str| -> String {
        let now = super::attack_calls::calls(t, "updateHitboxStats", &mut |x| written(x));
        // (the second line of one, in line with its first)
        crate::re!(r"(?m)^(\t+)(if \(self\.getHitboxStats\(\d+\) != null\) [^\n]*;)\n(updateHitboxStats\()").replace_all(&now, "$1$2\n$1$3").into_owned()
    };
    let rest = script.replacen(&text, "\u{1}", 1);
    *script = turn(&rest).replacen('\u{1}', &mine, 1);
    for f in frames.iter_mut() { *f = turn(f); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> String { super::text(t, &Calls::of(t)) }
    fn loops(t: &str) -> String { super::loops(t, &Calls::of(t)) }

    #[test]
    fn a_test_reads_the_plain_way() {
        assert_eq!(text("if (!(a.get() < 5)) {\n\tx();\n} else {\n\ty();\n}\n"), "if (a.get() >= 5) {\n\tx();\n} else {\n\ty();\n}\n");
        assert_eq!(text("if (!(a && b)) {\n\tx();\n} else {\n\ty();\n}\n"), "if (a && b) {\n\ty();\n} else {\n\tx();\n}\n");
        assert_eq!(text("if (a) {\n\tx();\n} else {\n\tif (b) {\n\t\ty();\n\t}\n}\n"), "if (a) {\n\tx();\n} else if (b) {\n\ty();\n}\n");
        let two = "if (a) {\n\tx();\n} else {\n\tif (b) {\n\t\ty();\n\t}\n\tz();\n}\n";
        assert_eq!(text(two), two);
        assert_eq!(text("a = c == !(b == 2);\n"), "a = c == !(b == 2);\n");
        assert_eq!(text("f((-1 * -v1), (-1 * v2));\n"), "f((v1), (-v2));\n");
        assert_eq!(text("if (self.getX() + self.getXSpeed() / 0.65 > 0) a();\nif (self.getXSpeed() / 0.65 > 0) a();\n"), "if (self.getX() + self.getXSpeed() / 0.65 > 0) a();\nif (self.getXSpeed() > 0) a();\n");
    }

    #[test]
    fn a_test_inside_the_same_test_goes_whole() {
        assert_eq!(text("if (x.get() == 1) {\n\tx.set(1);\n}\nb();\n"), "b();\n");
        let other = "if (x.get() == 1) {\n\tx.set(1);\n} else {\n\ta();\n}\n";
        assert_eq!(text(other), other);
        assert_eq!(text("if (a) {\n\tif (a) b(); else c();\n}\n"), "if (a) {\n\tb();\n}\n");
        assert_eq!(text("if (1 == 1) a(); else f(function() { b(); });\n"), "if (1 == 1) a(); else f(function() { b(); });\n");
        let more = "if (a && hitListening.get()) {\n\tself.removeEventListener(E.HIT, hit);\n\tb();\n}\n";
        assert_eq!(text(more), more);
        assert_eq!(text(&more.replace("\tb();\n", "")), "if (a) {\n\tself.removeEventListener(E.HIT, hit);\n}\n");
    }

    #[test]
    fn a_return_goes_only_where_its_function_ends_anyway() {
        assert_eq!(text("function f() {\n\tif (a) {\n\t\tb();\n\t\treturn;\n\t}\n}\n"), "function f() {\n\tif (a) {\n\t\tb();\n\t}\n}\n");
        for kept in ["function f() {\n\twhile (go()) {\n\t\ta();\n\t\treturn;\n\t}\n}\n", "if (a) {\n\tif (b) {\n\t\tc();\n\t\treturn;\n\t}\n}\nd();\n"] { assert_eq!(text(kept), kept); }
    }

    #[test]
    fn a_value_put_down_and_taken_up_again_is_only_taken_up() {
        let t = |f: &str| format!("function g() {{\n\tx.set(null);\n\tx.set(make());\n}}\nfunction make() {{\n\treturn {f};\n}}\n");
        assert!(!text(&t("3")).contains("x.set(null)"));
        assert!(text(&t("x.get()")).contains("x.set(null)"));
    }

    #[test]
    fn a_shot_a_power_may_not_have_is_asked_only_while_there_is_one() {
        let mut s = "function f() {\n\tshot.set(powerShot(power.get(), \"a\"));\n\tshot.get().setX(1);\n\tshot.get().setY(2);\n\tif (up || down) {\n\t\tx();\n\t}\n\tif (shot.get().isFacingRight()) {\n\t\tshot.get().kill();\n\t}\n\tvar a = shot.get().getX();\n}\n".to_string();
        let mut f = ["var b = powerShot(power.get(), \"b\");\nb.faceLeft();\nother.get().faceLeft();".to_string()];
        power_shots(&mut s, &mut f);
        assert_eq!(s, "function f() {\n\tshot.set(powerShot(power.get(), \"a\"));\n\tif (shot.get() != null) {\n\t\tshot.get().setX(1);\n\t\tshot.get().setY(2);\n\t}\n\tif (up || down) {\n\t\tx();\n\t}\n\tif (shot.get() != null && shot.get().isFacingRight()) {\n\t\tshot.get().kill();\n\t}\n\tvar a = shot.get() == null ? null : shot.get().getX();\n}\n");
        assert_eq!(f, ["var b = powerShot(power.get(), \"b\");\nif (b != null) b.faceLeft();\nother.get().faceLeft();".to_string()]);
    }

    #[test]
    fn a_count_over_a_list_is_a_loop() {
        assert_eq!(loops("function f() {\n\tvar i = 0;\n\twhile (i < a.get().length) {\n\t\tg(a.get()[i]);\n\t\ti += 1;\n\t}\n}\n"), "function f() {\n\tfor (i in 0...a.get().length) {\n\t\tg(a.get()[i]);\n\t}\n}\n");
        let changed = "function f() {\n\tvar i = 0;\n\twhile (i < a.get().length) {\n\t\ta.get().splice(i, 1);\n\t\ti += 1;\n\t}\n}\n";
        assert_eq!(loops(changed), changed);
        for body in ["a.get().shift();", "drop();"] {
            let t = format!("function f() {{\n\tvar i = 0;\n\twhile (i < a.get().length) {{\n\t\t{body}\n\t\ti += 1;\n\t}}\n}}\nfunction drop() {{\n\ta.get().splice(0, 1);\n}}\n");
            assert_eq!(loops(&t), t);
            assert_ne!(loops(&t.replace("drop();", "keep();")), if body == "drop();" { t } else { String::new() });
        }
        let after = "var i = 0;\nwhile (i < 3) {\n\tg(i);\n\ti += 1;\n}\nif (a) {\n\tb();\n}\nh(i);\n";
        assert_eq!(loops(after), after);
        let list = "function f() {\n\tvar l = [{ n: 1 }, { n: 2 }];\n\tfor (i in 0...l.length) {\n\t\tvar o = l[i];\n\t\tall.get().push(o.n);\n\t}\n}\n";
        assert!(records(list).contains("all.set(all.get().concat([1, 2]));"));
        for kept in [list.replace("\n\t}\n}", "\n\t}\n\tg(l);\n}"), list.replace("n: 2", "n: 2 * k")] { assert_eq!(records(&kept), kept); }
        assert_eq!(renamed("for (i in 0...v1.length) o.v1 = { v1: v1 };", &[("v1".to_string(), "list".to_string())].into()), "for (i in 0...list.length) o.v1 = { v1: list };");
    }

    #[test]
    fn a_value_set_where_it_is_read_is_a_local() {
        let mut s = "var a = self.makeInt(0);\nvar b = self.makeInt(0);\nfunction f() {\n\ta.set(1);\n\tb.set(a.get());\n}\nfunction g() {\n\treturn b.get();\n}\n".to_string();
        let mut f = ["a.set(0);\nx();".to_string(), "a.set(3);\nif (a.get() > 2) a.set(4);".to_string()];
        values(&mut s, &mut f);
        assert_eq!(s, "var b = self.makeInt(0);\nfunction f() {\n\tvar a = 1;\n\tb.set(a);\n}\nfunction g() {\n\treturn b.get();\n}\n");
        assert_eq!(f, ["x();".to_string(), "var a = 3;\nif (a > 2) a = 4;".to_string()]);
        // (one another function changes meanwhile stays)
        let mut s = "var a = self.makeInt(0);\nfunction f() {\n\ta.set(1);\n\tg();\n\treturn a.get();\n}\nfunction g() {\n\ta.set(2);\n}\n".to_string();
        let was = s.clone();
        values(&mut s, &mut []);
        assert_eq!(s, was);
    }

    #[test]
    fn two_listeners_for_one_thing_stay_two() {
        let t = |on: &str| format!("function initialize() {{\n\tself.addEventListener(E.HIT, one);\n\tself.addEventListener({on}, two);\n}}\nfunction one(?arg0) {{\n\tgo();\n}}\nfunction two(?arg0) {{\n\tgo();\n}}\n");
        let (mut same, mut other) = (t("E.HIT"), t("E.LAND"));
        merged(&mut same, &mut []);
        merged(&mut other, &mut []);
        assert!(same.contains("function two("), "{same}");
        assert!(!other.contains("two"), "{other}");
    }

    #[test]
    fn a_function_run_once_keeps_what_it_may_be_handed() {
        let t = |body: &str| format!("function update() {{\n\tgo();\n}}\nfunction go(?foe) {{\n\t{body}\n}}\n");
        let (mut plain, mut reads) = (t("a();"), t("a(foe);"));
        inlined(&mut plain, &mut []);
        inlined(&mut reads, &mut []);
        assert_eq!((plain.as_str(), reads), ("function update() {\n\ta();\n}\n", t("a(foe);")));
    }

    #[test]
    fn a_counter_not_done_is_under_its_length() {
        let mut s = "var t_length = self.makeInt(0);\nvar t_elapsed = self.makeInt(0);\nfunction t_new(?frames) { t_length.set(frames == null ? 0 : Std.int(frames)); t_elapsed.set(0); }\nfunction t_get_completed() { return t_elapsed.get() >= t_length.get(); }\nfunction f() {\n\tt_new(3);\n\tif (!t_get_completed()) a();\n}\n".to_string();
        frame_timers(&mut s, &mut []);
        assert!(s.contains("if (t.get() < 3) a();"), "{s}");
    }
}

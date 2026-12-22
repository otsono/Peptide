//! calls in written code, found and split by their brackets

/// each call of a function by its bare name, replaced by what `f` makes of its arguments (none: left
/// as it is), the calls inside its arguments first
pub fn calls(code: &str, name: &str, f: &mut dyn FnMut(&[String]) -> Option<String>) -> String {
    let b = code.as_bytes();
    let mut out = String::new();
    let mut at = 0;
    let key = format!("{name}(");
    while let Some(i) = code[at..].find(&key).map(|i| i + at) {
        let before = i.checked_sub(1).map(|j| b[j]);
        let own = !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.') && !code[..i].ends_with("function ");
        let start = i + key.len();
        let Some((args, end)) = own.then(|| split_args(code, start)).flatten() else { out.push_str(&code[at..start]); at = start; continue };
        out.push_str(&code[at..i]);
        let args: Vec<String> = args.iter().map(|a| calls(a, name, f)).collect();
        match f(&args) { Some(t) => out.push_str(&t), None => out.push_str(&format!("{key}{})", args.join(", "))) }
        at = end;
    }
    out.push_str(&code[at..]);
    out
}

/// the arguments from just past a call's opening bracket, and where the call ends
pub fn split_args(code: &str, start: usize) -> Option<(Vec<String>, usize)> {
    let b = code.as_bytes();
    let (mut i, mut depth, mut from) = (start, 0, start);
    let mut out = Vec::new();
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'') => { i += 1; while i < b.len() && b[i] != q { if b[i] == b'\\' { i += 1 } i += 1 } }
            b'(' | b'[' | b'{' => depth += 1,
            b')' if depth == 0 => {
                if i > from || !out.is_empty() { out.push(code[from..i].trim().to_string()); }
                return Some((out, i + 1));
            }
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => { out.push(code[from..i].trim().to_string()); from = i + 1; }
            _ => {}
        }
        i += 1;
    }
    None
}

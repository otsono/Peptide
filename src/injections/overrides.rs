//! overrides: an injection's script replacing a function of the game, written as Haxe writes it.
//!
//! ```haxe
//! #if fraymakers
//! class HalfDamage extends some.game.Fighter {
//!   override function takeDamage(amount) {
//!     return super.takeDamage(amount / 2);
//!   }
//! }
//! #end
//! ```
//!
//! the script language runs no classes, and the game has to be patched before any script runs.
//! so Peptide reads the class here, without running it, and does two things with it:
//!
//! - it tells the patcher which function to put an override point in (`Override`)
//! - it rewrites the class, in the script's text, into a plain function kept under a name the
//!   override point looks up and calls
//!
//! inside the body `self` is the object, the arguments have the names the script gave them, and
//! `super.takeDamage(...)` runs the game's own function.
//!
//! `#if fraymakers`, `#if ssf2`, `#else` and `#end` keep lines for one engine only, since a
//! class of one game is not a class of the other.
//!
//! `import some.game.Thing;` gives the script that class of the game under its short name
//! (`Thing`), for its static members and `new Thing(...)`. it is read here for the same reason:
//! the game is handed its classes before any script runs.

/// the most arguments an overridden function can take
pub const MOST_ARGS: usize = 6;

/// one function of the game a script overrides
#[derive(Debug, Clone, PartialEq)]
pub struct Override {
    /// the game's class, as the script wrote it after `extends`
    pub class: String,
    pub function: String,
    pub args: Vec<String>,
}

impl Override {
    /// the name the script's body is kept under, and the override point looks up
    pub fn key(&self) -> String {
        kept_as(&self.class, &self.function)
    }
}

/// a script ready for one engine: its text with every class rewritten, and what it overrides
#[derive(Debug)]
pub struct Translated {
    pub script: String,
    pub overrides: Vec<Override>,
    /// the game's classes the script imports, by full name
    pub imports: Vec<String>,
}

pub fn translate(script: &str, engine: &str) -> Result<Translated, String> {
    let (text, imports) = without_imports(&for_engine(script, engine)?, engine);
    let mut out = String::new();
    let mut overrides = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = find_word(rest, "class") {
        out.push_str(&rest[..at]);
        let class = read_class(&rest[at..])?;
        for function in &class.functions {
            out.push_str(&registration(&class.extends, function));
            overrides.push(Override { class: class.extends.clone(), function: function.name.clone(), args: function.args.clone() });
        }
        rest = &rest[at + class.length..];
    }
    out.push_str(rest);
    Ok(Translated { script: out, overrides, imports })
}

// ---- import ----

/// the name a script uses for an imported class: the last part of its full name
pub fn short_name(class: &str) -> &str {
    class.rsplit('.').next().unwrap_or(class)
}

/// the script without its `import` lines, and the classes they named. on fraymakers the
/// patcher hands each class to the interpreter, so the line goes; on ssf2 the interpreter can
/// look a class up itself, so the line becomes that.
fn without_imports(script: &str, engine: &str) -> (String, Vec<String>) {
    let mut imports = Vec::new();
    let lines: Vec<String> = script.lines().map(|line| {
        let Some(class) = line.trim().strip_prefix("import ").and_then(|rest| rest.trim().strip_suffix(';')) else {
            return line.to_string();
        };
        let class = class.trim();
        imports.push(class.to_string());
        match engine {
            "ssf2" => format!("{} = lookup(\"{class}\");", short_name(class)),
            _ => String::new(),
        }
    }).collect();
    (lines.join("\n"), imports)
}

// ---- #if / #else / #end ----

/// the lines of `script` meant for `engine`. a dropped line is left empty, so a script error
/// still names the line the author wrote.
fn for_engine(script: &str, engine: &str) -> Result<String, String> {
    let mut kept = Vec::new();
    let mut keeping: Vec<bool> = Vec::new();   // one per open #if
    for (number, line) in script.lines().enumerate() {
        let word = line.trim();
        if let Some(name) = word.strip_prefix("#if ") {
            keeping.push(name.trim() == engine);
            kept.push("");
        } else if word == "#else" {
            let open = keeping.last_mut().ok_or_else(|| format!("line {}: #else with no #if", number + 1))?;
            *open = !*open;
            kept.push("");
        } else if word == "#end" {
            keeping.pop().ok_or_else(|| format!("line {}: #end with no #if", number + 1))?;
            kept.push("");
        } else if keeping.iter().all(|k| *k) {
            kept.push(line);
        } else {
            kept.push("");
        }
    }
    if !keeping.is_empty() {
        return Err("an #if is never closed with #end".into());
    }
    Ok(kept.join("\n"))
}

// ---- reading a class ----

struct Class {
    extends: String,
    functions: Vec<Function>,
    /// how much of the text the class takes up, to its closing brace
    length: usize,
}

struct Function {
    name: String,
    args: Vec<String>,
    body: String,
}

/// `text` starts at the word `class`
fn read_class(text: &str) -> Result<Class, String> {
    let open = text.find('{').ok_or("a class has no body")?;
    let header: Vec<&str> = text[..open].split_whitespace().collect();
    let name = header.get(1).copied().unwrap_or("?");
    let extends = match header.as_slice() {
        [_, _, "extends", game_class] => game_class.to_string(),
        _ => return Err(format!("class {name} must be written `class {name} extends <the game's class>`")),
    };
    let close = open + matching_brace(&text[open..]).ok_or_else(|| format!("class {name} is never closed"))?;
    let functions = read_functions(name, &text[open + 1..close])?;
    Ok(Class { extends, functions, length: close + 1 })
}

fn read_functions(class: &str, body: &str) -> Result<Vec<Function>, String> {
    let mut functions = Vec::new();
    let mut rest = body;
    while let Some(at) = find_word(rest, "function") {
        if !is_blank_code(&rest[..at], &["override", "public", "private"]) {
            return Err(format!("class {class} can hold override functions only"));
        }
        if find_word(&rest[..at], "override").is_none() {
            return Err(format!("class {class}: a function here must be an `override function`"));
        }
        let after = &rest[at + "function".len()..];
        let open_args = after.find('(').ok_or("a function has no ( after its name")?;
        let close_args = after.find(')').ok_or("a function's arguments are never closed")?;
        let name = after[..open_args].trim().to_string();
        let args = argument_names(&after[open_args + 1..close_args]);
        if args.len() > MOST_ARGS {
            return Err(format!("{class}.{name} takes {} arguments: an override can take {MOST_ARGS}", args.len()));
        }
        let open_body = close_args + after[close_args..].find('{').ok_or_else(|| format!("{name} has no body"))?;
        let close_body = open_body + matching_brace(&after[open_body..]).ok_or_else(|| format!("{name} is never closed"))?;
        functions.push(Function { name, args, body: after[open_body + 1..close_body].to_string() });
        rest = &after[close_body + 1..];
    }
    if !is_blank_code(rest, &[]) {
        return Err(format!("class {class} can hold override functions only"));
    }
    Ok(functions)
}

/// `amount:Float, ?by` gives `amount`, `by`
fn argument_names(list: &str) -> Vec<String> {
    list.split(',')
        .map(|arg| arg.split(':').next().unwrap_or("").trim().trim_start_matches('?').to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

// ---- what a class becomes in the script ----

/// the name one overriding function is kept under in the script, which the override point in
/// the game looks up: `some.game.Fighter` + `takeDamage` is `__ov_some_game_Fighter_takeDamage`
fn kept_as(game_class: &str, function: &str) -> String {
    let plain: String = format!("{game_class}_{function}").chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("__ov_{plain}")
}

/// one overriding function as the script keeps it: a function under that name, handed the
/// object, the game's own function, and the arguments. `super.name(...)` is a call of the
/// game's own function, nothing in between.
fn registration(game_class: &str, function: &Function) -> String {
    let taken: Vec<&str> = ["self", "__original"].into_iter().chain(function.args.iter().map(String::as_str)).collect();
    let body = function.body.replace(&format!("super.{}(", function.name), "__original(");
    let body = without_last_return(&body);
    format!("{} = function({}) {{{body}}};", kept_as(game_class, &function.name), taken.join(", "))
}

/// a body that ends `return x;` ends `x;` instead. a function gives back its last value either
/// way, and the script language's `return` is the slow way to say so: it costs about as much as
/// the rest of a small override put together. a `return` further up is left as it is.
fn without_last_return(body: &str) -> String {
    let Some(at) = last_statement(body) else { return body.to_string() };
    let statement = &body[at..];
    match find_word(statement, "return") {
        Some(0) => format!("{}{}", &body[..at], &statement["return".len()..]),
        _ => body.to_string(),
    }
}

/// where the last statement of `body` starts, if the body ends with one closed by `;`
fn last_statement(body: &str) -> Option<usize> {
    if !body.trim_end().ends_with(';') {
        return None;
    }
    let mut depth = 0;
    let mut starts = vec![0];      // where each statement at the body's own level starts
    for (at, c) in code_chars(body) {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => {
                depth -= 1;
                // a block closed at the body's own level ends a statement too (an `if`, a loop)
                if depth == 0 && c == '}' {
                    starts.push(at + 1);
                }
            }
            ';' if depth == 0 => starts.push(at + 1),
            _ => {}
        }
    }
    // the last entry is past the final `;`: the statement before it is the last one
    let start = *starts.iter().rev().nth(1)?;
    let blank = body[start..].len() - body[start..].trim_start().len();
    Some(start + blank)
}

// ---- finding things in code, past its strings and comments ----

/// where the brace opening `text` is closed
fn matching_brace(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (at, c) in code_chars(text) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// where `word` stands as a whole word of the code
fn find_word(text: &str, word: &str) -> Option<usize> {
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    code_chars(text).map(|(at, _)| at).find(|&at| {
        text[at..].starts_with(word)
            && !text[..at].chars().next_back().is_some_and(is_name)
            && !text[at + word.len()..].chars().next().is_some_and(is_name)
    })
}

/// whether the code in `text` is nothing but white space and the `allowed` words
fn is_blank_code(text: &str, allowed: &[&str]) -> bool {
    let code: String = code_chars(text).map(|(_, c)| c).collect();
    code.split_whitespace().all(|word| allowed.contains(&word))
}

/// every character of `text` that is code: not inside a string or a comment
fn code_chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || loop {
        let (at, c) = chars.next()?;
        let next = chars.peek().map(|(_, n)| *n);
        match (c, next) {
            ('/', Some('/')) => {
                for (_, skipped) in chars.by_ref() {
                    if skipped == '\n' {
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                let mut last = ' ';
                for (_, skipped) in chars.by_ref() {
                    if last == '*' && skipped == '/' {
                        break;
                    }
                    last = skipped;
                }
            }
            ('"', _) | ('\'', _) => {
                while let Some((_, inside)) = chars.next() {
                    if inside == '\\' {
                        chars.next();
                    } else if inside == c {
                        break;
                    }
                }
            }
            _ => return Some((at, c)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = r#"
var before = 1;
#if fraymakers
class HalfDamage extends game.Fighter {
  // a brace in a comment } and in a string "}" are not the class's own
  override function takeDamage(amount:Float, ?by) {
    return super.takeDamage(amount / 2, by);
  }
}
#else
var other = 2;
#end
var after = 3;
"#;

    #[test]
    fn a_class_becomes_a_registration_and_names_its_override() {
        let t = translate(SCRIPT, "fraymakers").unwrap();
        assert_eq!(t.overrides, vec![Override { class: "game.Fighter".into(), function: "takeDamage".into(), args: vec!["amount".into(), "by".into()] }]);
        assert_eq!(t.overrides[0].key(), "__ov_game_Fighter_takeDamage");
        assert!(t.script.contains("__ov_game_Fighter_takeDamage = function(self, __original, amount, by) {"), "{}", t.script);
        assert!(t.script.contains("\n     __original(amount / 2, by);"), "{}", t.script);
        assert!(!t.script.contains("return"), "{}", t.script);
        assert!(t.script.contains("var before = 1;") && t.script.contains("var after = 3;"));
        assert!(!t.script.contains("class") && !t.script.contains("var other"));
    }

    #[test]
    fn the_other_engine_gets_the_else_lines_on_their_own_line_numbers() {
        let t = translate(SCRIPT, "ssf2").unwrap();
        assert!(t.overrides.is_empty());
        assert_eq!(t.script.lines().nth(10), Some("var other = 2;"));
    }

    #[test]
    fn an_import_names_a_class_and_keeps_its_line() {
        let script = "var a = 1;\nimport some.game.Thing;\nvar b = Thing.count;";
        let fray = translate(script, "fraymakers").unwrap();
        assert_eq!(fray.imports, vec!["some.game.Thing"]);
        assert_eq!(fray.script, "var a = 1;\n\nvar b = Thing.count;");
        let ssf2 = translate(script, "ssf2").unwrap();
        assert_eq!(ssf2.script.lines().nth(1), Some("Thing = lookup(\"some.game.Thing\");"));
    }

    #[test]
    fn only_a_return_that_ends_the_body_is_dropped() {
        let early = "if (a) { return 1; } return f({ x: 2 });";
        assert_eq!(without_last_return(early), "if (a) { return 1; }  f({ x: 2 });");
        let inside = "if (a) { return 1; }";
        assert_eq!(without_last_return(inside), inside);
        let none = "count += 1; f();";
        assert_eq!(without_last_return(none), none);
    }

    #[test]
    fn a_class_that_is_more_than_overrides_is_refused() {
        let plain = translate("class A extends B { function f() {} }", "ssf2").unwrap_err();
        assert!(plain.contains("override function"), "{plain}");
        let field = translate("class A extends B { var x = 1; }", "ssf2").unwrap_err();
        assert!(field.contains("override functions only"), "{field}");
        let alone = translate("class A { }", "ssf2").unwrap_err();
        assert!(alone.contains("extends"), "{alone}");
    }
}

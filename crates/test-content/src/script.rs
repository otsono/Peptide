//! the scripts Fraymakers content is written in (hscript), read and run with nothing installed.
//! `parse` refuses what the language refuses, so a script that parses here loads there; `Script`
//! runs one on objects a test makes, enough of the language's own library with it for the rules
//! the converter writes. what it does not know is a fault, never a quiet nothing.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

// ─── reading ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Tok { Name(String), Num(f64), Str(String), Regex, Op(&'static str), End }

/// one expression: everything is one, a block and a loop included
#[derive(Debug)]
pub enum Expr {
    Num(f64), Str(String), Name(String), Regex,
    Field(Box<Expr>, String), Index(Box<Expr>, Box<Expr>), Call(Box<Expr>, Vec<Expr>), New(String, Vec<Expr>),
    Unary(&'static str, Box<Expr>), Step { by: f64, before: bool, of: Box<Expr> },
    Binary(&'static str, Box<Expr>, Box<Expr>), Set(&'static str, Box<Expr>, Box<Expr>), Pick(Box<Expr>, Box<Expr>, Box<Expr>),
    Array(Vec<Expr>), Map(Vec<(Expr, Expr)>), Object(Vec<(String, Expr)>), Function(Rc<Function>),
    Block(Vec<Expr>), Var(Vec<(String, Option<Expr>)>), If(Box<Expr>, Box<Expr>, Option<Box<Expr>>),
    While { test: Box<Expr>, body: Box<Expr>, first: bool }, For(String, Box<Expr>, Box<Expr>),
    Switch(Box<Expr>, Vec<(Vec<Expr>, Vec<Expr>)>, Option<Vec<Expr>>),
    Return(Option<Box<Expr>>), Break, Continue, Throw(Box<Expr>), Try(Box<Expr>, String, Box<Expr>), Paren(Box<Expr>),
}

#[derive(Debug)]
pub struct Function { pub name: Option<String>, pub takes: Vec<Param>, pub body: Expr }

#[derive(Debug)]
pub struct Param { pub name: String, pub optional: bool, pub default: Option<Expr> }

const KEYWORDS: &[&str] = &["break", "continue", "switch", "case", "default", "function", "return", "var", "if", "else", "while", "for", "do", "new", "try", "catch",
    "throw", "in", "class", "static", "import", "package", "extends", "implements", "public", "private", "inline", "macro", "override", "dynamic", "abstract", "cast",
    "typedef", "enum", "untyped", "using", "interface", "operator", "overload", "final", "extern"];
// (longest first, so `>>=` is not read as `>` `>=`)
const OPS: &[&str] = &[">>>=", ">>>", "...", "<<=", ">>=", "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "=>", "->", "<<", ">>",
    "??", "?.", "+", "-", "*", "/", "%", "=", "<", ">", "!", "~", "&", "|", "^", "?", ":", ";", ",", ".", "(", ")", "[", "]", "{", "}"];

fn tokens(text: &str) -> Result<Vec<(Tok, usize)>, String> {
    let c: Vec<char> = text.chars().collect();
    let (mut i, mut line, mut out) = (0, 1, Vec::new());
    let word = |ch: char| ch.is_ascii_alphanumeric() || ch == '_';
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied().unwrap_or('\0');
        if ch == '\n' { line += 1; i += 1; continue }
        if ch.is_whitespace() { i += 1; continue }
        if ch == '/' && next == '/' { while i < c.len() && c[i] != '\n' { i += 1 } continue }
        if ch == '/' && next == '*' {
            let from = line;
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') { line += (c[i] == '\n') as usize; i += 1 }
            if i + 1 >= c.len() { return Err(format!("line {from}: a comment that never ends")) }
            i += 2;
            continue;
        }
        let at = line;
        if ch == '"' || ch == '\'' {
            let mut s = String::new();
            i += 1;
            loop {
                let Some(&d) = c.get(i) else { return Err(format!("line {at}: a text that never ends")) };
                i += 1;
                if d == ch { break }
                line += (d == '\n') as usize;
                if d != '\\' { s.push(d); continue }
                let e = c.get(i).copied().unwrap_or('\0');
                i += 1;
                match e {
                    'n' => s.push('\n'), 't' => s.push('\t'), 'r' => s.push('\r'), '"' | '\'' | '\\' | '/' => s.push(e),
                    'u' => {
                        let hex: String = c[i.min(c.len())..(i + 4).min(c.len())].iter().collect();
                        s.push(u32::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 4).and_then(char::from_u32).ok_or(format!("line {at}: \\u{hex} is no character"))?);
                        i += 4;
                    }
                    _ => return Err(format!("line {at}: `\\{e}` is not an escape")),
                }
            }
            out.push((Tok::Str(s), at));
            continue;
        }
        if ch == '~' && next == '/' {
            i += 2;
            while c.get(i).is_some_and(|d| *d != '/' && *d != '\n') { i += if c[i] == '\\' { 2 } else { 1 } }
            if c.get(i) != Some(&'/') { return Err(format!("line {at}: a pattern that never ends")) }
            i += 1;
            while c.get(i).is_some_and(|d| d.is_ascii_lowercase()) { i += 1 }
            out.push((Tok::Regex, at));
            continue;
        }
        if ch.is_ascii_digit() || (ch == '.' && next.is_ascii_digit()) {
            let from = i;
            if ch == '0' && (next == 'x' || next == 'X') {
                i += 2;
                while c.get(i).is_some_and(|d| d.is_ascii_hexdigit()) { i += 1 }
                let hex: String = c[from + 2..i].iter().collect();
                out.push((Tok::Num(u32::from_str_radix(&hex, 16).map_err(|_| format!("line {at}: 0x{hex} is no whole number"))? as i32 as f64), at));
            } else {
                while c.get(i).is_some_and(|d| d.is_ascii_digit()) { i += 1 }
                // (`0...3` is a range, not `0.` and two dots)
                if c.get(i) == Some(&'.') && c.get(i + 1) != Some(&'.') && !c.get(i + 1).is_some_and(|d| d.is_ascii_alphabetic()) { i += 1; while c.get(i).is_some_and(|d| d.is_ascii_digit()) { i += 1 } }
                if matches!(c.get(i), Some('e' | 'E')) {
                    i += 1;
                    if matches!(c.get(i), Some('+' | '-')) { i += 1 }
                    while c.get(i).is_some_and(|d| d.is_ascii_digit()) { i += 1 }
                }
                let n: String = c[from..i].iter().collect();
                out.push((Tok::Num(n.parse().map_err(|_| format!("line {at}: {n} is no number"))?), at));
            }
            if c.get(i).is_some_and(|d| word(*d)) { return Err(format!("line {at}: a name cannot start with a digit")) }
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let from = i;
            while c.get(i).is_some_and(|d| word(*d)) { i += 1 }
            out.push((Tok::Name(c[from..i].iter().collect()), at));
            continue;
        }
        let rest: String = c[i..(i + 4).min(c.len())].iter().collect();
        let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) else { return Err(format!("line {at}: unexpected `{ch}`")) };
        out.push((Tok::Op(op), at));
        i += op.len();
    }
    out.push((Tok::End, line));
    Ok(out)
}

/// a script's statements, or the line of the first thing the language does not take
pub fn parse(text: &str) -> Result<Vec<Expr>, String> {
    let mut p = Parser { toks: tokens(text)?, at: 0 };
    let mut out = Vec::new();
    while *p.peek() != Tok::End { out.push(p.statement()?) }
    Ok(out)
}

struct Parser { toks: Vec<(Tok, usize)>, at: usize }
type Read<T> = Result<T, String>;

impl Parser {
    fn peek(&self) -> &Tok { &self.toks[self.at].0 }
    fn peek_at(&self, n: usize) -> &Tok { self.toks.get(self.at + n).map_or(&Tok::End, |t| &t.0) }
    fn take(&mut self) -> Tok { let t = self.peek().clone(); if self.at + 1 < self.toks.len() { self.at += 1 } t }
    fn is(&self, op: &str) -> bool { matches!(self.peek(), Tok::Op(o) if *o == op) }
    fn word(&self, w: &str) -> bool { matches!(self.peek(), Tok::Name(n) if n == w) }
    fn eat(&mut self, op: &str) -> bool { let yes = self.is(op); if yes { self.take(); } yes }
    fn eat_word(&mut self, w: &str) -> bool { let yes = self.word(w); if yes { self.take(); } yes }
    fn unexpected<T>(&self, wanted: &str) -> Read<T> {
        let got = match self.peek() { Tok::Name(n) => n.clone(), Tok::Num(n) => n.to_string(), Tok::Str(s) => format!("\"{s}\""), Tok::Regex => "a pattern".into(), Tok::Op(o) => o.to_string(), Tok::End => "the end".into() };
        Err(format!("line {}: `{got}` where {wanted} belongs", self.toks[self.at].1))
    }
    fn need(&mut self, op: &str) -> Read<()> { if self.eat(op) { Ok(()) } else { self.unexpected(&format!("`{op}`")) } }
    fn name(&mut self) -> Read<String> {
        match self.peek() { Tok::Name(n) if !KEYWORDS.contains(&n.as_str()) => { let n = n.clone(); self.take(); Ok(n) } _ => self.unexpected("a name") }
    }

    fn statement(&mut self) -> Read<Expr> {
        // (an empty statement is one only after a block's end, which `ended` takes)
        let e = self.expr()?;
        self.ended(&e)?;
        Ok(e)
    }
    // (a script that is one record, as a fighter's stats are, ends with it)
    fn ended(&mut self, e: &Expr) -> Read<()> { if self.eat(";") || ends_in_block(e) || (*self.peek() == Tok::End && matches!(e, Expr::Object(_))) { Ok(()) } else { self.unexpected("`;`") } }

    fn block(&mut self) -> Read<Expr> {
        self.need("{")?;
        let mut out = Vec::new();
        while !self.eat("}") { if *self.peek() == Tok::End { return self.unexpected("`}`") } out.push(self.statement()?) }
        Ok(Expr::Block(out))
    }

    /// what a function, a test or a loop runs: `{}` there is an empty block, and an empty object anywhere else
    fn runs(&mut self) -> Read<Expr> {
        if self.is("{") && *self.peek_at(1) == Tok::Op("}") { return self.block() }
        self.expr()
    }

    fn kind(&mut self) -> Read<()> {
        self.name()?;
        while self.eat(".") { self.name()?; }
        if self.eat("<") { loop { self.kind()?; if !self.eat(",") { break } } self.need(">")?; }
        if self.eat("->") { self.kind()?; }
        Ok(())
    }

    fn params(&mut self) -> Read<Vec<Param>> {
        self.need("(")?;
        let mut out = Vec::new();
        while !self.is(")") {
            let optional = self.eat("?");
            let name = self.name()?;
            if self.eat(":") { self.kind()?; }
            let default = if self.eat("=") { Some(self.expr()?) } else { None };
            out.push(Param { name, optional: optional || default.is_some(), default });
            if !self.eat(",") { break }
        }
        self.need(")")?;
        Ok(out)
    }

    fn list(&mut self, end: &str) -> Read<Vec<Expr>> {
        let mut out = Vec::new();
        while !self.is(end) { out.push(self.expr()?); if !self.eat(",") { break } }
        self.need(end)?;
        Ok(out)
    }

    fn expr(&mut self) -> Read<Expr> {
        let left = self.pick()?;
        let Tok::Op(op) = self.peek() else { return Ok(left) };
        let op = *op;
        if !matches!(op, "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" | ">>>=") { return Ok(left) }
        if !matches!(left, Expr::Name(_) | Expr::Field(..) | Expr::Index(..)) { return self.unexpected("something to write to before it") }
        self.take();
        Ok(Expr::Set(op, Box::new(left), Box::new(self.expr()?)))
    }

    fn pick(&mut self) -> Read<Expr> {
        let test = self.binary(0)?;
        if !self.eat("?") { return Ok(test) }
        let yes = self.expr()?;
        self.need(":")?;
        Ok(Expr::Pick(Box::new(test), Box::new(yes), Box::new(self.expr()?)))
    }

    fn binary(&mut self, least: u8) -> Read<Expr> {
        let mut left = self.unary()?;
        loop {
            let Tok::Op(op) = self.peek() else { return Ok(left) };
            let op = *op;
            let level = match op { "??" => 1, "||" => 2, "&&" => 3, "..." => 4, "==" | "!=" | "<" | ">" | "<=" | ">=" => 5, "|" | "&" | "^" => 6, "<<" | ">>" | ">>>" => 7, "+" | "-" => 8, "*" | "/" => 9, "%" => 10, _ => return Ok(left) };
            if level <= least { return Ok(left) }
            self.take();
            left = Expr::Binary(op, Box::new(left), Box::new(self.binary(level)?));
        }
    }

    fn unary(&mut self) -> Read<Expr> {
        for op in ["!", "-", "~"] { if self.eat(op) { return Ok(Expr::Unary(op, Box::new(self.unary()?))) } }
        for (op, by) in [("++", 1.0), ("--", -1.0)] { if self.eat(op) { return Ok(Expr::Step { by, before: true, of: Box::new(self.unary()?) }) } }
        let e = self.primary()?;
        self.after(e)
    }

    /// what follows a value: its fields, items, calls
    fn after(&mut self, mut e: Expr) -> Read<Expr> {
        loop {
            // (a block or a loop is over at its end: what follows is another statement)
            if matches!(e, Expr::Block(_) | Expr::If(..) | Expr::For(..) | Expr::While { .. } | Expr::Switch(..) | Expr::Try(..) | Expr::Function(_) | Expr::Var(_) | Expr::Return(_) | Expr::Throw(_)) { return Ok(e) }
            if self.eat(".") {
                let Tok::Name(n) = self.peek().clone() else { return self.unexpected("a field") };
                self.take();
                e = Expr::Field(Box::new(e), n);
            } else if self.eat("(") { e = Expr::Call(Box::new(e), self.list(")")?) }
            else if self.eat("[") { let i = self.expr()?; self.need("]")?; e = Expr::Index(Box::new(e), Box::new(i)) }
            else if self.is("++") || self.is("--") {
                let by = if self.is("++") { 1.0 } else { -1.0 };
                self.take();
                return Ok(Expr::Step { by, before: false, of: Box::new(e) });
            } else { return Ok(e) }
        }
    }

    fn function(&mut self) -> Read<Expr> {
        let name = if self.is("(") { None } else { Some(self.name()?) };
        let takes = self.params()?;
        if self.eat(":") { self.kind()?; }
        Ok(Expr::Function(Rc::new(Function { name, takes, body: self.runs()? })))
    }

    fn arrow(&mut self, takes: Vec<Param>) -> Read<Expr> {
        self.need("->")?;
        let body = self.expr()?;
        // (an arrow answers its expression)
        let body = if matches!(body, Expr::Block(_)) { body } else { Expr::Return(Some(Box::new(body))) };
        Ok(Expr::Function(Rc::new(Function { name: None, takes, body })))
    }

    /// whether the brackets from here close before an arrow
    fn arrow_ahead(&self) -> bool {
        let (mut deep, mut n) = (0, 0);
        loop {
            match self.peek_at(n) { Tok::Op("(") => deep += 1, Tok::Op(")") => { deep -= 1; if deep == 0 { return *self.peek_at(n + 1) == Tok::Op("->") } } Tok::End => return false, _ => {} }
            n += 1;
        }
    }

    fn object(&mut self) -> Read<Expr> {
        self.need("{")?;
        let mut out: Vec<(String, Expr)> = Vec::new();
        while !self.is("}") {
            // (a keyword is a fine key)
            let key = match self.peek().clone() { Tok::Name(n) | Tok::Str(n) => n, _ => return self.unexpected("a key") };
            if out.iter().any(|(k, _)| *k == key) { return self.unexpected("a key the object does not have yet") }
            self.take();
            self.need(":")?;
            out.push((key, self.expr()?));
            if !self.eat(",") { break }
        }
        self.need("}")?;
        Ok(Expr::Object(out))
    }

    fn primary(&mut self) -> Read<Expr> {
        let braced = |p: &mut Parser| -> Read<Expr> { p.need("(")?; let e = p.expr()?; p.need(")")?; Ok(e) };
        match self.peek().clone() {
            Tok::Num(n) => { self.take(); Ok(Expr::Num(n)) }
            Tok::Str(s) => { self.take(); Ok(Expr::Str(s)) }
            Tok::Regex => { self.take(); Ok(Expr::Regex) }
            Tok::Op("(") if self.arrow_ahead() => { let takes = self.params()?; self.arrow(takes) }
            Tok::Op("(") => { self.take(); let e = self.expr()?; if self.eat(":") { self.kind()?; } self.need(")")?; Ok(Expr::Paren(Box::new(e))) }
            Tok::Op("[") => {
                self.take();
                if self.is("]") { self.take(); return Ok(Expr::Array(vec![])) }
                let (mut items, mut pairs) = (Vec::new(), Vec::new());
                while !self.is("]") {
                    let e = self.expr()?;
                    if self.eat("=>") { pairs.push((e, self.expr()?)) } else { items.push(e) }
                    if !self.eat(",") { break }
                }
                self.need("]")?;
                match (items.is_empty(), pairs.is_empty()) { (_, true) => Ok(Expr::Array(items)), (true, _) => Ok(Expr::Map(pairs)), _ => self.unexpected("either pairs or items before it") }
            }
            Tok::Op("{") => match (self.peek_at(1), self.peek_at(2)) {
                (Tok::Op("}"), _) => { self.take(); self.take(); Ok(Expr::Object(vec![])) }
                (Tok::Name(_) | Tok::Str(_), Tok::Op(":")) => self.object(),
                _ => self.block(),
            },
            Tok::Name(n) => match n.as_str() {
                "var" => {
                    self.take();
                    let mut out = Vec::new();
                    loop {
                        let name = self.name()?;
                        if self.eat(":") { self.kind()?; }
                        out.push((name, if self.eat("=") { Some(self.expr()?) } else { None }));
                        if !self.eat(",") { return Ok(Expr::Var(out)) }
                    }
                }
                "function" => { self.take(); self.function() }
                "if" => {
                    self.take();
                    let test = braced(self)?;
                    let yes = self.runs()?;
                    if self.is(";") && matches!(self.peek_at(1), Tok::Name(n) if n == "else") { self.take(); }
                    let no = if self.eat_word("else") { Some(Box::new(self.runs()?)) } else { None };
                    Ok(Expr::If(Box::new(test), Box::new(yes), no))
                }
                "while" => { self.take(); let test = braced(self)?; Ok(Expr::While { test: Box::new(test), body: Box::new(self.runs()?), first: true }) }
                "do" => {
                    self.take();
                    let body = self.runs()?;
                    if !matches!(body, Expr::Block(_)) { self.need(";")? }
                    if !self.eat_word("while") { return self.unexpected("`while`") }
                    Ok(Expr::While { test: Box::new(braced(self)?), body: Box::new(body), first: false })
                }
                "for" => {
                    self.take();
                    self.need("(")?;
                    let name = self.name()?;
                    if !self.eat_word("in") { return self.unexpected("`in`") }
                    let over = self.expr()?;
                    self.need(")")?;
                    Ok(Expr::For(name, Box::new(over), Box::new(self.runs()?)))
                }
                "switch" => {
                    self.take();
                    let of = braced(self)?;
                    self.need("{")?;
                    let (mut cases, mut other) = (Vec::new(), None);
                    while !self.eat("}") {
                        let values = if self.eat_word("default") { None } else if self.eat_word("case") {
                            let mut v = vec![self.expr()?];
                            while self.eat(",") { v.push(self.expr()?) }
                            Some(v)
                        } else { return self.unexpected("`case`") };
                        if other.is_some() { return self.unexpected("the end of a switch whose `default` was its last") }
                        self.need(":")?;
                        let mut body = Vec::new();
                        while !(self.word("case") || self.word("default") || self.is("}")) { body.push(self.statement()?) }
                        match values { Some(v) => cases.push((v, body)), None => other = Some(body) }
                    }
                    Ok(Expr::Switch(Box::new(of), cases, other))
                }
                "return" => { self.take(); if self.is(";") || self.is("}") { return Ok(Expr::Return(None)) } Ok(Expr::Return(Some(Box::new(self.expr()?)))) }
                "break" => { self.take(); Ok(Expr::Break) }
                "continue" => { self.take(); Ok(Expr::Continue) }
                "throw" => { self.take(); Ok(Expr::Throw(Box::new(self.expr()?))) }
                "try" => {
                    self.take();
                    let body = self.runs()?;
                    if self.is(";") { self.take(); }
                    if !self.eat_word("catch") { return self.unexpected("`catch`") }
                    self.need("(")?;
                    let name = self.name()?;
                    if self.eat(":") { self.kind()?; }
                    self.need(")")?;
                    Ok(Expr::Try(Box::new(body), name, Box::new(self.runs()?)))
                }
                "new" => {
                    self.take();
                    let mut name = self.name()?;
                    while self.eat(".") { name = self.name()?; }
                    if self.eat("<") { self.kind()?; while self.eat(",") { self.kind()?; } self.need(">")?; }
                    self.need("(")?;
                    Ok(Expr::New(name, self.list(")")?))
                }
                _ => {
                    let name = self.name()?;
                    if self.is("->") { return self.arrow(vec![Param { name, optional: false, default: None }]) }
                    Ok(Expr::Name(name))
                }
            },
            _ => self.unexpected("a value"),
        }
    }
}

/// whether a statement is over without its `;`: only one that ends in a block is
fn ends_in_block(e: &Expr) -> bool {
    match e {
        Expr::Block(_) | Expr::Switch(..) => true,
        Expr::Function(f) => ends_in_block(&f.body),
        Expr::Var(v) => v.last().and_then(|(_, e)| e.as_ref()).is_some_and(ends_in_block),
        Expr::If(_, yes, no) => ends_in_block(no.as_ref().unwrap_or(yes)),
        Expr::While { body, first, .. } => *first && ends_in_block(body),
        Expr::For(_, _, body) | Expr::Try(_, _, body) => ends_in_block(body),
        Expr::Binary(_, _, e) | Expr::Set(_, _, e) | Expr::Unary(_, e) | Expr::Pick(_, _, e) | Expr::Throw(e) => ends_in_block(e),
        Expr::Return(e) => e.as_ref().is_some_and(|e| ends_in_block(e)),
        _ => false,
    }
}

// ─── checking ───────────────────────────────────────────────────────────────

/// how many arguments a function takes, at least and at most (none where that is not known)
pub type Takes = Option<(usize, usize)>;

fn takes(f: &Function) -> Takes { Some((f.takes.iter().filter(|p| !p.optional).count(), f.takes.len())) }

/// the names a script declares at its top, which each of its functions and the code on its frames sees
pub fn declared(all: &[Expr]) -> BTreeMap<String, Takes> {
    let mut out = BTreeMap::new();
    for e in all { match e {
        Expr::Function(f) => { if let Some(n) = &f.name { out.insert(n.clone(), takes(f)); } }
        Expr::Var(v) => for (n, _) in v { out.insert(n.clone(), None); },
        _ => {}
    } }
    out
}

/// what a script reads by a name nothing declares there, and its calls of its own functions with
/// more or fewer arguments than they take. `outside` answers for the names it does not declare
/// itself: none for one that is not there
pub fn faults(all: &[Expr], outside: &dyn Fn(&str) -> Option<Takes>) -> Vec<String> {
    let mut c = Check { scopes: vec![declared(all)], outside, at: vec![], out: vec![] };
    for e in all { c.expr(e) }
    c.out
}

struct Check<'a> { scopes: Vec<BTreeMap<String, Takes>>, outside: &'a dyn Fn(&str) -> Option<Takes>, at: Vec<String>, out: Vec<String> }

impl Check<'_> {
    fn find(&self, name: &str) -> Option<Takes> { self.scopes.iter().rev().find_map(|s| s.get(name).copied()).or_else(|| (self.outside)(name)) }
    // (the top's names are all known from the start: `declared`)
    fn add(&mut self, name: &str, t: Takes) { if self.scopes.len() > 1 { self.scopes.last_mut().unwrap().insert(name.into(), t); } }
    fn say(&mut self, what: String) { let at = self.at.last().map_or(String::new(), |f| format!("in {f}: ")); self.out.push(at + &what) }
    fn name(&mut self, n: &str) { if !matches!(n, "null" | "true" | "false") && self.find(n).is_none() { self.say(format!("nothing is named {n}")) } }
    fn inside(&mut self, names: &[&str], run: impl FnOnce(&mut Self)) {
        self.scopes.push(names.iter().map(|n| (n.to_string(), None)).collect());
        run(self);
        self.scopes.pop();
    }
    fn all<'e>(&mut self, list: impl IntoIterator<Item = &'e Expr>) { for e in list { self.expr(e) } }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Num(_) | Expr::Str(_) | Expr::Regex | Expr::Break | Expr::Continue | Expr::Return(None) => {}
            Expr::Name(n) => self.name(n),
            Expr::New(n, given) => { self.name(n); self.all(given) }
            Expr::Call(f, given) => {
                self.expr(f);
                self.all(given);
                let Expr::Name(n) = &**f else { return };
                if let Some(Some((least, most))) = self.find(n) {
                    if !(least..=most).contains(&given.len()) { self.say(format!("{n} is handed {} arguments and takes {least} to {most}", given.len())) }
                }
            }
            Expr::Field(e, _) | Expr::Unary(_, e) | Expr::Step { of: e, .. } | Expr::Return(Some(e)) | Expr::Throw(e) | Expr::Paren(e) => self.expr(e),
            Expr::Index(a, b) | Expr::Binary(_, a, b) | Expr::Set(_, a, b) | Expr::While { test: a, body: b, .. } => { self.expr(a); self.expr(b) }
            Expr::Pick(a, b, c) => { self.expr(a); self.expr(b); self.expr(c) }
            Expr::If(a, b, c) => { self.expr(a); self.expr(b); self.all(c.as_deref()) }
            Expr::Array(l) => self.all(l),
            Expr::Map(l) => for (k, v) in l { self.expr(k); self.expr(v) },
            Expr::Object(l) => self.all(l.iter().map(|(_, v)| v)),
            Expr::Block(l) => self.inside(&[], |c| c.all(l)),
            Expr::Var(l) => for (n, v) in l { self.all(v); self.add(n, None) },
            Expr::For(n, over, body) => { self.expr(over); self.inside(&[n], |c| c.expr(body)) }
            Expr::Try(body, n, caught) => { self.expr(body); self.inside(&[n], |c| c.expr(caught)) }
            Expr::Switch(of, cases, other) => {
                self.expr(of);
                for (values, body) in cases { self.all(values); self.inside(&[], |c| c.all(body)) }
                self.inside(&[], |c| c.all(other.iter().flatten()));
            }
            Expr::Function(f) => {
                if let Some(n) = &f.name { self.add(n, takes(f)); self.at.push(n.clone()) }
                self.all(f.takes.iter().filter_map(|p| p.default.as_ref()));
                self.inside(&f.takes.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), |c| c.expr(&f.body));
                if f.name.is_some() { self.at.pop(); }
            }
        }
    }
}

// ─── running ────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub enum Value {
    Null, Bool(bool), Num(f64), Str(Rc<str>),
    Array(Rc<RefCell<Vec<Value>>>), Object(Rc<RefCell<BTreeMap<String, Value>>>), Map(Rc<RefCell<BTreeMap<String, Value>>>),
    Function(Rc<Closure>), Native(Rc<Native>),
    /// a set of constants, each its own name (`CState.STAND` is "STAND")
    Names,
}
pub struct Closure { made: Rc<Function>, scope: Rc<Scope> }
type Native = dyn Fn(&[Value]) -> Result<Value, String>;
struct Scope { vars: RefCell<HashMap<String, Value>>, out: Option<Rc<Scope>> }
enum Stop { Break, Continue, Return(Value), Thrown(Value) }
type Run<T = Value> = Result<T, Stop>;

fn fault<T>(what: impl Into<String>) -> Run<T> { Err(Stop::Thrown(Value::str(&what.into()))) }

impl Value {
    pub fn str(s: &str) -> Value { Value::Str(s.into()) }
    pub fn array(v: Vec<Value>) -> Value { Value::Array(Rc::new(RefCell::new(v))) }
    pub fn object(v: impl IntoIterator<Item = (String, Value)>) -> Value { Value::Object(Rc::new(RefCell::new(v.into_iter().collect()))) }
    pub fn native(f: impl Fn(&[Value]) -> Result<Value, String> + 'static) -> Value { Value::Native(Rc::new(f)) }
    pub fn num(&self) -> Result<f64, String> { if let Value::Num(n) = self { Ok(*n) } else { Err(format!("{} is no number", self.text())) } }
    /// as the language writes it out
    pub fn text(&self) -> String {
        match self {
            Value::Null => "null".into(), Value::Bool(b) => b.to_string(), Value::Num(n) => n.to_string(), Value::Str(s) => s.to_string(),
            Value::Array(a) => format!("[{}]", a.borrow().iter().map(Value::text).collect::<Vec<_>>().join(",")),
            Value::Object(o) | Value::Map(o) => format!("{{{}}}", o.borrow().iter().map(|(k, v)| format!("{k}: {}", if matches!(v, Value::Object(_) | Value::Function(_)) { "..".into() } else { v.text() })).collect::<Vec<_>>().join(", ")),
            Value::Function(_) | Value::Native(_) => "function".into(), Value::Names => "constants".into(),
        }
    }
    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true, (Value::Bool(a), Value::Bool(b)) => a == b, (Value::Num(a), Value::Num(b)) => a == b, (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => Rc::ptr_eq(a, b), (Value::Object(a), Value::Object(b)) | (Value::Map(a), Value::Map(b)) => Rc::ptr_eq(a, b),
            (Value::Function(a), Value::Function(b)) => Rc::ptr_eq(a, b), (Value::Native(a), Value::Native(b)) => Rc::ptr_eq(a, b), _ => false,
        }
    }
}

impl Scope {
    fn inside(out: &Rc<Scope>) -> Rc<Scope> { Rc::new(Scope { vars: Default::default(), out: Some(out.clone()) }) }
    fn get(&self, name: &str) -> Option<Value> { self.vars.borrow().get(name).cloned().or_else(|| self.out.as_ref()?.get(name)) }
    fn set(&self, name: &str, v: Value) -> bool {
        if let Some(slot) = self.vars.borrow_mut().get_mut(name) { *slot = v; return true }
        self.out.as_ref().is_some_and(|o| o.set(name, v))
    }
    fn add(&self, name: &str, v: Value) { self.vars.borrow_mut().insert(name.to_string(), v); }
}

/// a script being run: what it says is kept between runs, and its modules see its names
pub struct Script { globals: Rc<Scope> }

impl Default for Script { fn default() -> Self { Self::new() } }

impl Script {
    pub fn new() -> Script {
        let s = Script { globals: Rc::new(Scope { vars: Default::default(), out: None }) };
        let num = |a: &[Value], i: usize| a.get(i).ok_or("a number is missing".to_string()).and_then(Value::num);
        let one = |f: fn(f64) -> f64| Value::native(move |a| Ok(Value::Num(f(num(a, 0)?))));
        let two = |f: fn(f64, f64) -> f64| Value::native(move |a| Ok(Value::Num(f(num(a, 0)?, num(a, 1)?))));
        s.set("Math", Value::object([("PI", Value::Num(std::f64::consts::PI)), ("abs", one(f64::abs)), ("cos", one(f64::cos)), ("sin", one(f64::sin)), ("sqrt", one(f64::sqrt)), ("floor", one(f64::floor)),
            ("ceil", one(f64::ceil)), ("round", one(|x| (x + 0.5).floor())), ("max", two(f64::max)), ("min", two(f64::min)), ("atan2", two(f64::atan2)), ("pow", two(f64::powf))].map(|(k, v)| (k.to_string(), v))));
        s.set("Std", Value::object([("int".to_string(), one(f64::trunc)), ("string".to_string(), Value::native(|a| Ok(Value::str(&a.first().unwrap_or(&Value::Null).text()))))]));
        s
    }

    pub fn set(&self, name: &str, v: Value) { self.globals.add(name, v) }

    /// runs a script's text with everything it declares kept, and answers its last value
    pub fn run(&self, text: &str) -> Result<Value, String> { self.run_in(&self.globals, text) }

    /// runs a script of its own: it reads this one's names, and what it declares is `name`'s
    pub fn module(&self, name: &str, text: &str) -> Result<(), String> {
        let scope = Scope::inside(&self.globals);
        self.run_in(&scope, text)?;
        let declared = scope.vars.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>();
        self.set(name, Value::object(declared));
        Ok(())
    }

    fn run_in(&self, scope: &Rc<Scope>, text: &str) -> Result<Value, String> {
        let all = parse(text)?;
        // (a script's own functions are there from its start)
        for e in &all { if let Expr::Function(f) = e { if f.name.is_some() { let _ = eval(e, scope); } } }
        let mut last = Value::Null;
        for e in &all { if matches!(e, Expr::Function(f) if f.name.is_some()) { continue } last = eval(e, scope).map_err(stopped)?; }
        Ok(last)
    }

    pub fn call(&self, name: &str, args: &[Value]) -> Result<Value, String> {
        call(&self.globals.get(name).ok_or(format!("no function {name}"))?, args.to_vec()).map_err(stopped)
    }
}

fn stopped(s: Stop) -> String { match s { Stop::Thrown(v) => v.text(), Stop::Break | Stop::Continue => "a loop's word outside one".into(), Stop::Return(_) => "a return outside a function".into() } }

fn call(f: &Value, mut args: Vec<Value>) -> Run {
    let c = match f { Value::Function(c) => c, Value::Native(n) => return n(&args).or_else(fault), other => return fault(format!("{} is called and is no function", other.text())) };
    let scope = Scope::inside(&c.scope);
    let name = c.made.name.as_deref().unwrap_or("a function");
    let least = c.made.takes.iter().filter(|p| !p.optional).count();
    if args.len() < least { return fault(format!("{name} takes {least} values and is given {}", args.len())) }
    args.resize(args.len().max(c.made.takes.len()), Value::Null);
    for (p, v) in c.made.takes.iter().zip(args) {
        let v = match (&v, &p.default) { (Value::Null, Some(d)) => eval(d, &scope)?, _ => v };
        scope.add(&p.name, v);
    }
    match eval(&c.made.body, &scope) { Ok(_) => Ok(Value::Null), Err(Stop::Return(v)) => Ok(v), Err(e) => Err(e) }
}

// (nothing is not true)
fn truth(v: Value) -> Run<bool> { match v { Value::Bool(b) => Ok(b), Value::Null => Ok(false), other => fault(format!("{} is tested and is neither true nor false", other.text())) } }

fn body(all: &[Expr], scope: &Rc<Scope>) -> Run { let inner = Scope::inside(scope); let mut last = Value::Null; for e in all { last = eval(e, &inner)?; } Ok(last) }

fn eval(e: &Expr, s: &Rc<Scope>) -> Run {
    Ok(match e {
        Expr::Num(n) => Value::Num(*n),
        Expr::Str(t) => Value::str(t),
        Expr::Regex => return fault("a pattern is not run here"),
        Expr::Paren(e) => eval(e, s)?,
        Expr::Name(n) => match n.as_str() { "null" => Value::Null, "true" => Value::Bool(true), "false" => Value::Bool(false), _ => match s.get(n) { Some(v) => v, None => return fault(format!("nothing is named {n}")) } },
        Expr::Field(on, n) => field(&eval(on, s)?, n)?,
        Expr::Index(on, i) => match (eval(on, s)?, eval(i, s)?) {
            (Value::Array(a), Value::Num(i)) => a.borrow().get(i as usize).filter(|_| i >= 0.0).cloned().unwrap_or(Value::Null),
            (Value::Map(m), k) => m.borrow().get(&k.text()).cloned().unwrap_or(Value::Null),
            (on, i) => return fault(format!("{} has no item {}", on.text(), i.text())),
        },
        Expr::Call(f, args) => {
            let give = |s: &Rc<Scope>| args.iter().map(|a| eval(a, s)).collect::<Run<Vec<_>>>();
            if let Expr::Field(on, n) = &**f {
                let on = eval(on, s)?;
                if let Value::Array(_) | Value::Str(_) | Value::Map(_) = on { return method(&on, n, give(s)?) }
                let f = field(&on, n)?;
                if let Value::Null = f { return fault(format!("{} has no function {n}", on.text())) }
                return call(&f, give(s)?);
            }
            call(&eval(f, s)?, give(s)?)?
        }
        Expr::New(n, args) => {
            let args = args.iter().map(|a| eval(a, s)).collect::<Run<Vec<_>>>()?;
            match (n.as_str(), s.get(n)) { ("StringMap", _) => Value::Map(Default::default()), (_, Some(f)) => call(&f, args)?, _ => return fault(format!("nothing makes a {n}")) }
        }
        Expr::Unary("!", e) => Value::Bool(!truth(eval(e, s)?)?),
        Expr::Unary(op, e) => { let n = eval(e, s)?.num().or_else(fault)?; Value::Num(if *op == "-" { -n } else { !(n as i64 as i32) as f64 }) }
        Expr::Step { by, before, of } => {
            let was = eval(of, s)?.num().or_else(fault)?;
            store(of, Value::Num(was + by), s)?;
            Value::Num(if *before { was + by } else { was })
        }
        Expr::Binary("&&", a, b) => Value::Bool(truth(eval(a, s)?)? && truth(eval(b, s)?)?),
        Expr::Binary("||", a, b) => Value::Bool(truth(eval(a, s)?)? || truth(eval(b, s)?)?),
        Expr::Binary("??", a, b) => match eval(a, s)? { Value::Null => eval(b, s)?, v => v },
        Expr::Binary(op, a, b) => { let a = eval(a, s)?; work(op, a, eval(b, s)?)? }
        Expr::Set("=", to, v) => { let v = eval(v, s)?; store(to, v.clone(), s)?; v }
        Expr::Set(op, to, v) => { let was = eval(to, s)?; let v = work(&op[..op.len() - 1], was, eval(v, s)?)?; store(to, v.clone(), s)?; v }
        Expr::Pick(t, a, b) => if truth(eval(t, s)?)? { eval(a, s)? } else { eval(b, s)? },
        Expr::Array(v) => Value::array(v.iter().map(|e| eval(e, s)).collect::<Run<_>>()?),
        Expr::Map(v) => { let m: BTreeMap<_, _> = v.iter().map(|(k, v)| Ok((eval(k, s)?.text(), eval(v, s)?))).collect::<Run<_>>()?; Value::Map(Rc::new(RefCell::new(m))) }
        Expr::Object(v) => Value::object(v.iter().map(|(k, v)| Ok((k.clone(), eval(v, s)?))).collect::<Run<Vec<_>>>()?),
        Expr::Function(f) => {
            let v = Value::Function(Rc::new(Closure { made: f.clone(), scope: s.clone() }));
            if let Some(n) = &f.name { s.add(n, v.clone()) }
            v
        }
        Expr::Block(v) => body(v, s)?,
        Expr::Var(v) => { for (n, e) in v { let v = match e { Some(e) => eval(e, s)?, None => Value::Null }; s.add(n, v) } Value::Null }
        Expr::If(t, a, b) => if truth(eval(t, s)?)? { eval(a, &Scope::inside(s))? } else if let Some(b) = b { eval(b, &Scope::inside(s))? } else { Value::Null },
        Expr::While { test, body, first } => {
            if *first && !truth(eval(test, s)?)? { return Ok(Value::Null) }
            loop {
                match eval(body, s) { Err(Stop::Break) => break, Err(Stop::Continue) | Ok(_) => {} Err(e) => return Err(e) }
                if !truth(eval(test, s)?)? { break }
            }
            Value::Null
        }
        Expr::For(n, over, body) => {
            let mut i = 0;
            let over = match &**over { Expr::Binary("...", a, b) => { let (a, b) = (eval(a, s)?.num().or_else(fault)?, eval(b, s)?.num().or_else(fault)?); Value::array((a as i64..b as i64).map(|n| Value::Num(n as f64)).collect()) } e => eval(e, s)? };
            let list = match over { Value::Array(a) => a, Value::Map(m) => Rc::new(RefCell::new(m.borrow().values().cloned().collect())), other => return fault(format!("{} is walked and is no list", other.text())) };
            loop {
                let Some(v) = list.borrow().get(i).cloned() else { break };
                i += 1;
                let inner = Scope::inside(s);
                inner.add(n, v);
                match eval(body, &inner) { Err(Stop::Break) => break, Err(Stop::Continue) | Ok(_) => {} Err(e) => return Err(e) }
            }
            Value::Null
        }
        Expr::Switch(of, cases, other) => {
            let v = eval(of, s)?;
            for (values, then) in cases { for c in values { if eval(c, s)?.same(&v) { return body(then, s) } } }
            match other { Some(then) => body(then, s)?, None => Value::Null }
        }
        Expr::Return(v) => return Err(Stop::Return(match v { Some(v) => eval(v, s)?, None => Value::Null })),
        Expr::Break => return Err(Stop::Break),
        Expr::Continue => return Err(Stop::Continue),
        Expr::Throw(v) => return Err(Stop::Thrown(eval(v, s)?)),
        Expr::Try(b, n, c) => match eval(b, s) { Err(Stop::Thrown(v)) => { let inner = Scope::inside(s); inner.add(n, v); eval(c, &inner)? } other => other? },
    })
}

fn store(to: &Expr, v: Value, s: &Rc<Scope>) -> Run<()> {
    match to {
        Expr::Name(n) => if s.set(n, v) { Ok(()) } else { fault(format!("nothing is named {n}")) },
        Expr::Field(on, n) => match eval(on, s)? { Value::Object(o) => { o.borrow_mut().insert(n.clone(), v); Ok(()) } other => fault(format!("{} takes no field {n}", other.text())) },
        Expr::Index(on, i) => match (eval(on, s)?, eval(i, s)?) {
            (Value::Array(a), Value::Num(i)) if i >= 0.0 => { let mut a = a.borrow_mut(); let i = i as usize; if a.len() <= i { a.resize(i + 1, Value::Null) } a[i] = v; Ok(()) }
            (Value::Map(m), k) => { m.borrow_mut().insert(k.text(), v); Ok(()) }
            (on, i) => fault(format!("{} takes no item {}", on.text(), i.text())),
        },
        _ => fault("that cannot be written to"),
    }
}

fn field(on: &Value, n: &str) -> Run {
    Ok(match on {
        Value::Object(o) => o.borrow().get(n).cloned().unwrap_or(Value::Null),
        Value::Names => Value::str(n),
        Value::Array(a) if n == "length" => Value::Num(a.borrow().len() as f64),
        Value::Str(s) if n == "length" => Value::Num(s.chars().count() as f64),
        other => return fault(format!("{} has no field {n}", other.text())),
    })
}

fn work(op: &str, a: Value, b: Value) -> Run {
    if op == "==" || op == "!=" { return Ok(Value::Bool(a.same(&b) == (op == "=="))) }
    if op == "+" && (matches!(a, Value::Str(_)) || matches!(b, Value::Str(_))) { return Ok(Value::str(&(a.text() + &b.text()))) }
    if let (Value::Str(a), Value::Str(b)) = (&a, &b) { if let Some(v) = ordered(op, a.cmp(b)) { return Ok(Value::Bool(v)) } }
    // (nothing is neither more nor less than a number)
    if matches!(op, "<" | ">" | "<=" | ">=") && (matches!(a, Value::Null) || matches!(b, Value::Null)) { return Ok(Value::Bool(false)) }
    let (x, y) = (a.num().or_else(fault)?, b.num().or_else(fault)?);
    if matches!(op, "<" | ">" | "<=" | ">=") { return Ok(Value::Bool(x.partial_cmp(&y).and_then(|o| ordered(op, o)).unwrap_or(false))) }
    let (i, j) = (x as i64 as i32, y as i64 as i32);
    Ok(Value::Num(match op {
        "+" => x + y, "-" => x - y, "*" => x * y, "/" => x / y, "%" => x % y,
        "&" => (i & j) as f64, "|" => (i | j) as f64, "^" => (i ^ j) as f64, "<<" => i.wrapping_shl(j as u32) as f64, ">>" => i.wrapping_shr(j as u32) as f64, ">>>" => (i as u32).wrapping_shr(j as u32) as i32 as f64,
        _ => return fault(format!("`{op}` does not work on {x} and {y}")),
    }))
}
fn ordered(op: &str, o: std::cmp::Ordering) -> Option<bool> { Some(match op { "<" => o.is_lt(), ">" => o.is_gt(), "<=" => o.is_le(), ">=" => o.is_ge(), _ => return None }) }

/// what a list, a map and a text answer themselves
fn method(on: &Value, n: &str, args: Vec<Value>) -> Run {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let whole = |i: usize, len: usize, or: usize| match args.get(i) { Some(Value::Num(x)) => (if *x < 0.0 { (len as f64 + x).max(0.0) } else { *x } as usize).min(len), _ => or };
    Ok(match (on, n) {
        (Value::Array(a), "push") => { a.borrow_mut().push(arg(0)); Value::Num(a.borrow().len() as f64) }
        (Value::Array(a), "pop") => a.borrow_mut().pop().unwrap_or(Value::Null),
        (Value::Array(a), "shift") => if a.borrow().is_empty() { Value::Null } else { a.borrow_mut().remove(0) },
        (Value::Array(a), "copy") => Value::array(a.borrow().clone()),
        (Value::Array(a), "concat") => { let Value::Array(b) = arg(0) else { return fault("a list is joined to what is none") }; let mut all = a.borrow().clone(); all.extend(b.borrow().iter().cloned()); Value::array(all) }
        (Value::Array(a), "slice") => { let len = a.borrow().len(); let (from, to) = (whole(0, len, 0), whole(1, len, len)); Value::array(a.borrow().get(from..to).unwrap_or(&[]).to_vec()) }
        (Value::Array(a), "indexOf") => Value::Num(a.borrow().iter().position(|v| v.same(&arg(0))).map_or(-1.0, |i| i as f64)),
        (Value::Array(a), "remove") => { let at = a.borrow().iter().position(|v| v.same(&arg(0))); if let Some(i) = at { a.borrow_mut().remove(i); } Value::Bool(at.is_some()) }
        (Value::Array(a), "join") => { let by = arg(0).text(); Value::str(&a.borrow().iter().map(Value::text).collect::<Vec<_>>().join(&by)) }
        (Value::Array(a), "map") => { let all = a.borrow().clone(); Value::array(all.into_iter().map(|v| call(&arg(0), vec![v])).collect::<Run<_>>()?) }
        (Value::Array(a), "filter") => {
            let (all, mut kept) = (a.borrow().clone(), vec![]);
            for v in all { if truth(call(&arg(0), vec![v.clone()])?)? { kept.push(v) } }
            Value::array(kept)
        }
        (Value::Map(m), "get") => m.borrow().get(&arg(0).text()).cloned().unwrap_or(Value::Null),
        (Value::Map(m), "set") => { m.borrow_mut().insert(arg(0).text(), arg(1)); Value::Null }
        (Value::Map(m), "exists") => Value::Bool(m.borrow().contains_key(&arg(0).text())),
        (Value::Map(m), "remove") => Value::Bool(m.borrow_mut().remove(&arg(0).text()).is_some()),
        (Value::Map(m), "copy") => Value::Map(Rc::new(RefCell::new(m.borrow().clone()))),
        (Value::Map(m), "keys") => Value::array(m.borrow().keys().map(|k| Value::str(k)).collect()),
        (Value::Str(s), "indexOf") => Value::Num(s.find(&arg(0).text()).map_or(-1.0, |i| s[..i].chars().count() as f64)),
        (Value::Str(s), "charAt") => Value::str(&arg(0).num().ok().and_then(|i| s.chars().nth(i as usize)).map(String::from).unwrap_or_default()),
        (Value::Str(s), "split") => Value::array(s.split(&*arg(0).text()).map(Value::str).collect()),
        (Value::Str(s), "toLowerCase") => Value::str(&s.to_lowercase()),
        (Value::Str(s), "toUpperCase") => Value::str(&s.to_uppercase()),
        _ => return fault(format!("{} has no function {n}", on.text())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_language_refuses_is_refused_with_its_line() {
        for (text, line) in [("function a() {\n\tb();\n", 3), ("a();\n}", 2), ("var x = ;", 1), ("var = 3;", 1), ("a()\nb();", 2), ("if (a b();", 1), ("var x = 1 +;", 1), ("a(1,,2);", 1), ("x = { a: 1 b: 2 };", 1),
            ("switch (a) { b(); }", 1), ("for (i of a) b();", 1), ("var s = \"open;\n", 1), ("/* open", 1), ("var new = 1;", 1), ("1 = a;", 1), ("return a b;", 1), ("if (a) { b() }", 1), ("function(a b) {}", 1), ("x = [1, 2;", 1),
            ("else a();", 1), ("try { a(); }", 1), ("a.;", 1), ("var o = { a: 1, a: 2 };", 1), ("var o = { a: 1 }\nb();", 2), ("a = b ? c;", 1), ("while a() {}", 1), ("var 1a = 2;", 1), ("a = \"\\q\";", 1)] {
            let said = parse(text).err().unwrap_or_else(|| panic!("taken: {text}"));
            assert!(said.starts_with(&format!("line {line}:")), "{text:?}: {said}");
        }
    }

    #[test]
    fn what_the_language_takes_is_taken() {
        for text in ["var a = function(?b, c = 2) { return b; }\nvar d:Array<Int> = [];", "if (a) b(); else if (c) d(); else { e(); }", "var o = { break: {}, in: 1, \"a b\": [1 => 2] };", "for (i in 0...a.length) if (i % 2 == 0) continue; else b(i);",
            "do { a--; } while (a > 0);", "x = a ? b : c ? d : e;", "switch (a) { case 1, 2: b(); case \"x\": default: c(); }", "try { a(); } catch (e:Dynamic) { b(); }", "a.filter(o -> !o.gone).map((x, y) -> { return x; });",
            "var f = if (a) 1 else 2;", "a[0].b.c(function() d())++;", "var n = -1.5e3 + 0xFF + .5;", "while (true) { break; }", "x = (a : Int);", "new haxe.ds.StringMap().set('a', '\\'');", "r = ~/a\\/b/g;", "{ a: 1, b: { c: 2 } }"] {
            parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        }
    }

    #[test]
    fn a_name_nothing_declares_and_a_call_that_does_not_fit_are_seen() {
        let seen = |text: &str| faults(&parse(text).unwrap(), &|n| match n { "self" => Some(None), "given" => Some(Some((1, 1))), _ => None }).join("; ");
        for (text, says) in [("function a(x) { return x + y; }", "in a: nothing is named y"), ("function a(x, ?y) {}\na();", "a is handed 0 arguments and takes 1 to 2"), ("function a() { b(1, 2); }\nfunction b(x) {}", "in a: b is handed 2 arguments and takes 1 to 1"),
            ("function a() { if (self) { var n = 1; } return n; }", "in a: nothing is named n"), ("function a() { b = 1; }", "in a: nothing is named b"), ("function a() { for (i in 0...3) self(i); return i; }", "in a: nothing is named i"),
            ("given();", "given is handed 0 arguments and takes 1 to 1"), ("var o = { x: y };", "nothing is named y"), ("new Thing();", "nothing is named Thing"), ("function a() { function b(x) {} b(); }", "in a: b is handed 0 arguments and takes 1 to 1")] {
            assert_eq!(seen(text), says, "{text}");
        }
        // what is there: declared further down at the top, a function's own, caught, and a name of its own over the script's
        for text in ["function a() { return later; }\nvar later = 1;", "function a(b, ?c) { var d = b; return function(e) { return d + e + c; }; }\nfunction b() {}", "try { self.x(); } catch (e:Dynamic) { throw e; }",
            "function a(given) { given(); given(1, 2); }", "self.anything({ key: null }).more[0] = true;", "function a() { switch (self) { case 1: var x = 2; return x; default: return a(); } }"] {
            assert_eq!(seen(text), "", "{text}");
        }
    }

    #[test]
    fn a_script_runs_as_the_language_runs_it() {
        let s = Script::new();
        let got = |text: &str| s.run(text).map(|v| v.text()).unwrap_or_else(|e| format!("FAULT {e}"));
        assert_eq!(got("function add(a, ?b) { return b == null ? a : a + b; } add(1) + \",\" + add(1, 2);"), "1,3");
        assert_eq!(got("var made = []; for (i in 0...3) made.push(function() { return i; }); made.map(f -> f());"), "[0,1,2]");
        assert_eq!(got("var n = 0; var i = 0; while (i < 10) { i++; if (i % 2 == 0) continue; if (i > 7) break; n += i; } n;"), "16");
        assert_eq!(got("var o = { a: { b: 1 } }; var p = o.a; p.b += 4; o.a.b + 2 * 3 - 10 % 4;"), "9");
        assert_eq!(got("function pick(v) { switch (v) { case 1, 2: return \"low\"; case \"x\": return \"x\"; default: return \"else\"; } } pick(2) + pick(\"x\") + pick(3);"), "lowxelse");
        assert_eq!(got("var m = new haxe.ds.StringMap(); m.set(\"k\", 2); var c = m.copy(); c.set(\"k\", 3); m.get(\"k\") + c.get(\"k\") + (m.exists(\"z\") ? 100 : 0);"), "5");
        assert_eq!(got("var said = 0; try { throw 4; } catch (e:Dynamic) { said = e; } said;"), "4");
        assert_eq!(got("[1, 2, 3].slice(0, 2).concat([4]).indexOf(4);"), "2");
        assert_eq!(got("var x = null; x > 0;"), "false");
        // and what it cannot do it says
        assert_eq!(got("nobody();"), "FAULT nothing is named nobody");
        assert_eq!(got("var t = {}; t.jump();"), "FAULT {} has no function jump");
        assert_eq!(got("var z = null; z.a;"), "FAULT null has no field a");
        assert_eq!(got("function both(a, b) {} both(1);"), "FAULT both takes 2 values and is given 1");
        assert_eq!(got("undeclared = 1;"), "FAULT nothing is named undeclared");
    }
}

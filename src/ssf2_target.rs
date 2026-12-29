//! ssf2_target — the SSF2 backend of [`crate::debug_target::DebugTarget`]. It
//! executes the SAME engine-agnostic commands as Fraymakers, but over AVM2
//! reflection (file-IPC), so `e match.getCharacters()[0].physics.currentVelocityX`,
//! `hold down+special`, `seq …`, `spawn sandbag` etc. work with identical syntax.
//!
//! The heart is [`Ssf2Target::eval`]: a small evaluator that parses the same
//! property-path / index / method-call / assignment syntax and walks it via the
//! engine's reflection verbs (`GC`/`GET`/`IDX`/`CALL`/`CALL1`/`SETP`/`READ`),
//! mapping the Fraymakers debug vocabulary (`match`, `p0`, `.body.x`,
//! `.physics.currentVelocityX`, `getCharacter(i)`, `getStateName()`) onto SSF2's
//! live match object graph (the per-player character nodes and their
//! `.X/.Y/.XSpeed/.YSpeed`, `.State`).

use anyhow::{anyhow, Result};
use std::time::Duration;

use crate::debug_target::DebugTarget;
use crate::interpreter::SpawnArgs;
use crate::ssf2_link::request;

const T: Duration = Duration::from_secs(4);

pub struct Ssf2Target;

impl Ssf2Target {
    pub fn new() -> Self { Ssf2Target }

    /// Send one reflection verb line ("VERB\ta1\ta2") and return the reply.
    fn op(&self, wire: &str) -> Result<String> { request(wire, T) }

    /// Give the game its scripts now (commands.hsx and this launch's injections) rather than at the
    /// first line typed, so an injection is listening from the start.
    pub fn load_scripts(&self) -> Result<String> { self.script("0") }

    /// Run script text in the interpreter inside the game (the same language the other engine
    /// runs), after giving it `commands.hsx` once per connection. A line break travels as
    /// \x01 both ways: the link's protocol is one line.
    fn script(&self, src: &str) -> Result<String> {
        use std::sync::atomic::Ordering;
        let send = |s: &str| -> Result<String> {
            Ok(self.op(&format!("EV\t{}", s.replace('\t', " ").replace('\n', "\u{1}")))?.replace('\u{1}', "\n"))
        };
        if !crate::ssf2_link::SCRIPT_LOADED.load(Ordering::Relaxed) {
            let r = send(&format!("ENGINE = \"ssf2\"; HOOKS = {};\n{}\n{}", crate::injections::hooks_on(), crate::read_asset("commands.hsx"),
                crate::injections::wrappers::script("ssf2", &[])))?;
            if r.starts_with("ERR") {
                return Err(anyhow!("commands.hsx did not load: {r}"));
            }
            crate::ssf2_link::SCRIPT_LOADED.store(true, Ordering::Relaxed);
            for why in crate::injections::overrides_left_out().into_iter().chain(crate::injections::too_new()).chain(crate::injections::native_parts::unknown("ssf2")) {
                let _ = send(&format!("__injectionError = {why:?};"));
            }
            // this launch's injections, each script on its own: one that fails says so and the
            // rest still load
            for injection in crate::injections::enabled("ssf2") {
                for (name, ready) in crate::injections::scripts_for(&injection, "ssf2") {
                    let r = send(&ready)?;
                    if r.starts_with("ERR") {
                        eprintln!("[ssf2] injection {} ({name}): {r}", injection.id);
                        let _ = send(&format!("__injectionError = \"{}: \" + {:?};", injection.id, r));
                    }
                }
            }
        }
        send(src)
    }


    // ── live display-tree walk (the `tree` command) ────────────────────────
    //
    // The walk itself lives in the ENGINE now (the TREE verb): one round trip returns every
    // record, so all that's left host-side is rendering them. The previous host-driven walks
    // cost hundreds of round trips and, more importantly, were not atomic.

    /// Render an already-read record in the shared stage-node format at `depth`.
    fn render_record(f: &[String], depth: usize) -> String {
        let g = |i: usize| f.get(i).cloned().unwrap_or_else(|| "?".into());
        let absent = |v: &str| v == "?" || v == "null" || v == "undefined" || v.is_empty();
        let num = |v: &str| v.parse::<f64>().unwrap_or(0.0);
        let (name, w, h, vis) = (g(1), g(4), g(5), g(6));
        let (frame, total, label) = (g(8), g(9), g(10));
        let node = crate::debug_target::StageNode {
            depth,
            class: g(0),
            name: (!absent(&name)).then(|| name.clone()),
            x: num(&g(2)),
            y: num(&g(3)),
            size: (!absent(&w) && !absent(&h)).then(|| (num(&w), num(&h))),
            visible: vis != "false",
            frame: (!absent(&frame)).then(|| (num(&frame) as i64, num(&total) as i64)),
            label: (!absent(&label)).then(|| label.clone()),
            layer: None,
            // the node's WORLD bounding-box top-left. Its own x/y is a registration point,
            // which is not where the art starts — this is the reference Fraymakers' rasterised
            // image top-left can actually be compared against.
            abs: (!absent(&g(11)) && !absent(&g(12)))
                .then(|| (num(&g(11)), num(&g(12)))),
            alpha: (!absent(&g(13))).then(|| num(&g(13))),
        };
        crate::debug_target::fmt_stage_node(&node)
    }
}

impl Default for Ssf2Target { fn default() -> Self { Self::new() } }

// ─────────────────────────── expression model ─────────────────────────────

#[derive(Debug, Clone)]
enum Access {
    /// `name` / `name.member` after a root — a property get.
    Member(String),
    /// `[i]` or `(i)` index into a Vector/Array.
    Index(i64),
    /// `name(args)` — a method call (args are raw token strings).
    Call(String, Vec<String>),
}

/// Parse a dotted expression into (root, accessors, optional assignment value).
/// e.g. `match.getCharacter(0).body.x = 0`
fn parse_path(expr: &str) -> Result<(String, Vec<Access>, Option<String>)> {
    // split off a top-level assignment (`= value`)
    let (path, assign) = split_assign(expr);
    let mut chars = path.trim().chars().peekable();
    let mut accesses: Vec<Access> = Vec::new();

    // read an identifier
    let read_ident = |it: &mut std::iter::Peekable<std::str::Chars>| -> String {
        let mut s = String::new();
        while let Some(&c) = it.peek() {
            if c.is_alphanumeric() || c == '_' || c == '$' { s.push(c); it.next(); } else { break; }
        }
        s
    };

    // root identifier
    let root = read_ident(&mut chars);
    if root.is_empty() { return Err(anyhow!("expected an identifier at start of {expr:?}")); }

    loop {
        match chars.peek().copied() {
            None => break,
            Some('.') => {
                chars.next();
                let name = read_ident(&mut chars);
                if name.is_empty() { return Err(anyhow!("expected member after '.' in {expr:?}")); }
                if chars.peek() == Some(&'(') {
                    let args = read_args(&mut chars)?;
                    accesses.push(Access::Call(name, args));
                } else {
                    accesses.push(Access::Member(name));
                }
            }
            Some('[') => {
                chars.next();
                let mut inner = String::new();
                while let Some(&c) = chars.peek() { if c == ']' { break; } inner.push(c); chars.next(); }
                chars.next(); // ']'
                let i: i64 = inner.trim().parse().map_err(|_| anyhow!("non-integer index [{inner}]"))?;
                accesses.push(Access::Index(i));
            }
            Some(c) if c.is_whitespace() => { chars.next(); }
            Some(c) => return Err(anyhow!("unexpected char {c:?} in {expr:?}")),
        }
    }
    Ok((root, accesses, assign))
}

/// Split `lhs = rhs` at the first top-level `=` (not `==`/`!=`/`<=`/`>=`).
fn split_assign(expr: &str) -> (String, Option<String>) {
    let b = expr.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'=' if depth == 0 => {
                let prev = if i > 0 { b[i - 1] } else { b' ' };
                let next = if i + 1 < b.len() { b[i + 1] } else { b' ' };
                if !matches!(prev, b'=' | b'!' | b'<' | b'>') && next != b'=' {
                    return (expr[..i].to_string(), Some(expr[i + 1..].trim().to_string()));
                }
            }
            _ => {}
        }
        i += 1;
    }
    (expr.to_string(), None)
}

/// Read a parenthesised, comma-separated argument list (consumes through ')').
fn read_args(it: &mut std::iter::Peekable<std::str::Chars>) -> Result<Vec<String>> {
    it.next(); // '('
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    loop {
        match it.next() {
            None => return Err(anyhow!("unterminated argument list")),
            // Keep nested ()/[] verbatim so an arg that is itself a call survives
            // (e.g. `kill` = `setY(getY() + 3000)`); only the OUTER ')' closes the list.
            Some(c @ ('(' | '[')) => { depth += 1; cur.push(c); }
            Some(')') if depth == 0 => { if !cur.trim().is_empty() { args.push(cur.trim().to_string()); } break; }
            Some(c @ (')' | ']')) => { depth -= 1; cur.push(c); }
            Some(',') if depth == 0 => { args.push(cur.trim().to_string()); cur.clear(); }
            Some(c) => cur.push(c),
        }
    }
    Ok(args)
}

/// Split `s` on `sep` at the TOP level only — separators inside `()`/`[]`/`{}` or a
/// string literal are left intact. Used to drive a `;`-joined multi-statement line
/// (`reset`) and an `[a, b, …]` array literal (`info`) one element at a time on SSF2.
/// Empty/whitespace pieces are dropped; each kept piece is trimmed.
fn split_top_level(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if c == q { quote = None; }
            continue;
        }
        match c {
            '"' | '\'' => { quote = Some(c); cur.push(c); }
            '(' | '[' | '{' => { depth += 1; cur.push(c); }
            ')' | ']' | '}' => { depth -= 1; cur.push(c); }
            _ if c == sep && depth == 0 => {
                if !cur.trim().is_empty() { out.push(cur.trim().to_string()); }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() { out.push(cur.trim().to_string()); }
    out
}

/// Find a single top-level binary `+`/`-` in `s` (one that has a left operand — so a
/// leading sign or negative literal is NOT mistaken for an operator). Returns
/// `(op, lhs, rhs)`. Used to host-resolve a setter argument that's itself a read plus
/// an offset (`kill` = `setY(getY() + 3000)`).
fn split_binary(s: &str) -> Option<(char, &str, &str)> {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut found = None;
    for i in 0..b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'+' | b'-' if depth == 0 => {
                let prev = s[..i].trim_end().bytes().last();
                if matches!(prev, Some(c) if c.is_ascii_alphanumeric() || c == b')' || c == b']' || c == b'.') {
                    found = Some(i);
                }
            }
            _ => {}
        }
    }
    found.map(|p| (b[p] as char, &s[..p], &s[p + 1..]))
}

/// Format a resolved numeric value compactly: an integer-valued float prints without a
/// `.0` tail (so SETP gets `0`, not `0.0`), a fractional one prints normally.
fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// Map a Fraymakers hitbox stat name to the SSF2 attack-box setter that tune drives, or
/// `None` for a stat with no SSF2 analogue (skipped best-effort). Mutating the move's stored
/// first attack box persists (it is re-read each hit).
fn tune_accessor(fm: &str) -> Option<&'static str> {
    Some(match fm {
        "damage" => "Damage",
        "baseKnockback" => "KBConstant",
        "knockbackGrowth" => "Power",
        "angle" => "Direction",
        "weightKnockback" | "weightKB" => "WeightKB",
        "shieldDamage" => "ShieldDamage",
        _ => return None,
    })
}

/// The SSF2 label a Fraymakers animation name came from, out of what the conversion recorded.
///
/// The conversion writes the whole mapping beside the character it converted
/// (`conversion_stats.json`), so the host can hand each engine its own spelling of one name
/// rather than making the caller keep two vocabularies. `None` when nothing converted here has
/// that name, and the caller passes the name through.
pub fn ssf2_label_for(fm_name: &str) -> Option<String> {
    let files: Vec<std::path::PathBuf> = std::fs::read_dir("characters").into_iter().flatten().flatten().map(|e| e.path().join("conversion_stats.json")).collect();
    ssf2_label_in(&files, fm_name)
}

/// [`ssf2_label_for`], out of the records named (a project's own, for one kept anywhere).
pub fn ssf2_label_in(files: &[std::path::PathBuf], fm_name: &str) -> Option<String> {
    // the name as it is, then the clip it was cut from: this engine's `jab1` is a piece of the
    // source's `jab`, and `strong_forward_attack` a piece of its `a_forwardsmash`
    let mut want = fm_name.to_string();
    loop {
        if let Some(found) = ssf2_label_exactly(files, &want) { return Some(found) }
        let trimmed = want.trim_end_matches(|c: char| c.is_ascii_digit());
        let next = if trimmed.len() < want.len() { trimmed.to_string() }
            else { want[..want.rfind('_')?].to_string() };
        if next.is_empty() || next == want { return None }
        want = next;
    }
}

fn ssf2_label_exactly(files: &[std::path::PathBuf], fm_name: &str) -> Option<String> {
    use std::io::Read;
    for p in files {
        let Ok(mut f) = std::fs::File::open(p) else { continue };
        let mut text = String::new();
        if f.read_to_string(&mut text).is_err() { continue }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let Some(map) = v.get("ssf2_to_fm_anim").and_then(|m| m.as_object()) else { continue };
        for (ssf2, fm) in map {
            if fm.as_str() == Some(fm_name) { return Some(ssf2.clone()) }
        }
    }
    None
}

// ─────────────────────────── reflection mapping ───────────────────────────

impl Ssf2Target {
    /// Map a root identifier to the reflection ops that set `cur` to it.
    /// Mirrors the Fraymakers commands.hsx bindings (`match`, `p0`, `p1`).
    /// Map a root identifier to the reflection ops that set `cur` to it, using the
    /// shared [`crate::vocab`] table so the SSF2↔Fraymakers mapping lives at the
    /// interpreter level, not hard-coded here. Unknown roots fall back to a member
    /// read off the document root.
    fn emit_root(&self, root: &str) -> Result<Vec<String>> {
        Ok(match crate::vocab::root_ssf2(root) {
            Some(ops) => ops.iter().map(|s| s.to_string()).collect(),
            None => vec!["ROOT".into(), format!("GET\t{root}")],
        })
    }

    /// Map a method call onto reflection ops, consulting [`crate::vocab::CALLS`]
    /// first (the `commands.hsx` character-access vocabulary) and falling back to a
    /// generic 0/1-arg reflection call for anything engine-agnostic.
    fn emit_call(&self, name: &str, args: &[String]) -> Result<Vec<String>> {
        use crate::vocab::CallLowering;
        if let Some(lowering) = crate::vocab::call_lowering(name) {
            return Ok(match lowering {
                CallLowering::Ops(ops) => ops.iter().map(|s| s.to_string()).collect(),
                CallLowering::OpsThenIndex(ops) => {
                    let i: i64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(0);
                    let mut v: Vec<String> = ops.iter().map(|s| s.to_string()).collect();
                    v.push(format!("IDX\t{i}"));
                    v
                }
            });
        }
        // generic: a method call by name with no argument, one number, one string, or a string
        // and a number (a value the content keeps by name: `setGlobalVariable("k", 3)`)
        let quoted = |a: &str| {
            let a = a.trim();
            (a.len() >= 2 && ((a.starts_with('"') && a.ends_with('"')) || (a.starts_with('\'') && a.ends_with('\''))))
                .then(|| a[1..a.len() - 1].to_string())
        };
        Ok(match args.len() {
            0 => vec![format!("CALL\t{name}")],
            1 => match quoted(&args[0]) {
                Some(s) => vec![format!("CALLS\t{name}\t{s}")],
                None => vec![format!("CALL1\t{name}\t{}", args[0])], // numeric coerced engine-side
            },
            2 => match quoted(&args[0]) {
                Some(s) if quoted(&args[1]).is_none() => vec![format!("CALLSN\t{name}\t{s}|{}", args[1].trim())],
                _ => return Err(anyhow!("{name}(): a two-argument call takes a string and then a number")),
            },
            _ => return Err(anyhow!("{name}(): at most two arguments are supported via reflection")),
        })
    }
}

/// Set while a line the interpreter refused is being tried on the link's own walk.
static WALKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl DebugTarget for Ssf2Target {

    /// Evaluate an expression by walking the object graph via reflection.
    fn eval(&mut self, expr: &str) -> Result<String> {
        let expr = expr.trim();
        if expr.is_empty() { return Ok(String::new()); }

        // bare verb passthrough: allow raw reflection verbs (GC/GET/READ/SPAWN/…)
        let head = expr.split_whitespace().next().unwrap_or("");
        // HOLD passes the engine a RAW SSF2 control mask, bypassing the host->SSF2 translation.
        // That is how the translation table itself gets established: drive one bit, see which
        // animation the character plays, write the pair down.
        if matches!(head, "GC"|"RM"|"STATS"|"MC"|"ROOT"|"GET"|"IDX"|"CALL"|"CALL1"|"CALLS"|"CALLSN"|"SETP"|"READ"|"PING"|"SPAWN"|"GO"|"QUEUE"|"LOADED"|"LOADNEXT"|"HOLD") {
            return self.op(&expr.split_whitespace().collect::<Vec<_>>().join("\t"));
        }

        // EV <script>: the text goes to the script interpreter inside the game, whole
        if let Some(src) = expr.strip_prefix("EV ") {
            return self.script(src);
        }

        // a line is script, run by the interpreter inside the game: the same language and the
        // same names as the other engine (`commands.hsx`). what it cannot reach (a member
        // outside the public names, a call the link has a verb for) falls through to the
        // link's own walk below. `PEPTIDE_SSF2_WALK=1` skips the interpreter.
        if std::env::var_os("PEPTIDE_SSF2_WALK").is_none() && !WALKING.load(std::sync::atomic::Ordering::Relaxed)
            && !expr.contains(".updateHitboxStats(") {
            match self.script(expr) {
                Ok(r) if !r.starts_with("ERR") => return Ok(r),
                // the walk gets its try; if it fails too, the interpreter's error is the one
                // that says what was wrong with the line
                Ok(said) => {
                    WALKING.store(true, std::sync::atomic::Ordering::Relaxed);
                    let walked = self.eval(expr);
                    WALKING.store(false, std::sync::atomic::Ordering::Relaxed);
                    return match walked {
                        Ok(r) if !r.starts_with("ERR") => Ok(r),
                        _ => Ok(said),
                    };
                }
                Err(_) => {}
            }
        }

        // Multi-statement line (`stmt; stmt; …`, e.g. the `reset` macro): SSF2's
        // reflection link runs one navigation at a time, so drive each statement
        // separately and join the replies, instead of the `;`-joined hscript line FM
        // forwards whole. (A single statement has no top-level `;` and falls through.)
        let stmts = split_top_level(expr, ';');
        if stmts.len() > 1 {
            let mut out = Vec::new();
            for s in &stmts {
                if s.is_empty() { continue; }
                out.push(self.eval(s)?);
            }
            return Ok(out.join("\n"));
        }

        // Array literal (`[a, b, …]`, e.g. the `info` macro): SSF2 can't eval an
        // array literal, so compose the readout host-side — evaluate each element via
        // reflection and join. A missing/sealed element degrades to `?` (e.g. p1 in a
        // 1-player match) rather than failing the whole readout.
        if expr.starts_with('[') && expr.ends_with(']') {
            let inner = &expr[1..expr.len() - 1];
            let parts: Vec<String> = split_top_level(inner, ',').iter()
                .map(|e| self.eval(e).map(|v| v.trim().to_string()).unwrap_or_else(|_| "?".into()))
                .collect();
            return Ok(format!("[{}]", parts.join(", ")));
        }

        // tune (`<player>.updateHitboxStats(<move>, {stat:val,…})`). FM addresses a live
        // hitbox by index; SSF2 addresses by MOVE NAME (its attacks are move-name + per-box
        // data), so on SSF2 the index slot carries a move name. We navigate cur to the
        // player, then mutate stored attack box 0 of that move via the TUNE verb (which
        // sets the box's damage, knockback, direction and power).
        if let Some(rest) = expr.split_once(".updateHitboxStats(") {
            return self.eval_tune(rest.0, rest.1);
        }

        // commands.hsx composite globals that aren't a plain navigation: handle
        // them whole so `log(x)` / `matchStatus()` produce the same effect SSF2-side
        // as the hscript helpers do on Fraymakers.
        if let Some(r) = self.eval_commands_hsx(expr)? { return Ok(r); }

        let (root, accesses, assign) = parse_path(expr)?;
        let mut ops = self.emit_root(&root)?;

        // walk accessors, folding FM passthrough wrappers (body/physics) via the
        // shared vocab table so the FM↔SSF2 naming lives at the interpreter level.
        let mut i = 0;
        while i < accesses.len() {
            match &accesses[i] {
                // `damage._damage` idiom → getDamage()/setDamage(v). FM reads/writes
                // the damage percent through this wrapper field; SSF2 uses methods.
                Access::Member(m) if m == "damage"
                    && matches!(accesses.get(i + 1), Some(Access::Member(n)) if n == "_damage") =>
                {
                    if assign.is_some() && i + 2 == accesses.len() {
                        let v = self.resolve_value(assign.as_ref().unwrap())?;
                        ops.push(format!("CALL1\t{}\t{v}", crate::vocab::DAMAGE_SETTER));
                        return self.run_ops(&ops, false);
                    }
                    ops.push(format!("CALL\t{}", crate::vocab::DAMAGE_GETTER));
                    i += 2; continue;
                }
                Access::Member(m) if crate::vocab::is_passthrough(m) && i + 1 < accesses.len() => {
                    // .body.x → X ; .physics.currentVelocityX → XSpeed
                    if let Access::Member(next) = &accesses[i + 1] {
                        ops.push(format!("GET\t{}", crate::vocab::member_alias(next)));
                        i += 2; continue;
                    }
                    ops.push(format!("GET\t{m}"));
                }
                Access::Member(m) => {
                    let mapped = crate::vocab::member_alias(m);
                    // an assignment targets the LAST member → SETP, handled after the loop
                    if assign.is_some() && i + 1 == accesses.len() {
                        let val = assign.as_ref().unwrap();
                        // a quoted value is a string (SETS); anything else is a number (SETP)
                        match val.trim().strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                            Some(text) => ops.push(format!("SETS\t{mapped}\t{text}")),
                            None => ops.push(format!("SETP\t{mapped}\t{val}")),
                        }
                        return self.run_ops(&ops, false);
                    }
                    ops.push(format!("GET\t{mapped}"));
                }
                Access::Index(n) => ops.push(format!("IDX\t{n}")),
                // Position/velocity setter call (setX/setY/setXVelocity/…) → property
                // SET, and toState(CState.X) → setState(<n>). FM exposes these as live
                // methods; SSF2 writes the property (or calls its state setter). The arg
                // may itself be a read (`kill` = setY(getY()+3000)), resolved host-side.
                Access::Call(name, args)
                    if i + 1 == accesses.len()
                        && (crate::vocab::setter_field(name).is_some() || name == "toState") =>
                {
                    if let Some(field) = crate::vocab::setter_field(name) {
                        let raw = args.first().map(String::as_str).unwrap_or("0");
                        let v = self.resolve_value(raw)?;
                        ops.push(format!("SETP\t{field}\t{v}"));
                    } else {
                        let raw = args.first().map(String::as_str).unwrap_or("");
                        let n = crate::vocab::cstate_value(raw)
                            .ok_or_else(|| anyhow!("toState({raw:?}): no SSF2 state mapping (only neutral STAND is mapped)"))?;
                        ops.push(format!("CALL1\t{}\t{n}", crate::vocab::STATE_SETTER));
                    }
                    return self.run_ops(&ops, false);
                }
                Access::Call(name, args) => ops.extend(self.emit_call(name, args)?),
            }
            i += 1;
        }
        self.run_ops(&ops, true)
    }

    fn spawn(&mut self, args: &SpawnArgs) -> Result<String> {
        // the game takes one command a frame: at its own 30 frames a second, the seventy or so a
        // spawn sends take seconds. it runs at 240 for the spawn and is put back as the match
        // starts (and here too, should the spawn fail part way)
        let rate = self.stage_rate();
        if rate.is_some() { self.set_stage_rate(240.0); }
        let done = self.spawn_at(args, rate);
        if let Some(r) = rate { self.set_stage_rate(r); }
        done
    }
    fn speed(&mut self, n: u32) -> Result<String> {
        // the player's stage frame rate is the engine's clock: everything the gates measure
        // is counted in frames, so raising it runs the same frames sooner, the way the
        // other engine's `speed` does. 30 is its own rate
        let rate = 30 * n.max(1);
        // an assignment goes through the full eval (the quiet path only reads)
        self.eval(&format!("p0.MC.stage.frameRate = {rate}"))?;
        Ok(format!("speed {n}: SSF2 frame rate set to {rate} (30 is its own)"))
    }
    fn hold(&mut self, mask: u32) -> Result<String> {
        // Translate the host control mask to SSF2's ControlsObject bit layout and set
        // it as the persistent held mask for the controlled player (p0 → Players[0], player 1).
        // The per-frame applicator (inject_input_applicator) drives it; release = mask 0.
        let ssf2 = crate::vocab::fm_mask_to_ssf2(mask);
        self.op(&format!("HOLD\t0\t{ssf2}"))?;
        Ok(format!("hold mask={mask} (ssf2 controls={ssf2}, p0)"))
    }

    fn seq(&mut self, masks: &[u32]) -> Result<String> {
        // Queue a frame-accurate input timeline for p0. Each host mask is translated to
        // SSF2's bit layout; the engine-side applicator drains one per frame and
        // auto-releases at the end (mirrors Fraymakers draining one `i` line per frame).
        let csv = masks.iter()
            .map(|m| crate::vocab::fm_mask_to_ssf2(*m).to_string())
            .collect::<Vec<_>>().join(",");
        self.op(&format!("SEQ\t0\t{csv}"))?;
        Ok(format!("seq {} frames (ssf2, p0)", masks.len()))
    }

    /// SSF2 has no debug console (the engine's interactive command console is a
    /// Fraymakers-only capability). Declare the gap explicitly rather than silently
    /// degrading to a reflection readout, mirroring how `char_icon` reports its gap.
    fn console(&mut self) -> Result<String> {
        Ok("console: SSF2 has no debug console (Fraymakers-only capability)\n".into())
    }

    /// Walk the LIVE display list from the document root — the stage-triage ground
    /// truth. Re-navigates per node by child-index path (the reflection cursor is
    /// stateful), reading each node's class/name/position/size/visibility/frame.
    /// Display `.x/.y` here are PARENT-RELATIVE display coords; game-space coords
    /// live on the game objects' capital fields (`.X`/`.Y`), readable via `e`.
    // Draws the DISPLAY ROOT (the same receiver the tree walk starts from), so like the
    // Fraymakers side this can include art the camera never shows -- see the trait doc.
    // SSF2 writes the PNG itself rather than shipping it back: hex-encoding a ByteArray needs
    // a loop, and a backward branch fails AVM2 verification and takes the dispatcher down with
    // it. Same verb, same artefact on disk — only the transport differs, which is the whole
    // point of the seam.
    fn shot(&mut self, path: &std::path::Path) -> Result<String> {
        // SSF2 renders at its native 1280x720 view; the engine can't read the size off the
        // dispatcher's receiver, so it comes over the wire with the path.
        let reply = self.op(&format!("SHOT\t{}\t1280\t720", path.display()))?;
        if reply.contains("SHOT:ok") {
            let n = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            return Ok(format!("SHOT: wrote {} ({} bytes)", path.display(), n));
        }
        anyhow::bail!("ssf2 could not capture a frame: {}", reply.trim())
    }

    /// SSF2's camera, driven through the reflection link's `CAM` root verb (the camera is
    /// behind a static accessor, so it is not reachable by navigating the display list).
    ///
    /// The modes are the same three concepts Fraymakers has, so the command's names map onto
    /// SSF2's numbers rather than the caller having to know either engine's spelling.
    fn camera(&mut self, mode: Option<&str>, pos: Option<(f64, f64)>, zoom: Option<f64>) -> Result<String> {
        if let Some(i) = mode.and_then(crate::interpreter::followed_player) {
            return self.script(&format!("followPlayer(match.CamRef, {i}, [p0, p1, p2, p3][{i}].Height / 2, {})", zoom.unwrap_or(1.0)));
        }
        if let Some(m) = mode {
            self.script("stopFollowing()")?;
            let n = match m {
                "normal" | "follow" | "default" => 0,
                "zoom" => 1,
                "stage" => 2,
                _ => return Ok(format!("cam: unknown mode '{m}' (stage / normal / zoom / p1)")),
            };
            self.op("CAM")?;
            self.op(&format!("CALL1\tsetMode\t{n}"))?;
        }
        if pos.is_some() || zoom.is_some() {
            return Ok("cam: SSF2's camera takes targets, not a locked position or zoom —                        mode is what it can be driven with here".into());
        }
        self.op("CAM")?;
        let mode = self.op("CALL\tgetMode").and_then(|_| self.op("READ")).unwrap_or_default();
        Ok(format!("cam mode {}", mode.trim()))
    }

    fn tree(&mut self, depth: u32) -> Result<String> {
        // ONE round trip: the engine walks its own display list recursively (the TREE verb)
        // and returns every record at once. Besides being fast, it's ATOMIC — the host-driven
        // walks took long enough that the live display list shifted mid-traversal, so the same
        // object could appear more than once and others could be missed.
        let reply = self.op(&format!("TREE\t{}", depth.max(1)))?;
        let mut out = String::new();
        for rec in reply.split(";;").filter(|r| !r.trim().is_empty()) {
            let f: Vec<String> = rec.split('|').map(|s| s.trim().to_string()).collect();
            // field 0 is the depth the engine recorded; the rest is the standard record
            let d: usize = f.first().and_then(|v| v.parse().ok()).unwrap_or(0);
            out.push_str(&Self::render_record(&f[1..], d));
            out.push('\n');
        }
        Ok(out)
    }

    /// Live add-player: drop the `sandbag` dummy into a RESERVED match slot. spawn reserves
    /// a spare slot (exist=false, null character); this finds it, loads the dummy's stats
    /// (what a new fighter reads), then the ADDCHAR verb fills the slot
    /// and constructs the fighter live (self-registering into the match). Returns the
    /// engine reply (ADDCHAR surfaces any engine-side error via the link).
    fn add_character(&mut self) -> Result<String> {
        let ch = "sandbag";
        // find the first reserved/empty slot (character is null) in the player settings
        let slot = (0..4).find(|i| {
            let _ = self.op("GC"); let _ = self.op("GET\tcurrentGame"); let _ = self.op("GET\tPlayerSettings"); let _ = self.op(&format!("IDX\t{i}"));
            matches!(self.op("GET\tcharacter").and_then(|_| self.op("READ")),
                     Ok(r) if r == "null" || r == "undefined" || r.trim().is_empty())
        });
        let Some(slot) = slot else {
            return Ok("addCharacter: no free slot (match is full at 4 players). spawn fewer to leave room.".into());
        };
        let _ = self.op(&format!("QUEUE1\t{ch}"));
        let _ = self.op("MLOAD");
        // wait for the dummy's stats to load (exactly what the Character ctor reads)
        // checked each frame the game draws, within the same overall allowance
        let deadline = std::time::Instant::now() + Duration::from_secs(12);
        while std::time::Instant::now() < deadline {
            crate::session::frame_wait(1, Duration::from_millis(400));
            let _ = self.op("STATS");
            if self.op(&format!("CALLS\tgetStats\t{ch}")).is_ok()
                && self.op("READ").map(|r| r.contains("[object")).unwrap_or(false) { break; }
        }
        let r = self.op(&format!("ADDCHAR\t{ch}\t{slot}"))?;
        Ok(format!("addCharacter {ch} → slot {slot}: {r}"))
    }
    fn exit(&mut self) -> Result<()> { crate::platform::end_processes_matching("SSF2-patched"); Ok(()) }
    fn load(&mut self) -> Result<String> { self.op("LOADED") }

    /// SSF2 matchStatus: cheap when idle (short-circuit if no live match), else the
    /// composed `<id>|<dmg>|<anim>` feed read live from the engine.
    /// SSF2 has no script interpreter, so `animFeed(i)` can't be evaluated as hscript;
    /// the same fields are read by reflection instead and returned in the same shape.
    /// Play a named move by telling the character to force the attack its own file calls that.
    ///
    /// The name comes in as Fraymakers spells it, because that is the one vocabulary; this side
    /// is handed the SSF2 label the conversion recorded for it. Without the mapping the name is
    /// passed through, which is right for a file whose label already reads the same.
    fn play_move(&mut self, idx: usize, name: &str) -> Result<String> {
        let label = crate::ssf2_target::ssf2_label_for(name).unwrap_or_else(|| name.to_string());
        let mut ops = self.emit_root(&format!("p{idx}"))?;
        ops.push(format!("CALLS\tforceAttack\t{label}"));
        let r = self.run_ops(&ops, false)?;
        Ok(format!("MOVE:p{idx} {name} -> forceAttack({label}) {}", r.trim()))
    }

    fn char_anim(&mut self, idx: usize) -> Result<Option<crate::debug_target::AnimState>> {
        if !self.match_live() { return Ok(None); }
        Ok(crate::debug_target::AnimState::parse(&self.compose_anim_feed(idx)?))
    }

    /// Open a recording window by TRUNCATING the file the injected ENTER_FRAME recorder
    /// appends to (`abc_inject::inject_frame_recorder`). The recorder always runs; the
    /// host decides what counts as a window, which means no engine-side gate and no
    /// engine round trip at all. `on: false` is a no-op — there's nothing to disarm.
    fn char_hit(&mut self, idx: usize) -> Result<Option<crate::debug_target::HitState>> {
        if !self.match_live() { return Ok(None); }
        Ok(crate::debug_target::HitState::parse(&self.compose_hit_feed(idx)?))
    }

    /// The whole hit window at SSF2's own frame rate, taken from the recorder rather than polled.
    ///
    /// Every read here is a separate reflection round trip, so polling lands a sample about once
    /// every 14 engine frames -- a hitstop can start and finish inside one gap, and the launch
    /// with it. The injected recorder writes a line per frame carrying position, speed and
    /// damage, so the window is opened, the input played, and the frames read back whole.
    fn hit_trace(&mut self, idx: usize, frames: u32, masks: &[u32])
        -> Result<Option<Vec<crate::debug_target::HitState>>> {
        crate::ssf2_link::frames_clear();
        if !masks.is_empty() { let _ = self.seq(masks); }
        // wait on the engine's own clock: the stream itself says how far it has got
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let _ = self.eval_quiet("match.characterCount()"); // pump the socket
            let n = crate::ssf2_link::frames_take().len();
            if n as u32 > frames || std::time::Instant::now() > deadline { break; }
            crate::session::frame_wait(1, std::time::Duration::from_millis(100));
        }
        let pushed = crate::ssf2_link::frames_take();
        if pushed.is_empty() { return Ok(None); } // no recorder in this build: fall back to polling
        // every line names the character it describes, so the window is that character's frames
        Ok(Some(pushed.iter().filter_map(|l| {
            // <label>|<frame>|<x>|<y>|<xspeed>|<yspeed>|<netx>|<nety>|<damage>|<player>
            let f: Vec<&str> = l.split('|').collect();
            if f.len() < 10 { return None; }
            if f[9].trim().parse::<usize>().ok()? != idx { return None; }
            let n = |t: &str| t.trim().parse::<f64>().ok();
            Some(crate::debug_target::HitState {
                damage: n(f[8])?,
                x: n(f[2]).unwrap_or(0.0),
                y: n(f[3]).unwrap_or(0.0),
                state: f[0].trim().to_string(),
                // the NET pair: this engine keeps knockback in its own fields and a launch never
                // reaches the plain speed ones
                vel: Some((n(f[6]).unwrap_or(0.0), n(f[7]).unwrap_or(0.0))),
            })
        }).collect()))
    }

    fn record(&mut self, on: bool) -> Result<String> {
        if on { crate::ssf2_link::frames_clear(); }
        Ok(crate::debug_target::fmt_record(on))
    }

    /// Close the window: read every frame the engine recorded since `record`.
    ///
    /// This is the whole point. The engine is present at every frame and writes one line
    /// per frame, so a 14-frame attack yields 14 lines no matter how slow the host is —
    /// where polling for the same thing sampled about once per 14 frames and reported
    /// `frames_seen=0`. Reading is a file read, not an engine round trip.
    fn frame_trace(&mut self, raw: bool, all: bool) -> Result<String> {
        // A no-op round trip first: the engine's pushes only reach the host when the
        // response reader is draining the socket, so ask it something to flush whatever
        // has queued up since the last command.
        let _ = self.eval_quiet("match.characterCount()");
        // the driven fighter's frames only: every fighter's recorder pushes on the same
        // socket, and two streams read together alternate a run for each of them every frame
        let pushed: Vec<String> = crate::ssf2_link::frames_take().into_iter()
            .filter(|l| all || l.split('|').nth(9).is_none_or(|t| t.trim() == "0"))
            .collect();
        if raw { return Ok(crate::debug_target::fmt_trace_raw(&pushed)); }
        let runs = crate::debug_target::rle_frames(&pushed);
        // end position of each run; both engines' streams carry position per frame now
        let end_of = |upto: usize| pushed.get(upto.saturating_sub(1))
            .and_then(|l| { let f: Vec<&str> = l.split('|').collect();
                if f.len() >= 4 { Some(format!(" end=({},{})", f[2], f[3])) } else { None } })
            .unwrap_or_default();
        let mut seen = 0usize;
        let ends: Vec<Option<String>> = runs.iter().map(|(_, n)| {
            seen += n;
            let e = end_of(seen);
            if e.is_empty() { None } else { Some(e) }
        }).collect();
        Ok(crate::debug_target::fmt_trace(pushed.len(), &runs, &ends))
    }

    fn match_status(&mut self) -> Result<Option<String>> {
        if !self.match_live() { return Ok(None); }
        let feed = self.compose_match_status()?;
        // "MATCHSTATUS:" with no records → treat as empty (no widget rows).
        Ok(if feed.trim_end() == "MATCHSTATUS:" { None } else { Some(feed) })
    }

    /// SSF2 has no stock-icon ripping pipeline yet, so there's no icon to supply —
    /// the matchStatus widget shows a glyph. (A genuine capability gap, declared
    /// explicitly rather than silently skipped in the GUI.)
    fn char_icon(&mut self, _slot: u32) -> Result<Option<String>> { Ok(None) }

    fn window_owners(&self) -> &'static str { "ssf2" }

    /// SSF2's link is a request at a time, with no end of its own to report, so the game is asked
    fn alive(&mut self) -> bool {
        crate::ssf2_link::request("PING", std::time::Duration::from_millis(700)).map(|r| r == "pong").unwrap_or(false)
    }

    fn disconnect(&mut self) { crate::ssf2_link::disconnect(); }
}

impl Ssf2Target {
    /// Resolve a setter argument to a numeric string, host-side, so a setter whose
    /// argument is itself a read (`kill` = `setY(getY() + 3000)`) lowers to a single
    /// property SET. Handles a plain number, a `CState.<NAME>`, one top-level `+`/`-`
    /// between two operands, and otherwise a nested expression evaluated via reflection.
    fn resolve_value(&self, raw: &str) -> Result<String> {
        let s = raw.trim();
        if let Ok(n) = s.parse::<f64>() { return Ok(fmt_num(n)); }
        if let Some((op, lhs, rhs)) = split_binary(s) {
            let a: f64 = self.resolve_value(lhs)?.parse().map_err(|_| anyhow!("non-numeric operand {lhs:?}"))?;
            let b: f64 = self.resolve_value(rhs)?.parse().map_err(|_| anyhow!("non-numeric operand {rhs:?}"))?;
            return Ok(fmt_num(if op == '+' { a + b } else { a - b }));
        }
        if let Some(n) = crate::vocab::cstate_value(s) { return Ok(n.to_string()); }
        let r = self.eval_quiet(s)?;
        r.trim().parse::<f64>().map(fmt_num)
            .map_err(|_| anyhow!("value {s:?} did not evaluate to a number (got {r:?})"))
    }

    /// Run a sequence of navigation ops, then READ (or, for an assignment that
    /// already emitted SETP, just confirm).
    fn run_ops(&self, ops: &[String], read: bool) -> Result<String> {
        // A MISSING MEMBER MUST NOT LOOK LIKE DATA. SSF2's reflection leaves the cursor
        // where it was when a property doesn't exist, so `p0.nonexistent` READs back as
        // `[object Character]` — the receiver — and reads exactly like a real value. That
        // silently produced wrong answers repeatedly: an injected slot that reported NaN,
        // an animation's frame echoing the animation object back, and `info`
        // rendering a missing p1 as four `[object Character]` fields.
        //
        // Detect it precisely rather than by guessing at the shape of the reply: READ once
        // BEFORE the final GET and once after, and if the cursor didn't move while an
        // object is on it, the member is absent. One extra round trip per eval (sub-ms),
        // and only when the expression ends in a property get.
        let ends_in_get = read && ops.last().is_some_and(|o| o.starts_with("GET\t"));
        let mut last = String::new();
        for (i, op) in ops.iter().enumerate() {
            if ends_in_get && i + 1 == ops.len() {
                let before = self.op("READ").unwrap_or_default();
                self.op(op)?;
                let after = self.op("READ")?;
                if after == before && after.starts_with("[object ") {
                    let member = op.split('\t').nth(1).unwrap_or("?");
                    return Err(anyhow!(
                        "no member {member:?} on {after} (the cursor did not move — SSF2 \
                         reflection leaves it in place for a missing property, so this \
                         would otherwise read back as the receiver)"));
                }
                return Ok(after);
            }
            last = self.op(op)?;
        }
        if read { self.op("READ") } else { Ok(last) }
    }

    /// tune on SSF2: `<player>` + the `updateHitboxStats(...)` arg text
    /// `<move>, { stat: val, … })`. Navigates the link's `peptideCur` to the player's
    /// Character, then for each stat sends a TUNE verb that mutates stored attack box 0 of
    /// the named move (SSF2 addresses attacks by move name, not a flat hitbox index).
    fn eval_tune(&self, player: &str, args: &str) -> Result<String> {
        let args = args.trim().trim_end_matches(')').trim();
        // split "<move>, { … }" at the first comma → move name + object text
        let (mv, obj) = args.split_once(',')
            .ok_or_else(|| anyhow!("tune: expected `<move>, {{stats}}` (got {args:?})"))?;
        let mv = mv.trim();
        let obj = obj.trim().trim_start_matches('{').trim_end_matches('}');
        // navigate cur → the target Character (p0/p1/…)
        for op in self.emit_root(player)? { self.op(&op)?; }
        // apply each stat that maps to an SSF2 attack-box setter
        let mut applied: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        for pair in obj.split(',') {
            let pair = pair.trim();
            if pair.is_empty() { continue; }
            let (k, v) = pair.split_once(':')
                .ok_or_else(|| anyhow!("tune: bad stat `{pair}` (expected key:value)"))?;
            let (k, v) = (k.trim(), v.trim());
            match tune_accessor(k) {
                Some(acc) => {
                    // the TUNE verb reads the box stat back after setting; surface any
                    // engine-side error (e.g. an unknown move name → null) instead of
                    // falsely reporting success.
                    let r = self.op(&format!("TUNE\t{mv}\t{acc}\t{v}"))?;
                    if r.contains("ERR") {
                        return Err(anyhow!("tune {player} {mv}: {r} (is {mv:?} a valid move name?)"));
                    }
                    applied.push(format!("{k}={} (box0 {acc}={})", v, r.trim()));
                }
                None => skipped.push(k.to_string()),
            }
        }
        let mut out = format!("tune {player} {mv}: {}", if applied.is_empty() { "nothing applied".into() } else { applied.join(", ") });
        if !skipped.is_empty() { out.push_str(&format!(" (no SSF2 analogue: {})", skipped.join(", "))); }
        Ok(out)
    }

    /// Handle the `commands.hsx` globals that are whole helpers rather than a plain
    /// property navigation, so they produce the SAME effect on SSF2 as the hscript
    /// definitions do on Fraymakers. Returns `Ok(Some(result))` if it owned the
    /// expression, `Ok(None)` to let the generic evaluator handle it.
    ///
    ///   * `log(<expr>)`     → engine `trace(<expr>)`, replies `logged: <expr>`
    ///                         (commands.hsx: `__td.log(msg); return "logged: "+msg`).
    ///   * `matchStatus()`   → the `MATCHSTATUS:` host-poll feed, composed from
    ///                         per-character reflection reads (id|damage|animation),
    ///                         exactly the shape commands.hsx emits on Fraymakers.
    fn eval_commands_hsx(&self, expr: &str) -> Result<Option<String>> {
        let e = expr.trim();
        // log(<arg>) — strip the call and forward the literal argument text.
        if let Some(inner) = e.strip_prefix("log(").and_then(|s| s.strip_suffix(')')) {
            let msg = inner.trim().trim_matches(|c| c == '"' || c == '\'');
            return Ok(Some(self.op(&format!("LOG\t{msg}"))?));
        }
        // matchStatus() — build the feed host-side (no in-bytecode loop needed).
        if e == "matchStatus()" || e == "matchStatus" {
            return Ok(Some(self.compose_match_status()?));
        }
        // iconFeed(i) — SSF2 has no stock-icon ripping pipeline (unlike Fraymakers'
        // commands.hsx::iconFeed), so the feed is empty and the widget keeps its
        // glyph. Answered here so `e iconFeed(n)` behaves rather than throwing.
        if e.starts_with("iconFeed(") && e.ends_with(')') {
            let i = e["iconFeed(".len()..e.len()-1].trim();
            return Ok(Some(format!("ICON:{i}:")));
        }
        Ok(None)
    }

    /// Is a match live right now? A cheap, short-timeout probe used to skip the
    /// (multi-round-trip) matchStatus compose while sitting at the SSF2 menu, so the
    /// host poll doesn't stall on per-field timeouts when there's nothing to read.
    fn match_live(&self) -> bool {
        let t = Duration::from_millis(600);
        let _ = request("GC", t);
        let _ = request("GET\tstageData", t);
        matches!(request("READ", t), Ok(r) if r != "null" && r != "undefined" && !r.trim().is_empty())
    }

    /// Compose the `MATCHSTATUS:` feed from live reflection, mirroring
    /// `commands.hsx::matchStatus`: one `;`-separated `<id>|<damage>|<animation>`
    /// record per character. Every field is read defensively — a missing/sealed
    /// property degrades to `?`/`0` instead of throwing, so the feed never fails
    /// (a thrown poll on Fraymakers would land in chat; here it would time out).
    fn compose_match_status(&self) -> Result<String> {
        // character count = match.getCharacters().length
        let count: usize = self.eval_quiet("match.characterCount()")
            .ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let mut out = String::from("MATCHSTATUS:");
        for i in 0..count {
            if i > 0 { out.push(';'); }
            let base = format!("match.getCharacter({i})");
            // SSF2 accessors verified live against the engine's fighter. The
            // Fraymakers analogue is in commands.hsx::matchStatus (content id |
            // damage | current animation). Each read falls back to the same
            // null-guard sentinel commands.hsx uses on any reflection error.
            let sane = |s: String| if s == "null" || s == "undefined" || s.is_empty() { None } else { Some(s) };
            let id   = self.eval_quiet(&format!("{base}.getLinkageID()")).ok().and_then(sane).unwrap_or_else(|| "?".into());
            let dmg  = self.eval_quiet(&format!("{base}.getDamage()")).ok().and_then(sane).unwrap_or_else(|| "0".into());
            // The FRAME LABEL is the animation name. the current animation's name is the
            // MovieClip symbol ("mario_stand"), which is a Flash symbol name and must never
            // be surfaced as an animation identity (AGENT_CONTEXT: refer to SSF2 animations
            // by xframe/label only). It also disagrees with Fraymakers, which reports the
            // bare "stand", so a widget fed by both engines showed two names for one state.
            // No fallback to the symbol name on purpose: an unknown label reads as "?",
            // which is honest, where a symbol name is confidently wrong.
            let anim = self.eval_quiet(&format!("{base}.MC.currentLabel")).ok().and_then(sane)
                .unwrap_or_else(|| "?".into());
            out.push_str(&format!("{id}|{dmg}|{anim}"));
        }
        Ok(out)
    }

    /// `commands.hsx::animFeed`: the animation CLOCK for one character, in the shared
    /// `<anim>|<frame>|<total>|<x>|<y>|<state>` shape, read live off the character's
    /// MovieClip. Three ways the two engines disagree, all reconciled here so a
    /// cross-engine frame comparison actually compares the same thing:
    ///
    /// * **identity** — `currentLabel` is the timeline label ("stand"), which is what
    ///   Fraymakers reports as `currentAnimation`. the current animation's name is the
    ///   hitbox-animation name ("mario_stand") and would never match.
    /// * **origin** — SSF2 MovieClip frames are 1-based, Fraymakers' are 0-based.
    /// * **total** — SSF2's `totalFrames` is the length of the character's WHOLE
    ///   timeline (every animation concatenated, e.g. 95), not of the current
    ///   animation; Fraymakers reports the current animation's length. There's no
    ///   cheap SSF2 equivalent, so this reports `-1` (unknown) and lets the watcher
    ///   end on a label change or a frame wrap instead of on a frame count. Reporting
    ///   SSF2's number here would make every animation look like it ended early.
    ///
    /// Position is the character's own `X`/`Y` fields, not `getX()` (which carries an
    /// offset).
    ///
    /// SAMPLING RATE — the reason a frame COUNT off this is not trustworthy. Every field
    /// is a separate synchronous reflection round trip over file-IPC, so one sample costs
    /// several, and measured against a live match a sample lands roughly every ~14 SSF2
    /// frames. A 14-frame attack is therefore over between two samples: `await` reports
    /// which animation played (correct) but `frames_seen=0` (useless). `state` is dropped
    /// from the sample for that reason — nothing decides on it, and it was pure latency.
    /// Comparing frame counts against Fraymakers needs ENGINE-SIDE recording (have SSF2
    /// log its own label+frame each tick, then read the trace), not faster polling.
    fn compose_anim_feed(&self, idx: usize) -> Result<String> {
        let base = format!("match.getCharacter({idx})");
        let sane = |s: String| {
            let t = s.trim().to_string();
            if t == "null" || t == "undefined" || t.is_empty() { None } else { Some(t) }
        };
        let Some(anim) = self.eval_quiet(&format!("{base}.MC.currentLabel")).ok().and_then(sane)
        else { return Ok(String::new()) };
        let num = |e: &str| self.eval_quiet(e).ok().and_then(sane)
            .and_then(|s| s.parse::<f64>().ok());
        let frame = num(&format!("{base}.MC.currentFrame")).map(|f| f - 1.0).unwrap_or(-1.0);
        let x = num(&format!("{base}.X")).unwrap_or(0.0);
        let y = num(&format!("{base}.Y")).unwrap_or(0.0);
        Ok(format!("{anim}|{frame}|-1|{x}|{y}|?"))
    }

    /// The hit record, composed from SSF2's own fields.
    ///
    /// Composed from this engine's own accessors, the same way `compose_anim_feed` and
    /// `match_status` are, so the RECORD is the shared one (damage taken, and where the character
    /// is) while the reads are whatever SSF2 calls them.
    ///
    /// What differs is the RATE. Every field is a separate reflection round trip, so a sample
    /// lands roughly every ~14 SSF2 frames. Damage totals still come out right because damage
    /// persists, but the distance moved between two samples covers those frames, not one, so it
    /// is not per-frame speed the way the Fraymakers side is. State is left unread for the same
    /// reason `compose_anim_feed` drops it: pure latency, and nothing decides on it.
    fn compose_hit_feed(&self, idx: usize) -> Result<String> {
        let base = format!("match.getCharacter({idx})");
        let sane = |s: String| {
            let t = s.trim().to_string();
            if t == "null" || t == "undefined" || t.is_empty() { None } else { Some(t) }
        };
        let num = |e: &str| self.eval_quiet(e).ok().and_then(sane)
            .and_then(|s| s.parse::<f64>().ok());
        let Some(d) = num(&format!("{base}.getDamage()")) else { return Ok(String::new()) };
        let x = num(&format!("{base}.X")).unwrap_or(0.0);
        let y = num(&format!("{base}.Y")).unwrap_or(0.0);
        Ok(format!("{d}|{x}|{y}|?"))
    }

    /// Like `eval`, but never recurses into the commands.hsx interceptor and is
    /// used only for the small reads `match_status` composes. (Plain navigation;
    /// reflection errors surface as `Err` so the caller can substitute a sentinel.)
    fn eval_quiet(&self, expr: &str) -> Result<String> {
        let (root, accesses, _) = parse_path(expr)?;
        let mut ops = self.emit_root(&root)?;
        let mut i = 0;
        while i < accesses.len() {
            match &accesses[i] {
                Access::Member(m) if crate::vocab::is_passthrough(m) && i + 1 < accesses.len() => {
                    if let Access::Member(next) = &accesses[i + 1] {
                        ops.push(format!("GET\t{}", crate::vocab::member_alias(next)));
                        i += 2; continue;
                    }
                    ops.push(format!("GET\t{m}"));
                }
                Access::Member(m) => ops.push(format!("GET\t{}", crate::vocab::member_alias(m))),
                Access::Index(n) => ops.push(format!("IDX\t{n}")),
                Access::Call(name, args) => ops.extend(self.emit_call(name, args)?),
            }
            i += 1;
        }
        self.run_ops(&ops, true)
    }
}

impl Ssf2Target {
    /// the game's stage frame rate, read through the walk verbs (no fighter needed)
    fn stage_rate(&self) -> Option<f64> {
        self.op("ROOT").ok()?;
        self.op("GET\tstage").ok()?;
        self.op("GET\tframeRate").ok()?;
        self.op("READ").ok()?.trim().parse().ok()
    }
    fn set_stage_rate(&self, rate: f64) {
        let _ = self.op("ROOT");
        let _ = self.op("GET\tstage");
        let _ = self.op(&format!("SETP\tframeRate\t{rate}"));
    }

    /// a match asked for as the game comes up can lose its place to what the title screen was still loading, and never
    /// loads: one with no stage a third of the way through its allowance is asked for once more
    fn spawn_at(&mut self, args: &SpawnArgs, rate: Option<f64>) -> Result<String> {
        if let Some(said) = self.spawn_once(args, rate, 3)? { return Ok(said); }
        if rate.is_some() { self.set_stage_rate(240.0); }
        self.spawn_once(args, rate, 1)?.ok_or_else(|| anyhow!("the stage {} did not load: is it one of this game's?", args.stage.clone().unwrap_or_else(|| crate::config::Config::load().ssf2_stage())))
    }

    /// `None`: its stage did not load within that part of the allowance
    fn spawn_once(&mut self, args: &SpawnArgs, rate: Option<f64>, part: u32) -> Result<Option<String>> {
        // `--versus` (args.force_versus) is a no-op here BY DESIGN: SSF2 has no separate
        // training mode, every match is a versus Game, so the flag that forces versus on
        // Fraymakers is already the only mode on SSF2. Same engine-subset parity as assists
        // being Fraymakers-only and stamina being SSF2-only. We accept it and ignore it.
        let _ = args.force_versus;
        crate::ssf2_link::anim_reset();
        // Stage: caller-supplied, else the configured SSF2 stage (parity with how
        // Fraymakers resolves its stage from config — names differ per engine).
        let stage = args.stage.clone()
            .unwrap_or_else(|| crate::config::Config::load().ssf2_stage());
        // SHARED match rules (match_settings.conf — the same source Fraymakers bakes
        // into its start-match), so an SSF2 spawn plays by the same rules.
        let ms = crate::interpreter::load_match_settings();
        // Players: comma-separated character list; player 0 is the one you control,
        // the rest are idle dummies. (Assists are Fraymakers-only → ignored here.)
        let chars: Vec<String> = if args.characters.is_empty() {
            vec![args.character().to_string()]
        } else { args.characters.clone() };
        let n = chars.len().max(1);
        // Reserve one spare slot (capped at SSF2's 4-player max) so `addCharacter` has a
        // pre-allocated slot to fill live — the match's player containers are fixed-size
        // once the match starts, so a slot can't be grown afterward. The spare is marked
        // as not taking part, with no character, below, so the start skips it (no ghost fighter).
        let slots = (n + 1).min(4);

        // a match already running is ended first: the engine's own start ignores a new game
        // while one is in progress, so the spawn would answer as if it had happened and leave
        // the old match playing. its own end-of-match path is used, then its stage data freed
        if self.match_live() {
            // the engine's own end of a game first: it stops the match's per-frame loop and
            // its fighters' events. skipped, the old fighters kept polling the controller the
            // new ones were handed (a one-frame tap was eaten) and their scripts kept throwing
            let _ = self.eval("GC.stageData.endGame(true)");
            crate::session::frame_wait(6, Duration::from_millis(1500));
            if rate.is_some() { self.set_stage_rate(240.0); }
            let _ = self.eval("MC.disposeAllMenus()");
            let _ = self.eval("GC.endMatch()");
            let _ = self.eval("GC.destroyStageData()");
            crate::session::frame_wait(2, Duration::from_millis(400));
        }
        // (ending a match puts the game back on its own frame rate: raised again for the rest)
        if rate.is_some() { self.set_stage_rate(240.0); }
        // SPAWN: build a VERSUS Game with `slots` player slots, set player 0's character,
        // queue stage+char0, load. (3rd arg = slot count → Game(slots, VERSUS).)
        self.op(&format!("SPAWN\t{}\t{}\t{}", chars[0], stage, slots))?;

        // Add players 1..N: each is an idle dummy — a human slot (so NO CPU AI) that
        // simply never receives input (only player 0 is driven by the input injector),
        // so it stands still. Set character (SETS = string set; SETP coerces to Number),
        // queue its resources, then re-drive the load for them.
        // (`PEPTIDE_SSF2_CPU_LEVEL=9` makes them computer players of that level instead, so they
        // fight: a busy match to measure the game's own cost on)
        let cpu = std::env::var("PEPTIDE_SSF2_CPU_LEVEL").ok().and_then(|v| v.parse::<u32>().ok()).filter(|l| (1..=9).contains(l));
        for (i, ch) in chars.iter().enumerate().skip(1) {
            let _ = self.op("GC"); let _ = self.op("GET\tcurrentGame"); let _ = self.op("GET\tPlayerSettings"); let _ = self.op(&format!("IDX\t{i}"));
            let _ = self.op(&format!("SETS\tcharacter\t{ch}"));
            match cpu {
                Some(level) => { let _ = self.op("SETP\thuman\t0"); let _ = self.op(&format!("SETP\tlevel\t{level}")); }
                None => { let _ = self.op("SETP\thuman\t1"); }
            }
            let _ = self.op("SETP\tcostume\t0");
            let _ = self.op(&format!("QUEUE1\t{ch}"));
        }
        if n > 1 { let _ = self.op("MLOAD"); }

        // Mark reserved spare slots [n..slots) as non-participating (not taking part, no
        // character) so the match start skips them and the match doesn't count
        // them as fighters. addCharacter later flips exist=true and fills one.
        for i in n..slots {
            let _ = self.op("GC"); let _ = self.op("GET\tcurrentGame"); let _ = self.op("GET\tPlayerSettings"); let _ = self.op(&format!("IDX\t{i}"));
            let _ = self.op("SETP\texist\t0"); // the slot's character stays null, so the match start skips it
        }

        // Apply the FULL match config on the REAL config objects BEFORE startMatch reads
        // them. Global rules and the per-player stock count each live
        // on the game's own config objects (which ones: docs/SSF2_CHARACTER_API.local.md);
        // the stock count is set where the match start reads it, not on its display copy. Best-effort; never fail the
        // spawn over a single setting. cur stays put across the SETPs.
        let ut = if ms.time > 0 { 1 } else { 0 };
        let team = if ms.team_damage { 1 } else { 0 };
        let stam = if ms.using_stamina { 1 } else { 0 };
        let _ = self.op("GC"); let _ = self.op("GET\tcurrentGame"); let _ = self.op("GET\tLevelData");
        let _ = self.op(&format!("SETP\tlives\t{}", ms.lives));
        let _ = self.op("SETP\tusingLives\t1");
        let _ = self.op(&format!("SETP\ttime\t{}", ms.time));
        let _ = self.op(&format!("SETP\tusingTime\t{ut}"));
        let _ = self.op(&format!("SETP\tdamageRatio\t{}", ms.damage_ratio));
        let _ = self.op(&format!("SETP\tteamDamage\t{team}"));
        let _ = self.op(&format!("SETP\tusingStamina\t{stam}"));
        let _ = self.op(&format!("SETP\tstartStamina\t{}", ms.start_stamina));
        let _ = self.op(&format!("SETP\tstartDamage\t{}", ms.start_damage));
        let _ = self.op(&format!("SETP\tsizeRatio\t{}", ms.size_ratio));
        // Live goes straight to the fighters, as it does in Fraymakers
        if std::env::var_os("PEPTIDE_SSF2_AT_ONCE").is_some() { for show in ["showCountdown", "showEntrances"] { let _ = self.op(&format!("SETP\t{show}\t0")); } }
        // per-player rules (lives = the real stock source; damage/start-damage)
        for i in 0..n {
            let _ = self.op("GC"); let _ = self.op("GET\tcurrentGame"); let _ = self.op("GET\tPlayerSettings"); let _ = self.op(&format!("IDX\t{i}"));
            let _ = self.op(&format!("SETP\tlives\t{}", ms.lives));
            let _ = self.op(&format!("SETP\tdamageRatio\t{}", ms.damage_ratio));
            let _ = self.op(&format!("SETP\tstartDamage\t{}", ms.start_damage));
        }
        // items (best-effort; ItemFrequency on the Game)
        let _ = self.op("GC"); let _ = self.op("GET\tcurrentGame");
        let _ = self.op(&format!("SETP\tItemFrequency\t{}", ms.item_frequency));

        // wait for the stage library to register (load-ready signal). More slack for
        // multiplayer (extra character resources to decrypt/parse).
        // checked each frame the game draws (its own clock), within the same overall allowance.
        // the stage's song joins what is loading as the stage comes in, and a match started
        // without it can put its fighters at 0,0: everything asked for has to be there too
        let (mut staged, mut ready) = (false, false);
        let (began, allowed) = (std::time::Instant::now(), Duration::from_millis(400 * (40 + 15 * (n as u64 - 1)).max(40)));
        while began.elapsed() < if staged { allowed } else { allowed / part } {
            crate::session::frame_wait(1, Duration::from_millis(400));
            // the resource table is selected before every ask: the settings above leave the
            // match's own objects selected, and CALLS sets cur to what it got. a call that
            // throws still answers, with its error, and leaves cur where it was, so the reply
            // is checked too: an object that was already selected is not the stage's library
            if !staged {
                let _ = self.op("RM");
                let asked = self.op(&format!("CALLS\tgetLibraryMC\tstage_{stage}"))
                    .map(|r| !r.starts_with("ERR")).unwrap_or(false);
                staged = asked && self.op("READ").map(|r| r.contains("[object")).unwrap_or(false);
            }
            if staged && self.op("LOADED").is_ok_and(|r| r.trim() == "true") { ready = true; break; }
        }
        // the match starts at the game's own rate
        if let Some(r) = rate { self.set_stage_rate(r); }
        // a match started with no stage never comes up, and the next one does not either
        if !staged { return Ok(None); }
        self.op("GO")?;

        Ok(Some(format!("spawn {} on {} (versus, {} player(s): lives={}, time={}, damage_ratio={}, loaded={ready})",
                   chars.join(","), stage, n, ms.lives, ms.time, ms.damage_ratio)))
    }
}

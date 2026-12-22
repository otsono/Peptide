//! A fighter's jumps, written for the animation the code is in.
//!
//! The source's code jumps its clip to a label or a frame; here a clip is cut into animations, so
//! where a jump goes depends on which one plays. The writer leaves each jump as a mark
//! (`stanceJump("label", "Class")`, `toClipFrame(n, "Class")`, `clipFrame("Class")`), and this puts
//! the engine call in its place: in a frame's code for the one animation that code is on, in a
//! function for the animations whose code runs it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::compile::quote;

/// (animation, label, whether the label is its first frame), by the clip's class
type Labels = BTreeMap<String, Vec<(String, String, bool)>>;
/// (animation, its first clip frame, how many), by the clip's class
type Frames = BTreeMap<String, Vec<(String, u32, u32)>>;

pub struct Jumps<'a> {
    pub labels: &'a Labels,
    pub frames: &'a Frames,
    /// the animations whose first frame's own code moves the fighter on, or jumps
    pub risky: BTreeSet<String>,
    /// those of them a jump goes past the first frame of (`playLabelIn`)
    pub past: RefCell<BTreeSet<String>>,
    pub landings: Landings,
    /// the animation each attack that lands the engine's way lands in
    pub landed: RefCell<BTreeMap<String, String>>,
    /// the animations of an attack (any other lands the engine's own way)
    pub attacks: BTreeSet<String>,
}

/// the functions a fighter's own landings go through
#[derive(Default)]
pub struct Landings {
    /// a listener that only lands it: in which of the engine's landing animations
    pub plain: BTreeMap<String, &'static str>,
    /// a listener that only goes on from a label of the clip: the label, the clip's class, and the
    /// stats it sets for it
    pub on: BTreeMap<String, (String, String, Vec<(String, String)>)>,
    /// a function that swaps one for the other: (the one that goes on, the one that lands)
    pub swap: BTreeMap<String, (String, String)>,
}

impl Landings {
    pub fn of(uses: &Uses) -> Landings {
        let mut l = Landings::default();
        for (n, body) in &uses.bodies {
            let lines: Vec<&str> = body.lines().skip(1).map(str::trim).filter(|t| !t.is_empty() && *t != "}" && !t.starts_with("//") && !t.starts_with("self.removeEventListener(GameObjectEvent.LAND,")).collect();
            match lines.as_slice() {
                ["self.toState(CState.LAND);"] => { l.plain.insert(n.clone(), "land_light"); }
                ["self.toState(CState.LAND, \"land_heavy\");"] => { l.plain.insert(n.clone(), "land_heavy"); }
                _ => {}
            }
            let mut to = None;
            let mut stats = Vec::new();
            let only = lines.iter().all(|t| {
                if let Some(b) = t.strip_prefix("self.updateAnimationStats({ ").and_then(|r| r.strip_suffix(" });")) {
                    for kv in b.split(", ") { if let Some((k, v)) = kv.split_once(": ") { stats.push((k.to_string(), v.to_string())); } }
                    return true;
                }
                let Some((args, _)) = t.strip_prefix("stanceJump(").and_then(|_| call_args(t, 11)).filter(|_| to.is_none()) else { return false };
                to = Some((args[0].trim_matches('"').to_string(), args.get(1).map(|c| c.trim_matches('"').to_string()).unwrap_or_default()));
                args[0].starts_with('"')
            });
            if let (true, Some((label, class))) = (only, to) { l.on.insert(n.clone(), (label, class, stats)); }
        }
        let two = crate::re!(r"^function \w+\(\??(\w+)\) \{\n\tif \((\w+)\) \{\n((?:\t\t[^\n]*\n)*)\t\} else \{\n((?:\t\t[^\n]*\n)*)\t\}\n\}$");
        let adds = crate::re!(r"self\.addEventListener\(GameObjectEvent\.LAND, (\w+)");
        for (n, body) in &uses.bodies {
            let Some(c) = two.captures(body).filter(|c| c[1] == c[2]) else { continue };
            let (Some(a), Some(b)) = (adds.captures(&c[3]), adds.captures(&c[4])) else { continue };
            if l.on.contains_key(&a[1]) && l.plain.contains_key(&b[1]) { l.swap.insert(n.clone(), (a[1].to_string(), b[1].to_string())); }
        }
        l
    }
}

/// where the code being written is
enum At<'x> {
    /// an animation and the engine frame's index in it
    Frame(&'x str, u32),
    /// a function, the animations it may run in (none known: any that shows the clip), and whether
    /// it may be told again and again
    Function(&'x BTreeSet<String>, bool),
}

/// the engine's state for an animation it moves in: entering one by its animation alone would leave
/// the fighter in the state it was in
fn movement(anim: &str) -> Option<&'static str> {
    Some(match anim {
        "dash" => "DASH", "run" => "RUN", "run_turn" => "RUN_TURN", "skid" => "SKID",
        "walk_in" => "WALK_IN", "walk_loop" => "WALK_LOOP", "walk_out" => "WALK_OUT",
        // (a pummel done holds on: only from the hold is there another, or a throw)
        "grab_hold" => "GRAB_HOLD",
        _ => return None,
    })
}
fn start(anim: &str) -> String {
    match movement(anim) { Some(s) => format!("self.toState(CState.{s})"), None => format!("self.playAnimation({})", quote(anim)) }
}

impl Jumps<'_> {
    /// from one animation: the statements that take it to a label, none where it is there already
    fn from(&self, class: &str, label: &str, a: &str, index: Option<u32>) -> Vec<String> {
        // (a function several clips share: the one the animation shows)
        let class = if class.is_empty() || class.contains('|') { self.class_of(a, Some(label)).unwrap_or("") } else { class };
        let hits: Vec<&(String, String, bool)> = self.hits(class).into_iter().filter(|h| h.1 == label).collect();
        if let Some(h) = hits.iter().find(|h| h.0 == a) {
            if !h.2 { return vec![format!("self.playFrameLabel({})", quote(label))] }
            if index == Some(0) { return vec![] }
            return vec![format!("self.playAnimation({})", quote(a))];
        }
        match hits.first() { Some(h) => self.across(h, label), None => vec![] }
    }

    /// into another animation of the clip, at a label of it
    fn across(&self, h: &(String, String, bool), label: &str) -> Vec<String> {
        if h.2 { return vec![start(&h.0)] }
        if self.risky.contains(&h.0) {
            self.past.borrow_mut().insert(h.0.clone());
            return vec![format!("playLabelIn({}, {})", quote(&h.0), quote(label))];
        }
        vec![start(&h.0), format!("self.playFrameLabel({})", quote(label))]
    }

    /// what the clips of a class show (of several, `A|B`, for code they share)
    fn hits(&self, class: &str) -> Vec<&(String, String, bool)> { class.split('|').filter_map(|c| self.labels.get(c)).flatten().collect() }
    fn rows(&self, class: &str) -> Vec<&(String, u32, u32)> { class.split('|').filter_map(|c| self.frames.get(c)).flatten().collect() }

    /// the class of the clip an animation shows (the one with the label, where it shows several)
    fn class_of(&self, a: &str, label: Option<&str>) -> Option<&str> {
        let shows = || self.frames.iter().filter(|(_, v)| v.iter().any(|(n, _, _)| n == a)).map(|(c, _)| c.as_str());
        shows().find(|c| label.is_some_and(|l| self.labels.get(*c).is_some_and(|h| h.iter().any(|x| x.1 == l)))).or_else(|| shows().next())
    }

    /// the animations that show a class's clip (every class's with the label, for none named), of
    /// those the code runs in where any do
    fn anims(&self, class: &str, label: Option<&str>, runs: &BTreeSet<String>) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for (c, v) in self.frames {
            if !class.is_empty() && !class.split('|').any(|k| k == c) { continue }
            if class.is_empty() && label.is_some_and(|l| !self.labels.get(c).is_some_and(|h| h.iter().any(|x| x.1 == l))) { continue }
            for (a, _, _) in v { if !all.contains(a) { all.push(a.clone()); } }
        }
        let some: Vec<String> = all.iter().filter(|a| runs.contains(*a)).cloned().collect();
        if some.is_empty() { all } else { some }
    }

    fn to_label(&self, class: &str, label: &str, at: &At) -> Vec<String> {
        let (runs, again) = match at {
            At::Frame(a, i) => return self.from(class, label, a, Some(*i)),
            At::Function(runs, again) => (*runs, *again),
        };
        let anims = self.anims(class, Some(label), runs);
        let mut ways: Vec<(Vec<String>, Vec<String>)> = Vec::new();
        for a in &anims {
            let way = self.from(class, label, a, None);
            if way.is_empty() { continue }
            match ways.iter_mut().find(|(w, _)| *w == way) { Some((_, from)) => from.push(a.clone()), None => ways.push((way, vec![a.clone()])) }
        }
        // (told again and again, it starts an animation once)
        let once = |w: &Vec<String>, from: &[String]| -> Vec<String> {
            match w.as_slice() {
                [one] if again && from.len() > 1 => {
                    let to = self.labels.values().flatten().find(|h| h.1 == label && h.2 && start(&h.0) == *one).map(|h| h.0.clone());
                    match to { Some(t) if from.contains(&t) => vec![format!("if (self.getAnimation() != {}) {one}", quote(&t))], _ => w.clone() }
                }
                _ => w.clone(),
            }
        };
        match ways.as_slice() {
            [] => vec![],
            [(w, from)] => once(w, from),
            // (a label inside one animation, reached from it and from another)
            [(a, _), (b, _)] if a.len() == 1 && b.len() == 2 && b[1] == a[0] => self.enter(b),
            [(b, _), (a, _)] if a.len() == 1 && b.len() == 2 && b[1] == a[0] => self.enter(b),
            _ => {
                let mut out = vec!["switch (self.getAnimation()) {".to_string()];
                for (w, from) in &ways { out.push(format!("\tcase {}: {};", from.iter().map(|a| quote(a)).collect::<Vec<_>>().join(", "), w.join("; "))); }
                out.push("}".into());
                out
            }
        }
    }
    fn enter(&self, w: &[String]) -> Vec<String> {
        let anim = w[0].split('"').nth(1).unwrap_or("");
        if anim.is_empty() { return w.to_vec() }
        vec![format!("if (self.getAnimation() != {}) {}", quote(anim), w[0]), w[1].clone()]
    }

    /// to a label worked out as it runs
    fn to_text(&self, class: &str, expr: &str, at: &At) -> Vec<String> {
        let plain = vec![format!("self.playFrameLabel({expr})")];
        let class = match (class, at) { ("", At::Frame(a, _)) => self.class_of(a, None).unwrap_or(""), (c, _) => c };
        let hits = self.hits(class);
        if hits.is_empty() { return plain }
        // (one that starts or ends with text written out is one of the labels that do)
        let head = expr.strip_prefix('"').and_then(|r| r.split_once('"')).map(|(h, _)| h).unwrap_or("");
        let mut names: Vec<&str> = hits.iter().map(|h| h.1.as_str()).filter(|l| l.starts_with(head)).collect();
        names.sort();
        names.dedup();
        let ways: Vec<(&str, Vec<String>)> = names.iter().map(|l| (*l, self.to_label(class, l, at))).filter(|(_, w)| !w.is_empty()).collect();
        if ways.iter().all(|(l, w)| *w == [format!("self.playFrameLabel({})", quote(l))]) { return plain }
        let mut out = vec![format!("switch ({expr}) {{")];
        for (l, w) in &ways { out.push(format!("\tcase {}: {}{}", quote(l), w.join(if w.len() > 1 && w[0].ends_with('{') { "\n\t" } else { "; " }), if w.last().is_some_and(|x| x == "}") { "" } else { ";" })); }
        out.push("}".into());
        out
    }

    /// to a frame of the clip by its number
    fn to_frame(&self, class: &str, expr: &str, at: &At) -> Vec<String> {
        let whole = |f: u32| -> String {
            let e = if expr.contains(['/', '.']) && !expr.ends_with(".get()") { format!("Std.int({expr})") } else if expr.contains([' ']) { format!("({expr})") } else { expr.to_string() };
            if f == 1 { format!("{e} * 2 - 1") } else { format!("({e} - {f}) * 2 + 1") }
        };
        let class = match (class, at) { ("", At::Frame(a, _)) => self.class_of(a, None).unwrap_or(""), (c, _) => c };
        let none = BTreeSet::new();
        let (runs, one): (&BTreeSet<String>, Option<&str>) = match at { At::Frame(a, _) => (&none, Some(a)), At::Function(r, _) => (r, None) };
        let rows = self.rows(class);
        let anims = match one { Some(a) => vec![a.to_string()], None => self.anims(class, None, runs) };
        if let Ok(n) = expr.parse::<u32>() {
            let shows = |r: &&&(String, u32, u32)| n >= r.1 && n < r.1 + r.2;
            let here: Vec<&&(String, u32, u32)> = rows.iter().filter(|r| anims.contains(&r.0)).filter(shows).collect();
            if here.len() == anims.len() && here.iter().all(|r| r.1 == here[0].1) && !here.is_empty() {
                return vec![format!("self.playFrame({})", (n - here[0].1) * 2 + 1)];
            }
            if let Some(r) = rows.iter().find(shows) {
                let mut out = vec![if anims.contains(&r.0) { format!("if (self.getAnimation() != {}) {}", quote(&r.0), start(&r.0)) } else { start(&r.0) }];
                out.push(format!("self.playFrame({})", (n - r.1) * 2 + 1));
                return out;
            }
            return vec![];
        }
        // (so many frames on from the one it is on)
        if let Some(c) = crate::re!(r"^Std\.int\(\(self\.getCurrentFrame\(\) \+ \d+\) / 2\) ([+-]) (\d+)$").captures(expr) {
            if anims.len() == 1 || rows.iter().all(|r| anims.contains(&r.0)) { return vec![format!("self.playFrame(self.getCurrentFrame() {} {})", &c[1], c[2].parse::<u32>().unwrap_or(0) * 2)] }
        }
        // (a clip one animation shows whole, or every animation it may run in shows from one frame on)
        let froms: BTreeSet<u32> = rows.iter().filter(|r| anims.contains(&r.0)).map(|r| r.1).collect();
        let last = rows.iter().map(|r| r.1 + r.2).max().unwrap_or(0);
        if froms.len() == 1 && rows.iter().filter(|r| anims.contains(&r.0)).all(|r| r.1 + r.2 == last) { return vec![format!("self.playFrame({})", whole(*froms.iter().next().unwrap_or(&1)))] }
        let list = |f: &dyn Fn(&(String, u32, u32)) -> String| rows.iter().map(|r| f(r)).collect::<Vec<_>>().join(", ");
        vec![format!("goToFrame({expr}, [{}], [{}], [{}])", list(&|r| quote(&r.0)), list(&|r| r.1.to_string()), list(&|r| r.2.to_string()))]
    }

    /// the frame of the clip it shows, and that frame against a number
    fn frame_of(&self, class: &str, at: &At, against: Option<(&str, i64)>) -> String {
        let class = match (class, at) { ("", At::Frame(a, _)) => self.class_of(a, None).unwrap_or(""), (c, _) => c };
        let rows = self.rows(class);
        let from = |a: &str| rows.iter().find(|r| r.0 == a).map(|r| r.1);
        let test = |v: &str| against.map(|(op, n)| format!("{v} {op} {n}")).unwrap_or_else(|| v.to_string());
        let froms: BTreeSet<u32> = match at {
            At::Frame(a, i) => return match from(a) { Some(f) => test(&(f + i / 2).to_string()), None => test("clipFrame()") },
            At::Function(runs, _) => if rows.is_empty() { BTreeSet::new() } else { self.anims(class, None, runs).iter().filter_map(|a| from(a)).collect() },
        };
        if froms.len() != 1 { return test("clipFrame()") }
        let f = *froms.iter().next().unwrap_or(&1) as i64;
        if let Some((op, n)) = against {
            let e = 2 * (n - f);
            match op { ">=" | "<" => return format!("self.getCurrentFrame() {op} {}", e + 1), ">" | "<=" => return format!("self.getCurrentFrame() {op} {}", e + 2), _ => {} }
        }
        test(&if f == 1 { "Std.int((self.getCurrentFrame() + 1) / 2)".to_string() } else { format!("Std.int((self.getCurrentFrame() + {}) / 2)", 2 * f - 1) })
    }

    /// a frame's code with its jumps written
    pub fn frame(&self, code: &str, anim: &str, index: u32) -> String { self.write(code, &At::Frame(anim, index)) }

    /// a function's code with its jumps written: the animations whose code runs it, and whether a
    /// timer does
    pub fn function(&self, code: &str, runs: &BTreeSet<String>, again: bool) -> String { self.write(code, &At::Function(runs, again)) }

    /// the animation a listener that goes on from a label lands in, where the label starts one
    fn lands_in(&self, on: &str, at: &At) -> Option<Vec<(String, String)>> {
        let (label, class, _) = self.landings.on.get(on)?;
        let anims: Vec<String> = match at { At::Frame(a, _) => vec![a.to_string()], At::Function(runs, _) => self.anims(class, Some(label), runs) };
        anims.into_iter().map(|a| {
            let class = if class.is_empty() || class.contains('|') { self.class_of(&a, Some(label))? } else { class };
            let h = self.hits(class).into_iter().find(|h| h.1 == *label)?;
            (h.2 && h.0 != a).then(|| (a, h.0.clone()))
        }).collect::<Option<Vec<_>>>().filter(|v| !v.is_empty())
    }

    /// a frame's code with only its landings written
    pub fn landed_frame(&self, code: &str, anim: &str) -> String { self.land(code, &At::Frame(anim, 0)) }

    /// its landings, as the engine's own where it has one for them
    fn land(&self, code: &str, at: &At) -> String {
        let call = crate::re!(r"(?m)^(\t*)(\w+)\((true|false)\);$");
        let out = call.replace_all(code, |c: &regex::Captures| {
            let Some((on, plain)) = self.landings.swap.get(&c[2]) else { return c[0].to_string() };
            // (one whose `continue` is further on in the same animation listens for its landing)
            let Some(to) = self.lands_in(on, at) else {
                let (t, to) = (&c[1], quote(self.landings.plain.get(plain).copied().unwrap_or("land_light")));
                return if &c[3] == "true" { format!("{t}self.updateAnimationStats({{ landType: LandType.NONE }});\n{t}self.addEventListener(GameObjectEvent.LAND, {on});") }
                    else { format!("{t}self.removeEventListener(GameObjectEvent.LAND, {on});\n{t}self.updateAnimationStats({{ landType: LandType.NORMAL, landAnimation: {to} }});") }
            };
            self.landed.borrow_mut().extend(to);
            format!("{}Common.setAutocancel({});", &c[1], &c[3] == "false")
        }).into_owned();
        let listen = crate::re!(r"(?m)^(\t*)self\.(add|remove)EventListener\(GameObjectEvent\.LAND, (\w+)(?:, \{[^}]*\})?\);\n?");
        listen.replace_all(&out, |c: &regex::Captures| {
            let end = if c[0].ends_with('\n') { "\n" } else { "" };
            let attack = match at { At::Frame(a, _) => self.attacks.contains(*a), At::Function(runs, _) => runs.is_empty() || runs.iter().any(|a| self.attacks.contains(a)) };
            let to = match self.landings.plain.get(&c[3]) {
                Some(_) if !attack => return String::new(),
                Some(a) => a.to_string(),
                None => match self.lands_in(&c[3], at) { Some(v) if v.iter().all(|x| x.1 == v[0].1) => v[0].1.clone(), _ => return c[0].to_string() },
            };
            if &c[2] == "add" { format!("{}self.updateAnimationStats({{ landType: LandType.NORMAL, landAnimation: {} }});{end}", &c[1], quote(&to)) }
            else { format!("{}self.updateAnimationStats({{ landType: LandType.NONE }});{end}", &c[1]) }
        }).into_owned()
    }

    fn write(&self, code: &str, at: &At) -> String {
        let mut out = self.land(code, at);
        let marks = crate::re!(r"\b(stanceJump|toClipFrame|clipFrame)\(");
        let mut from = 0;
        while let Some((head, open, name)) = marks.captures_at(&out, from).and_then(|c| Some((c.get(0)?.start(), c.get(0)?.end(), c[1].to_string()))) {
            if out[..head].ends_with("function ") { from = open; continue }
            let Some((args, end)) = call_args(&out, open) else { break };
            let class = |i: usize| args.get(i).map(|s| s.trim_matches('"').to_string()).unwrap_or_default();
            if name == "clipFrame" {
                if args.is_empty() { from = open; continue }
                let before = out[..head].trim_end();
                let alone = before.ends_with(['(', '&', '|', '=', '{', ';', '?']) || before.ends_with("return");
                let after = crate::re!(r"^ (>=|<=|==|!=|<|>) (\d+)\b").captures(&out[end..]).filter(|_| alone);
                let (text, end) = match &after {
                    Some(c) => (self.frame_of(&class(0), at, Some((c.get(1).map(|m| m.as_str()).unwrap_or(""), c[2].parse().unwrap_or(0)))), end + c.get(0).map(|m| m.len()).unwrap_or(0)),
                    None => (self.frame_of(&class(0), at, None), end),
                };
                out.replace_range(head..end, &text);
                from = head + text.len();
                continue;
            }
            // (its argument may hold a mark of its own: that first)
            let inner = self.write(&args[0], at);
            let mut stmts = match (&name[..], inner.strip_prefix('"').and_then(|r| r.strip_suffix('"')).filter(|l| !l.contains('"'))) {
                ("stanceJump", Some(l)) => self.to_label(&class(1), l, at),
                ("stanceJump", None) => self.to_text(&class(1), &inner, at),
                _ => self.to_frame(&class(1), &inner, at),
            };
            // (after its code ended the animation or started another: only while it still plays it)
            if let At::Frame(a, _) = at {
                let line = out[..head].rfind('\n').map(|i| i + 1).unwrap_or(0);
                let own = out[line..head].chars().take_while(|c| *c == '\t').count();
                let moved = out[..line].lines().rev().take_while(|l| !l.trim().is_empty()).filter(|l| l.chars().take_while(|c| *c == '\t').count() <= own)
                    .any(|l| ["self.endAnimation()", "self.toState(", "startAttack(", "forceAttackAsked("].iter().any(|k| l.trim_start().starts_with(k)));
                if moved && !stmts.is_empty() { stmts = vec![format!("if (self.getAnimation() == {}) {}", quote(a), if stmts.len() == 1 { stmts[0].clone() } else { format!("{{ {}; }}", stmts.join("; ")) })]; }
            }
            let line = out[..head].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let indent: String = out[line..head].chars().take_while(|c| *c == '\t').collect();
            let end = if out[end..].starts_with(';') { end + 1 } else { end };
            if out[line..head] == indent {
                if stmts.is_empty() {
                    let stop = if out[end..].starts_with('\n') { end + 1 } else { end };
                    out.replace_range(line..stop, "");
                    from = line;
                    continue;
                }
                let text = stmts.iter().map(|s| if s.ends_with(['{', '}', ';', ',']) { s.clone() } else { format!("{s};") }).collect::<Vec<_>>().join(&format!("\n{indent}")).replace("\n\t\t\n", "\n");
                out.replace_range(head..end, &text);
                from = head + text.len();
            } else {
                // (in a line with more on it: one statement, or a block of them)
                let text = match stmts.as_slice() { [] => "{}".to_string(), [s] => format!("{s};"), s => format!("{{ {} }}", s.iter().map(|x| if x.ends_with(['{', '}', ';']) { x.trim().to_string() } else { format!("{};", x.trim()) }).collect::<Vec<_>>().join(" ")) };
                out.replace_range(head..end, &text);
                from = head + text.len();
            }
        }
        // (a branch left with nothing in it)
        let empty = crate::re!(r"(?m)^(\t*)\} else \{\n\t*\}$");
        let bare = crate::re!(r"(?m)^\t*if \([^\n;{}]*\) \{\n\t*\}(?:\n|\z)");
        let other = crate::re!(r"(?m)^(\t*)if \(([^\n;{}]*)\) \{\n\t*\} else \{$");
        let out = empty.replace_all(&out, "$1}").into_owned();
        let out = other.replace_all(&out, "${1}if (!($2)) {").into_owned();
        if out != code { quiet_ifs(&out, bare) } else { out }
    }
}

/// empty `if`s whose test only reads, taken out
fn quiet_ifs(code: &str, bare: &regex::Regex) -> String {
    bare.replace_all(code, |c: &regex::Captures| {
        let t = &c[0];
        let calls = crate::re!(r"([\w.]+)\(").captures_iter(t).any(|m| !(m[1].starts_with("self.is") || m[1].starts_with("self.get") || m[1].ends_with(".get") || &m[1] == "if" || m[1].starts_with("Math.") || m[1].starts_with("Std.")));
        if calls { t.to_string() } else { String::new() }
    }).into_owned()
}

/// a call's arguments from just inside its bracket, and where the call ends
pub fn call_args(text: &str, open: usize) -> Option<(Vec<String>, usize)> {
    let (mut depth, mut quoted, mut at, mut args) = (0i32, false, open, Vec::new());
    let mut esc = false;
    for (i, ch) in text[open..].char_indices() {
        let i = open + i;
        if quoted { if esc { esc = false } else if ch == '\\' { esc = true } else if ch == '"' { quoted = false } continue }
        match ch {
            '"' => quoted = true,
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => { let a = text[at..i].trim(); if !a.is_empty() { args.push(a.to_string()); } return Some((args, i + 1)) }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => { args.push(text[at..i].trim().to_string()); at = i + 1; }
            _ => {}
        }
    }
    None
}

/// each of a script's functions with the names of its own it uses, and whether each use is a call
pub struct Uses { pub bodies: BTreeMap<String, String>, uses: BTreeMap<String, Vec<(String, bool)>>, names: Option<regex::Regex> }
impl Uses {
    pub fn of(script: &str) -> Uses {
        let mut bodies = BTreeMap::new();
        for m in crate::re!(r"(?m)^function (\w+)\((?:[^\n]*\}$|[^\n]*[^}\n]\n(?:(?:[^}\n][^\n]*)?\n)*\})").captures_iter(script) { bodies.insert(m[1].to_string(), m[0].to_string()); }
        let mut names: Vec<&String> = bodies.keys().collect();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        let names = (!names.is_empty()).then(|| regex::Regex::new(&format!(r"\b({})\b(\(?)", names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join("|"))).ok()).flatten();
        let mut u = Uses { bodies, uses: BTreeMap::new(), names };
        u.uses = u.bodies.iter().map(|(n, b)| (n.clone(), u.names_in(b.split_once('\n').map(|(h, r)| if r.is_empty() { h } else { r }).unwrap_or(b)))).collect();
        u
    }
    fn names_in(&self, code: &str) -> Vec<(String, bool)> {
        let Some(re) = &self.names else { return vec![] };
        re.captures_iter(code).filter(|c| c.get(0).is_none_or(|m| !code[..m.start()].ends_with('.'))).map(|c| (c[1].to_string(), !c[2].is_empty())).collect()
    }
    /// every function code runs, and whether only through a timer or a listener
    pub fn reached(&self, code: &str) -> BTreeMap<String, bool> {
        let mut out: BTreeMap<String, bool> = BTreeMap::new();
        let mut work: Vec<(String, bool)> = self.names_in(code).into_iter().map(|(n, call)| (n, !call)).collect();
        while let Some((n, later)) = work.pop() {
            if out.get(&n).is_some_and(|had| !*had || later) { continue }
            out.insert(n.clone(), later);
            for (m, call) in self.uses.get(&n).into_iter().flatten() { work.push((m.clone(), later || !*call)); }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jumps<'a>(labels: &'a Labels, frames: &'a Frames) -> Jumps<'a> {
        Jumps { labels, frames, risky: BTreeSet::new(), past: Default::default(), landings: Landings::default(), landed: Default::default(), attacks: BTreeSet::new() }
    }
    fn clip() -> (Labels, Frames) {
        let at = |a: &str, l: &str, s: bool| (a.to_string(), l.to_string(), s);
        ([("Up".to_string(), vec![at("up", "loop", false), at("up_land", "continue", true)])].into(),
         [("Up".to_string(), vec![("up".to_string(), 1, 20), ("up_land".to_string(), 21, 8)])].into())
    }

    #[test]
    fn a_jump_is_written_for_the_animation_its_code_is_in() {
        let (l, f) = clip();
        let j = jumps(&l, &f);
        assert_eq!(j.frame("stanceJump(\"loop\", \"Up\");", "up", 10), "self.playFrameLabel(\"loop\");");
        assert_eq!(j.frame("stanceJump(\"continue\", \"Up\");\nx();", "up", 10), "self.playAnimation(\"up_land\");\nx();");
        // (to where it is already: nothing)
        assert_eq!(j.frame("stanceJump(\"continue\", \"Up\");\nx();", "up_land", 0), "x();");
        assert_eq!(j.frame("if (a) {\n\tstanceJump(\"continue\", \"Up\");\n} else {\n\tx();\n}", "up_land", 0), "if (!(a)) {\n\tx();\n}");
        assert_eq!(j.frame("toClipFrame(5, \"Up\");", "up", 0), "self.playFrame(9);");
        assert_eq!(j.frame("if (n.get() != clipFrame(\"Up\")) x();", "up_land", 4), "if (n.get() != 23) x();");
    }

    #[test]
    fn a_functions_jump_is_for_the_animations_that_run_it() {
        let (l, f) = clip();
        let j = jumps(&l, &f);
        let one: BTreeSet<String> = ["up".to_string()].into();
        assert_eq!(j.function("if (clipFrame(\"Up\") >= 15) stanceJump(\"loop\", \"Up\");", &one, false), "if (self.getCurrentFrame() >= 29) self.playFrameLabel(\"loop\");");
        assert_eq!(j.function("\tstanceJump(\"loop\", \"Up\");", &BTreeSet::new(), false), "\tif (self.getAnimation() != \"up\") self.playAnimation(\"up\");\n\tself.playFrameLabel(\"loop\");");
    }

    #[test]
    fn a_one_line_function_ends_on_its_line() {
        let u = Uses::of("function a(x) { return x; }\nfunction b() {\n\ta(1);\n}\n");
        assert_eq!(u.bodies["a"], "function a(x) { return x; }");
        assert_eq!(u.reached("b();").keys().cloned().collect::<Vec<_>>(), ["a", "b"]);
    }
}

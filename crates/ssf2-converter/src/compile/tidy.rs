//! The last pass over a project's scripts, once every file of it is written: what another object
//! may ask is published only where some object asks it, a value nothing reads is not kept, and a
//! test with nothing left to do goes with it. Text over the scripts and the code on their entities'
//! frames, whatever wrote it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::attack_calls::split_args;

/// a script with the code on its entity's frames
struct Object {
    script: PathBuf,
    entity: Option<usize>,
}

pub struct Project {
    texts: BTreeMap<PathBuf, String>,
    entities: Vec<(PathBuf, Value, bool)>,
    objects: Vec<Object>,
}

fn key(s: &str) -> String { s.to_lowercase().replace('_', "") }

impl Project {
    pub fn load(library: &Path) -> Project {
        let mut paths = Vec::new();
        super::prune::collect(&library.join("scripts"), &mut paths);
        paths.sort();
        let texts: BTreeMap<PathBuf, String> = paths.into_iter().filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t))).collect();
        let mut entities = Vec::new();
        for e in std::fs::read_dir(library.join("entities")).into_iter().flatten().flatten() {
            if e.path().extension().is_none_or(|x| x != "entity") { continue }
            if let Some(v) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok()) { entities.push((e.path(), v, false)); }
        }
        let objects = texts.keys().filter_map(|p| {
            let file = p.file_name()?.to_str()?;
            if !file.ends_with("Script.hx") || file == "AiScript.hx" { return None }
            let name = if file == "Script.hx" { p.parent()?.file_name()?.to_str()? } else { file.strip_suffix("Script.hx")? };
            let entity = entities.iter().position(|(p, _, _)| p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| key(s) == key(name) || key(s) == key(name) + "projectile"));
            Some(Object { script: p.clone(), entity })
        }).collect();
        Project { texts, entities, objects }
    }

    pub fn has_fighter(&self) -> bool { self.texts.keys().any(|p| p.file_name().is_some_and(|n| n == "CharacterStats.hx")) }

    pub fn save(self) {
        for (p, t) in &self.texts { if std::fs::read_to_string(p).is_ok_and(|was| &was != t) { let _ = std::fs::write(p, t); } }
        for (p, v, changed) in &self.entities { if *changed { if let Ok(t) = serde_json::to_string_pretty(v) { let _ = std::fs::write(p, t); } } }
    }

    /// what other code asks of an object, published only where some code does (`/*asked*/`)
    pub fn publish_asked(&mut self) {
        let ask = crate::re!(r"exports\.([A-Za-z_]\w*)");
        let mut asked: BTreeSet<String> = BTreeSet::new();
        let codes: Vec<String> = self.entities.iter().flat_map(|(_, v, _)| codes(v)).collect();
        for t in self.texts.values().chain(codes.iter()) {
            for (l, _) in mask(t).lines().zip(t.lines()).filter(|(_, l)| !l.contains("/*asked*/")) { asked.extend(ask.captures_iter(l).map(|c| c[1].to_string())); }
        }
        for t in self.texts.values_mut().filter(|t| t.contains("/*asked*/")) {
            let mut seen = BTreeSet::new();
            *t = t.split_inclusive('\n').filter(|l| {
                if !l.contains("/*asked*/") { return true }
                ask.captures(l).is_some_and(|c| asked.contains(&c[1])) && (l.starts_with("\t\t") || seen.insert(l.to_string()))
            }).collect::<String>().replace(" /*asked*/", "");
        }
    }

    /// the animations below an entity's own line of those the engine plays by itself that nothing its
    /// project plays, or an item of any (`item`, the code every item carries), ever starts: their
    /// code is taken off their frames, but for the end of each
    fn unplayed(&mut self, i: usize, prune: &dyn Fn(&str, &str) -> String, item: &str) {
        let Some(entity) = self.objects[i].entity else { return };
        let script = self.texts[&self.objects[i].script].clone();
        let v = &self.entities[entity].1;
        let names: Vec<String> = v["animations"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).map(String::from).collect();
        let Some(line) = names.iter().position(|n| n.starts_with("---")) else { return };
        let of = animations(v);
        let code = codes(v);
        let text = crate::re!(r#""([^"\\\n]*)""#);
        // each name a line writes out, and each it joins as it runs (`"charge" + n`), `\u{1}` for what
        // is not written there
        let named = |l: &str| -> Vec<String> {
            let m = mask(l);
            let mut out = Vec::new();
            let mut past = 0;
            for c in text.captures_iter(l) {
                let Some(lit) = c.get(0) else { continue };
                out.push(c[1].to_string());
                if lit.start() < past { continue }
                let mut name = format!("{}{}", if l[..lit.start()].ends_with(" + ") { "\u{1}" } else { "" }, &c[1]);
                past = lit.end();
                while l[past..].starts_with(" + ") {
                    past += 3;
                    if let Some(c) = text.captures(&l[past..]).filter(|c| c.get(0).is_some_and(|m| m.start() == 0)) { name.push_str(&c[1]); past += c[0].len(); continue }
                    let mut depth = 0;
                    let end = m[past..].bytes().position(|b| { if matches!(b, b'(' | b'[') { depth += 1; } else if matches!(b, b')' | b']') { depth -= 1; } depth < 0 || depth == 0 && matches!(b, b' ' | b',' | b';') });
                    past += end.unwrap_or(m.len() - past);
                    name.push('\u{1}');
                }
                if name.contains('\u{1}') { out.push(name); }
            }
            out
        };
        let is = |s: &str, n: &str| {
            let Some((head, rest)) = s.split_once('\u{1}') else { return s == n || s.len() > 2 && (s.ends_with('_') && n.starts_with(s) || s.starts_with('_') && n.ends_with(s)) };
            let (middle, tail) = rest.rsplit_once('\u{1}').unwrap_or(("", rest));
            (!head.is_empty() || !tail.is_empty() || middle.len() > 2) && n.strip_prefix(head).and_then(|n| n.strip_suffix(tail)).is_some_and(|n| middle.split('\u{1}').try_fold(n, |n, k| n.find(k).map(|i| &n[i + k.len()..])).is_some())
        };
        // (a table of a clip's own labels names its animations only for one already on it)
        let says = |t: &str| -> BTreeSet<String> {
            t.lines().filter(|l| !l.contains("goToLabel(") && !l.contains("goToFrame(") && !l.contains("shownBefore.get()") && l.matches('"').count() < 26).flat_map(|l| {
                let l = l.trim_start();
                let l = if l.starts_with("case ") { l.split_once("\":").map(|x| x.1).unwrap_or("") } else { l };
                named(l)
            }).collect()
        };
        let mut said: BTreeSet<String> = says(item);
        for (p, t) in &self.texts {
            if *p == self.objects[i].script { continue }
            let stats = p.file_name().is_some_and(|n| n == "AnimationStats.hx");
            if stats && p.parent() != self.objects[i].script.parent() { continue }
            // (what an animation's stats name: the one it goes on to)
            if stats { said.extend(crate::re!(r#"Animation: "([^"]+)""#).captures_iter(t).map(|c| c[1].to_string())); } else if p.to_string_lossy().ends_with("Script.hx") { said.extend(says(t)); }
        }
        for (k, (_, v, _)) in self.entities.iter().enumerate() { if k != entity { for c in codes(v) { said.extend(says(&c)); } } }
        let mut live: BTreeSet<&str> = names[..line].iter().map(|s| s.as_str()).collect();
        loop {
            let frames: String = code.iter().zip(&of).filter(|(_, a)| live.contains(a.as_str())).map(|(c, _)| format!("{c}\n")).collect();
            let mut now = said.clone();
            now.extend(says(&frames));
            now.extend(says(&prune(&script, &frames)));
            let more: Vec<&str> = names[line..].iter().map(|s| s.as_str()).filter(|n| !live.contains(n) && now.iter().any(|s| is(s, n))).collect();
            if more.is_empty() { break }
            live.extend(more);
        }
        let kept: Vec<String> = code.iter().zip(&of).map(|(c, a)| if live.contains(a.as_str()) { c.clone() } else if c.contains("self.endAnimation();") { "self.endAnimation();".into() } else { String::new() }).collect();
        if kept == code { return }
        let mut n = 0;
        put(&mut self.entities[entity].1, &kept, &mut n);
        self.entities[entity].2 = true;
    }

    /// the clip each keyframe's code of an entity runs in, by its animation's metadata
    fn clips_of(&self, script: &Path, entity: usize) -> Vec<String> {
        let v = &self.entities[entity].1;
        let row = crate::re!(r#"(?m)^\t(\w+): \{.*?\bclip: "([^"]+)""#);
        let clip: BTreeMap<String, String> = self.texts.get(&script.with_file_name("AnimationStats.hx")).map(|t| row.captures_iter(t).map(|c| (c[1].to_string(), c[2].to_string())).collect()).unwrap_or_default();
        animations(v).into_iter().map(|a| clip.get(&a).cloned().unwrap_or(a)).collect()
    }

    /// the voices its attacks roll for: the engine's own attack voice, where every roll is among the
    /// same ones, else one of the roll's
    fn voices(&mut self, script: &Path, text: &mut String, frames: &mut [String], rolls: Vec<Roll>) {
        if rolls.is_empty() { return }
        let one = rolls.iter().all(|r| r.ids == rolls[0].ids);
        let stats = script.with_file_name("CharacterStats.hx");
        let set = crate::re!(r"(?m)^(\s*)attackVoiceIds\s*:\s*\[[^\]]*\]");
        let native = one && self.texts.get(&stats).is_some_and(|t| set.is_match(t));
        if native {
            if let Some(t) = self.texts.get_mut(&stats) {
                *t = set.replace(t, format!("${{1}}attackVoiceIds: [{}]", rolls[0].ids.join(", ")).as_str()).into_owned();
                let rate = crate::re!(r"attackVoiceSilenceRate\s*:\s*[\d.]+");
                let quiet = format!("attackVoiceSilenceRate: {}", rolls[0].silent);
                *t = if rate.is_match(t) { rate.replace(t, quiet.as_str()).into_owned() } else { set.replace(t, |c: &regex::Captures| format!("{},\n{}{quiet}", &c[0], &c[1])).into_owned() };
            }
        }
        for t in std::iter::once(text).chain(frames.iter_mut()) {
            for (i, r) in rolls.iter().enumerate() {
                let mark = format!("playRolledVoice({i});");
                if !t.contains(&mark) { continue }
                let with = if native { "self.playAttackVoice();".to_string() }
                    else { format!("if (Random.getFloat(0, 1) >= {}) AudioClip.play(self.getResource().getContent([{}][Random.getInt(0, {})]));", r.silent, r.ids.join(", "), r.ids.len() - 1) };
                *t = t.replace(&mark, &with);
            }
        }
    }

    /// each object's script and frames, tidied until nothing more goes
    pub fn tidy(&mut self, prune: &dyn Fn(&str, &str) -> String, item: &str, stage: bool, engine: &BTreeSet<String>) {
        if stage {
            let frames = self.entities.iter().flat_map(|(_, v, _)| codes(v)).collect::<Vec<_>>().join("\n");
            for t in self.texts.values_mut() { *t = prune(t, &frames); }
            return
        }
        for i in 0..self.objects.len() {
            self.unplayed(i, prune, item);
            let path = self.objects[i].script.clone();
            let mut script = self.texts.remove(&path).unwrap_or_default();
            let at = self.objects[i].entity;
            let mut frames: Vec<String> = match at { Some(e) => codes(&self.entities[e].1), None => self.entities.iter().flat_map(|(_, v, _)| codes(v)).collect() };
            let clips = at.map(|e| self.clips_of(&path, e)).unwrap_or_default();
            let starting = at.map(|e| first_frames(&self.entities[e].1)).unwrap_or_default();
            let mut voices = Vec::new();
            // (0 before its first roll)
            let rolled: BTreeSet<String> = sets(&script, &frames).0.into_iter().filter(|(_, l)| l.as_ref().is_some_and(|l| l.iter().any(|s| s.3 != "0") && l.iter().all(|s| matches!(s.3.as_str(), "0" | "Random.getFloat(0, 1)")))).map(|(n, _)| n).collect();
            for f in frames.iter_mut() { *f = voice_rolls(f, &rolled, &mut voices); }
            script = voice_rolls(&script, &rolled, &mut voices);
            self.voices(&path, &mut script, &mut frames, voices);
            // (what the passes that change a script's own shape are for: a fighter with its frames)
            let fighter = at.is_some() && self.texts.contains_key(&path.with_file_name("CharacterStats.hx"));
            let anims = at.map(|e| animations(&self.entities[e].1)).unwrap_or_default();
            if fighter {
                super::plain::forms(&mut script, &mut frames);
            }
            script = listened(&script);
            for f in frames.iter_mut() { *f = listened(f); }
            for turn in 0..2 {
            for _ in 0..12 {
                let before = (script.clone(), frames.clone());
                script = blocks(&script);
                if at.is_some() { for f in frames.iter_mut() { *f = blocks(f); } }
                script = prune(&script, &frames.join("\n"));
                unread(&mut script, &mut frames, at.is_some());
                if at.is_some() { one_value(&mut script, &mut frames, &clips, &anims, &starting); }
                truths(&mut script, &mut frames);
                if at.is_some() {
                    let was = script.clone();
                    let calls = super::plain::Calls::of(&was);
                    script = super::plain::text(&script, &calls);
                    for f in frames.iter_mut() { *f = super::plain::text(f, &calls); }
                    super::plain::steps(&mut script, &mut frames);
                    super::plain::values(&mut script, &mut frames);
                }
                if fighter {
                    super::plain::frame_timers(&mut script, &mut frames);
                    super::plain::own_calls(&mut script, &mut frames);
                    super::plain::called_off(&mut script, &mut frames);
                    super::plain::inlined(&mut script, &mut frames);
                    super::plain::merged(&mut script, &mut frames);
                }
                if (&script, &frames) == (&before.0, &before.1) { break }
            }
            if turn == 1 || !fighter { break }
            // (its variables declared where they are set, and what that makes plain)
            script = super::plain::dead(&locals(&script));
            for f in frames.iter_mut() { *f = locals(f); }
            super::plain::box_stats(&mut script, &mut frames);
            }
            script = brief(&locals(&script));
            if fighter {
                for f in frames.iter_mut() { *f = locals(f); }
                super::plain::arguments(&mut script, &mut frames);
                super::plain::names(&mut script, &mut frames, &anims, engine);
                super::plain::merged(&mut script, &mut frames);
                super::plain::power_shots(&mut script, &mut frames);
                script = super::plain::ordered(&script);
                let top: BTreeSet<String> = crate::re!(r"(?m)^(?:function|var) (\w+)").captures_iter(&script).map(|c| c[1].to_string()).chain(engine.iter().cloned()).collect();
                script = super::plain::local_names(&script, &top);
                let mut told = BTreeSet::new();
                for f in frames.iter_mut() {
                    *f = super::plain::local_names(f, &top);
                    // (what a frame leaves out, said the first time)
                    *f = f.split_inclusive('\n').filter(|l| !l.trim_start().starts_with("// (the source ") || told.insert(l.trim().to_string())).collect::<String>().trim_matches('\n').to_string();
                }
            }
            if let Some(e) = at {
                for f in frames.iter_mut() { *f = locals(f); }
                let mut n = 0;
                put(&mut self.entities[e].1, &frames, &mut n);
                self.entities[e].2 = true;
            }
            self.texts.insert(path, script);
        }
    }
}

/// a listener added where it is not listening yet: taken off first, and added
fn listened(code: &str) -> String {
    let asks = crate::re!(r"(?m)^(\t*)if \(!(\w+)Listening\.get\(\)\) \{\n\t+((?:self\.addEventListener|listenInMove)\((\w+\.\w+), (\w+)[^\n]*\);)\n\t+(\w+)Listening\.set\(true\);\n\t*\}");
    asks.replace_all(code, |c: &regex::Captures| {
        if c[2] != c[5] || c[2] != c[6] { return c[0].to_string() }
        if c[3].starts_with("listenInMove(") { format!("{}{}", &c[1], &c[3]) } else { format!("{0}self.removeEventListener({1}, {2});\n{0}{3}", &c[1], &c[4], &c[5], &c[3]) }
    }).into_owned()
}

/// the code on each keyframe of an entity, in order
fn codes(v: &Value) -> Vec<String> {
    v["keyframes"].as_array().into_iter().flatten().filter_map(|k| k["code"].as_str()).map(String::from).collect()
}
/// the animation each keyframe with code is on, in the same order
fn animations(v: &Value) -> Vec<String> {
    let mut layer: BTreeMap<&str, &str> = BTreeMap::new();
    for a in v["animations"].as_array().into_iter().flatten() {
        for l in a["layers"].as_array().into_iter().flatten() { layer.insert(l.as_str().unwrap_or(""), a["name"].as_str().unwrap_or("")); }
    }
    let mut of: BTreeMap<&str, &str> = BTreeMap::new();
    for l in v["layers"].as_array().into_iter().flatten() {
        let Some(a) = l["$id"].as_str().and_then(|i| layer.get(i)) else { continue };
        for k in l["keyframes"].as_array().into_iter().flatten() { of.insert(k.as_str().unwrap_or(""), a); }
    }
    v["keyframes"].as_array().into_iter().flatten().filter(|k| k["code"].is_string()).map(|k| k["$id"].as_str().and_then(|i| of.get(i)).unwrap_or(&"").to_string()).collect()
}
/// whether each keyframe with code is the first of its animation, in the same order
fn first_frames(v: &Value) -> Vec<bool> {
    let first: BTreeSet<&str> = v["layers"].as_array().into_iter().flatten().filter_map(|l| l["keyframes"][0].as_str()).collect();
    v["keyframes"].as_array().into_iter().flatten().filter(|k| k["code"].is_string()).map(|k| k["$id"].as_str().is_some_and(|i| first.contains(i))).collect()
}
fn put(v: &mut Value, codes: &[String], n: &mut usize) {
    for k in v["keyframes"].as_array_mut().into_iter().flatten() {
        if !k["code"].is_string() { continue }
        if let Some(c) = codes.get(*n) { k["code"] = Value::String(c.clone()); }
        *n += 1;
    }
}

/// a text with its comments and what its strings say blanked, each byte where it was
pub fn mask(code: &str) -> String {
    let b = code.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => while i < b.len() && b[i] != b'\n' { out[i] = b' '; i += 1 },
            b'/' if b.get(i + 1) == Some(&b'*') => {
                while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) { if b[i] != b'\n' { out[i] = b' '; } i += 1 }
                for _ in 0..2 { if i < b.len() { out[i] = b' '; i += 1 } }
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q { if b[i] == b'\\' { out[i] = b'_'; i += 1; }
                    if i < b.len() { out[i] = if b[i] == b'\n' { b'\n' } else { b'_' }; } i += 1 }
                i += 1;
            }
            c => { if !c.is_ascii() { out[i] = b' '; } i += 1 }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| code.to_string())
}

/// where the bracket opened at `i` closes (its own place)
pub(super) fn closes(m: &[u8], i: usize) -> Option<usize> {
    let mut d = 0;
    for (k, c) in m.iter().enumerate().skip(i) {
        match c { b'(' | b'[' | b'{' => d += 1, b')' | b']' | b'}' => { d -= 1; if d == 0 { return Some(k) } } _ => {} }
    }
    None
}

/// whether working a value out changes nothing: it only reads
pub(super) fn quiet(code: &str) -> bool {
    let m = mask(code);
    if m.contains("function") || m.contains("++") || m.contains("--") || m.contains("return") || m.contains('{') && m.contains(';') { return false }
    if crate::re!(r"[^=!<>]=[^=>]").is_match(&m) { return false }
    crate::re!(r"(new )?([\w.\])]*?)(\w+)\(").captures_iter(&m).all(|c| {
        let (on, n) = (&c[2], &c[3]);
        if c.get(1).is_some() { return matches!(n, "Rectangle" | "Point" | "Array" | "StringMap" | "IntMap" | "Object") || on.starts_with("haxe") }
        matches!(on, "Math." | "Random." | "Std." | "StringTools.") || (on.ends_with('.') && (n == "get" || n.starts_with("get") || n.starts_with("is") || n.starts_with("has")
            || matches!(n, "inState" | "inStateGroup" | "indexOf" | "exists" | "copy" | "concat" | "flipX" | "toLowerCase" | "toUpperCase" | "slice" | "substr" | "charAt" | "create")))
    })
}

fn is_word(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' }

/// a script's comments, the ones about it: what each function is for in its first sentence, and none
/// over a value or inside its code but what says something was left out
fn brief(script: &str) -> String {
    let lines: Vec<&str> = script.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if l.starts_with('\t') && l.trim_start().starts_with("//") {
            if l.contains("(not ported") || l.contains("(the source shows") || l.contains("art is drawn into") { out.push(l.to_string()); }
            i += 1;
            continue
        }
        if !l.starts_with("//") || l.starts_with("// ----") || i == 0 { out.push(l.to_string()); i += 1; continue }
        let from = i;
        while i < lines.len() && lines[i].starts_with("//") && !lines[i].starts_with("// ----") { i += 1; }
        if !lines.get(i).is_some_and(|l| l.starts_with("function ")) { continue }
        let all = lines[from..i].iter().map(|l| l.trim_start_matches('/').trim()).collect::<Vec<_>>().join(" ");
        let first = all.split_once(". ").map(|x| x.0).unwrap_or(&all);
        let first = if first.len() > 150 { first.split_once(": ").or_else(|| first.split_once(" (")).or_else(|| first.split_once(", ")).map(|x| x.0).unwrap_or(first) } else { first };
        if first.len() <= 150 && !first.is_empty() { out.push(format!("// {first}")); }
    }
    let mut out = out.join("\n");
    if script.ends_with('\n') { out.push('\n'); }
    out
}

/// tests with nothing to do, and statements of nothing, taken out
pub fn blocks(code: &str) -> String {
    let mut code = code.to_string();
    let mut m = mask(&code);
    let mut resume = 0;
    loop {
        let b = m.as_bytes();
        let mut edit: Option<(usize, usize, String)> = None;
        let mut i = resume;
        while edit.is_none() {
            let Some(at) = m[i..].find("if (").map(|k| k + i) else { break };
            i = at + 4;
            if at > 0 && is_word(b[at - 1]) { continue }
            let Some(end) = closes(b, at + 3) else { continue };
            let after = end + 1 + m[end + 1..].len() - m[end + 1..].trim_start().len();
            if b.get(after) != Some(&b'{') { continue }
            let Some(close) = closes(b, after) else { continue };
            if !code[after + 1..close].trim().is_empty() || !quiet(&code[at + 4..end]) { continue }
            let chained = m[..at].trim_end().ends_with("else");
            let rest = m[close + 1..].trim_start();
            let from = close + 1 + m[close + 1..].len() - rest.len();
            if !rest.starts_with("else") || rest.as_bytes().get(4).is_some_and(|c| is_word(*c)) {
                let start = if chained { m[..at].trim_end().len() - 4 } else { at };
                let start = if chained { m[..start].trim_end().len() } else { start };
                edit = Some((start, close + 1, String::new()));
            } else {
                let body = from + 4 + m[from + 4..].len() - m[from + 4..].trim_start().len();
                if b.get(body) == Some(&b'{') { edit = Some((at, body, format!("if (!({})) ", &code[at + 4..end]))); }
            }
        }
        if edit.is_none() {
            // (an else with nothing in it)
            for c in crate::re!(r"\s*\belse \{\s*\}").find_iter(&m) {
                if code[c.start()..c.end()].contains("//") { continue }
                edit = Some((c.start(), c.end(), String::new()));
                break;
            }
        }
        let Some((from, to, with)) = edit else { if resume == 0 { break } resume = 0; continue };
        code.replace_range(from..to, &with);
        m.replace_range(from..to, &mask(&with));
        // (what holds this one opens before it: the text before is read again once the rest is done)
        resume = from;
        while !code.is_char_boundary(resume) { resume -= 1; }
    }
    let code = crate::re!(r"(?m)^(\t+)if \(!\((\w+(?:\.\w+\(\))*)\)\) ").replace_all(&code, "${1}if (!$2) ").into_owned();
    // (an object it may not have made yet asked whether it is gone)
    let code = crate::re!(r"(?m)^(\t+)if \(!(\w+\.get\(\))\.isDisposed\(\)").replace_all(&code, "${1}if ($2 != null && !$2.isDisposed()").into_owned();
    let m = mask(&code);
    // (a line of nothing, a return its function ends with anyway)
    let mut out = String::new();
    let mut masks = m.split_inclusive('\n');
    let mut blank = 0;
    for l in code.split_inclusive('\n') {
        let ml = masks.next().unwrap_or("");
        if ml.trim() == ";" && l.trim() == ";" { continue }
        let l = crate::re!(r"(;|\{|\}) ;+").replace_all(l, "$1").into_owned();
        blank = if l.trim().is_empty() { blank + 1 } else { 0 };
        if blank < 2 && !(l.trim().is_empty() && l.starts_with('\t')) { out.push_str(&l); }
    }
    crate::re!(r"(?m)^(function [^\n]*\{\n(?:[^}\n][^\n]*\n)*?)\treturn;\n\}").replace_all(&out, "$1}").into_owned()
}

/// a voice rolled among several, and how often none plays
struct Roll { ids: Vec<String>, silent: String }

/// a run of tests that each play one voice where a roll (`rolled`: what only ever holds one) fell in
/// that voice's share and it was not the last one played, as one line: a voice with a bigger share is
/// among them more than once
fn voice_rolls(code: &str, rolled: &BTreeSet<String>, rolls: &mut Vec<Roll>) -> String {
    let test = crate::re!(r#"^(\t*)if \((\w+)\.get\(\) > ([\d.]+) && (\w+)\.get\(\) <= ([\d.]+)(?: && (\w+)\.get\(\) != (\d+))?\) \{$"#);
    let play = crate::re!(r#"^\t*(?:AudioClip\.play\(self\.getResource\(\)\.getContent\(|playToEnd\()("[^"]*")\)+;$"#);
    let note = crate::re!(r"^\t*\w+\.set\((\d+)\);$");
    let lines: Vec<&str> = code.lines().collect();
    let one = |i: usize| -> Option<(String, String, f64, f64, String, usize)> {
        let c = test.captures(lines.get(i)?)?;
        if c[2] != c[4] || !rolled.contains(&c[2]) { return None }
        let id = play.captures(lines.get(i + 1)?)?[1].to_string();
        let mut end = i + 2;
        if let Some(n) = note.captures(lines.get(end)?) { if c.get(7).is_some_and(|m| m.as_str() != &n[1]) { return None } end += 1; }
        (lines.get(end)?.trim() == "}").then_some((c[1].to_string(), c[2].to_string(), c[3].parse().ok()?, c[5].parse().ok()?, id, end + 1))
    };
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let mut ids = Vec::new();
        let (mut at, mut upto, mut silent, mut tab) = (i, None, String::new(), String::new());
        while let Some((t, v, from, to, id, next)) = one(at) {
            match &upto { None => { silent = format!("{from}"); tab = t; } Some((w, end)) => if w != &v || *end != from { break } }
            ids.push((id, to - from));
            upto = Some((v, to));
            at = next;
        }
        if ids.len() > 1 && upto.is_some_and(|(_, end)| end == 1.0) {
            out.push(format!("{tab}playRolledVoice({});", rolls.len()));
            let least = ids.iter().map(|i| i.1).fold(1.0, f64::min).max(0.01);
            rolls.push(Roll { ids: ids.iter().flat_map(|(id, share)| std::iter::repeat_n(id.clone(), (share / least).round() as usize)).collect(), silent });
            i = at;
            continue
        }
        out.push(lines[i].to_string());
        i += 1;
    }
    let mut out = out.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

/// the values each container of its is ever set to, and where (the text, from, to); none for one set
/// some way that cannot be read, or used as anything but what it holds
type Sets = BTreeMap<String, Option<Vec<(usize, usize, usize, String)>>>;
fn sets(script: &str, frames: &[String]) -> (Sets, BTreeMap<String, BTreeSet<usize>>) {
    let mut reads: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let head = crate::re!(r"(?m)^var (\w+) = self\.make\w+\(");
    let word = crate::re!(r"[A-Za-z_]\w*");
    let mut out: Sets = head.captures_iter(&mask(script)).map(|c| (c[1].to_string(), Some(Vec::new()))).collect();
    for (t, code) in std::iter::once(script).chain(frames.iter().map(|f| f.as_str())).enumerate() {
        let m = mask(code);
        for w in word.find_iter(&m) {
            let Some(e) = out.get_mut(w.as_str()) else { continue };
            if super::plain::field(m.as_bytes(), w.start()) { continue }
            let rest = &m[w.end()..];
            if rest.starts_with(".get()") { reads.entry(w.as_str().to_string()).or_default().insert(t); continue }
            if m[..w.start()].ends_with("var ") { continue }
            let Some(list) = e else { continue };
            let Some((a, end)) = rest.starts_with(".set(").then(|| split_args(code, w.end() + 5)).flatten().filter(|(a, _)| a.len() == 1) else { *e = None; continue };
            list.push((t, w.start(), end, a[0].clone()));
        }
    }
    (out, reads)
}

/// whether a value is written out whole: numbers, texts and records of them
fn written_out(v: &str) -> bool {
    let m = mask(v);
    !m.contains('(') && crate::re!(r"[A-Za-z_]\w*").find_iter(&m).all(|w| matches!(w.as_str(), "true" | "false") || m[w.end()..].trim_start().starts_with(':') || m[..w.start()].ends_with('"') || m[..w.start()].ends_with('_') || {
        let before = m[..w.start()].matches('"').count();
        before % 2 == 1
    })
}

/// code that runs on a frame of an animation: a frame's own, or a case of the move code a fighter
/// lends (in the script): the text it is in, from where to where, how far in its lines are, and the
/// animation with whether it is its first frame
struct Place<'a> { text: usize, from: usize, code: &'a str, mask: String, tabs: usize, anim: String, starts: bool }

/// a container only ever given one value written out, by the time anything reads it: that value where
/// it is read. one only its frames use may be given another in each clip. whether there was one
fn one_value(script: &mut String, frames: &mut [String], clips: &[String], anims: &[String], starting: &[bool]) -> bool {
    let (all, read_in) = sets(script, frames);
    let (was, had) = (script.clone(), frames.to_vec());
    let masked = mask(&was);
    let fs = super::plain::functions(&was);
    // (the names each function uses that are not its own arguments and variables)
    let names_in: Vec<BTreeSet<String>> = fs.iter().map(|(_, a, b)| {
        let t = &was[*a..*b];
        let mut all = super::plain::idents(t);
        for c in crate::re!(r"\bvar (\w+)|[(,] ?\?(\w+)").captures_iter(t) { if let Some(n) = c.get(1).or(c.get(2)) { all.remove(n.as_str()); } }
        all
    }).collect();
    if anims.len() != frames.len() { return false }
    let mut places: Vec<Place> = had.iter().enumerate().map(|(i, f)| Place { text: i + 1, from: 0, code: f, mask: mask(f), tabs: 0, anim: anims[i].clone(), starts: starting[i] }).collect();
    let case = crate::re!(r#"(?m)^\t\t\tcase "(\w+)#(\d+)":\n"#);
    for (n, a, b) in fs.iter().filter(|f| f.0.ends_with("moveCode")) {
        let heads: Vec<_> = case.captures_iter(&was[*a..*b]).filter_map(|c| Some((a + c.get(0)?.start(), a + c.get(0)?.end(), format!("{n} {}", &c[1]), &c[2] == "1"))).collect();
        for (i, (_, from, anim, starts)) in heads.iter().enumerate() {
            let to = heads.get(i + 1).map(|h| h.0).unwrap_or(*b);
            places.push(Place { text: 0, from: *from, code: &was[*from..to], mask: masked[*from..to].to_string(), tabs: 4, anim: anim.clone(), starts: *starts });
        }
    }
    let start: BTreeMap<String, String> = crate::re!(r"(?m)^var (\w+) = self\.make\w+\((.*)\);").captures_iter(&was).map(|c| (c[1].to_string(), c[2].to_string())).collect();
    let whole: BTreeSet<String> = crate::re!(r"(?m)^var (\w+) = self\.makeInt\(").captures_iter(&was).map(|c| c[1].to_string()).collect();
    let mut any = false;
    for (name, list) in all {
        let (Some(list), Some(reads)) = (list, read_in.get(&name)) else { continue };
        if counts(&name, script, frames) { continue }
        let by_clip = !reads.contains(&0) && list.iter().all(|(t, ..)| *t > 0) && clips.len() == frames.len();
        let at = |t: usize| if by_clip { clips[t - 1].as_str() } else { "" };
        for clip in reads.iter().map(|t| at(*t)).collect::<BTreeSet<&str>>() {
            let here: Vec<usize> = reads.iter().copied().filter(|t| at(*t) == clip).collect();
            let read = crate::dyn_re(&format!(r"(^|[^\w.]){name}\.get\(\)"));
            // the functions that come to read it
            let mut callers: BTreeSet<&String> = fs.iter().filter(|(n, a, b)| !by_clip && !n.ends_with("moveCode") && read.is_match(&was[*a..*b])).map(|f| &f.0).collect();
            loop {
                let more: Vec<&String> = fs.iter().zip(&names_in).filter(|((n, ..), w)| !callers.contains(n) && !n.ends_with("moveCode") && callers.iter().any(|c| w.contains(*c))).map(|((n, ..), _)| n).collect();
                if more.is_empty() { break }
                callers.extend(more);
            }
            // where a piece of code first comes to it
            let first = |m: &str| callers.iter().filter_map(|c| super::plain::uses(m, c).first().copied()).chain(read.find(m).map(|m| m.start())).min();
            // whether a place sets it outright, and whether it is the one a set is in
            let base = |p: &Place, from: usize| { let before = &p.code[..from]; let line = before.rfind('\n').map(|k| k + 1).unwrap_or(0); before[line..].len() == p.tabs && before[line..].bytes().all(|c| c == b'\t') && !before.contains("return;") };
            let holds = |p: &Place, g: &(usize, usize, usize, String)| g.0 == p.text && g.1 >= p.from && g.1 < p.from + p.code.len();
            // (one set again before anything reads it was never that, nor is one a clip starts over
            // with, where what reads it is on one that sets it)
            let given: Vec<&(usize, usize, usize, String)> = list.iter().filter(|g| at(g.0) == clip && !places.iter().filter(|p| holds(p, g)).any(|p| {
                let from = g.1 - p.from;
                start.get(&name) == Some(&g.3) && p.code.starts_with("if (shownClip.get() != ") && !p.code[..from].contains("\n}")
                    || list.iter().any(|k| holds(p, k) && k.1 > g.1 && base(p, k.1 - p.from) && first(&p.mask[from..k.1 - p.from]).is_none())
            })).collect();
            // (one put back to what it starts at, or given another, is not always that)
            let Some(v) = given.first().map(|g| g.3.clone()).filter(|v| given.iter().all(|g| g.3 == *v)) else { continue };
            if matches!(v.as_str(), "null" | "true" | "false") || !written_out(&v) || v.len() > 400 { continue }
            // (a whole number is kept without the rest)
            let v = match v.parse::<f64>() { Ok(n) if whole.contains(&name) => (n as i64).to_string(), _ => v };
            // (nor before it is given it: it is set as the object is made; or what reads it comes after
            // where its frame sets it outright, or on an animation that sets it so as it starts)
            let outright = |p: &Place, before: usize| given.iter().any(|g| holds(p, g) && g.1 - p.from < before && base(p, g.1 - p.from));
            let after = |p: &Place, from: usize| outright(p, from) || !p.starts && places.iter().any(|k| k.anim == p.anim && k.starts && outright(k, usize::MAX));
            let making = given.iter().filter(|g| g.0 == 0).any(|g| {
                let mut at = g.1;
                (0..4).any(|_| {
                    let Some((n, a, _)) = fs.iter().find(|(_, a, b)| *a < at && at < *b) else { return false };
                    let before = &masked[*a..at];
                    at = 0;
                    if before.contains("return") || read.is_match(before) || callers.iter().any(|c| *c != n && before.contains(&format!("{c}("))) { return false }
                    // (the first thing its first frame does, where nothing asks it sooner)
                    if before.strip_prefix("function") == Some(" update() {\n\tif (!started.get()) {\n\t\tstarted.set(true);\n\t\t") { return !callers.iter().any(|c| was.lines().any(|l| l.contains("self.exports.") && !super::plain::uses(l, c).is_empty())) }
                    if !before.ends_with("\n\t") { return false }
                    if n == "initialize" { return true }
                    let calls: Vec<usize> = super::plain::uses(&masked, n).into_iter().filter(|k| !masked[..*k].ends_with("function ")).collect();
                    if let [k] = calls.as_slice() { at = *k; }
                    false
                })
            });
            let settled = making || !callers.iter().any(|c| super::plain::ROOTS.contains(&c.as_str())) && places.iter().filter(|p| !by_clip || here.contains(&p.text)).all(|p| first(&p.mask).is_none_or(|k| after(p, k + 1)));
            if !settled { continue }
            let texts = || here.iter().map(|t| if *t == 0 { &*script } else { &had[*t - 1] });
            if v.starts_with(['{', '[']) && here.len() > 6 { continue }
            // (a value something is asked of keeps its name: a number with a member after it is not code)
            if !v.starts_with('"') && texts().any(|t| crate::dyn_re(&format!(r"\b{name}\.get\(\)[.\[]")).is_match(t)) { continue }
            // (one asked against a number written out says more by its name)
            if texts().any(|t| crate::dyn_re(&format!(r"(^|[^\w.]){name}\.get\(\) (?:[=!]=|[<>]=?) \(?-?\d|(?:^|[(\s])-?[\d.]+\)? (?:[=!]=|[<>]=?) {name}\.get\(\)")).is_match(t)) { continue }
            let with = if v.starts_with('-') { format!("({v})") } else { v };
            for t in here {
                let text = if t == 0 { &mut *script } else { &mut frames[t - 1] };
                *text = read.replace_all(text, |c: &regex::Captures| format!("{}{with}", &c[1])).into_owned();
            }
            any = true;
        }
    }
    any
}
fn counts(name: &str, script: &str, frames: &[String]) -> bool {
    let re = crate::dyn_re(&format!(r"\b{name}\.(?:inc|dec)\("));
    std::iter::once(script).chain(frames.iter().map(|f| f.as_str())).any(|t| re.is_match(t))
}

/// what a value is, as far as its text says: `Thing` something no test takes for nothing, `Other` one
/// of several of these
#[derive(Clone, Copy, PartialEq)]
enum Kind { Nothing, Zero, Truth, Number, Thing, Other, Unknown }

/// what a value that is one of several is
fn among(kinds: impl IntoIterator<Item = Kind>) -> Kind {
    kinds.into_iter().fold(Kind::Nothing, |a, b| match (a, b) {
        (a, b) if a == b => a,
        (Kind::Nothing, k) | (k, Kind::Nothing) | (Kind::Zero, k @ (Kind::Truth | Kind::Number)) | (k @ (Kind::Truth | Kind::Number), Kind::Zero) => k,
        (Kind::Thing, Kind::Unknown) | (Kind::Unknown, Kind::Thing) => Kind::Unknown,
        _ => Kind::Other,
    })
}

/// (`made`: what a function of the script's own hands back)
fn kind(v: &str, made: &dyn Fn(&str) -> Kind) -> Kind {
    let v = v.trim();
    let m = mask(v);
    let b = m.as_bytes();
    let whole = |open: usize| closes(b, open).is_some_and(|k| k + 1 == b.len());
    if m.starts_with('(') && whole(0) { return kind(&v[1..v.len() - 1], made) }
    // (what stands outside every bracket)
    let mut depth = 0;
    let flat: String = m.bytes().map(|c| { if matches!(c, b')' | b']' | b'}') { depth -= 1; } let out = if depth > 0 { '_' } else { c as char }; if matches!(c, b'(' | b'[' | b'{') { depth += 1; } out }).collect();
    if flat.contains(';') || depth != 0 { return Kind::Unknown }
    if let Some(q) = flat.find(" ? ") {
        let mut open = 0;
        let colon = (q..flat.len()).find(|k| { if flat[*k..].starts_with(" ? ") { open += 1; } else if flat[*k..].starts_with(" : ") { open -= 1; } open == 0 });
        return colon.map(|k| among([kind(&v[q + 3..k], made), kind(&v[k + 3..], made)])).unwrap_or(Kind::Unknown)
    }
    if [" && ", " || ", " == ", " != ", " < ", " > ", " <= ", " >= "].iter().any(|o| flat.contains(o)) || flat.starts_with('!') || matches!(v, "true" | "false") { return Kind::Truth }
    if v == "null" { return Kind::Nothing }
    if v == "0" { return Kind::Zero }
    if flat.contains(" + ") && flat.contains('"') || flat.starts_with('"') { return Kind::Thing }
    if v.parse::<f64>().is_ok() || flat.starts_with('-') || [" + ", " - ", " * ", " / ", " % "].iter().any(|o| flat.contains(o)) { return Kind::Number }
    if m.starts_with(['{', '[']) && whole(0) { return Kind::Thing }
    let Some(open) = m.find('(').filter(|k| whole(*k)) else { return Kind::Unknown };
    if m.starts_with("Math.") || m.starts_with("Std.int(") || m.starts_with("Random.get") { return Kind::Number }
    if m.starts_with("new ") || m.starts_with("match.create") || m.ends_with("Controls()") { return Kind::Thing }
    if m[..open].bytes().all(is_word) { made(&m[..open]) } else { Kind::Unknown }
}

/// a test of a value of no known kind, as the test of what its code gives it: true or false, or a
/// thing it may have none of
fn truths(script: &mut String, frames: &mut [String]) {
    let (all, _) = sets(script, frames);
    let (was, had) = (script.clone(), frames.to_vec());
    let fs = super::plain::functions(&was);
    let start: BTreeMap<&str, &str> = crate::re!(r"(?m)^var (\w+) = self\.make\w+\((.*)\);").captures_iter(&was).filter_map(|c| Some((c.get(1)?.as_str(), c.get(2)?.as_str()))).collect();
    let made = |n: &str| {
        let Some((_, a, b)) = fs.iter().find(|f| f.0 == n) else { return Kind::Unknown };
        among(crate::re!(r"\breturn(?: ([^;\n]*))?;").captures_iter(&was[*a..*b]).map(|c| c.get(1).map(|v| kind(v.as_str(), &|_| Kind::Unknown)).unwrap_or(Kind::Nothing)))
    };
    let is = |x: &str, t: &str| -> Kind {
        if x == "self.getGrabbedFoe()" || x.starts_with("self.getAllGrabbedFoes()[") && x.ends_with(']') { return Kind::Thing }
        let name = x.strip_suffix(".get()").unwrap_or(x);
        let given = if x != name && all.contains_key(name) {
            let Some(Some(l)) = all.get(name) else { return Kind::Other };
            among(l.iter().map(|g| g.3.as_str()).chain(start.get(name).copied()).map(|v| kind(v, &made)))
        } else if x == name && x.bytes().all(is_word) {
            let m = mask(t);
            let head = m.lines().next().unwrap_or("");
            let set = crate::dyn_re(&format!(r"(?:^|[^\w.]){x}(?: = ([^\n]*);$| ?(?:=[^=]|[-+*/]=|\+\+|--))"));
            // (an argument is whatever it is called with)
            let own = m.contains(&format!("var {x} = ")) && !(head.starts_with("function ") && crate::dyn_re(&format!(r"\b{x}\b")).is_match(head));
            if own { among(t.lines().flat_map(|l| set.captures_iter(l).map(|c| c.get(1).map(|v| kind(v.as_str(), &made)).unwrap_or(Kind::Other)).collect::<Vec<_>>())) } else { Kind::Unknown }
        } else { Kind::Unknown };
        // (something its code calls is an object, as is a name it plays)
        let used = || { let by = crate::dyn_re(&format!(r"(?:^|[^\w.]){0}\.(?:is|get|set)[A-Z]\w*\(|self\.play(?:Animation|FrameLabel)\({0}\)", regex::escape(x))); by.is_match(t) || x != name && all.contains_key(name) && std::iter::once(&was).chain(&had).any(|t| by.is_match(t)) };
        if matches!(given, Kind::Unknown | Kind::Nothing) && used() { Kind::Thing } else { given }
    };
    let one = |t: &str| -> String {
        let mut out = t.to_string();
        let mut from = 0;
        while let Some(i) = out[from..].find(" != false && ").map(|i| i + from) {
            from = i + 5;
            let line = out[..i].rfind('\n').map(|k| k + 1).unwrap_or(0);
            let Some(k) = out[line..i].rfind(" != null && ").map(|k| k + line) else { continue };
            let x = out[k + 12..i].to_string();
            let to = i + 13 + x.len() + 5;
            if x.is_empty() || !out[line..k].ends_with(&x) || !out[i + 13..].starts_with(&format!("{x} != 0")) || out[to..].starts_with(|c: char| c == '.' || c.is_alphanumeric()) { continue }
            let mut at = k - x.len();
            if out[line..at].ends_with(|c: char| c == '.' || c == '_' || c.is_alphanumeric()) { continue }
            let mut to = to;
            let test = match is(&x, t) { Kind::Zero | Kind::Truth => format!("{x} == true"), Kind::Thing => format!("{x} != null"), Kind::Number => format!("{x} != null && {x} != 0"), _ => continue };
            // (in brackets of its own, among others of the test)
            if out[..at].ends_with("((") && out[to..].starts_with("))") || (out[..at].ends_with("&& (") || out[..at].ends_with("|| (") || out[..at].ends_with("((")) && [") && ", ") || ", "))"].iter().any(|e| out[to..].starts_with(e)) { at -= 1; to += 1; }
            out.replace_range(at..to, &test);
            from = at;
            if !test.ends_with(" != null") { continue }
            // (and once is enough)
            let end = out[at..].find('\n').map(|k| k + at).unwrap_or(out.len());
            let past = at + x.len() + 8;
            for again in [format!(" && ({x} != null)"), format!(" && {x} != null")] { if out[past..end].starts_with(&again) { out.replace_range(past..past + again.len(), ""); break } }
            for open in [format!("({x} != null) && "), format!("{x} != null && ")] { if out[line..at].ends_with(&open) { out.replace_range(at - open.len()..at, ""); from = at - open.len(); break } }
        }
        out
    };
    for (_, a, b) in fs.iter().rev() { let t = one(&was[*a..*b]); script.replace_range(*a..*b, &t); }
    for f in frames.iter_mut() { *f = one(f); }
}

/// containers its code only ever sets, and functions of its that do nothing, with what sets and
/// calls them
fn unread(script: &mut String, frames: &mut [String], own_frames: bool) {
    let head = crate::re!(r"(?m)^(?:var (\w+) = self\.make\w+\(|function (\w+)\([^)]*\) \{\s*\}$)");
    let names: BTreeSet<String> = head.captures_iter(&mask(script)).filter_map(|c| c.get(1).or(c.get(2)).map(|m| m.as_str().to_string())).collect();
    let word = crate::re!(r"[A-Za-z_]\w*");
    // each name's uses: the text (0 the script), from where, to where, and what is left there
    let mut uses: BTreeMap<&str, Option<Vec<(usize, usize, usize, String)>>> = BTreeMap::new();
    for (t, code) in std::iter::once(&*script).chain(frames.iter()).enumerate() {
        let m = mask(code);
        let b = m.as_bytes();
        for w in word.find_iter(&m) {
            let Some(n) = names.get(w.as_str()) else { continue };
            if super::plain::field(b, w.start()) { continue }
            let line = m[..w.start()].rfind('\n').map(|k| k + 1).unwrap_or(0);
            if t == 0 && matches!(&m[line..w.start()], "var " | "function ") { continue }
            let e = uses.entry(n.as_str()).or_insert_with(|| Some(Vec::new()));
            let Some(list) = e else { continue };
            let gone = (|| {
                if t > 0 && !own_frames { return None }
                let rest = &m[w.end()..];
                let (open, args) = if rest.starts_with(".set(") { (w.end() + 4, true) } else if rest.starts_with(".inc();") || rest.starts_with(".dec();") { (w.end() + 4, false) } else if rest.starts_with('(') { (w.end(), true) } else { return None };
                let (a, end) = split_args(code, open + 1)?;
                if b.get(end) != Some(&b';') { return None }
                let before = m[..w.start()].trim_end();
                let first = before.is_empty() || before.ends_with([';', '{', '}']) || (before.ends_with(':') && m[line..].trim_start().starts_with("case ")) ;
                // (a test's one statement, with no block of its own)
                let bare = before.ends_with(')') && m[line..w.start()].trim_start().starts_with("if (") || before.ends_with("else");
                if !first && !bare { return None }
                let left = if !args || a.iter().all(|x| quiet(x)) { String::new() } else if let [one] = a.as_slice() {
                    let one = one.trim();
                    let mo = mask(one);
                    let call = mo.ends_with(')') && mo.find('(').and_then(|k| closes(mo.as_bytes(), k)).is_some_and(|k| k + 1 == mo.len()) && !one.starts_with('(') && !one.starts_with("new ");
                    if !call { return None }
                    format!("{one};")
                } else { return None };
                Some((t, w.start(), end + 1, if bare && left.is_empty() { "{}".into() } else { left }))
            })();
            match gone { Some(g) => list.push(g), None => *e = None }
        }
    }
    let mut edits: Vec<(usize, usize, usize, String)> = uses.into_values().flatten().flatten().collect();
    edits.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
    let mut last = (usize::MAX, usize::MAX);
    for (t, from, to, with) in edits {
        // (one inside another's: on the next turn)
        if t == last.0 && to > last.1 { continue }
        last = (t, from);
        let code = if t == 0 { &mut *script } else { &mut frames[t - 1] };
        // (a line it was alone on goes whole)
        let start = code[..from].rfind('\n').map(|k| k + 1).unwrap_or(0);
        let end = code[to..].find('\n').map(|k| k + to + 1).unwrap_or(code.len());
        if with.is_empty() && code[start..from].trim().is_empty() && code[to..end].trim().is_empty() { code.replace_range(start..end, ""); } else { code.replace_range(from..to, &with); }
    }
}

/// each variable declared where it is first given its value
pub fn locals(code: &str) -> String {
    let mut lines: Vec<String> = code.lines().map(String::from).collect();
    let mut masks: Vec<String> = mask(code).lines().map(String::from).collect();
    let decl = crate::re!(r"^(\t*)var (\w+) = (?:null|true|false|-?[\d.]+|Math\.NaN|\[\]|_*);$");
    let indent = |l: &str| l.len() - l.trim_start_matches('\t').len();
    let has = |m: &str, n: &str| {
        let b = m.as_bytes();
        m.match_indices(n).any(|(i, _)| (i == 0 || (!is_word(b[i - 1]) && !super::plain::field(b, i))) && !b.get(i + n.len()).is_some_and(|c| is_word(*c)))
    };
    let mut i = 0;
    while i < lines.len() {
        let Some((tabs, name)) = decl.captures(&masks[i].replace('"', "")).map(|c| (c[1].len(), c[2].to_string())) else { i += 1; continue };
        // (a script's own, at its top, is no function's)
        if tabs == 0 && code.contains("\nfunction ") { i += 1; continue }
        let end = (i + 1..lines.len()).find(|k| !masks[*k].trim().is_empty() && indent(&masks[*k]) < tabs).unwrap_or(lines.len());
        let named: Vec<usize> = (i + 1..end).filter(|k| has(&masks[*k], &name)).collect();
        let Some((&first, &last)) = named.first().zip(named.last()) else { lines.remove(i); masks.remove(i); continue };
        let m = &masks[first];
        let depth = indent(m);
        let set = m.trim_start().strip_prefix(name.as_str()).and_then(|r| r.strip_prefix(" = ")).filter(|r| r.ends_with(';') && !has(r, &name));
        let whole = set.is_some_and(|r| { let mut d = 0i32; for c in r.bytes() { match c { b'(' | b'[' | b'{' => d += 1, b')' | b']' | b'}' => d -= 1, _ => {} } } d == 0 });
        let inside = (first..=last).all(|k| masks[k].trim().is_empty() || indent(&masks[k]) >= depth);
        // (the loop it is set again in reads what the turn before left only through that first set)
        if whole && inside {
            lines[first] = format!("{}var {}", "\t".repeat(depth), lines[first].trim_start());
            masks[first] = format!("{}var {}", "\t".repeat(depth), masks[first].trim_start());
            lines.remove(i);
            masks.remove(i);
            continue
        }
        i += 1;
    }
    let mut out = lines.join("\n");
    if code.ends_with('\n') { out.push('\n'); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_with_nothing_to_do_goes() {
        assert_eq!(blocks("a();\nif (x.get() == 1) {\n}\nb();\n").replace('\n', ""), "a();b();");
        assert_eq!(blocks("if (x) {\n\ta();\n} else {\n}\n"), "if (x) {\n\ta();\n}\n");
        assert_eq!(blocks("if (x) {\n} else {\n\ta();\n}\n"), "if (!(x)) {\n\ta();\n}\n");
        assert!(blocks("if (did()) {\n}\n").contains("did()"));
    }

    #[test]
    fn a_value_only_set_is_not_kept() {
        let mut s = "var a = self.makeInt(0);\nvar b = self.makeInt(0);\nfunction f() {\n\ta.set(1);\n\tb.set(a2());\n\tif (b.get() == 1) g();\n}\n".to_string();
        unread(&mut s, &mut [], true);
        assert!(!s.contains("a.set"), "{s}");
        assert!(s.contains("b.set"), "{s}");
    }

    /// a script with its frames' code (an animation and the code, the first of each the one it starts
    /// with), its values read as what they always are
    fn settled(script: &str, frames: &[(&str, &str)]) -> (String, Vec<String>) {
        let anims: Vec<String> = frames.iter().map(|f| f.0.to_string()).collect();
        let starting: Vec<bool> = (0..anims.len()).map(|i| i == 0 || anims[i - 1] != anims[i]).collect();
        let (mut s, mut f) = (script.to_string(), frames.iter().map(|f| f.1.to_string()).collect::<Vec<_>>());
        one_value(&mut s, &mut f, &anims, &anims, &starting);
        (s, f)
    }

    #[test]
    fn a_value_is_written_in_only_where_it_has_been_set() {
        let made = "var bonus = self.makeInt(0);\n";
        let code = |r: &str| format!("{made}function hit() {{\n\tself.addDamage(5 + bonus.get());\n}}\n{r}");
        // set as its animation starts, read later on it and by what only it calls
        let (s, f) = settled(&code(""), &[("jab", "bonus.set(10);"), ("jab", "hit();\nif (bonus.get() > most.get()) a();")]);
        assert!(s.contains("5 + 10") && f[1].contains("10 > most"), "{s} {f:?}");
        // set as he is made; and one a clip that never reads it starts over with
        let (s, _) = settled(&code("function initialize() {\n\tself.addEventListener(E.HIT, hit);\n\tmake();\n}\nfunction make() {\n\tbonus.set(10);\n}\n"), &[]);
        assert!(s.contains("5 + 10"), "{s}");
        let (s, _) = settled(&code(""), &[("jab", "bonus.set(10);\nhit();"), ("tilt", "if (shownClip.get() != \"tilt\") {\n\tbonus.set(0);\n}")]);
        assert!(s.contains("5 + 10"), "{s}");
        // on the first frame of a shot; and in the move code a fighter lends
        let (s, _) = settled(&code("function update() {\n\tif (!started.get()) {\n\t\tstarted.set(true);\n\t\tframe1();\n\t}\n\thit();\n}\nfunction frame1() {\n\tbonus.set(10);\n}\n"), &[]);
        assert!(s.contains("5 + 10"), "{s}");
        let lent = |v: &str| code(&format!("function moveCode(me, anim, frame) {{\n\tactAs(me, function() {{\n\t\tswitch (anim + \"#\" + frame) {{\n\t\t\tcase \"jab#1\":\n\t\t\t\t{v}\n\t\t\tcase \"jab#3\":\n\t\t\t\thit();\n\t\t}}\n\t}});\n}}\n"));
        let (s, _) = settled(&lent("bonus.set(10);"), &[("jab", "bonus.set(10);\nhit();")]);
        assert!(s.contains("5 + 10"), "{s}");
        let some = lent("if (held) bonus.set(10);");
        assert_eq!(settled(&some, &[("jab", "bonus.set(10);\nhit();")]).0, some);
        // a whole number keeps no more than that
        let (s, _) = settled(&code(""), &[("jab", "bonus.set(3.8);\nhit();")]);
        assert!(s.contains("5 + 3)"), "{s}");
        // set only sometimes; put back; read by another animation, by the engine, or first
        for (r, frames) in [
            ("function update() {\n\tif (held) bonus.set(10);\n\thit();\n}\n", vec![("jab", "a();")]),
            ("", vec![("jab", "if (held) {\n\tbonus.set(10);\n}\nhit();")]),
            ("", vec![("jab", "bonus.set(10);"), ("jab", "hit();\nbonus.set(0);")]),
            ("", vec![("jab", "bonus.set(10);"), ("tilt", "hit();")]),
            ("function update() {\n\thit();\n}\n", vec![("jab", "bonus.set(10);")]),
            ("", vec![("jab", "hit();\nbonus.set(10);")]),
            ("", vec![("jab", "bonus.set(10);\nif (bonus.get() != null) bonus.get().stop();")]),
            ("", vec![("jab", "bonus.set(10);\nhit();"), ("tilt", "if (shownClip.get() != \"tilt\") {\n\tbonus.set(0);\n}\nhit();")]),
        ] {
            let t = code(r);
            assert_eq!(settled(&t, &frames), (t.clone(), frames.iter().map(|f| f.1.to_string()).collect()));
        }
    }

    #[test]
    fn only_a_roll_is_a_voice_rolled() {
        let t = |to: &str| format!("if (r.get() > 0.4 && r.get() <= {to}) {{\n\tAudioClip.play(self.getResource().getContent(\"a\"));\n}}\nif (r.get() > {to} && r.get() <= 1) {{\n\tAudioClip.play(self.getResource().getContent(\"b\"));\n}}\n");
        let rolled: BTreeSet<String> = ["r".to_string()].into();
        assert_eq!(voice_rolls(&t("0.7"), &rolled, &mut vec![]), "playRolledVoice(0);\n");
        let mut rolls = vec![];
        voice_rolls(&t("0.8"), &rolled, &mut rolls);
        assert_eq!(rolls[0].ids, ["\"a\"", "\"a\"", "\"b\""]);
        assert_eq!(voice_rolls(&t("0.7"), &BTreeSet::new(), &mut vec![]), t("0.7"));
    }

    #[test]
    fn a_test_of_a_value_is_what_its_code_gives_it() {
        let test = |x: &str| format!("({x} != null && {x} != false && {x} != 0)");
        let asked = |more: &str, v: &str, used: &str| { let mut s = format!("{more}function f() {{\n\tvar v1 = {v};\n\tif ({}) {{\n\t\t{used}\n\t}}\n}}\n", test("v1")); truths(&mut s, &mut []); s.lines().rfind(|l| l.contains("if (")).unwrap_or("").trim().to_string() };
        let whole = format!("if ({}) {{", test("v1"));
        assert_eq!(asked("", "self.getX() > 3 && on.get()", "a();"), "if (v1 == true) {");
        assert_eq!(asked("", "foe.get() == null || foe.get().exports.count == null ? null : foe.get().exports.count.get()", "a();"), whole);
        assert_eq!(asked("", "foe == null ? null : match.createVfx(foe, self)", "a();"), "if (v1 != null) {");
        assert_eq!(asked("", "foe.owner", "v1.isDisposed();"), "if (v1 != null) {");
        assert_eq!(asked("", "foe.owner", "v12.isDisposed();"), whole);
        assert_eq!(asked("function ready() { return false; }\n", "ready()", "v1.getX();"), "if (v1 == true) {");
        assert_eq!(asked("function ready() { if (a) return 2; return false; }\n", "ready()", "v1.getX();"), whole);
        // (what it starts at is one of them)
        for (start, is) in [("null", "if (t.get() != null) a();"), ("false", "if (t.get() != null && t.get() != false && t.get() != 0) a();")] {
            let mut s = format!("var t = self.makeObject({start});\nfunction f() {{\n\tt.set(match.createVfx(b, self));\n\tif (t.get() != null && t.get() != false && t.get() != 0) a();\n}}\n");
            truths(&mut s, &mut []);
            assert!(s.contains(is), "{s}");
        }
    }

    #[test]
    fn an_animation_named_as_it_runs_keeps_its_code() {
        let v = |names: &[&str]| serde_json::json!({
            "animations": names.iter().map(|n| serde_json::json!({ "name": n, "layers": [n] })).collect::<Vec<_>>(),
            "layers": names.iter().map(|n| serde_json::json!({ "$id": n, "keyframes": [format!("k{n}")] })).collect::<Vec<_>>(),
            "keyframes": names.iter().map(|n| serde_json::json!({ "$id": format!("k{n}"), "code": "go();" })).collect::<Vec<_>>(),
        });
        let script = PathBuf::from("ownScript.hx");
        let mut p = Project { texts: [(script.clone(), "function f() {\n\tself.playAnimation(\"charge\" + n.get());\n\tplay(\"get\" + kind(\"a\", 1) + \"Stat\");\n}\n".to_string())].into(), entities: vec![(PathBuf::new(), v(&["jab", "--- other", "charge1", "getup"]), false)], objects: vec![Object { script, entity: Some(0) }] };
        p.unplayed(0, &|t, _| t.to_string(), "");
        assert_eq!(codes(&p.entities[0].1), ["go();", "", "go();", ""]);
    }

    #[test]
    fn a_variable_is_declared_where_it_is_set() {
        assert_eq!(locals("function f() {\n\tvar v1 = null;\n\tvar v2 = null;\n\tv1 = 0;\n\tv1 = g();\n\tif (v1) {\n\t\tv2 = 3;\n\t\th(v2);\n\t}\n}\n"),
            "function f() {\n\tvar v1 = g();\n\tif (v1) {\n\t\tvar v2 = 3;\n\t\th(v2);\n\t}\n}\n");
        let kept = "function f() {\n\tvar v1 = null;\n\tif (c) {\n\t\tv1 = 3;\n\t}\n\treturn v1;\n}\n";
        assert_eq!(locals(kept), kept);
    }
}

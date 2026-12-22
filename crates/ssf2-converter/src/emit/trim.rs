//! What a fighter's written code keeps that nothing asks: a note of whether something listens, a
//! timer's number nothing stops it by, a stat written and never read, a value set back before it is
//! set anyway. Text over the finished script and its frames' code, in one place because only the two
//! together say what is asked.

use std::collections::{BTreeMap, BTreeSet};

/// the script and every frame's code, changed together
pub struct Text<'a> { pub script: &'a mut String, pub frames: Vec<&'a mut String> }

impl Text<'_> {
    fn any(&self, t: &str) -> bool { self.script.contains(t) || self.frames.iter().any(|f| f.contains(t)) }
    fn matches(&self, re: &regex::Regex) -> bool { re.is_match(self.script) || self.frames.iter().any(|f| re.is_match(f)) }
    fn each(&mut self, mut f: impl FnMut(&str) -> String) {
        *self.script = f(self.script);
        for c in self.frames.iter_mut() { **c = f(c); }
    }
    /// the variables declared by names of a kind, with the one comment line above each
    fn vars(&self, kind: &str) -> BTreeSet<String> {
        crate::dyn_re(&format!(r"(?m)^var (\w+{kind}) = ")).captures_iter(self.script).map(|c| c[1].to_string()).collect()
    }
    fn undeclare(&mut self, id: &str) {
        *self.script = crate::dyn_re(&format!(r"(?m)^(?://[^\n]*\n)?var {id} = [^\n]*\n")).replace_all(self.script, "").into_owned();
    }

    /// a note of whether something listens, where nothing asks
    pub fn notes(&mut self) {
        for id in self.vars("Listening") {
            if self.any(&format!("{id}.get()")) { continue }
            let set = crate::dyn_re(&format!(r"(?m)^\t*{id}\.set\((?:true|false)\);\n?"));
            self.each(|c| set.replace_all(c, "").trim_end_matches('\n').to_string());
            self.undeclare(&id);
        }
        if !self.script.ends_with('\n') { self.script.push('\n'); }
    }

    /// a timer's number, where nothing stops it but its being made again, and a frame that makes it
    /// runs once (`again`: whether a frame's code can run twice while the timer goes on)
    pub fn timers(&mut self, again: &[bool]) {
        for id in self.vars("__timer") {
            let make = crate::dyn_re(&format!(r"(?m)^(\t*)self\.removeTimer\({id}\.get\(\)\);\n(?:\t*{id}Left\.set\([^;\n]*\);\n)?\t*{id}\.set\(self\.addTimer\(([^\n]*)\)\);"));
            let stop = crate::dyn_re(&format!(r"\b{id}\b"));
            // (what is left of it once its makings are taken out is what stops it)
            let bare = |c: &str| { let c = make.replace_all(c, ""); crate::dyn_re(&format!(r"(?m)^\t*{id}\.set\(-1\);\n?")).replace_all(&c, "").into_owned() };
            let script = self.script.replace(&format!("var {id} = "), "").replace(&format!("function() {{ {id}Left"), "");
            if stop.is_match(&bare(&script)) || self.frames.iter().enumerate().any(|(i, f)| stop.is_match(&bare(f)) || (again[i] && make.is_match(f))) || make.is_match(self.script) { continue }
            let left = crate::dyn_re(&format!(r"function\(\) \{{ {id}Left\.set\({id}Left\.get\(\) - 1\); if \({id}Left\.get\(\) == 0\) {id}\.set\(-1\); (.*?); \}}"));
            let gone = crate::dyn_re(&format!(r"(?m)^\t*{id}\.set\(-1\);\n?"));
            self.each(|c| {
                let c = make.replace_all(c, |m: &regex::Captures| {
                    let args = left.replace(&m[2], |k: &regex::Captures| match k[1].strip_suffix("()").filter(|n| n.chars().all(|x| x.is_ascii_alphanumeric() || x == '_')) { Some(n) => n.to_string(), None => format!("function() {{ {}; }}", &k[1]) });
                    format!("{}self.addTimer({args});", &m[1])
                });
                gone.replace_all(&c, "").into_owned()
            });
            self.undeclare(&id);
            self.undeclare(&format!("{id}Left"));
        }
        // (a counted one that keeps its number only to be stopped keeps its count)
        for id in self.vars("__timerLeft") { if !self.any(&format!("{id}.get()")) { self.undeclare(&id); } }
        // (each by the name of what it runs)
        for id in self.vars("__timer").into_iter().chain(self.vars("__timerLeft")) {
            let name = id.replace("__timerLeft", "TimerLeft").replace("__timer", "Timer");
            if self.matches(&crate::dyn_re(&format!(r"\b{name}\b"))) { continue }
            let word = crate::dyn_re(&format!(r"\b{id}\b"));
            *self.script = crate::dyn_re(&format!(r"(?m)^//[^\n]*\n(var {id} = )")).replace(self.script, "$1").into_owned();
            self.each(|c| word.replace_all(c, name.as_str()).into_owned());
        }
        // (a timer goes with its state unless asked to stay)
        self.each(|c| c.replace(", { persistent: false })", ")").replace("{ persistent: false, pauseCondition", "{ pauseCondition"));
    }

    /// a clip's values its first frame sets back that no code reads, with the values themselves
    pub fn unread_values(&mut self, ids: &BTreeSet<String>) -> BTreeSet<String> {
        let mut gone = BTreeSet::new();
        for id in ids {
            let used = crate::dyn_re(&format!(r"\b{id}\b"));
            let only = crate::dyn_re(&format!(r"(?m)^\t*{id}\.set\([^\n;]*\);\n?"));
            let pure = |c: &str| only.find_iter(c).all(|m| !crate::re!(r"[\w.]\([^)]").is_match(m.as_str().trim_start().split_once(".set(").map(|x| x.1).unwrap_or("")) );
            if !self.matches(&only) && self.script.contains(&format!("{id}.get()")) { continue }
            let bare = self.script.replace(&format!("var {id} = "), "");
            if used.is_match(&only.replace_all(&bare, "")) || self.frames.iter().any(|f| used.is_match(&only.replace_all(f, ""))) { continue }
            if !pure(self.script) || !self.frames.iter().all(|f| pure(f)) { continue }
            self.each(|c| only.replace_all(c, "").trim_end_matches('\n').to_string());
            self.script.push('\n');
            self.undeclare(id);
            gone.insert(id.clone());
        }
        gone
    }
}

impl Text<'_> {
    /// functions and values of these names that nothing else names, taken out
    pub fn unused(&mut self, names: &[String]) {
        loop {
            let mut any = false;
            for n in names {
                let word = crate::dyn_re(&format!(r"\b{n}\b"));
                if self.frames.iter().any(|f| word.is_match(f)) { continue }
                let of = crate::dyn_re(&format!(r"(?m)^(?://[^\n]*\n)*(?:var {n} = (?:[^\n]*[\[{{]\n(?:[\t ][^\n]*\n)*[\]}}];\n|[^\n]*\n)|function {n}\((?:[^\n]*\}}\n|[^\n]*[^}}\n]\n(?:(?:[^}}\n][^\n]*)?\n)*\}}\n)\n?)"));
                let without = of.replace(self.script, "").into_owned();
                if without == *self.script || word.is_match(&without) { continue }
                *self.script = without;
                any = true;
            }
            if !any { return }
        }
    }
}

/// whether a frame's code sets a value outright before anything of it could read it
pub fn sets_first(code: &str, id: &str, functions: &BTreeMap<String, String>) -> bool {
    for l in code.lines() {
        if let Some(v) = l.strip_prefix(&format!("{id}.set(")) { return !v.contains(id) }
        if l.contains(id) || l.starts_with('\t') && l.contains("return") { return false }
        // (a function of its own run before it may read it)
        if crate::re!(r"\b(\w+)\(").captures_iter(l).any(|c| functions.get(&c[1]).is_some_and(|b| b.contains(id))) { return false }
    }
    false
}

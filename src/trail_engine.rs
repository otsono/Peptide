//! the editor's Live: the open animation played for real in a game kept running in the
//! background (Fraymakers, or SSF2 for a project native to it), over and over on a stage of its
//! own with a second fighter to hit, the game's own picture shown in the editor.
//!
//! everything asked of the game goes through a session (`peptide session`) of its own, as
//! commands a person could type: script through the game's public script calls, and captures.

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// the folder this app's own sessions, tested packages and frames are kept in: Peptide's own for
/// the command line and the first window, and one of `instances/<n>` for each window open beside
/// it, so two windows never share a game. a window takes the first folder no other one holds.
pub fn instance_root() -> PathBuf {
    INSTANCE.get().map(|(dir, _)| dir.clone()).unwrap_or_else(crate::platform::peptide_home_dir)
}
static INSTANCE: std::sync::OnceLock<(PathBuf, Option<std::fs::File>)> = std::sync::OnceLock::new();

/// a window takes its folder (see `instance_root`), held until the app ends
pub fn claim_instance() {
    let _ = INSTANCE.get_or_init(|| claim_in(&crate::platform::peptide_home_dir()));
}

fn claim_in(home: &Path) -> (PathBuf, Option<std::fs::File>) {
    let locks = home.join("instances");
    if std::fs::create_dir_all(&locks).is_err() { return (home.to_path_buf(), None); }
    for n in 0..64u32 {
        let Ok(lock) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(locks.join(format!("{n}.lock"))) else { continue };
        // (a window that ended, crash or not, lets go of its folder with it)
        if lock.try_lock().is_ok() {
            return (if n == 0 { home.to_path_buf() } else { locks.join(n.to_string()) }, Some(lock));
        }
    }
    (home.to_path_buf(), None)
}

/// the session Live keeps for itself, apart from one a person is driving.
pub fn session_dir() -> PathBuf {
    instance_root().join("trail-session")
}

/// where the editor's game reads the project it tests: packed here, never into the project's
/// publish folders, so testing leaves what was exported as it was
pub fn test_packages() -> PathBuf { instance_root().join("test-packages") }

/// a project packed to test with, into `test_packages`: what the packer warns of, and what it is made of
fn pack_for_test(project: &Path) -> Result<(Vec<String>, crate::pack::Parts), String> { pack_into(project, &test_packages()) }
fn pack_into(project: &Path, root: &Path) -> Result<(Vec<String>, crate::pack::Parts), String> {
    crate::pack::pack_parts(&["--project".to_string(), project.display().to_string(), "--test-root".to_string(), root.display().to_string()])
        .map_err(|e| format!("packing {}: {e}", project.display()))
}

/// Pack a music `.fraytools` project into `test_packages()` and, if `stage_id` is empty, generate
/// + pack `peptide_live` carrying its tracks so Test Project plays the music in-match.
pub fn pack_music_for_test(project: &Path, stage_id: &mut String) -> Result<PathBuf, String> {
    let project = crate::places::project(project).map_err(|e| e.to_string())?;
    let project_dir = project.parent().ok_or("the project has no folder")?;
    pack_for_test(&project)?;
    if stage_id.is_empty() {
        let stage_proj = crate::trail_stage::write_with_music(
            &session_dir(),
            Some(crate::trail_stage::MusicOverlay { project_dir, preferred_track_id: None }),
        ).map_err(|e| e.to_string())?;
        pack_for_test(&stage_proj)?;
        *stage_id = crate::trail_stage::ID.to_string();
    }
    Ok(test_packages())
}

/// and its own window kept out of sight: the editor shows the game's frames itself (see src/frametap)
fn hidden_env() -> (&'static str, std::ffi::OsString) { ("PEPTIDE_FRAMETAP_HIDE", "1".into()) }

/// what a Fraymakers session the editor starts is told, so it reads the packages tested with
fn test_env() -> Vec<(&'static str, std::ffi::OsString)> { vec![("PEPTIDE_TEST_PACKAGES", test_packages().into_os_string())] }

/// the user's own game session (`peptide session`, or one the app started), if one is running:
/// a name goes to the game inside a line of script: one that could end its place there is never sent
pub fn sayable(id: &str, animation: &str) -> Result<(), String> {
    match [id, animation].into_iter().find(|n| n.contains(['"', '\\']) || n.contains(char::is_control)) { Some(n) => Err(format!("{n:?} can't be played by its name")), None => Ok(()) }
}

/// the fighter `id` is started again from its package (the one an export just wrote) and put
/// into `animation`, so an edit is seen in play at once. the state it plays in is the one the
/// animation's own name leads to: the longest start of it the game has a state called.
pub fn live_play(id: &str, animation: &str, respawn: bool, session: Option<&Path>) -> Result<String, String> {
    sayable(id, animation)?;
    let dir = session.map(Path::to_path_buf).unwrap_or_else(|| crate::platform::peptide_home_dir().join("session"));
    let meta = std::fs::read_to_string(dir.join("meta")).map_err(|_| "no game is running".to_string())?;
    let field = |k: &str| meta.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string));
    if crate::session::live_pairing(&dir).is_none() { return Err("no game is running".into()); }
    if field("engine").as_deref() != Some("fraymakers") { return Err("the running session is not Fraymakers".into()); }
    let mut link = Link::new(&dir, false);
    if respawn {
        link.tell(&format!("spawn {id}"), "<< LAUNCHED", 60)?;
        link.wait("<< ANIM:", 60)?;
    }
    let at = |link: &mut Link, code: &str| -> Result<String, String> {
        if code.len() >= 430 { return Err("the line for the game is too long".into()); }
        let reply = link.tell(&format!("e@p0 {code}"), "<< E:", 30)?;
        if reply.starts_with("ERR") { Err(format!("the game refused `{code}`: {reply}")) } else { Ok(reply.trim().to_string()) }
    };
    // a form's animations carry the form's name in front (form__animation): the fighter turns into it first
    let (form, plain) = match animation.split_once("__") { Some((f, a)) => (Some(f), a), None => (None, animation) };
    if let Some(form) = form {
        at(&mut link, &format!("if (self.exports.__formSwitch != null) {{ self.exports.__formSwitch(\"{form}\", null, null); }} 1"))?;
        link.ticks(20)?;
    }
    let upper = plain.to_uppercase();
    let mut names = vec![upper.clone(), upper.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()];
    while let Some((head, _)) = names.last().cloned().unwrap_or_default().rsplit_once('_') { names.push(head.to_string()); }
    let mut state = None;
    for name in names.iter().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        match at(&mut link, &format!("CState.{name}")) {
            Ok(r) if r.parse::<i64>().is_ok() => { state = Some(name.clone()); break; }
            Ok(_) => {}
            Err(e) if e.contains("refused") => {}
            Err(e) => return Err(e),       // (the game is not answering: that is what to say, not that it has no such state)
        }
    }
    let state = state.ok_or_else(|| format!("the game has no state that {plain} is played in"))?;
    at(&mut link, &format!("self.toState(CState.{state}, \"{animation}\"); 1"))?;
    Ok(format!("playing {animation} in the running game"))
}

/// one script error as the game reported it (the More Hscript Errors patch puts them in a
/// session's log): what it said, the line it gave, and the script or content it named, each distinct
/// one once with how often it came. the newest session logs are read, the last stretch of each.
pub fn script_errors() -> Value {
    let mut seen: Vec<(String, usize, &str)> = Vec::new();
    for (log, from) in error_logs() {
        let Some(text) = unread(&log) else { continue };
        for (said, count) in reports(&text) {
            match seen.iter_mut().find(|(s, _, _)| *s == said) { Some(row) => row.1 += count, None => seen.push((said, count, from)) }
        }
    }
    Value::Array(seen.into_iter().map(|(said, count, from)| { let mut e = script_error(&said); e["count"] = serde_json::json!(count); e["from"] = serde_json::json!(from); e }).collect())
}

fn error_logs() -> [(PathBuf, &'static str); 3] {
    let live = "the editor's Live view";
    [(crate::platform::peptide_home_dir().join("session").join("out.log"), "your game session"), (session_dir().join("out.log"), live), (ssf2_dir().join("out.log"), live)]
}

/// how far into each log the errors were put away, and when that log was made (a new one is told from its start)
type Marks = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;
static CLEARED: std::sync::Mutex<Marks> = std::sync::Mutex::new(Vec::new());
/// how often they were
static CLEARS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// puts away what the game has reported so far: only what it reports from here on is told
pub fn clear_script_errors() {
    for (log, _) in error_logs() { put_away(&log); }
    CLEARS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

fn put_away(log: &Path) {
    let mut marks = CLEARED.lock().unwrap_or_else(|e| e.into_inner());
    marks.retain(|(p, _, _)| p != log);
    if let Ok(m) = std::fs::metadata(log) { marks.push((log.to_path_buf(), m.len(), m.created().ok())); }
}

/// the last stretch of a log, from where its errors were last put away
fn unread(log: &Path) -> Option<String> {
    let mut f = std::fs::File::open(log).ok()?;
    let m = f.metadata().ok()?;
    let mark = CLEARED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(p, at, made)| p == log && *at <= m.len() && *made == m.created().ok()).map_or(0, |(_, at, _)| *at);
    let mut bytes = Vec::new();
    f.seek(SeekFrom::Start(mark.max(m.len().saturating_sub(400_000)))).ok()?;
    f.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// what a stretch of a session's log reports, in order, each once with how often it came. an error
/// is told as `SCRIPTERR` and again as the console's own line; a warning, and some errors, only as that.
fn reports(text: &str) -> Vec<(String, usize)> {
    let mut seen: Vec<(String, usize, usize)> = Vec::new();
    // a match that is cut short for the next one makes the game's own mode trip over it: that is not the project's doing
    let mut swapping = false;
    for line in text.lines() {
        if line.starts_with(">> SENT \"s ") { swapping = true; } else if line.starts_with(LAUNCHED) { swapping = false; }
        let (said, console) = if let Some((_, said)) = line.split_once("SCRIPTERR: ") { (said.trim().to_string(), false) }
            else if let Some((_, said)) = line.split_once("SCRIPTLOG: [ Error ] ") { (said.trim().to_string(), true) }
            else if let Some((_, said)) = line.split_once("SCRIPTLOG: [ Warn ] ") { (format!("Warning: {}", said.trim().trim_start_matches("Warning: ")), true) }
            else { continue };
        if swapping && said.starts_with("Null access ") { continue }
        let at = seen.iter().position(|(s, _, _)| *s == said).unwrap_or_else(|| { seen.push((said, 0, 0)); seen.len() - 1 });
        if console { seen[at].2 += 1; } else { seen[at].1 += 1; }
    }
    seen.into_iter().map(|(said, told, console)| (said, told.max(console))).collect()
}

/// the parts of one reported error: `{ said, message, line, origin, warning }`. a warning gives no origin, but can name the content it is about.
pub fn script_error(said: &str) -> Value {
    let (body, origin) = match said.rfind(" (origin: ") { Some(i) => (&said[..i], said[i + 10..].trim_end_matches(')').to_string()), None => (said, String::new()) };
    let body = body.trim_start_matches("Script Interpret Error: ").trim_start_matches("Script Parse Error: ");
    let body = if !origin.is_empty() { body.strip_prefix(origin.as_str()).unwrap_or(body) } else { body };
    let body = body.strip_prefix("debugger").or_else(|| body.strip_prefix("hscript")).unwrap_or(body);
    // a line number leads the message, between colons
    let digits: String = body.trim_start_matches(':').chars().take_while(|c| c.is_ascii_digit()).collect();
    let line = if body.starts_with(':') { digits.parse::<u64>().ok() } else { None };
    let message = match line { Some(_) => body.trim_start_matches(':')[digits.len()..].trim_start_matches(':').trim(), None => body.trim() };
    let (message, warning) = match message.strip_prefix("Warning: ") { Some(m) => (m, true), None => (message, false) };
    let about = message.split_once("content '").and_then(|(_, rest)| rest.split_once('\'')).map(|(id, _)| id);
    let origin = if warning && origin.is_empty() { about.unwrap_or("").to_string() } else { origin };
    serde_json::json!({ "said": said, "message": message, "line": line, "origin": origin, "warning": warning })
}

/// the name in an `ANIM:` line (the log can run the next reply or command straight on after it, unbroken)
fn anim_named(said: &str) -> String { said[..said.len() - after_anim(said).len()].trim().to_string() }
/// what runs on after the name in an `ANIM:` line: a reply (`<<`) or a command (`>>`), or nothing
fn after_anim(said: &str) -> &str { said.find(['<', '>']).map_or("", |i| &said[i..]) }

/// the session's two files: commands go in at the end of one, replies are read off the other.
struct Link {
    control: PathBuf,
    log: PathBuf,
    seen: u64,
    pending: String,
    /// the animation the game last said the fighter changed to (its `ANIM:` line), if it has said one
    anim: Option<String>,
}

/// what a Fraymakers session says once its match is up
const LAUNCHED: &str = "<< LAUNCHED";

impl Link {
    /// starts reading where the log now ends (or from its start, for a session just made).
    fn new(dir: &Path, from_start: bool) -> Link {
        let log = dir.join("out.log");
        let seen = if from_start { 0 } else { std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0) };
        Link { control: dir.join("control"), log, seen, pending: String::new(), anim: None }
    }

    /// the next line starting with `want`, less that start. the log is a file another process
    /// appends to, with nothing to wake a reader, so it is looked at again every few
    /// milliseconds: the wait is for the game's reply, never for a length of time.
    fn wait(&mut self, want: &str, secs: u64) -> Result<String, String> {
        let mut until = Instant::now() + Duration::from_secs(secs);
        let mut gone = false;
        loop {
            if let Ok(mut f) = std::fs::File::open(&self.log) {
                if f.seek(SeekFrom::Start(self.seen)).is_ok() {
                    let mut more = String::new();
                    let _ = f.read_to_string(&mut more);
                    self.seen += more.len() as u64;
                    self.pending.push_str(&more);
                }
            }
            while let Some(end) = self.pending.find('\n') {
                let line: String = self.pending.drain(..=end).collect();
                let mut line = line.trim_end();
                // (a change of animation is written as it happens, so a reply or a command can run on after it, unbroken)
                if let Some(a) = line.strip_prefix("ANIM:") { self.anim = Some(anim_named(a)); line = after_anim(a); }
                if let Some(rest) = line.strip_prefix(want) { return Ok(rest.to_string()); }
                // (the session says the game is gone, then how it ended, a moment after)
                if let Some((_, how)) = line.split_once("the game ended") { return Err(format!("the game stopped{how}")); }
                if line.contains("engine gone") { if !gone { gone = true; until = until.min(Instant::now() + Duration::from_secs(1)); } continue }
                // (the match a session starts with did not come up)
                if let Some((_, why)) = line.split_once("quick-boot spawn failed: ") { return Err(why.to_string()); }
                // a script that failed while something else was waited for is still a failure
                if let Some(why) = line.strip_prefix("<< E:ERR") { return Err(format!("the game's script stopped{why}")); }
            }
            // (a session whose game never answered it is over, and writes no log)
            if want == LAUNCHED {
                let said = std::fs::read_to_string(self.log.with_file_name("session.out")).unwrap_or_default();
                if said.contains("did not connect within") { return Err("the game took too long to start, try Live again".into()); }
                if let Some(why) = said.lines().find_map(|l| l.split_once("boot failed: ")) { return Err(why.1.to_string()); }
            }
            if gone && Instant::now() > until { return Err("the game stopped".into()); }
            if Instant::now() > until { return Err(format!("the game gave no \"{}\" reply in {secs} seconds", want.trim())); }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// nothing is being asked: whether the game is still there, by what its session has written since
    fn still_there(&mut self) -> Result<(), String> {
        let (from, mut more) = (self.seen, String::new());
        let Ok(mut f) = std::fs::File::open(&self.log) else { return Ok(()) };
        if f.seek(SeekFrom::Start(from)).is_err() || f.read_to_string(&mut more).is_err() { return Ok(()) }
        if more.contains("engine gone") || more.contains("the game ended") { self.pending.clear(); return self.wait("the game ended", 2).map(|_| ()) }
        // (a line still being written is left for the next look)
        let whole = more.rfind('\n').map_or(0, |i| i + 1);
        if let Some(a) = more[..whole].lines().filter_map(|l| l.trim_end().strip_prefix("ANIM:")).next_back() { self.anim = Some(anim_named(a)); }
        self.seen = from + whole as u64;
        Ok(())
    }

    fn tell(&mut self, cmd: &str, want: &str, secs: u64) -> Result<String, String> {
        // what the log already holds answers earlier commands (a reply can be written there more
        // than once), so none of it is this command's: reading starts at the log's end. what the fighter changed
        // to meanwhile is still kept (a change comes as it happens, between replies as often as not)
        let end = std::fs::metadata(&self.log).map(|m| m.len()).unwrap_or(self.seen);
        if end > self.seen {
            if let Ok(mut f) = std::fs::File::open(&self.log) {
                let mut more = String::new();
                if f.seek(SeekFrom::Start(self.seen)).is_ok() && f.take(end - self.seen).read_to_string(&mut more).is_ok() { self.pending.push_str(&more); }
            }
        }
        if let Some(a) = self.pending.lines().filter_map(|l| l.trim_end().strip_prefix("ANIM:")).next_back() { self.anim = Some(anim_named(a)); }
        self.seen = end;
        self.pending.clear();
        let mut f = std::fs::OpenOptions::new().append(true).open(&self.control).map_err(|e| format!("the session's command file: {e}"))?;
        writeln!(f, "{cmd}").map_err(|e| e.to_string())?;
        self.wait(want, secs)
    }

    /// script run in the game, where the match, the stage and the script calls are in reach.
    fn say(&mut self, code: &str) -> Result<String, String> { self.say_for(code, 30) }

    fn say_for(&mut self, code: &str, secs: u64) -> Result<String, String> {
        if code.len() >= 440 { return Err(format!("a line of {} letters is longer than the game takes", code.len())); }
        let reply = self.tell(&format!("e {code}"), "<< E:", secs)?;
        if reply.starts_with("ERR") { Err(format!("the game refused `{code}`: {reply}")) } else { Ok(reply.trim().to_string()) }
    }

    fn ticks(&mut self, frames: usize) -> Result<(), String> { self.tell(&format!("tick {frames}"), "<< TICK:", 30).map(|_| ()) }

    /// a line the user typed, run as a session's own line is, and everything the game said to it: the line goes in with
    /// a mark behind it, and what the log holds up to the mark's answer is the line's
    fn ask(&mut self, cmd: &str) -> Result<Vec<String>, String> { self.ask_after(None, cmd) }

    /// the same, with a line of the loop's own run just before it and nothing between them (a move begun, then watched)
    fn ask_after(&mut self, first: Option<&str>, cmd: &str) -> Result<Vec<String>, String> {
        static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mark = format!("tvAsked{}", ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
        self.seen = std::fs::metadata(&self.log).map(|m| m.len()).unwrap_or(self.seen);
        self.pending.clear();
        let mut f = std::fs::OpenOptions::new().append(true).open(&self.control).map_err(|e| format!("the session's command file: {e}"))?;
        if let Some(first) = first { writeln!(f, "{first}").map_err(|e| e.to_string())?; }
        writeln!(f, "{}\ne \"{mark}\"", cmd.replace(['\n', '\r'], " ")).map_err(|e| e.to_string())?;
        let (until, mut out) = (Instant::now() + Duration::from_secs(120), Vec::new());
        loop {
            if let Ok(mut f) = std::fs::File::open(&self.log) {
                if f.seek(SeekFrom::Start(self.seen)).is_ok() {
                    let mut more = String::new();
                    let _ = f.read_to_string(&mut more);
                    self.seen += more.len() as u64;
                    self.pending.push_str(&more);
                }
            }
            while let Some(at) = self.pending.find('\n') {
                let line: String = self.pending.drain(..=at).collect();
                let line = line.trim_end();
                // (the mark's answer, however the game words an answer)
                if line.starts_with("<< ") && line.ends_with(&mark) { return Ok(out); }
                if line.contains("engine gone") || line.contains("the game ended") { return Err("the game stopped".into()); }
                if let Some(a) = line.strip_prefix("ANIM:") { self.anim = Some(anim_named(a)); }
                if let Some(said) = line.strip_prefix("<< ") { if !said.starts_with("FRAME") { out.push(said.to_string()); } }
            }
            if Instant::now() > until { out.push("no answer in 120 seconds".into()); return Ok(out); }
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

/// what the kept Fraymakers game holds of the project it plays: which project, in which part of a match, and what its
/// package was made of. written as the package is made, before the game reads it, so a save made while a match starts is
/// told apart from what that match read.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Holding { project: PathBuf, key: String, parts: crate::pack::Parts }

fn holding(dir: &Path) -> Option<Holding> { serde_json::from_str(&std::fs::read_to_string(dir.join("holding")).ok()?).ok() }
fn now_holds(dir: &Path, h: &Holding) { let _ = std::fs::write(dir.join("holding"), json!(h).to_string()); }

/// how much of what is running has to start over to show a package that changed
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Need { Nothing, InPlace, Match, Game }

impl Holding {
    /// what the game needs to hold `new`. a fighter's scripts, numbers, boxes, timelines and pictures go into the match in
    /// play (and the game says what of them it could not take); what the manifest lists, the sounds and the colours are read once
    /// a game. (a stage's or an assist's pictures and entities are the match's own: those take a new game)
    fn need(&self, new: &Holding) -> Need {
        let (a, b) = (&self.parts, &new.parts);
        let fighter = new.key.starts_with("character:");
        if self.project != new.project || self.key != new.key || a.id != b.id || a.held != b.held { return Need::Game; }
        let drawn = a.entities != b.entities || a.pictures != b.pictures;
        if drawn && !fighter { return Need::Game; }
        let written = a.scripts != b.scripts || a.stats != b.stats;
        if written && !fighter { return Need::Match; }
        if drawn || written { Need::InPlace } else { Need::Nothing }
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() { out.extend(walk(&path)); } else { out.push(path); }
    }
    out
}

/// the game lets go of the project's package, so the next match that uses it reads it from disk
/// again (the match in play keeps what it holds until it ends).
fn forget(link: &mut Link, id: &str) -> Result<(), String> {
    if !is_safe_id(id) { return Ok(()); }
    link.say(&format!("var id = \"private::{id}\"; var r = __Loaded.getResourceByID(id); if (r != null) {{ __Loaded.poolHash.remove(id); __Loaded.pool.remove(r); }} 1")).map(|_| ())
}

/// the lines of `live_take.hsx`, each paragraph of it as the one line the game takes
fn take_lines() -> Vec<String> {
    include_str!("live_take.hsx").replace("\r\n", "\n").split("\n\n")
        .map(|p| p.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("//")).collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty()).collect()
}

/// what a step of the game's scripts answers when it went through
fn done(answer: String) -> Result<(), String> { if answer == "ok" { Ok(()) } else { Err(format!("the game answered {answer}")) } }

/// the package of this id, as it now is on disk, put into the match in play (`live_take.hsx`), its fighter being `who`.
/// whether all of it is in play now: the rest only a new match reads.
fn take_package(link: &mut Link, id: &str, who: &str, drawn: bool, pictures: bool) -> Result<bool, String> {
    if !is_safe_id(who) { return Err(format!("{who} is not a name the game can be asked for")); }
    take_read(link, id)?;
    if link.say(&format!("tvWhole(\"{who}\")"))? != "ok" { return Err("a stats script has an error, so the game is still using the last ones that worked".into()); }
    if link.say("tvParsed()")? != "ok" { return Err("a script has an error, so the game is still using the last one that worked".into()); }
    if drawn { take_entities(link, id, pictures)?; done(link.say("tvSprites()")?)?; } else { done(link.say("tvAsDrawn()")?)?; }
    done(link.say(&format!("tvContents(\"{id}\")"))?)?;
    let numbers = [link.say(&format!("tvNumbers(\"{who}\")"))?, link.say(&format!("tvAnimNumbers(\"{who}\")"))?];
    done(link.say("tvStats()")?)?;
    let scripts = link.say(&format!("tvScripts(\"{who}\")"))?;
    if scripts != "match" { done(scripts.clone())?; }
    Ok(scripts == "ok" && numbers.iter().all(|n| n == "ok"))
}

fn take_read(link: &mut Link, id: &str) -> Result<(), String> {
    if !is_safe_id(id) { return Err(format!("{id} is not a name the game can be asked for")); }
    done(link.say(&format!("tvRead(\"{id}\")"))?).map_err(|_| "the game could not read the package again".to_string())
}

/// what is drawn of it, and its boxes
fn take_entities(link: &mut Link, id: &str, pictures: bool) -> Result<(), String> {
    for step in [format!("tvSheets({pictures})"), format!("tvBoxes(\"{id}\")"), format!("tvEntities(\"{id}\")")] { done(link.say(&step)?)?; }
    Ok(())
}

/// the project with the page's unsaved edits in it: the project itself when there are none, else a copy of it kept beside
/// the game's other test files, brought up to date file by file and given the edits a save would write.
fn drafted(project: &Path, edits: &Value) -> Result<PathBuf, String> { drafted_in(&instance_root().join("live-draft"), project, edits) }

fn drafted_in(root: &Path, project: &Path, edits: &Value) -> Result<PathBuf, String> {
    if edits.as_array().is_none_or(|b| b.is_empty()) { return Ok(project.to_path_buf()); }
    let (Some(dir), Some(file)) = (project.parent(), project.file_name()) else { return Err("the project has no folder".into()) };
    let copy = root.join(dir.file_name().unwrap_or("project".as_ref()));
    let mark = |f: &Path| f.metadata().ok().map(|m| json!([m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64)]));
    let index = root.join("copied.json");
    let was: Value = std::fs::read_to_string(&index).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    // (one project's copy at a time)
    if was["project"] != json!(project) { let _ = std::fs::remove_dir_all(root); }
    let was = if was["project"] == json!(project) { was["files"].clone() } else { Value::Null };
    let of = |e: std::io::Error| format!("copying the project to test its edits: {e}");
    let mut files = serde_json::Map::new();
    let mut dirs = vec![PathBuf::new()];
    while let Some(at) = dirs.pop() {
        std::fs::create_dir_all(copy.join(&at)).map_err(of)?;
        for e in std::fs::read_dir(dir.join(&at)).map_err(of)?.flatten() {
            // (hidden files are not the project's, and what it builds is built again)
            if e.file_name().to_string_lossy().starts_with('.') || (at.as_os_str().is_empty() && e.file_name() == "build") { continue; }
            let rel = at.join(e.file_name());
            // (a link is copied as what it leads to: never out of the project, nor round to a folder it is in)
            if e.file_type().is_ok_and(|t| t.is_symlink()) {
                let to = crate::places::at(dir, &rel);
                if std::fs::canonicalize(&to).ok().is_none_or(|to| std::fs::canonicalize(dir.join(&at)).is_ok_and(|a| a.starts_with(to))) { continue; }
            }
            let (from, to) = (dir.join(&rel), copy.join(&rel));
            if from.is_dir() { dirs.push(rel); continue; }
            let key = rel.to_string_lossy().replace('\\', "/");
            let from_mark = mark(&from);
            if was[&key] != json!([from_mark, mark(&to)]) || from_mark.is_none() { std::fs::copy(&from, &to).map_err(of)?; }
            files.insert(key, json!([from_mark, mark(&to)]));
        }
    }
    // (one deleted from the project, or that an earlier edit made, is not in it)
    for f in walk(&copy) {
        let Ok(rel) = f.strip_prefix(&copy) else { continue };
        let key = rel.to_string_lossy().replace('\\', "/");
        if !files.contains_key(&key) && !key.starts_with("build/") { let _ = std::fs::remove_file(&f); }
    }
    std::fs::write(&index, json!({ "project": project, "files": files }).to_string()).map_err(of)?;
    let copied = copy.join(file);
    crate::trail_view::save(&copied, &json!({ "batch": edits, "force": true }))?;
    Ok(copied)
}

/// a stretch played by hand and kept: how the two stood when it began (as the game wrote it down, for that same game to
/// read), and the controls held from there on. it outlives the match, so a new one plays it too.
#[derive(Clone)]
struct Clip { project: PathBuf, fighter: String, start: String, controls: Vec<[u32; 3]> }
impl Clip { fn frames(&self) -> usize { self.controls.iter().map(|c| c[0] as usize).sum() } }
static LIVE_CLIP: std::sync::Mutex<Option<Clip>> = std::sync::Mutex::new(None);
fn clip_kept() -> Option<Clip> { LIVE_CLIP.lock().ok().and_then(|c| c.clone()) }

/// the clip is let go of.
pub fn live_clip_clear() { if let Ok(mut c) = LIVE_CLIP.lock() { *c = None; } live_wake(); }

/// a package made from the project as it now is, for the match in play: what it is made of, for a game that says what it holds
struct Fresh { holding: Option<Holding> }
static LIVE_NEW: std::sync::Mutex<Option<Fresh>> = std::sync::Mutex::new(None);
/// what Live is playing: the project, and what of it
static LIVE_ON: std::sync::Mutex<Option<(PathBuf, LiveTarget)>> = std::sync::Mutex::new(None);
type Said = std::sync::Arc<std::sync::Mutex<Box<dyn Fn(&str, &str) + Send>>>;
static LIVE_SAID: std::sync::Mutex<Option<Said>> = std::sync::Mutex::new(None);
/// how many frames the animation the loop plays lasts, once an edit changed it (0: as it was when Live started)
static LIVE_TOTAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// the project changed while Live plays it: `{ batch, total }`, the edits not saved yet as a save would send them.
/// the package is made again beside the match, the newest asked for only, and the loop puts it in (`LiveGame::take`).
pub fn live_draft(req: Value) {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static ASKED: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);
    static BUSY: AtomicBool = AtomicBool::new(false);
    if !LIVE.load(SeqCst) { return; }
    if let Ok(mut a) = ASKED.lock() { *a = Some(req); }
    if BUSY.swap(true, SeqCst) { return; }
    std::thread::spawn(|| loop {
        let next = ASKED.lock().ok().and_then(|mut a| { let n = a.take(); if n.is_none() { BUSY.store(false, SeqCst); } n });
        let Some(req) = next else { return };
        let run = LIVE_RUN.load(SeqCst);
        let Some((home, target)) = LIVE_ON.lock().ok().and_then(|on| on.clone()) else { continue };
        let made = (|| -> Result<Fresh, String> {
            let _one = GAME.lock().unwrap_or_else(|e| e.into_inner());
            let project = drafted(&home, &req["batch"])?;
            let dir = project.parent().ok_or("the project has no folder")?.to_path_buf();
            crate::native_project::opened(&project);
            let g = live_game(crate::native_project::native_of(&dir));
            let spec = g.prepare(&project, &dir, &target, &g.dir(), &mut |_| {})?;
            // (Live was left, or started again, meanwhile: that start tells its own)
            if LIVE.load(SeqCst) && LIVE_RUN.load(SeqCst) == run {
                if let Some(said) = LIVE_SAID.lock().ok().and_then(|s| s.clone()) { if let Ok(said) = said.lock() { tell_left(&home, &spec, &**said); } }
            }
            Ok(Fresh { holding: spec.parts.map(|parts| Holding { project: home.clone(), key: spec.cache_key, parts }) })
        })();
        // (Live was started again meanwhile, on the project as it is by now)
        if !LIVE.load(SeqCst) || LIVE_RUN.load(SeqCst) != run { continue; }
        match made {
            Ok(new) => {
                if let Some(total) = req["total"].as_u64() { LIVE_TOTAL.store(total as usize, SeqCst); }
                if let Ok(mut n) = LIVE_NEW.lock() { *n = Some(new); }
                live_wake();
            }
            Err(why) => if let Some(said) = LIVE_SAID.lock().ok().and_then(|s| s.clone()) { if let Ok(said) = said.lock() { said("draft", &json!({ "error": why }).to_string()); } },
        }
    });
}

/// the kept game is set up by one Live start at a time (one asked for while another runs waits for it)
static GAME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// what a match is made of: who plays, where, with which assist, and what of the project it holds
struct LiveMatchSpec {
    roster: String,
    stage: String,
    assist: String,
    cache_key: String,
    /// what the project's package was made of, for a game that says what it holds (`Holding`)
    parts: Option<crate::pack::Parts>,
    /// the project's edits the package does not have, and what is wrong with what it does
    left_out: Vec<String>,
    warnings: Vec<String>,
}

/// what Live last told the page of a package, and of which project
static LIVE_LEFT: std::sync::Mutex<Option<(PathBuf, Vec<String>)>> = std::sync::Mutex::new(None);

/// what is missing from a package or wrong with it, told as Live starts and then as it changes: `{ left, warnings, missing }`,
/// the lines not told already and how many edits it lacks in all
fn tell_left(home: &Path, spec: &LiveMatchSpec, said: &dyn Fn(&str, &str)) {
    let Ok(mut told) = LIVE_LEFT.lock() else { return };
    said("left", &left_of(&mut told, home, &spec.left_out, &spec.warnings).to_string());
}
fn left_of(told: &mut Option<(PathBuf, Vec<String>)>, home: &Path, left_out: &[String], warnings: &[String]) -> Value {
    let was = told.take().filter(|(of, _)| of == home).map(|(_, lines)| lines).unwrap_or_default();
    let new = |lines: &[String]| lines.iter().filter(|l| !was.contains(l)).cloned().collect::<Vec<_>>();
    let answer = json!({ "left": new(left_out), "warnings": new(warnings), "missing": left_out.len() });
    *told = Some((home.to_path_buf(), left_out.iter().chain(warnings).cloned().collect()));
    answer
}

/// what Live plays for the open project: a fighter's move, or the project's stage, assist or music
/// in a match of the fighter it is tested with (played by hand, as is a project of no fighter)
#[derive(Clone, Debug, PartialEq, Eq)]
enum LiveTarget {
    Character { fighter: String, move_name: String, total: usize },
    ByHand { fighter: String },
    Stage { stage_id: String, fighter: String },
    Assist { assist_id: String, fighter: String },
    Music { resource_id: String, track_id: String, fighter: String },
}

impl LiveTarget {
    fn kind_str(&self) -> &'static str {
        match self {
            LiveTarget::Character { .. } | LiveTarget::ByHand { .. } => "character",
            LiveTarget::Stage { .. } => "stage",
            LiveTarget::Assist { .. } => "assist",
            LiveTarget::Music { .. } => "music",
        }
    }

    fn fighter(&self) -> &str {
        match self {
            LiveTarget::Character { fighter, .. } | LiveTarget::ByHand { fighter } | LiveTarget::Stage { fighter, .. }
            | LiveTarget::Assist { fighter, .. } | LiveTarget::Music { fighter, .. } => fighter,
        }
    }

    fn cache_key(&self) -> String {
        match self {
            LiveTarget::Character { fighter, .. } => format!("character:{fighter}"),
            LiveTarget::ByHand { fighter } => format!("hand:{fighter}"),
            LiveTarget::Stage { stage_id, .. } => format!("stage:{stage_id}"),
            LiveTarget::Assist { assist_id, .. } => format!("assist:{assist_id}"),
            LiveTarget::Music { resource_id, track_id, .. } => format!("music:{resource_id}:{track_id}"),
        }
    }
}

fn is_safe_id(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// what Live plays for `project`, by the content its manifest declares. `tester`: who plays a
/// project that is not a fighter (the one it is tested with, else the game's default).
fn resolve_live_target(
    project: &Path,
    project_dir: &Path,
    move_name: &str,
    selected_file: &str,
    tester: &str,
    view: Option<&Value>,
) -> Result<LiveTarget, String> {
    let fighter = tester.to_string();
    match crate::platform::project_content(project) {
        Some(crate::platform::ProjectContent::Stage(stage_id)) => {
            if !is_safe_id(&stage_id) { return Err(format!("{stage_id} is not a stage id the game can be asked for")); }
            Ok(LiveTarget::Stage { stage_id, fighter })
        }
        Some(crate::platform::ProjectContent::Assist(assist_id)) => {
            if !is_safe_id(&assist_id) { return Err(format!("{assist_id} is not an assist id the game can be asked for")); }
            Ok(LiveTarget::Assist { assist_id, fighter })
        }
        Some(crate::platform::ProjectContent::Music { resource_id, tracks }) => {
            // the track open in the editor, else the first the manifest declares
            let open = Path::new(selected_file);
            let stem = open.extension().and_then(|e| e.to_str())
                .filter(|e| ["ogg", "wav", "mp3"].iter().any(|x| e.eq_ignore_ascii_case(x)))
                .and_then(|_| open.file_stem()).and_then(|s| s.to_str());
            let track_id = stem
                .and_then(|st| tracks.iter().find(|t| t.id.eq_ignore_ascii_case(st) || t.audio_id.eq_ignore_ascii_case(st)))
                .or_else(|| tracks.first())
                .map(|t| t.id.clone())
                .ok_or_else(|| "the manifest declares no music".to_string())?;
            if !is_safe_id(&resource_id) || !is_safe_id(&track_id) { return Err(format!("{track_id} is not a track id the game can be asked for")); }
            Ok(LiveTarget::Music { resource_id, track_id, fighter })
        }
        char_or_none => {
            let view_owned;
            let v = match view {
                Some(v) => v,
                None => { view_owned = project_view(project, project_dir, move_name)?; &view_owned }
            };
            // the fighter whose script lists the trails, else the character the manifest declares
            let own = v["run"]["fighter"].as_str().map(str::to_string)
                .or(match char_or_none { Some(crate::platform::ProjectContent::Character(id)) => Some(id), _ => None });
            // (a project of no fighter, its effects and the like, is tested in a match of the one it sets, else the game's
            // default, played by hand: it has no move of its own to start)
            let Some(own) = own else { return Ok(LiveTarget::ByHand { fighter }) };
            let move_of = |m: &Value| (m["name"].as_str().unwrap_or(move_name).to_string(), m["total"].as_u64().unwrap_or(0) as usize);
            let (full, total) = if move_name.is_empty() {
                // (no animation open: the fighter stands, or does the first thing it has)
                let moves = v["moves"].as_object();
                moves.and_then(|m| m.get("stand").filter(|x| x["total"].as_u64().unwrap_or(0) > 0))
                    .or_else(|| moves.and_then(|m| m.values().find(|x| x["total"].as_u64().unwrap_or(0) > 0)))
                    .map(move_of).unwrap_or_default()
            } else if of_another(v, project_dir, &own, move_name).is_some() { Default::default() } else { move_of(&v["moves"][move_name]) };
            // (nothing read to play: the match is still there to play by hand)
            Ok(LiveTarget::Character { fighter: own, move_name: if total == 0 { String::new() } else { full }, total })
        }
    }
}

/// why the animation open is not looped: it is of an entity other than the fighter's, which has none of it or its own of
/// that name. none where the project does not say which entity the fighter's is
fn of_another(v: &Value, project_dir: &Path, fighter: &str, move_name: &str) -> Option<String> {
    let m = &v["moves"][move_name];
    let (name, id, file) = (m["name"].as_str()?, m["entityId"].as_str()?, m["entity"].as_str()?);
    let entities = v["entities"].as_array()?;
    let own = match crate::native_project::fighter_entity(project_dir) {
        // (another form's animation is asked of that form, `LiveGame::cast`)
        Some(_) if name.contains("__") => return None,
        Some(path) => entities.iter().find(|e| e["path"].as_str() == Some(path.as_str()))?["id"].as_str()?.to_string(),
        None => crate::trail_view::content_sprite(project_dir, fighter)?,
    };
    if own == id || !entities.iter().any(|e| e["id"].as_str() == Some(own.as_str())) { return None; }
    Some(format!("Live can't loop {name}: it is an animation of {}, not of the fighter.", file.rsplit('/').next().unwrap_or(file)))
}

/// what was read of the project for a move, kept until something in its library changes: Live
/// asks for it every start, and reading a large project again is a second or two.
fn project_view(project: &Path, project_dir: &Path, move_name: &str) -> Result<Value, String> {
    static KEPT: std::sync::Mutex<Option<(String, Value)>> = std::sync::Mutex::new(None);
    fn newest(dir: &Path, best: &mut u64) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() { newest(&path, best); continue; }
            if let Ok(t) = e.metadata().and_then(|m| m.modified()) { *best = (*best).max(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)); }
        }
    }
    let mut stamp = 0;
    newest(&project_dir.join("library"), &mut stamp);
    let key = format!("{}|{move_name}|{stamp}", project.display());
    if let Some((k, v)) = KEPT.lock().ok().and_then(|g| g.clone()) { if k == key { return Ok(v); } }
    let view: Value = serde_json::from_str(&crate::trail_view::view(project, false, &[move_name.to_string()])?).map_err(|e| e.to_string())?;
    if let Ok(mut g) = KEPT.lock() { *g = Some((key, view.clone())); }
    Ok(view)
}

/// the file the editor's own game shares its frames through (macOS).
pub fn tap_file() -> PathBuf { session_dir().join("frametap.bin") }

/// the SSF2 kept for the editor's Live, beside the Fraymakers one, and where it shares its frames.
pub fn ssf2_dir() -> PathBuf { session_dir().with_file_name("trail-session-ssf2") }
pub fn ssf2_tap_file() -> PathBuf { ssf2_dir().join("frametap.bin") }

/// where the game the page names shares its frames: `editor` and `ssf2` are the two kept for Live.
#[cfg(target_os = "macos")]
pub fn tap_of(source: &str) -> Option<PathBuf> {
    match source { "editor" => Some(tap_file()), "ssf2" => Some(ssf2_tap_file()), _ => None }
}

/// what the page asks of the Live loop. the clip being recorded: 0 none, 1 asked for, 2 running, 3 asked to stop.
static LIVE_HUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static LIVE_REC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// the fighter is played by hand (the loop stands aside), and the controls held for it
static LIVE_PLAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_MASK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// online's rollback is to be tested, once; and a few frames at a time, as an online match rolls back, not all at once
static LIVE_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_ONLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the game draws its collision boxes; the damage the second fighter starts a turn with; what it does
static LIVE_BOXES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_FOE_DAMAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LIVE_FOE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// whose saved controls the keyboard plays with, by the name the game keeps them under (empty: the game's own choice)
static LIVE_TAG: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// the same for the controller, where the game reads it itself
static LIVE_PAD: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// how loud the game is, in hundredths
static LIVE_VOLUME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(100);
/// wakes the loop while it waits for something to be asked of it
static LIVE_WAKE: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>> = std::sync::Mutex::new(None);

fn live_wake() { if let Ok(tx) = LIVE_WAKE.lock() { if let Some(tx) = tx.as_ref() { let _ = tx.send(()); } } }

/// the options of the Live game, from the page: `{ hud, boxes, foe: "stand" | "shield" | "jump" | "crouch", damage, online, volume: 0-100, tag, pad }`.
/// what is not named stays as it is.
pub fn live_options(o: &Value) {
    use std::sync::atomic::Ordering::SeqCst;
    if let Some(v) = o["hud"].as_bool() { LIVE_HUD.store(v, SeqCst); }
    if let Some(v) = o["boxes"].as_bool() { LIVE_BOXES.store(v, SeqCst); }
    if let Some(v) = o["online"].as_bool() { LIVE_ONLINE.store(v, SeqCst); }
    if let Some(v) = o["volume"].as_u64() { LIVE_VOLUME.store(v.min(100) as u8, SeqCst); }
    if let Some(v) = o["damage"].as_u64() { LIVE_FOE_DAMAGE.store(v.min(999) as u32, SeqCst); }
    if let Some(v) = o["foe"].as_str() { LIVE_FOE.store(match v { "shield" => 1, "jump" => 2, "crouch" => 3, _ => 0 }, SeqCst); }
    for (asked, kept) in [("tag", &LIVE_TAG), ("pad", &LIVE_PAD)] { if let (Some(v), Ok(mut tag)) = (o[asked].as_str(), kept.lock()) { *tag = v.to_string(); } }
    live_wake();
}

/// the lines the page asked the Live game to run, each with whether it runs as the next turn's move begins (a watch
/// of what the move does) or as soon as the loop can
static LIVE_ASKED: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());

/// a line for the Live game, as one typed to a session: the loop runs it between its own and says what the game answered.
pub fn live_ask(line: &str, with_move: bool) {
    if line.trim().is_empty() { return; }
    if let Ok(mut q) = LIVE_ASKED.lock() { q.push((line.trim().to_string(), with_move)); }
    live_wake();
}

/// the fighter is played by hand from here on (or goes back to its loop).
pub fn live_by_hand(on: bool) {
    LIVE_PLAY.store(on, std::sync::atomic::Ordering::SeqCst);
    // (keys let go still reach the game: one it never heard of would stay down)
    if !on { if let Ok(mut q) = LIVE_KEYS.lock() { q.retain(|k| !k.2); } }
    if !on { LIVE_MASK.store(0, std::sync::atomic::Ordering::SeqCst); }
    live_wake();
}

/// the controls held for the fighter played by hand, as the session's own mask of them (a controller's).
pub fn live_hold(mask: u32) { LIVE_MASK.store(mask, std::sync::atomic::Ordering::SeqCst); live_wake(); }

/// the keys pressed and let go on the game played by hand, in order: (key code, which of a pair it is, down).
/// each goes to the game's own keyboard, so its controls and the player's bindings make of it what they would
static LIVE_KEYS: std::sync::Mutex<Vec<(u32, u32, bool)>> = std::sync::Mutex::new(Vec::new());

const DIRECTIONS: u32 = 0xF;
/// a controller's right stick: up, down, left and right, in the order of the directions
const RIGHT_STICK: u32 = DIRECTIONS << 13;
const STRONG: u32 = 0x400000;

/// a controller's controls as Fraymakers takes them from here: its right stick is a strong attack the way it is pushed
/// (on its own the control does nothing unless the game reads the stick itself)
fn pad_fm(mask: u32) -> u32 {
    match (mask & RIGHT_STICK) >> 13 { 0 => mask, way => mask & !(RIGHT_STICK | DIRECTIONS) | STRONG | way }
}

/// the same as the session names SSF2's: its grab is the one called action, and strong with a direction held is its right
/// stick's (attack pressed with one already held is a tilt there)
fn pad_ssf2(mask: u32) -> u32 {
    let held = mask & !(0x40 | 0x400) | if mask & 0x400 != 0 { 0x40 } else { 0 };
    if mask & 0x40 == 0 { return held; }
    match [4, 8, 1, 2].into_iter().find(|way| mask & way != 0) { Some(way) => held & !DIRECTIONS | way << 13, None => held | STRONG }
}

/// a key pressed or let go on the game played by hand: its code, and 1 or 2 for the left or right one of a pair.
pub fn live_key(code: u32, location: u32, down: bool) {
    if let Ok(mut q) = LIVE_KEYS.lock() { q.push((code, location, down)); }
    live_wake();
}

/// online's rollback is tested on what plays next: the clip, else the open move, else two seconds of whatever the hands
/// do. it is saved as it begins and put back there and played forward again in one step (or every few frames), the way an
/// online match rolls back, and what came out is compared with the first playing.
/// the new match a change waits for is begun
static LIVE_AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn live_again() { LIVE_AGAIN.store(true, std::sync::atomic::Ordering::SeqCst); live_wake(); }
pub fn live_test() { LIVE_TEST.store(true, std::sync::atomic::Ordering::SeqCst); live_wake(); }

/// a clip is asked for or ended: from here on what is played by hand is kept, and once ended the loop plays that.
pub fn live_record(on: bool) {
    use std::sync::atomic::Ordering;
    let steps: &[(u8, u8)] = if on { &[(0, 1)] } else { &[(1, 0), (2, 3)] };
    for (from, to) in steps {
        if LIVE_REC.compare_exchange(*from, *to, Ordering::SeqCst, Ordering::SeqCst).is_ok() { break; }
    }
    live_wake();
}

/// what a rollback over a recorded stretch left, from the game's answer `first/frames/again`: each
/// side is one `animation,frame,x,y,damage` per fighter and then the count of projectiles.
pub fn rolled(answer: &str) -> Value {
    let parts: Vec<&str> = answer.split('/').collect();
    if parts.len() != 3 { return json!({ "error": answer }); }
    let side = |t: &str| -> Vec<String> { t.split(';').map(str::to_string).collect() };
    let (was, now) = (side(parts[0]), side(parts[2]));
    let mut differs = Vec::new();
    for (i, (a, b)) in was.iter().zip(now.iter()).enumerate() {
        if a == b { continue; }
        let last = i + 1 == was.len();
        let short = |t: &str| { let f: Vec<&str> = t.split(',').collect(); if f.len() >= 2 { format!("{} {}", f[0], f[1]) } else { t.to_string() } };
        let (fa, fb): (Vec<&str>, Vec<&str>) = (a.split(',').collect(), b.split(',').collect());
        // the animation and frame say it when they differ; else the place or the damage does
        let (x, y) = if last { (format!("{a} projectiles"), format!("{b} projectiles")) }
            else if fa.len() == 5 && fb.len() == 5 && fa[..2] == fb[..2] {
                if fa[4] != fb[4] { (format!("{}%", fa[4]), format!("{}%", fb[4])) } else { (format!("at {}, {}", fa[2], fa[3]), format!("at {}, {}", fb[2], fb[3])) }
            } else { (short(a), short(b)) };
        differs.push(json!({ "who": if last { Value::Null } else { json!(i + 1) }, "was": x, "now": y }));
    }
    json!({ "frames": parts[1].trim().parse::<u64>().unwrap_or(0), "differs": differs })
}

static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// what the game was last told of the page's options, so it is told again only when they change
struct Told { hud: bool, boxes: bool, foe: u8, mask: u32, volume: Option<u8>, tag: Option<String>, pad: Option<String> }

/// one game the Live loop can drive. everything the loop asks of a game goes through here, so it
/// is one loop for both: what a game has no way to do, it says so here and the loop leaves it out.
trait LiveGame: Send {
    /// where its kept session is, and where it shares its frames
    fn dir(&self) -> PathBuf;
    fn tap(&self) -> Vec<(&'static str, std::ffi::OsString)>;
    /// what else its session is started with, from what `prepare` left in `dir`
    fn env(&self, _dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> { Vec::new() }
    /// a kept session started with other packages than `prepare` just made, which only a new one can read
    fn stale(&self, _dir: &Path) -> bool { false }
    /// noted as a session is started, so `stale` can tell
    fn started(&self, _dir: &Path) {}
    /// a stale kept session can be brought up to date in place, each match, by `refresh`
    fn refreshable(&self, _dir: &Path) -> bool { false }
    /// what changed since the session started, put into the match just begun: true when anything was
    fn refresh(&self, _link: &mut Link, _dir: &Path) -> Result<bool, String> { Ok(false) }
    /// a package made while a match is in play put into it, as far as it can be: what the rest still needs
    fn take(&self, link: &mut Link, dir: &Path, new: &Fresh) -> Result<(Need, bool), String>;
    /// a new match begun on what the last `take` left waiting for one
    fn renew(&self, _link: &mut Link, _dir: &Path, _new: &Fresh) -> Result<(), String> { Ok(()) }
    /// the words that start its session, and what it says once a match is up
    fn session(&self) -> Vec<&'static str>;
    fn launched(&self) -> &'static str;
    fn starting(&self) -> &'static str;
    /// the fighter a project of none is tested with, where the project sets none
    fn fighter(&self) -> String;
    /// who plays there and what the move is called: `(fighter, move)`
    fn cast(&self, _project_dir: &Path, home: &str, full: &str) -> (String, String) { (home.to_string(), full.to_string()) }
    /// a project's own stage, assist or music can be what a match is made of (else such a project is
    /// tested as one of no fighter is: in a match of the one it is tested with, played by hand)
    fn plays_content(&self, _target: &LiveTarget) -> bool { false }
    /// what has to be on disk before a match (its packages), and the match it runs
    fn prepare(&self, project: &Path, project_dir: &Path, target: &LiveTarget, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<LiveMatchSpec, String>;
    /// the folder its session is started in, when that matters
    fn root(&self, _project_dir: &Path) -> Option<PathBuf> { None }
    /// the package of this id is read again by the next match
    fn forget(&self, _link: &mut Link, _id: &str) -> Result<(), String> { Ok(()) }
    /// the match is let settle, and taught what the loop will ask of it
    fn settle(&self, link: &mut Link) -> Result<(), String>;
    fn learn(&self, _link: &mut Link) -> Result<(), String> { Ok(()) }
    /// Live's own grid put in place of the art of a stage of the game's (a game that has no stage of ours to play on), or on
    /// a stage picked to test on just what the game lays over a match taken off
    fn scene(&self, _link: &mut Link, _grid: bool) -> Result<(), String> { Ok(()) }
    /// told how big to draw, where the game can be
    fn sized(&self) {}
    /// script run in the game, for its answer
    fn ask(&self, link: &mut Link, code: &str) -> Result<String, String>;
    /// where the fighter stands, and the two put back there with the second at this damage
    fn place_now(&self, link: &mut Link) -> Result<(f64, f64), String>;
    fn place(&self, link: &mut Link, at: (f64, f64), damage: u32) -> Result<(), String>;
    /// the move begun; false when the game will not start it
    fn begin(&self, link: &mut Link, name: &str, at: (f64, f64)) -> Result<bool, String>;
    /// what is said of a move the game would not start
    fn refused(&self, name: &str) -> String { format!("the game will not start {name}") }
    /// the game's own name for a move of the project in that folder
    fn spell(&self, _project_dir: &Path, name: &str) -> String { name.to_string() }
    /// the controls held for the fighter played by hand
    fn hold(&self, link: &mut Link, mask: u32) -> Result<(), String>;
    /// a key pressed or let go, given to the game's own keyboard
    fn key(&self, link: &mut Link, code: u32, location: u32, down: bool) -> Result<(), String>;
    /// the page's options, where the game has them
    fn show(&self, _link: &mut Link, _told: &mut Told) -> Result<(), String> { Ok(()) }
    /// the controls the game has saved by name: `{ name, kind: "keyboard" | "pad", pad: what each of a controller's own does,
    /// on: the controllers the game remembers it for }`
    fn tags(&self, _link: &mut Link) -> Result<Vec<Value>, String> { Ok(Vec::new()) }
    /// how loud the whole game is, in hundredths
    fn volume(&self, link: &mut Link, volume: u8) -> Result<(), String>;
    /// a match can be saved and put back, so online's rollback can be tested: the state saved (and the last
    /// one rolled back over first), and the last rollback of a test. `stands` says how
    /// the two stand before a test, and `stand` puts them back so after it
    fn rolls(&self) -> bool { false }
    fn step(&self, _link: &mut Link) -> Result<String, String> { Ok(String::new()) }
    fn end(&self, _link: &mut Link) -> Result<String, String> { Ok(String::new()) }
    fn stands(&self, _link: &mut Link) -> Result<String, String> { Ok(String::new()) }
    fn stand(&self, _link: &mut Link, _how: &str) -> Result<(), String> { Ok(()) }
    /// a clip: the match is remembered as it stands and the controls kept from there on, for how it stood; the
    /// controls kept, `[frames, fighter, second]` for each stretch of the same; and it is put back there and those
    /// controls given again. `here`: the match in play is the one it was recorded in, or has played it before
    fn mark(&self, link: &mut Link) -> Result<String, String>;
    fn cut(&self, link: &mut Link) -> Result<Vec<[u32; 3]>, String>;
    fn back(&self, link: &mut Link, clip: &Clip, here: bool) -> Result<(), String>;
    /// the controls are the player's again
    fn free(&self, link: &mut Link) -> Result<(), String>;
    /// frames a second
    fn rate(&self) -> f64;
    /// how many of its own frames an animation of this many of the project's lasts, and how many it runs between looks at the page
    fn frames(&self, total: usize) -> usize { total }
    fn stride(&self) -> usize { 6 }
}

/// the tag asked for, when it is not the one the game was last told
fn new_tag(asked: &std::sync::Mutex<String>, told: &Option<String>) -> Option<String> { asked.lock().ok().map(|t| t.clone()).filter(|t| told.as_ref() != Some(t)) }

/// a name as a script writes it, each space a tab (`tvTag` and `tvPad` read them back): a line's own spaces are made one
/// on the way to the game, and its ends have none. (the list of tags ends with a "." of its own, so that it is never empty and
/// the last name keeps its end)
fn quoted(name: &str) -> String { json!(name).to_string().replace(' ', "\\t") }

struct Fraymakers;
struct Ssf2;

/// the game a name from the page stands for.
fn live_game(native: crate::native_project::Native) -> Box<dyn LiveGame> {
    match native { crate::native_project::Native::Ssf2 => Box::new(Ssf2), crate::native_project::Native::Fraymakers => Box::new(Fraymakers) }
}

impl LiveGame for Fraymakers {
    fn fighter(&self) -> String { crate::config::Config::load().char_name() }
    fn dir(&self) -> PathBuf { session_dir() }
    fn tap(&self) -> Vec<(&'static str, std::ffi::OsString)> { crate::game_view::tap_env(&tap_file()) }
    fn session(&self) -> Vec<&'static str> { vec!["session", "--no-overlay"] }
    fn env(&self, _dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> { let mut e = test_env(); e.push(hidden_env()); e }
    // (a game kept from before it was told where the tested packages are reads the published ones)
    fn stale(&self, dir: &Path) -> bool { !dir.join("tested").exists() }
    fn started(&self, dir: &Path) { let _ = std::fs::write(dir.join("tested"), ""); }
    fn launched(&self) -> &'static str { LAUNCHED }
    fn starting(&self) -> &'static str { "starting the game (about 20 seconds, the first time only)" }
    fn plays_content(&self, _target: &LiveTarget) -> bool { true }
    fn prepare(&self, project: &Path, project_dir: &Path, target: &LiveTarget, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<LiveMatchSpec, String> {
        crate::config::Config::load().fraymakers_needed()?;
        note("packing the project");
        let (warnings, parts) = pack_for_test(project)?;
        // the stage of its own a match is played on, and what plays on it: a music project's music, else nothing
        let live_stage = || -> Result<String, String> {
            let made = match target {
                LiveTarget::Music { track_id, .. } => crate::trail_stage::write_with_music(dir, Some(crate::trail_stage::MusicOverlay { project_dir, preferred_track_id: Some(track_id) })),
                _ => crate::trail_stage::write(dir),
            };
            pack_for_test(&made.map_err(|e| e.to_string())?)?;
            Ok(crate::trail_stage::ID.to_string())
        };
        let (stage, assist) = match target {
            LiveTarget::Stage { stage_id, .. } => (stage_id.clone(), String::new()),
            LiveTarget::Assist { assist_id, .. } => (live_stage()?, assist_id.clone()),
            _ => (live_stage()?, String::new()),
        };
        let fighter = target.fighter();
        Ok(LiveMatchSpec { roster: format!("{fighter},{fighter}"), stage, assist, cache_key: target.cache_key(), parts: Some(parts), left_out: Vec::new(), warnings })
    }
    fn forget(&self, link: &mut Link, id: &str) -> Result<(), String> { forget(link, id) }
    fn take(&self, link: &mut Link, dir: &Path, new: &Fresh) -> Result<(Need, bool), String> {
        let (Some(new), Some(was)) = (new.holding.as_ref(), holding(dir)) else { return Ok((Need::Game, false)) };
        let need = was.need(new);
        if need != Need::InPlace { return Ok((need, false)); }
        let all = take_package(link, &new.parts.id, new.key.trim_start_matches("character:"), was.parts.entities != new.parts.entities || was.parts.pictures != new.parts.pictures, was.parts.pictures != new.parts.pictures)?;
        // (one taken in part is like neither: undone or changed again, it is taken again)
        let mut holds = new.clone();
        if !all { holds.parts.scripts = 0; holds.parts.stats = 0; }
        now_holds(dir, &holds);
        Ok((if all { Need::Nothing } else { Need::Match }, !all))
    }
    fn renew(&self, link: &mut Link, dir: &Path, new: &Fresh) -> Result<(), String> {
        let Some(new) = new.holding.as_ref() else { return Ok(()) };
        let up = std::fs::read_to_string(dir.join("match")).map_err(|e| format!("the match in play: {e}"))?;
        let mut up = up.lines();
        let mut part = || up.next().unwrap_or_default();
        done(link.say("tvAfresh()")?)?;
        link.tell(format!("spawn {} {} {}", part(), part(), part()).trim_end(), self.launched(), 60)?;
        self.settle(link)?;
        // (what the game was taught went with the match that ended)
        self.learn(link)?;
        now_holds(dir, new);
        Ok(())
    }
    fn settle(&self, link: &mut Link) -> Result<(), String> {
        link.wait("<< ANIM:", 60)?;
        link.tell("speed 8", "<< U:", 15)?;
        link.ticks(150)?;
        link.tell("speed 1", "<< U:", 15).map(|_| ())
    }
    fn learn(&self, link: &mut Link) -> Result<(), String> {
        for code in LIVE_SCRIPT { link.say(code)?; }
        for code in take_lines() { link.say(&code)?; }
        link.say(&format!("tvHitF = __File.append({}, true); tvTaken = []; 1", json!(link.log.with_file_name("hits").to_string_lossy().replace('\\', "/"))))?;
        link.say(LIVE_HITS).map(|_| ())
    }
    fn ask(&self, link: &mut Link, code: &str) -> Result<String, String> { link.say(code) }
    fn place_now(&self, link: &mut Link) -> Result<(f64, f64), String> {
        let at = link.say("var a = match.getCharacters(); a[0].getX() + \"|\" + a[0].getY()")?;
        let mut n = at.split('|').filter_map(|t| t.trim().parse::<f64>().ok());
        n.next().zip(n.next()).ok_or(format!("the game answered {at}"))
    }
    fn place(&self, link: &mut Link, at: (f64, f64), damage: u32) -> Result<(), String> {
        link.say(&format!("var a = match.getCharacters(); a[0].setX({x}); a[0].setY({y}); if (a.length > 1) {{ a[1].setX({x} + 60); a[1].setY({y}); a[1].setDamage({damage}); }} 1", x = at.0, y = at.1))?;
        link.ticks(12)
    }
    fn begin(&self, link: &mut Link, name: &str, at: (f64, f64)) -> Result<bool, String> {
        let playing = |link: &mut Link| -> Result<bool, String> { Ok(link.say("match.getCharacters()[0].getAnimation()")?.eq_ignore_ascii_case(name)) };
        link.tell(&format!("move {name}"), "<< MOVE:", 15)?;
        link.ticks(2)?;
        if playing(link)? { return Ok(true); }
        // a move the ground will not start is tried from the air (an aerial started standing only lands)
        link.say(&format!("var c = match.getCharacters()[0]; c.setY({} - 150); c.setYSpeed(0); 1", at.1))?;
        link.ticks(2)?;
        link.tell(&format!("move {name}"), "<< MOVE:", 15)?;
        link.ticks(2)?;
        playing(link)
    }
    fn hold(&self, link: &mut Link, mask: u32) -> Result<(), String> { link.say(&format!("tvMe = {}; 1", pad_fm(mask))).map(|_| ()) }
    fn key(&self, link: &mut Link, code: u32, location: u32, down: bool) -> Result<(), String> { link.say(&format!("tvKey({code}, {location}, {down})")).map(|_| ()) }
    fn show(&self, link: &mut Link, told: &mut Told) -> Result<(), String> {
        use std::sync::atomic::Ordering;
        let (hud, boxes, foe) = (LIVE_HUD.load(Ordering::SeqCst), LIVE_BOXES.load(Ordering::SeqCst), LIVE_FOE.load(Ordering::SeqCst));
        if hud != told.hud {
            link.say(&format!("for (c in match.getCharacters()) c.getDamageCounterContainer().alpha = {}; 1", if hud { 1 } else { 0 }))?;
            told.hud = hud;
        }
        if boxes != told.boxes {
            if boxes { link.say("var d = __Drawn.currentPluginInstance; if (d == null || d.match != p0.match) new __Drawn(p0.match); 1")?; }
            link.say(&format!("var b = {boxes}; __Drawn.DEBUG_BOX_HIT = b; __Drawn.DEBUG_BOX_HURT = b; __Drawn.DEBUG_BOX_GRAB = b; 1"))?;
            told.boxes = boxes;
        }
        if foe != told.foe {
            link.say(&format!("tvFoeM = {}; 1", [0, 0x100, 0x80, 0x2][foe as usize % 4]))?;
            told.foe = foe;
        }
        let volume = LIVE_VOLUME.load(Ordering::SeqCst);
        if told.volume != Some(volume) {
            self.volume(link, volume)?;
            told.volume = Some(volume);
        }
        if let Some(tag) = new_tag(&LIVE_TAG, &told.tag) {
            link.say(&format!("tvTag(\"keyboard\", {})", quoted(&tag)))?;
            told.tag = Some(tag);
        }
        if let Some(pad) = new_tag(&LIVE_PAD, &told.pad) {
            link.say(&format!("tvTag(\"pad\", {})", quoted(&pad)))?;
            told.pad = Some(pad);
        }
        Ok(())
    }
    fn tags(&self, link: &mut Link) -> Result<Vec<Value>, String> {
        let said = link.say("tvTags()")?;
        let kept = link.say("tvTagOf()").unwrap_or_default();
        // (one that cannot be read is not offered, and takes none of the others with it)
        Ok(said.split('\t').filter_map(|t| t.split_once(':')).filter_map(|(kind, name)| {
            let pad = if kind == "pad" { serde_json::from_str(&link.say(&format!("tvPad({})", quoted(name))).ok()?).ok()? } else { Value::Null };
            Some(json!({ "name": name, "kind": kind, "pad": pad, "on": if kind == "pad" { kept_for(&kept, name) } else { Vec::new() } }))
        }).collect())
    }
    fn volume(&self, link: &mut Link, volume: u8) -> Result<(), String> {
        link.say(&format!("__Sound.get().masterVolume = {}; 1", f64::from(volume) / 100.0)).map(|_| ())
    }
    fn rolls(&self) -> bool { true }
    fn step(&self, link: &mut Link) -> Result<String, String> { link.say("tvStep()") }
    fn end(&self, link: &mut Link) -> Result<String, String> { link.say("tvEnd()") }
    fn stands(&self, link: &mut Link) -> Result<String, String> { link.say("tvStand()") }
    fn stand(&self, link: &mut Link, how: &str) -> Result<(), String> { done(link.say(&format!("tvPose({how})"))?)?; self.free(link) }
    fn mark(&self, link: &mut Link) -> Result<String, String> { link.say("tvMark()") }
    fn cut(&self, link: &mut Link) -> Result<Vec<[u32; 3]>, String> {
        let n = link.say("tvCut()")?.parse::<usize>().map_err(|_| "the game kept no controls".to_string())?;
        // (an answer has a length of its own to keep to: the stretches come a few at a time)
        let mut all = Vec::new();
        while all.len() < n {
            let got: Vec<[u32; 3]> = serde_json::from_str(&link.say(&format!("tvPart({})", all.len()))?).map_err(|e| format!("the controls kept: {e}"))?;
            if got.is_empty() { return Err("the game lost the controls it kept".into()); }
            all.extend(got);
        }
        Ok(all)
    }
    fn back(&self, link: &mut Link, clip: &Clip, here: bool) -> Result<(), String> {
        if here { return done(link.say("tvBack()")?); }
        link.say("tvClip = []; 1")?;
        for some in clip.controls.chunks(24) { link.say(&format!("tvLoad({})", json!(some)))?; }
        done(link.say(&format!("tvPose({})", clip.start))?)
    }
    fn free(&self, link: &mut Link) -> Result<(), String> { link.say("tvPlay = false; 1").map(|_| ()) }
    fn rate(&self) -> f64 { 60.0 }
    fn frames(&self, total: usize) -> usize { total + 45 }
}

/// the controllers, by the game's names for them, that the game remembers this tag for (`kept`: `controller:tag`, a tab between)
fn kept_for<'a>(kept: &'a str, tag: &str) -> Vec<&'a str> {
    kept.split('\t').filter_map(|k| k.split_once(':')).filter(|(_, name)| *name == tag).map(|(on, _)| on).collect()
}

/// the files a swap puts in the game, the project's package first
fn swap_files(dir: &Path) -> Vec<PathBuf> {
    let text = std::fs::read_to_string(dir.join("swap")).unwrap_or_default();
    text.lines().next().unwrap_or("").split(';').filter_map(|one| one.split_once('=').map(|(_, p)| PathBuf::from(p))).collect()
}

/// the project's package, as a swap puts it in the game
fn swap_package(dir: &Path) -> Option<PathBuf> { swap_files(dir).into_iter().next() }

/// a mark of what a swap puts in besides the package: the costume table, the game's list of its content
fn swap_rest(dir: &Path) -> String {
    swap_files(dir).iter().skip(1).map(|p| {
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&std::fs::read(p).unwrap_or_default(), &mut h);
        format!("{}@{:x}\n", p.display(), std::hash::Hasher::finish(&h))
    }).collect()
}

/// what a swap names and when what it names was last written: a session started on it reads that
fn swap_said(file: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(file) else { return String::new() };
    let first = text.lines().next().unwrap_or("").to_string();
    let when: Vec<String> = first.split(';').filter_map(|one| one.split_once('=')).map(|(_, p)| {
        std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis()).to_string()
    }).collect();
    format!("{first}@{}", when.join(","))
}

/// what the package's code is made from, as the project has it: each script and entity by its path, the text of a script that
/// holds a fighter's boxes (the project's notes on it say so) and a mark of any other
fn written(project_dir: &Path) -> Value {
    let mut out = serde_json::Map::new();
    for path in walk(&project_dir.join("library")) {
        if !path.extension().is_some_and(|e| e == "as" || e == "entity") { continue; }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let meta: Value = std::fs::read(format!("{}.meta", path.display())).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let boxes = meta["pluginMetadata"][crate::native_project::NOTES]["declared"].as_array().is_some_and(|d| d.last().is_some_and(|l| l == "hitboxes"));
        let said = if boxes { json!({ "text": String::from_utf8_lossy(&bytes) }) } else { { let mut h = std::hash::DefaultHasher::new(); std::hash::Hash::hash(&bytes, &mut h); json!(std::hash::Hasher::finish(&h)) } };
        out.insert(path.strip_prefix(project_dir).unwrap_or(&path).to_string_lossy().into_owned(), said);
    }
    Value::Object(out)
}

/// the numbers that differ between two of `written`, each (was, now); `None` when anything but a number of a box did
fn written_changes(was: &Value, now: &Value) -> Option<Vec<(f64, f64)>> {
    let (was, now) = (was.as_object()?, now.as_object()?);
    if was.len() != now.len() { return None; }
    let mut out = Vec::new();
    for (path, now) in now {
        let was = was.get(path)?;
        if was == now { continue; }
        let ((a, m), (b, n)) = (numbers_apart(was["text"].as_str()?), numbers_apart(now["text"].as_str()?));
        if a != b { return None; }
        out.extend(m.into_iter().zip(n).filter(|(x, y)| x != y));
    }
    Some(out)
}

/// a script's text with its comments and numbers taken out, and the numbers in order (one in a string or a name is text)
fn numbers_apart(text: &str) -> (String, Vec<f64>) {
    let (mut rest, mut numbers, mut quote) = (String::new(), Vec::new(), None);
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if quote.is_none() {
            let end = if text[at..].starts_with("//") { Some("\n") } else if text[at..].starts_with("/*") { Some("*/") } else { None };
            if let Some(end) = end {
                at = text[at + 2..].find(end).map_or(text.len(), |n| at + 2 + n + end.len());
                rest.push(' ');
                continue;
            }
        }
        let word = rest.chars().last().is_some_and(|p| p.is_alphanumeric() || p == '_' || p == '$');
        if quote.is_none() && !word {
            let sign = usize::from(c == '-');
            let len = text[at + sign..].bytes().take_while(|b| b.is_ascii_digit() || *b == b'.').count();
            if let Some(n) = (len > 0).then(|| text[at..at + sign + len].parse::<f64>().ok()).flatten() {
                rest.push('#');
                numbers.push(n);
                at += sign + len;
                continue;
            }
        }
        match quote {
            Some(_) if c == '\\' => { rest.push(c); at += 1; if let Some(next) = text[at..].chars().next() { rest.push(next); at += next.len_utf8(); } continue; }
            Some(q) if q == c => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        rest.push(c);
        at += c.len_utf8();
    }
    (rest, numbers)
}

impl Ssf2 {
    /// the box changes between the package the game started on and the one `prepare` made; `None`
    /// when something else changed, and no changes at all when the game plays no package of the project's
    fn changes(&self, dir: &Path) -> Result<Option<Vec<ssf2_converter::declared_write::BoxChange>>, String> {
        let (Some(new), Ok(old)) = (swap_package(dir), std::fs::read(dir.join("started.ssf"))) else {
            return Ok(if swap_package(dir).is_none() && !dir.join("started.ssf").exists() { Some(Vec::new()) } else { None });
        };
        // (the rest is read once, as the game starts)
        if swap_rest(dir) != std::fs::read_to_string(dir.join("started.rest")).unwrap_or_default() { return Ok(None) }
        let new = std::fs::read(&new).map_err(|e| e.to_string())?;
        let (old, new) = (ssf2_converter::ssf::decompress(&old).map_err(|e| e.to_string())?, ssf2_converter::ssf::decompress(&new).map_err(|e| e.to_string())?);
        // (a change past the code, such as a clip set to play another way, takes a new game)
        if !ssf2_converter::clip_write::same_but_code(&old, &new).map_err(|e| e.to_string())? { return Ok(None) }
        let mut all = Vec::new();
        let fighters = std::fs::read_to_string(dir.join("fighters")).unwrap_or_default();
        let fighters: Vec<&str> = fighters.lines().filter(|l| !l.is_empty()).collect();
        if old == new { return Ok(Some(all)) }
        for fighter in fighters {
            match ssf2_converter::declared_write::box_changes(&old, &new, fighter).map_err(|e| e.to_string())? { Some(c) => all.extend(c), None => return Ok(None) }
        }
        // (a script changed is none of them: the game runs the one it read as it started)
        let read = |name: &str| std::fs::read(dir.join(name)).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok()).unwrap_or_default();
        let Some(numbers) = written_changes(&read("started.said"), &read("said")) else { return Ok(None) };
        if !numbers.iter().all(|(was, now)| all.iter().any(|c| c.was == *was && c.now == *now)) { return Ok(None) }
        Ok(Some(all))
    }

    /// these box values set on the match's fighters, each where it still holds the number it should; one set before
    /// and not among them goes back to the number the game started with
    fn set_boxes(&self, link: &mut Link, mut changes: Vec<ssf2_converter::declared_write::BoxChange>) -> Result<bool, String> {
        let mut set = SSF2_SET.lock().unwrap_or_else(|e| e.into_inner());
        let same = |a: &ssf2_converter::declared_write::BoxChange, b: &ssf2_converter::declared_write::BoxChange| a.attacks == b.attacks && a.box_key == b.box_key && a.field == b.field;
        for old in set.iter() { if !changes.iter().any(|c| same(c, old)) { changes.push(ssf2_converter::declared_write::BoxChange { now: old.was, ..old.clone() }); } }
        for c in &changes {
            let acc = match c.field.as_str() { "kbConstant" => "KBConstant".to_string(), "weightKB" => "WeightKB".to_string(), f => f[..1].to_uppercase() + &f[1..] };
            let holds = set.iter().find(|old| same(c, old)).map_or(c.was, |old| old.now);
            if holds == c.now { continue; }
            let mut took = false;
            for who in ["p0", "p1"] {
                for attack in &c.attacks {
                    let at = format!("{who}.AttackDataObj.getAttack(\"{attack}\").AttackBoxes[\"{}\"].{acc}", c.box_key);
                    if self.ask(link, &at).ok().and_then(|t| t.parse::<f64>().ok()) != Some(holds) { continue }
                    self.ask(link, &format!("{at} = {}", c.now))?;
                    if self.ask(link, &at).ok().and_then(|t| t.parse::<f64>().ok()) != Some(c.now) { return Err(format!("{} {} {} did not take {}", c.attacks.join("/"), c.box_key, c.field, c.now)) }
                    took = true;
                }
            }
            if !took { return Err(format!("no fighter in the match has {} {} {} at {holds}", c.attacks.join("/"), c.box_key, c.field)) }
        }
        let any = !changes.is_empty();
        *set = changes;
        Ok(any)
    }
}

/// the box values set on the match in play since it began, each with the number the game started with
static SSF2_SET: std::sync::Mutex<Vec<ssf2_converter::declared_write::BoxChange>> = std::sync::Mutex::new(Vec::new());

impl LiveGame for Ssf2 {
    fn fighter(&self) -> String { crate::config::Config::load().ssf2_char() }
    fn dir(&self) -> PathBuf { ssf2_dir() }
    fn tap(&self) -> Vec<(&'static str, std::ffi::OsString)> { crate::game_view::tap_env_ssf2(&ssf2_tap_file()) }
    fn session(&self) -> Vec<&'static str> { vec!["ssf2", "session", "--no-overlay"] }
    fn launched(&self) -> &'static str { "<< spawn" }
    fn starting(&self) -> &'static str { "starting SSF2 (about 15 seconds, the first time only)" }
    // a move of another form the project holds is that form's own fighter there, under its own name
    fn cast(&self, project_dir: &Path, home: &str, full: &str) -> (String, String) {
        // (the game knows a fighter by the name its package declares, whatever id the project files it under)
        let declared = crate::native_project::fighters_of(project_dir);
        let home = if declared.iter().any(|f| f == home) { home } else { declared.first().map_or(home, |f| f.as_str()) };
        match full.split_once("__") { Some((form, rest)) if !form.is_empty() => (form.to_string(), rest.to_string()), _ => (home.to_string(), full.to_string()) }
    }
    // the project plays as its own package, in the slot of the game's copy of that fighter
    fn prepare(&self, project: &Path, project_dir: &Path, target: &LiveTarget, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<LiveMatchSpec, String> {
        crate::config::Config::load().ssf2_needed()?;
        let fighter = target.fighter();
        note("building the package");
        let built = crate::native_project::for_ssf2(project).map_err(|e| format!("building the package: {e:#}"))?;
        let fighters = crate::native_project::fighters_of(project_dir);
        let (said, own_stage) = crate::ssf2::live_swap(&built.path, built.costumes.as_deref(), &fighters, crate::ssf2::LIVE_STAGE, dir).map_err(|e| format!("{e:#}"))?;
        std::fs::write(dir.join("swap"), said).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("fighters"), fighters.join("\n")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("said"), written(project_dir).to_string()).map_err(|e| e.to_string())?;
        // (a stage project is played on itself: the game's stage its package goes in for, or the
        // stage it is when the game lists it afresh)
        let stage = match target {
            LiveTarget::Stage { .. } => own_stage.or_else(|| crate::ssf2::stage_known_as(&built.path)).ok_or("the game couldn't find this stage")?,
            _ => crate::ssf2::LIVE_STAGE.to_string(),
        };
        Ok(LiveMatchSpec { roster: format!("{fighter},{fighter}"), stage, assist: String::new(), cache_key: target.cache_key(), parts: None, left_out: built.not_written(), warnings: Vec::new() })
    }
    // (its stages are its packages: a stage project plays on its own, and music in place of the
    // tracks the match's stage plays. it has no assists, so those are played by hand)
    fn plays_content(&self, target: &LiveTarget) -> bool { matches!(target, LiveTarget::Stage { .. } | LiveTarget::Music { .. }) }
    fn env(&self, dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> {
        std::iter::once(("PEPTIDE_SSF2_AT_ONCE", "1".into())).chain(std::fs::read_to_string(dir.join("swap")).ok().map(|s| ("PEPTIDE_SSF2_DATA", s.into()))).collect()
    }
    // (the game reads its packages as it starts: a changed one needs a new game)
    fn stale(&self, dir: &Path) -> bool { swap_said(&dir.join("swap")) != std::fs::read_to_string(dir.join("swapped")).unwrap_or_default() }
    fn started(&self, dir: &Path) {
        let _ = std::fs::write(dir.join("swapped"), swap_said(&dir.join("swap")));
        // (and the package it started on, to tell later what has changed since)
        match swap_package(dir) { Some(p) => { let _ = std::fs::copy(p, dir.join("started.ssf")); } None => { let _ = std::fs::remove_file(dir.join("started.ssf")); } }
        let _ = std::fs::write(dir.join("started.rest"), swap_rest(dir));
        let _ = std::fs::copy(dir.join("said"), dir.join("started.said"));
    }
    // what changed since the game started is only attack box values: each is set on the match's
    // fighters, where it still holds the number the game started with, and read back. a match is
    // built from the package the game started on, so this is done for every match.
    fn refreshable(&self, dir: &Path) -> bool { self.changes(dir).is_ok_and(|c| c.is_some()) }
    fn refresh(&self, link: &mut Link, dir: &Path) -> Result<bool, String> {
        if let Ok(mut set) = SSF2_SET.lock() { set.clear(); }
        let Some(changes) = self.changes(dir)? else { return Err("the game has to restart for this change".into()) };
        self.set_boxes(link, changes)
    }
    fn take(&self, link: &mut Link, dir: &Path, _new: &Fresh) -> Result<(Need, bool), String> {
        let Some(changes) = self.changes(dir)? else { return Ok((Need::Game, false)) };
        self.set_boxes(link, changes).map(|_| (Need::Nothing, false))
    }
    // (a move is named there by what the conversion recorded for it, read from the folder the projects are in)
    fn root(&self, project_dir: &Path) -> Option<PathBuf> {
        project_dir.parent().filter(|p| p.file_name().is_some_and(|n| n == "characters")).and_then(|p| p.parent()).map(Path::to_path_buf)
    }
    fn settle(&self, link: &mut Link) -> Result<(), String> { link.ticks(45) }
    fn ask(&self, link: &mut Link, code: &str) -> Result<String, String> { link.tell(&format!("e {code}"), "<< ", 20).map(|t| t.trim().to_string()) }
    fn learn(&self, link: &mut Link) -> Result<(), String> { for code in LIVE_SCRIPT_SSF2 { self.ask(link, code)?; } Ok(()) }
    fn scene(&self, link: &mut Link, grid: bool) -> Result<(), String> { self.ask(link, &if grid { crate::trail_stage::grid_ssf2() } else { crate::trail_stage::bare_ssf2() }).map(|_| ()) }
    // (the size it is wanted at, while nothing of it shows yet)
    fn sized(&self) {
        #[cfg(target_os = "macos")]
        crate::game_view::fit_told(&ssf2_tap_file());
    }
    fn place_now(&self, link: &mut Link) -> Result<(f64, f64), String> {
        let mut read = |code: &str| -> Result<f64, String> { let t = self.ask(link, code)?; t.parse::<f64>().map_err(|_| format!("the game answered {t}")) };
        Ok((read("p0.X")?, read("p0.Y")?))
    }
    fn place(&self, link: &mut Link, at: (f64, f64), damage: u32) -> Result<(), String> {
        for code in [format!("p0.X = {}", at.0), format!("p0.Y = {}", at.1), format!("p1.X = {}", at.0 + 46.0), format!("p1.Y = {}", at.1), "p0.faceRight()".to_string(), "p1.faceLeft()".to_string()] { self.ask(link, &code)?; }
        link.tell(&format!("dmg p1 {damage}"), "<< ", 10)?;
        link.ticks(6)
    }
    fn begin(&self, link: &mut Link, name: &str, at: (f64, f64)) -> Result<bool, String> {
        // started, and the game says the fighter changed to it
        let started = |link: &mut Link| -> Result<bool, String> {
            link.anim = None;
            if !link.tell(&format!("move {name}"), "<< MOVE:", 15)?.trim_end().ends_with("ok") { return Ok(false); }
            link.ticks(2)?;
            Ok(link.anim.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(name)))
        };
        if started(link)? { return Ok(true); }
        // a move the ground will not start is tried from the air (an aerial started standing only lands)
        self.ask(link, &format!("p0.Y = {}", at.1 - 150.0))?;
        link.ticks(2)?;
        started(link)
    }
    // (a move is started there as an attack: standing, walking and the like are its fighter's own, played from the controls)
    fn refused(&self, name: &str) -> String { format!("SSF2 won't start {name} on its own: play it by hand") }
    // (a project converted from SSF2 records, beside it, the name each of its animations had there)
    fn spell(&self, project_dir: &Path, name: &str) -> String {
        crate::ssf2_target::ssf2_label_in(&[crate::places::at(project_dir, "conversion_stats.json")], name).unwrap_or_else(|| name.to_string())
    }
    fn hold(&self, link: &mut Link, mask: u32) -> Result<(), String> {
        // (nothing held hands the fighter back to its own controller, and so to the keyboard)
        self.ask(link, &format!("if (p0 != null) tvHold({}); 1", crate::vocab::fm_mask_to_ssf2(pad_ssf2(mask)))).map(|_| ())
    }
    fn key(&self, link: &mut Link, code: u32, location: u32, down: bool) -> Result<(), String> {
        self.ask(link, &format!("tvKey({code}, {location}, {down})")).map(|_| ())
    }
    fn show(&self, link: &mut Link, told: &mut Told) -> Result<(), String> {
        use std::sync::atomic::Ordering;
        let hud = LIVE_HUD.load(Ordering::SeqCst);
        if hud != told.hud {
            for who in ["p0", "p1"] { self.ask(link, &format!("{who}.HealthBox.visible = {hud}"))?; }
            told.hud = hud;
        }
        let volume = LIVE_VOLUME.load(Ordering::SeqCst);
        if told.volume != Some(volume) {
            self.volume(link, volume)?;
            told.volume = Some(volume);
        }
        if let Some(tag) = new_tag(&LIVE_TAG, &told.tag) {
            self.ask(link, &format!("tvTag({})", quoted(&tag)))?;
            told.tag = Some(tag);
        }
        if let Some(pad) = new_tag(&LIVE_PAD, &told.pad) {
            self.ask(link, &format!("tvPick({})", quoted(&pad)))?;
            told.pad = Some(pad);
        }
        Ok(())
    }
    // (it keeps a set of keys for each of its players, and the names its players give for controllers alone. what a
    // controller's buttons do is told by the numbers it gives them itself, so the game is left to read it: `tvPick`)
    fn tags(&self, link: &mut Link) -> Result<Vec<Value>, String> {
        let said = self.ask(link, "tvTags()")?;
        if said.starts_with("ERR") { return Err(said); }
        Ok(said.split('\t').filter_map(|t| t.split_once(':')).map(|(kind, name)| json!({ "name": name, "kind": kind })).collect())
    }
    fn volume(&self, link: &mut Link, volume: u8) -> Result<(), String> {
        self.ask(link, &format!("lookup(\"flash.media.SoundMixer\").soundTransform = new flash.media.SoundTransform({}); 1", f64::from(volume) / 100.0)).map(|_| ())
    }
    // (it runs half as many frames a second: the same stretch of time, then a pause)
    fn frames(&self, total: usize) -> usize { total / 2 + 22 }
    fn stride(&self) -> usize { 3 }
    // (it cannot save a match: a clip starts from where and how the two stood, on their feet or in the air)
    fn mark(&self, link: &mut Link) -> Result<String, String> { self.ask(link, "tvMark()") }
    fn cut(&self, link: &mut Link) -> Result<Vec<[u32; 3]>, String> {
        let log = self.ask(link, "tvOn = false; tvLog.join(\",\")")?;
        let mut all: Vec<[u32; 3]> = Vec::new();
        for held in log.split(',').filter_map(|t| t.trim().parse::<u32>().ok()) {
            match all.last_mut() { Some(last) if last[1] == held => last[0] += 1, _ => all.push([1, held, 0]) }
        }
        Ok(all)
    }
    fn back(&self, link: &mut Link, clip: &Clip, _here: bool) -> Result<(), String> {
        let pose = format!("tvPose({})", clip.start);
        self.ask(link, &pose)?;
        // (one put down out of a launch lands first, then stands where it stood)
        link.ticks(8)?;
        self.ask(link, "tvSeq = []; 1")?;
        for some in clip.controls.chunks(24) { self.ask(link, &format!("tvLoad({})", json!(some)))?; }
        self.ask(link, &pose)?;
        self.ask(link, "tvGo()").map(|_| ())
    }
    fn free(&self, link: &mut Link) -> Result<(), String> { self.ask(link, "if (p0 != null) { p0.ControlSettings.peptideSeq = null; p0.ControlSettings.peptideActive = false; } 1").map(|_| ()) }
    fn rate(&self) -> f64 { 30.0 }
}

/// the stage the project sets to be tested on. a stage is played on itself, and music on Live's own
fn tested_on(project_dir: &Path, target: &LiveTarget) -> Option<String> {
    if matches!(target, LiveTarget::Stage { .. } | LiveTarget::Music { .. }) { return None; }
    crate::native_project::test_setup(project_dir).1
}
/// the match is on the game's own plain stage, to be drawn as Live's grid: any other is played as it is
fn on_grid(project_dir: &Path, target: &LiveTarget) -> bool { !matches!(target, LiveTarget::Stage { .. }) && tested_on(project_dir, target).is_none() }

/// one of the two games up on the project, with a match configured for `target`: a game kept
/// from before is used where it can be (given what changed in place, or told to read the project
/// again), else one is started. `again`: a new match even when the one up is of this project as it is.
/// `home`: the project itself, where `project` may be the copy with its unsaved edits in it (`drafted`).
/// `said` is told what the project's package lacks.
fn game_up(g: &dyn LiveGame, home: &Path, project: &Path, target: &LiveTarget, again: bool, note: &mut dyn FnMut(&str), said: &dyn Fn(&str, &str)) -> Result<Link, String> {
    let project_dir = project.parent().ok_or("the project has no folder")?;
    let dir = g.dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut spec = g.prepare(project, project_dir, target, &dir, note)?;
    tell_left(home, &spec, said);
    if let Some(stage) = tested_on(project_dir, target) { spec.stage = stage; }
    // a game kept from before that does not share its frames is ended, so the one started here does
    let tap = g.tap();
    if !tap.is_empty() && !dir.join("tapped").exists() { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    // a kept game on an older package takes what changed in place where it can, and is started again where it cannot
    if g.stale(&dir) {
        if let Some(p) = crate::session::live_pairing(&dir) { if p.engine_pid.is_none() || !g.refreshable(&dir) { crate::session::end_pairing(&p); } }
    }
    let new = spec.parts.take().map(|parts| Holding { project: home.to_path_buf(), key: spec.cache_key.clone(), parts });
    // (a match already up that was given part of a change is behind too)
    let need = new.as_ref().map_or(Need::Nothing, |new| holding(&dir).map_or(Need::Game, |was| was.need(new)));
    if need == Need::Game { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    // the injections go in as a game starts: one started with others than are on now is started again
    let injections = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    if std::fs::read_to_string(dir.join("injections")).ok().as_deref() != Some(injections.as_str()) {
        if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); }
    }
    let kept = crate::session::live_pairing(&dir).filter(|p| p.engine_pid.is_some());
    // one that read the project before it was last saved is made to read it again
    let behind = kept.is_some() && need != Need::Nothing;
    // (what the match up holds: a new one is spawned when it is of something else)
    let match_key = format!("{}\n{}\n{}\n{}\n{}\n{}", spec.roster, spec.stage, spec.assist, spec.cache_key, home.display(), swap_said(&dir.join("swap")));
    let same = !again && !behind && std::fs::read_to_string(dir.join("match")).is_ok_and(|was| was == match_key);
    let mut link = match kept {
        Some(_) if same => Link::new(&dir, false),
        Some(_) => {
            let mut link = Link::new(&dir, false);
            if let (true, Some(new)) = (behind, &new) {
                // (a new match reads the scripts and the numbers; it draws from the pictures and boxes the game keeps, so those
                // are made new before it begins, and all of it is drawn from them, the portraits too)
                if new.key.starts_with("character:") {
                    for code in take_lines() { link.say(&code)?; }
                    take_read(&mut link, &new.parts.id)?;
                    take_entities(&mut link, &new.parts.id, true)?;
                }
                g.forget(&mut link, &new.parts.id)?;
            }
            link.tell(format!("spawn {} {} {}", spec.roster, spec.stage, spec.assist).trim_end(), g.launched(), 60)?;
            link
        }
        None => {
            note(g.starting());
            let _ = std::fs::remove_file(dir.join("out.log"));
            CLEARED.lock().unwrap_or_else(|e| e.into_inner()).retain(|(p, _, _)| !p.starts_with(&dir));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quiet = || std::fs::File::create(dir.join("session.out")).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
            let _ = if tap.is_empty() { std::fs::remove_file(dir.join("tapped")) } else { std::fs::write(dir.join("tapped"), "") };
            let mut start = std::process::Command::new(exe);
            start.args(g.session()).args(["--char", &spec.roster, "--stage", &spec.stage]);
            if !spec.assist.is_empty() { start.args(["--assist", &spec.assist]); }
            start.arg("--dir").arg(&dir).envs(tap).envs(g.env(&dir))
                .stdin(std::process::Stdio::null()).stdout(quiet()).stderr(quiet());
            if let Some(root) = g.root(project_dir) { start.current_dir(root); }
            crate::platform::no_console(&mut start);
            // the app's own session, and so its game, ends with the app on Windows, however the app ends: left behind, a
            // game would play on (or stay stopped) with its window gone. one started from a terminal is meant to stay up
            let mut begun = BEGUN.lock().unwrap_or_else(|e| e.into_inner());
            let Some(sessions) = begun.as_mut() else { return Err("Peptide is closing".into()) };
            let up = if cfg!(windows) && INSTANCE.get().is_some() { crate::platform::spawn_tied(&mut start) } else { start.spawn() };
            sessions.push(up.map_err(|e| format!("starting the session: {e}"))?);
            drop(begun);
            g.started(&dir);
            let _ = std::fs::write(dir.join("injections"), &injections);
            let mut link = Link::new(&dir, true);
            link.wait(g.launched(), 150)?;
            link
        }
    };
    if !same {
        // (before anything of the match is waited for: a game turned down is not heard at full volume meanwhile)
        g.volume(&mut link, LIVE_VOLUME.load(std::sync::atomic::Ordering::SeqCst))?;
        g.settle(&mut link)?;
    }
    match g.refresh(&mut link, &dir) {
        Ok(true) => note("the project's changes put into the running game"),
        Ok(false) => {}
        // (the next start begins the game on the new package)
        Err(e) => { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } return Err(format!("{e}. Try again and the game will restart with it")) }
    }
    if let Some(new) = new { now_holds(&dir, &new); }
    let _ = std::fs::write(dir.join("match"), match_key);
    Ok(link)
}

/// Live could not go on: why, and the last of what its session and its game wrote, go to the app's log (Show Log)
fn live_failed(dir: &Path, why: &str) {
    eprintln!("live: {why}");
    for name in ["out.log", "game.err", "game.out", "session.out"] {
        let text = String::from_utf8_lossy(&std::fs::read(dir.join(name)).unwrap_or_default()).into_owned();
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        if !lines.is_empty() { eprintln!("live: the end of {name}\n{}", lines[lines.len().saturating_sub(30)..].join("\n")); }
    }
}

/// Start Editor Live for `project` (character move, stage, assist, or music track).
/// Runs until `live_stop` or another `live_start` supersedes it.
/// `edits`: what of it is not saved yet, as a save would send it: Live plays the project with them in it.
pub fn live_start(project: &Path, edits: &Value, move_name: &str, selected_file: &str, note: &mut dyn FnMut(&str), said: Box<dyn Fn(&str, &str) + Send>) -> Result<Option<String>, String> {
    use std::sync::atomic::Ordering;
    let want = LIVE_WANT.fetch_add(1, Ordering::SeqCst) + 1;
    match live_begin(want, project, edits, move_name, selected_file, note, said) {
        // (a start given up since has nobody to tell: its failure would be taken for that of the one asked for after it)
        Err(why) if LIVE_WANT.load(Ordering::SeqCst) != want => { eprintln!("live: a start given up on ended: {why}"); Ok(None) }
        done => done,
    }
}
fn live_begin(want: u64, project: &Path, edits: &Value, move_name: &str, selected_file: &str, note: &mut dyn FnMut(&str), said: Box<dyn Fn(&str, &str) + Send>) -> Result<Option<String>, String> {
    use std::sync::atomic::Ordering;
    let cancelled = || LIVE_WANT.load(Ordering::SeqCst) != want;
    let mut emit = |m: &str| {
        if !cancelled() { note(m); }
    };
    if cancelled() { return Ok(None); }
    let home = crate::places::project(project).map_err(|e| e.to_string())?;
    crate::native_project::opened(&home);
    let project = { let _one = GAME.lock().unwrap_or_else(|e| e.into_inner()); drafted(&home, edits)? };
    let project_dir = project.parent().ok_or("the project has no folder")?.to_path_buf();
    crate::native_project::opened(&project);
    let g = live_game(crate::native_project::native_of(&project_dir));
    // (a project that is not a fighter is played by the one it is tested with, else the game's default)
    let tester = crate::native_project::test_setup(&project_dir).0.unwrap_or_else(|| g.fighter());
    let mut target = resolve_live_target(&project, &project_dir, move_name, selected_file, &tester, None)?;
    // (a game that cannot be asked for a project's own stage, assist or music tests it as it tests a project of no fighter)
    if !g.plays_content(&target) && !matches!(target, LiveTarget::Character { .. }) { target = LiveTarget::ByHand { fighter: tester }; }
    /// what each turn of the loop does: a move played, an assist called, or nothing but what the hands do
    enum LoopMode { Move { shown: String, name: String, total: usize }, Assist, Hand }
    let plain = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let (target, loop_mode) = match target {
        LiveTarget::Character { fighter: home, total: 0, .. } => {
            if let Some(why) = project_view(&project, &project_dir, move_name).ok().and_then(|v| of_another(&v, &project_dir, &home, move_name)) { said("left", &json!({ "warnings": [why] }).to_string()); }
            let (fighter, _) = g.cast(&project_dir, &home, "");
            (LiveTarget::Character { fighter, move_name: String::new(), total: 0 }, LoopMode::Hand)
        }
        LiveTarget::Character { fighter: home, move_name: full, total } => {
            let (fighter, name) = g.cast(&project_dir, &home, &full);
            let shown = if move_name.is_empty() { full.clone() } else { move_name.to_string() };
            let name = g.spell(&project_dir, &name);
            if !plain(&fighter) || !plain(&name) { return Err(format!("{full} is not a name the game can be asked for")); }
            (LiveTarget::Character { fighter, move_name: full, total }, LoopMode::Move { shown, name, total })
        }
        t @ LiveTarget::Assist { .. } => (t, LoopMode::Assist),
        t => (t, LoopMode::Hand),
    };
    if !plain(target.fighter()) { return Err(format!("{} is not a name the game can be asked for", target.fighter())); }
    let target_kind = target.kind_str();
    if matches!(loop_mode, LoopMode::Hand) { live_by_hand(true); said("hand", "1"); }
    let dir = g.dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if cancelled() { return Ok(None); }
    LIVE.store(false, Ordering::SeqCst);
    LIVE_REC.store(0, Ordering::SeqCst);
    LIVE_TEST.store(false, Ordering::SeqCst);
    LIVE_AGAIN.store(false, Ordering::SeqCst);
    LIVE_TOTAL.store(0, Ordering::SeqCst);
    // (what is asked of the project from here on is read by this start, or is a change to put into its match)
    if let Ok(mut n) = LIVE_NEW.lock() { *n = None; }
    // a clip of another project, or another fighter, is not this one's to play
    if let Ok(mut c) = LIVE_CLIP.lock() { if c.as_ref().is_some_and(|c| c.project != home || c.fighter != target.fighter()) { *c = None; said("clip", "{}"); } }
    if let Ok(mut on) = LIVE_ON.lock() { *on = Some((home.clone(), target.clone())); }
    let run = LIVE_RUN.fetch_add(1, Ordering::SeqCst) + 1;
    // (before the wait for the start ahead of this one: that one may be waiting on the game itself)
    let using = InUse::new(&dir, cancelled);
    let one = GAME.lock().unwrap_or_else(|e| e.into_inner());
    if cancelled() { return Ok(None); }
    let link = game_up(g.as_ref(), &home, &project, &target, true, &mut emit, &|what, m| if !cancelled() { said(what, m) }).inspect_err(|why| live_failed(&dir, why));
    // (a start called off told the page nothing: the next one tells it all)
    if cancelled() { if let Ok(mut told) = LIVE_LEFT.lock() { *told = None; } }
    let mut link = link?;
    if cancelled() { return Ok(None); }
    g.sized();
    if !matches!(target, LiveTarget::Stage { .. }) { g.scene(&mut link, on_grid(&project_dir, &target))?; }
    // where the two stand at the start of every turn: the second a little in front of the first
    let at = g.place_now(&mut link)?;
    g.learn(&mut link)?;
    drop(one);
    if cancelled() { return Ok(None); }
    hold().settle();
    emit("playing");
    LIVE.store(true, Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    if let Ok(mut wake) = LIVE_WAKE.lock() { *wake = Some(tx); }
    // hits are told the moment they land, apart from the loop: it may be waiting on its own frames, or on the player
    let said: Said = std::sync::Arc::new(std::sync::Mutex::new(said));
    if let Ok(mut s) = LIVE_SAID.lock() { *s = Some(said.clone()); }
    let (hits, log, tell_hit) = (dir.join("hits"), dir.join("out.log"), said.clone());
    std::thread::spawn(move || {
        // the whole lines added to a file since it was last read
        let added = |file: &Path, seen: &mut u64| {
            let mut more = Vec::new();
            if let Ok(mut f) = std::fs::File::open(file) { if f.seek(SeekFrom::Start(*seen)).is_ok() { let _ = f.read_to_end(&mut more); } }
            more.truncate(more.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
            *seen += more.len() as u64;
            String::from_utf8_lossy(&more).into_owned()
        };
        let (mut seen, mut logged) = (std::fs::metadata(&hits).map_or(0, |m| m.len()), 0);
        // an error or a warning not said before is shown as it comes, a few times a second at most
        let (mut known, mut fresh, mut shown) = (std::collections::HashSet::new(), false, None::<Instant>);
        let mut clears = CLEARS.load(Ordering::SeqCst);
        while LIVE.load(Ordering::SeqCst) && LIVE_RUN.load(Ordering::SeqCst) == run {
            for hit in added(&hits, &mut seen).lines() { if let Ok(said) = tell_hit.lock() { said("hit", hit); } }
            // (put away, each is new again; one that came since is told now)
            let now = CLEARS.load(Ordering::SeqCst);
            if now != clears { clears = now; known.clear(); fresh = true; }
            for (report, _) in reports(&added(&log, &mut logged)) { fresh |= known.insert(report); }
            if fresh && shown.is_none_or(|at| at.elapsed() > Duration::from_millis(300)) {
                (fresh, shown) = (false, Some(Instant::now()));
                if let Ok(said) = tell_hit.lock() { said("errors", ""); }
            }
            // (a file the game adds to, with nothing to wake its reader: looked at again within the frame)
            std::thread::sleep(Duration::from_millis(12));
        }
    });
    std::thread::spawn(move || {
        let _using = using;
        let said = |what: &str, m: &str| { if let Ok(said) = said.lock() { said(what, m); } };
        // (`want` too: Live can be left in the moment between the start's last look and this)
        let alive = || LIVE.load(Ordering::SeqCst) && LIVE_RUN.load(Ordering::SeqCst) == run && LIVE_WANT.load(Ordering::SeqCst) == want;
        let mut told = Told { hud: true, boxes: false, foe: 0, mask: 0, volume: None, tag: None, pad: None };
        // (a game that cannot say has none to pick)
        said("tags", &json!(g.tags(&mut link).unwrap_or_default()).to_string());
        // (a move is said to be refused only when two turns in a row are: the first turn of a match can fall in its countdown)
        let (mut refused, mut refusals) = (false, 0);
        // a clip being recorded: how the two stood as it began. and whether this match can be put back to the clip's start
        let (mut recording, mut here): (Option<String>, bool) = (None, false);
        let tell_clip = |c: &Clip| said("clip", &json!({ "seconds": c.frames() as f64 / g.rate() }).to_string());
        // what the page asked to be run: now (`with_move` false), or with the move just begun; by hand, all of it
        let asked = |link: &mut Link, with_move: Option<bool>| -> Result<(), String> {
            loop {
                let next = LIVE_ASKED.lock().ok().and_then(|mut q| q.iter().position(|(_, m)| with_move.is_none_or(|w| w == *m)).map(|i| q.remove(i)));
                let Some((line, _)) = next else { return Ok(()) };
                let out = link.ask(&line)?;
                said("line", &json!({ "ask": line, "out": out }).to_string());
            }
        };
        // the project changed: what the match can take of it is put in, and the page told what it could not
        let changed = || LIVE_NEW.lock().is_ok_and(|n| n.is_some()) || LIVE_AGAIN.load(Ordering::SeqCst);
        // what of a change is in the game and waits for a new match, which begins only when it is asked for
        let waiting = std::cell::RefCell::new(None::<Fresh>);
        // (true when a new match began: nothing the loop knew of the last one holds)
        let take = |link: &mut Link, told: &mut Told, here: &mut bool| -> Result<bool, String> {
            let new = LIVE_NEW.lock().ok().and_then(|mut n| n.take());
            let Some(new) = new else {
                let Some(new) = LIVE_AGAIN.swap(false, Ordering::SeqCst).then(|| waiting.take()).flatten() else { return Ok(false) };
                g.renew(link, &dir, &new)?;
                *here = false;
                *told = Told { hud: true, boxes: false, foe: 0, mask: 0, volume: told.volume, tag: None, pad: None };
                g.show(link, told)?;
                said("draft", &json!({ "need": false }).to_string());
                return Ok(true);
            };
            let answer = match g.take(link, &dir, &new) {
                Ok((need, waits)) => { waiting.replace(waits.then_some(new)); json!({ "need": need != Need::Nothing, "match": waits }) }
                // (the match goes on with what it had, unless it is the game that is gone)
                Err(why) => { link.still_there()?; json!({ "error": why }) }
            };
            said("draft", &answer.to_string());
            Ok(false)
        };
        // a clip begins, or ends and is kept
        let begin = |link: &mut Link, recording: &mut Option<String>, here: &mut bool| -> Result<(), String> {
            if LIVE_REC.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst).is_err() { return Ok(()); }
            if let Ok(mut c) = LIVE_CLIP.lock() { *c = None; }
            *recording = Some(g.mark(link)?);
            *here = true;
            said("rec", "on");
            Ok(())
        };
        let finish = |link: &mut Link, recording: &mut Option<String>| -> Result<(), String> {
            let Some(start) = recording.take() else { return Ok(()) };
            LIVE_REC.store(0, Ordering::SeqCst);
            let clip = Clip { project: home.clone(), fighter: target.fighter().to_string(), start, controls: g.cut(link)? };
            tell_clip(&clip);
            if let Ok(mut c) = LIVE_CLIP.lock() { *c = Some(clip); }
            Ok(())
        };
        while alive() {
            let turn = (|| -> Result<bool, String> {
                g.show(&mut link, &mut told)?;
                take(&mut link, &mut told, &mut here)?;
                let (play, clip) = (LIVE_PLAY.load(Ordering::SeqCst), clip_kept());
                // a rollback test asked for: what plays next, saved as it begins, then rolled back over
                let test = LIVE_TEST.swap(false, Ordering::SeqCst) && g.rolls();
                if play && !test {
                    // played by hand: the game is told what is held as it changes, and nothing else moves the fighter
                    while alive() && LIVE_PLAY.load(Ordering::SeqCst) {
                        g.show(&mut link, &mut told)?;
                        // (a clip being recorded is of one match: what changed waits for its end)
                        if recording.is_none() && changed() {
                            let how = g.stands(&mut link)?;
                            if take(&mut link, &mut told, &mut here)? { g.stand(&mut link, &how)?; }
                        }
                        if LIVE_TEST.load(Ordering::SeqCst) && recording.is_none() { break; }
                        asked(&mut link, None)?;
                        let keys: Vec<(u32, u32, bool)> = LIVE_KEYS.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                        for (code, location, down) in keys { g.key(&mut link, code, location, down)?; }
                        let mask = LIVE_MASK.load(Ordering::SeqCst);
                        if mask != told.mask {
                            // (an assist project's assist is always there to call)
                            if matches!(loop_mode, LoopMode::Assist) && mask & ASSIST_BUTTON != 0 { g.ask(&mut link, "p0.setAssistCharge(1); 1")?; }
                            g.hold(&mut link, mask)?;
                            told.mask = mask;
                        }
                        begin(&mut link, &mut recording, &mut here)?;
                        if LIVE_REC.load(Ordering::SeqCst) == 3 { finish(&mut link, &mut recording)?; }
                        // nothing to do until the page asks for something (or the loop is to end)
                        let _ = rx.recv_timeout(std::time::Duration::from_millis(250));
                        while rx.try_recv().is_ok() {}
                        link.still_there()?;
                    }
                    let keys: Vec<(u32, u32, bool)> = LIVE_KEYS.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                    for (code, location, _) in keys.into_iter().filter(|k| !k.2) { g.key(&mut link, code, location, false)?; }
                    if told.mask != 0 { g.hold(&mut link, 0)?; told.mask = 0; }
                    // (the loop asked for while recording ends the clip, and plays it)
                    finish(&mut link, &mut recording)?;
                    return Ok(true);
                }
                asked(&mut link, Some(false))?;
                // (a test leaves a match played by hand where it was)
                let stood = if test && play { Some(g.stands(&mut link)?) } else { None };
                let (on, watched, frames) = if let Some(clip) = &clip {
                    g.back(&mut link, clip, here)?;
                    here = true;
                    (true, false, clip.frames())
                } else { if !(test && play && matches!(loop_mode, LoopMode::Hand)) { g.place(&mut link, at, LIVE_FOE_DAMAGE.load(Ordering::SeqCst))?; } match &loop_mode {
                    LoopMode::Move { name, total, .. } => {
                        // a watch asked for goes in right behind the move, so that the move plays inside what is watched: the turn is the watch
                        let watch = LIVE_ASKED.lock().ok().and_then(|mut q| q.iter().position(|(_, m)| *m).map(|i| q.remove(i)));
                        match watch {
                            Some((line, _)) => {
                                let out = link.ask_after(Some(&format!("move {name}")), &line)?;
                                said("line", &json!({ "ask": line, "out": out }).to_string());
                                (true, true, 0)
                            }
                            None => (g.begin(&mut link, name, at)?, false, g.frames(match LIVE_TOTAL.load(Ordering::SeqCst) { 0 => *total, now => now })),
                        }
                    }
                    // the assist called, full, and three seconds of what it does
                    LoopMode::Assist => {
                        g.ask(&mut link, "p0.setAssistCharge(1); 1")?;
                        g.hold(&mut link, ASSIST_BUTTON)?;
                        link.ticks(6)?;
                        g.hold(&mut link, 0)?;
                        link.ticks(2)?;
                        (true, false, 180)
                    }
                    LoopMode::Hand => (true, false, 120),
                } };
                if test { g.step(&mut link)?; }
                // the rest of the turn, a few frames at a time, so the page is answered at once
                let mut left = if watched { 0 } else { frames };
                let (mut rolls, mut over, mut differs) = (0, 0, json!([]));
                let mut count = |answer: &str| {
                    if answer.is_empty() { return; }
                    let r = rolled(answer);
                    rolls += 1;
                    over += r["frames"].as_u64().unwrap_or(0);
                    if let Some(why) = r.get("error") { differs = json!([{ "who": Value::Null, "was": "", "now": why }]); }
                    else if differs.as_array().is_some_and(|d| d.is_empty()) { differs = r["differs"].clone(); }
                };
                while left > 0 && alive() {
                    let run = left.min(g.stride());
                    link.ticks(run)?;
                    left -= run;
                    // (nothing but the game touches a match a test is rolling back over)
                    if test { if LIVE_ONLINE.load(Ordering::SeqCst) { count(&g.step(&mut link)?); } continue; }
                    if LIVE_PLAY.load(Ordering::SeqCst) || LIVE_TEST.load(Ordering::SeqCst) { break; }
                    g.show(&mut link, &mut told)?;
                    // (a change is seen at once: the turn starts over with it in)
                    if changed() || (clip.is_some() && clip_kept().is_none()) { break; }
                    asked(&mut link, Some(false))?;
                    if clip.is_some() { asked(&mut link, Some(true))?; }
                }
                if test {
                    count(&g.end(&mut link)?);
                    said("roll", &json!({ "frames": over, "rolls": rolls, "differs": differs }).to_string());
                }
                if clip.is_some() && (test || LIVE_PLAY.load(Ordering::SeqCst) || clip_kept().is_none()) { g.free(&mut link)?; }
                if let Some(how) = &stood { g.stand(&mut link, how)?; }
                // (a state saved from before many small rollbacks cannot always be gone back to: the clip begins from how the two stood)
                if test { here = false; }
                Ok(on)
            })();
            match turn {
                Ok(true) => { refusals = 0; if refused { refused = false; said("note", ""); } }
                Ok(false) => {
                    refusals += 1;
                    if !refused && refusals >= 2 && alive() {
                        if let LoopMode::Move { ref shown, .. } = loop_mode {
                            refused = true;
                            said("note", &g.refused(shown));
                        }
                    }
                }
                // (what stopped it is said: the game gone, a reply that never came and a script that failed each want their own fix)
                Err(why) => { if alive() { live_failed(&dir, &why); said("dead", &if why.starts_with("the game stopped") { why } else { format!("Live stopped: {why}") }); } break; }
            }
        }
        // a clip the loop was stopped under is kept as far as it went, and nothing is left held
        if recording.is_some() { let _ = finish(&mut link, &mut recording); }
        if clip_kept().is_some() { let _ = g.free(&mut link); }
        let _ = g.hold(&mut link, 0);
        if LIVE_REC.load(Ordering::SeqCst) != 0 && LIVE_RUN.load(Ordering::SeqCst) == run { LIVE_REC.store(0, Ordering::SeqCst); }
    });
    Ok(Some(format!("{}|{}|{target_kind}", at.0, at.1)))
}

/// what the Live loop has the game learn as a match starts. the match's state in a line; the
/// controls held each frame for the fighter and the one in front of it, written at the start of
/// every frame and kept by frame, so that frames played again are given what they were given
/// first; and a rollback: back to the state saved, forward again to where the match was.
const LIVE_SCRIPT: &[&str] = &[
    "tvSum = function() { var s = \"\"; for (c in match.getCharacters()) s += c.getAnimation() + \",\" + c.getCurrentFrame() + \",\" + Math.round(c.getX() * 100) / 100 + \",\" + Math.round(c.getY() * 100) / 100 + \",\" + c.getDamage() + \";\"; return s + match.getProjectiles().length; }; 1",
    "tvIn = new haxe.ds.IntMap(); tvFoeIn = new haxe.ds.IntMap(); tvMe = 0; tvFoeM = 0; tvRe = false; tvHeld = false; tvPlay = false; tvClip = []; tvFrom = 0; tvPut = function(c, w) { var f = c.inputFeed; f._pressedControls.buttons = w & (-1 - c.m_heldControls.buttons); f._heldControls.buttons = w; }; 1",
    "tvNow = function(F) { var w = p0.inputFeed._heldControls.buttons; if (tvPlay) { var c = tvClip[F - tvFrom]; w = c == null ? 0 : c[0]; tvQ = c == null ? 0 : c[1]; tvPut(p0, w); } else { tvWearAll(); if (tvMe != 0 && !tvHears) { w = w | tvMe; tvPut(p0, w); } tvQ = tvFoeM == 128 && F % 50 > 1 ? 0 : tvFoeM; } tvIn.set(F, w); tvFoeIn.set(F, tvQ); }; 1",
    "tvKey = function(k, l, down) { var w = __Window.getInstance(); var kind = __Type.createEnum(__EventKind, down ? \"EKeyDown\" : \"EKeyUp\", null); if (l == 1 || l == 2) { var a = new __Event(kind); a.keyCode = k | (l == 1 ? 256 : 512); w.event(a); } var e = new __Event(kind); e.keyCode = k; w.event(e); return 1; }; 1",
    // a clip: the match saved as it stands, how the two stand in it, and then the controls each frame was given
    "tvHow = function(c) { return \"[\" + [c.getState(), \"\\\"\" + c.getAnimation() + \"\\\"\", c.getCurrentFrame(), c.getX(), c.getY(), c.getXSpeed(), c.getYSpeed(), c.getDamage(), c.isFacingRight()].join(\",\") + \"]\"; }; 1",
    "tvStand = function() { var s = []; for (c in match.getCharacters()) s.push(tvHow(c)); return \"[\" + s.join(\",\") + \"]\"; }; 1",
    "tvMark = function() { var m = p0.match; m.flushStates(); m.pushState(); tvFrom = m.elapsedFrames; tvPlay = false; return tvStand(); }; 1",
    "tvCut = function() { tvClip = []; tvRuns = []; var last = null; for (F in tvFrom...p0.match.elapsedFrames + 1) { var w = tvIn.get(F); var q = tvFoeIn.get(F); if (w == null) w = 0; if (q == null) q = 0; tvClip.push([w, q]); if (last != null && last[1] == w && last[2] == q) last[0]++; else { last = [1, w, q]; tvRuns.push(last); } } return tvRuns.length; }; 1",
    "tvPart = function(i) { var s = []; while (i < tvRuns.length && s.length < 12) { s.push(\"[\" + tvRuns[i].join(\",\") + \"]\"); i++; } return \"[\" + s.join(\",\") + \"]\"; }; tvLoad = function(a) { for (r in a) for (i in 0...r[0]) tvClip.push([r[1], r[2]]); return 1; }; 1",
    "tvBack = function() { var m = p0.match; m.popState(); tvStats(); m.pushState(); tvPlay = true; return \"ok\"; }; 1",
    "tvPose = function(a) { var all = match.getCharacters(); for (i in 0...all.length) { var c = all[i]; var t = a[i]; c.toState(t[0], t[1]); c.playFrame(t[2]); c.setX(t[3]); c.setY(t[4]); c.setXSpeed(t[5]); c.setYSpeed(t[6]); c.setDamage(t[7]); if (t[8]) c.faceRight(); else c.faceLeft(); } var m = p0.match; m.flushStates(); m.pushState(); tvFrom = m.elapsedFrames; tvPlay = true; return \"ok\"; }; 1",
    "tvRoll = function() { var m = p0.match; var a = tvSum(); var to = m.elapsedFrames; m.popState(); tvRe = true; var k = 0; while (m.elapsedFrames < to && k < 3000) { m.processTick(); k++; } tvRe = false; return a + \"/\" + k + \"/\" + tvSum(); }; 1",
    "tvStep = function() { var r = tvHeld ? tvRoll() : \"\"; p0.match.pushState(); tvHeld = true; return r; }; tvEnd = function() { var r = tvHeld ? tvRoll() : \"\"; tvHeld = false; return r; }; 1",
    // the controls the game has saved by name, and one of them given to the fighter's keyboard and one to its controller. each is
    // the fighter's from its first press, so what is wanted is looked at every frame. (the game gives each player one device: the
    // second one pressed goes to the other fighter, whose controls are Live's own, and is handed over.) the game's own choice
    // stays the one it remembers, kept where a new match finds it: the devices are the game's, not the match's
    "tvPr = __Type.resolveClass(\"pxf.input.devices.Profile\"); tvG = __Type.resolveClass(\"pxf.events.GameInputEvent\"); tvAt = [tvG.INPUT_UP, tvG.INPUT_DOWN, tvG.INPUT_LEFT, tvG.INPUT_RIGHT, tvG.INPUT_ATTACK, tvG.INPUT_SPECIAL, tvG.INPUT_ACTION, tvG.INPUT_JUMP, tvG.INPUT_SHIELD1, tvG.INPUT_SHIELD2, tvG.INPUT_GRAB]; 1",
    "tvAt = tvAt.concat([tvG.INPUT_EMOTE, 0, tvG.INPUT_RIGHT_STICK_UP, tvG.INPUT_RIGHT_STICK_DOWN, tvG.INPUT_RIGHT_STICK_LEFT, tvG.INPUT_RIGHT_STICK_RIGHT, tvG.INPUT_DASH, 0, tvG.INPUT_SHORT_HOP, tvG.INPUT_SHIELD_AIR, tvG.INPUT_TILT, tvG.INPUT_STRONG, tvG.INPUT_TAP_JUMP, tvG.INPUT_CROUCH, tvG.INPUT_FULL_HOP]); 1",
    // the game keeps one list for each of its two graphics builds: the other one's are offered too, by the name of its build.
    // the two number a controller's buttons apart: `tvNums[a DirectX number]` is the same button in SDL
    "tvNums = [17, 18, 19, 20, 12, 10, 13, 14, 15, 16, 6, 7, 8, 9]; tvDx = tvPr.getProfileSaveKey() == \"inputProfilesDx\"; tvNum = function(k, dx) { var i = Std.parseInt(k); return i < 0 ? k : dx ? \"\" + tvNums.indexOf(i) : i < 14 ? \"\" + tvNums[i] : \"\"; }; 1",
    "tvRest = new haxe.ds.StringMap(); tvTake = function(q, n) { if (q.deviceType == \"pad\") { var m = q.inputMap; var all = [for (k in m.keys()) [tvNum(k, tvDx), m.get(k)]]; for (k in [for (k in m.keys()) k]) m.remove(k); for (a in all) if (a[0] != \"\" && a[0] != \"-1\") m.set(a[0], a[1]); } q.name = n; tvRest.set(n, q); }; 1",
    "try { var had = __Type.resolveClass(\"pxf.util.SaveData\").getValue(tvDx ? \"inputProfilesSdl\" : \"inputProfilesDx\"); if (had != null) { var o = tvPr.profileSaveJsonToConfig(tvPr.profileReader.fromJson(had, \"\")); for (n in o.keys()) tvTake(tvPr.clone(o.get(n)), n + (tvDx ? \" (SDL)\" : \" (DirectX)\")); } } catch (e:Dynamic) {} 1",
    "tvFind = function(n) { n = n.split(\"\\t\").join(\" \"); var q = tvPr.profiles.get(n); return q == null ? tvRest.get(n) : q; }; tvTags = function() { return [for (m in [tvPr.profiles, tvRest]) for (n in m.keys()) m.get(n).deviceType + \":\" + n].concat([\".\"]).join(\"\\t\"); }; 1",
    // (the tag the game remembers for the first of each kind of controller)
    "tvTagOf = function() { var c = tvPr.deviceProfileCache; return [for (k in c.keys()) if (k != \"keyboard\" && c.get(k).get(0) != null) k + \":\" + c.get(k).get(0)].concat([\".\"]).join(\"\\t\"); }; 1",
    "tvPad = function(n) { var q = tvFind(n); var s = []; for (k in q.inputMap.keys()) { var m = 0; for (e in q.inputMap.get(k)) { var i = tvAt.indexOf(e); if (i >= 0 && (i != 23 || q.flags & 1 != 0)) m = m | (1 << i); } if (m != 0) s.push(\"\\\"\" + (tvDx ? tvNum(k, false) : k) + \"\\\":\" + m); } return \"{\" + s.join(\",\") + \"}\"; }; 1",
    "if (__loaded.worn == null) __loaded.worn = []; tvPadTag = null; tvKeyTag = null; tvHears = false; tvWear = function(d, q) { var was = null; for (w in __loaded.worn) if (w[0] == d) was = w; if (q == null) { if (was == null) return; q = was[1]; __loaded.worn.remove(was); } else { if (d.profile.name == q.name) return; if (was == null) __loaded.worn.push([d, d.profile]); } tvPr.applyToDevice(d, q, false); }; 1",
    // (emptying a player's list switches its devices off, so that comes first)
    "tvBoth = function() { if (p1 == null || p1 == p0 || p1.inputFeed.deviceList.length == 0) return; var its = p1.inputFeed.deviceList; p1.inputFeed.setDevices([]); p0.inputFeed.setDevices(p0.inputFeed.deviceList.concat(its)); }; 1",
    // (a controller the game reads itself is left to it, unless a tag is picked: then the two read the same)
    "tvWearAll = function() { tvBoth(); tvHears = false; for (d in p0.inputFeed.deviceList) if (d.profile != null) { if (d.type == \"pad\") { tvWear(d, tvPadTag); tvHears = tvPadTag == null; } else if (d.type == \"keyboard\") tvWear(d, tvKeyTag); } }; 1",
    "tvTag = function(kind, n) { var q = tvFind(n); if (kind == \"pad\") tvPadTag = q; else { tvKeyTag = q; if (q != null && [for (d in p0.inputFeed.deviceList) if (d.type == \"keyboard\") d].length == 0) { tvKey(135, 0, true); tvKey(135, 0, false); } } tvWearAll(); return n; }; 1",
    // (last: a frame may be played between any two lines)
    "match.addEventListener(MatchEvent.TICK_START, function(e) { var F = p0.match.elapsedFrames; if (tvRe) { var w = tvIn.get(F); tvPut(p0, w == null ? 0 : w); tvQ = tvFoeIn.get(F); if (tvQ == null) tvQ = 0; } else tvNow(F); if (p1 != null && p1 != p0) tvPut(p1, tvQ); }, { persistent: true }); 1",
];

/// each hit written down as it lands: who took it and how much (`hits`, beside the log), but for one in frames played again
const LIVE_HITS: &str = "match.addEventListener(MatchEvent.TICK_START, function(e) { var who = [p0, p1]; for (i in 0...2) { var c = who[i]; if (c == null || c.damage == null) continue; var d = c.damage._damage; if (!tvRe && i < tvTaken.length && d > tvTaken[i]) { tvHitF.writeString(i + \"|\" + (d - tvTaken[i]) + \"\\n\"); tvHitF.flush(); } tvTaken[i] = d; } }, { persistent: true }); 1";

/// what the Live loop has SSF2 learn: a key goes to the stage as the player's keyboard would send it, the game
/// told first that its window is the one in front (it reads no keys while it isn't)
const LIVE_SCRIPT_SSF2: &[&str] = &[
    "tvKey = function(k, l, down) { if (p0 == null) return 0; var s = p0.MC.stage; if (down) s.dispatchEvent(new flash.events.Event(\"activate\")); var t = (s.focus != null) ? s.focus : s; t.dispatchEvent(new flash.events.KeyboardEvent(down ? \"keyDown\" : \"keyUp\", true, false, 0, k, l)); return 1; }; 1",
    // a clip: how the two stand, and then the controls the fighter is given each frame. (a move used again and again gets
    // weaker there: a clip begins with none used, each time it is played)
    "tvLog = []; tvOn = false; tvSeq = []; p0.MC.addEventListener(\"enterFrame\", function(ev) { if (tvOn && p0 != null) tvLog.push(p0.ControlSettings.getControlStatus().controls); }); 1",
    "tvHow = function(c) { return \"[\" + [c.X, c.Y, c.XSpeed, c.YSpeed, c.getDamage(), c.FacingForward, c.CollisionObj.ground].join(\",\") + \"]\"; }; 1",
    "tvMark = function() { p0.resetStaleMoves(); p1.resetStaleMoves(); tvLog = []; tvOn = true; return \"[\" + tvHow(p0) + \",\" + tvHow(p1) + \"]\"; }; 1",
    "tvPose = function(a) { for (i in 0...2) { var c = (i == 0) ? p0 : p1; var t = a[i]; c.resetMovement(); c.killAllSpeeds(); c.resetKnockback(); c.resetStaleMoves(); c.HitLag = 0; c.X = t[0]; c.Y = t[1]; c.toIdle(); if (t[6]) c.attachToGround(); c.XSpeed = t[2]; c.YSpeed = t[3]; c.setDamage(t[4]); if (t[5]) c.faceRight(); else c.faceLeft(); } return 1; }; 1",
    "tvLoad = function(a) { for (r in a) for (i in 0...r[0]) tvSeq.push(r[1]); return 1; }; tvGo = function() { var s = p0.ControlSettings; s.peptideSeq = tvSeq; s.peptideSeqIdx = 0; s.peptideActive = true; return 1; }; 1",
    // the sets of keys the game has saved, one for each player it seats (the fighter's own is the first), and the one it plays with
    "tvSave = function(k) { return raw(lookup(\"com.mcleodgaming.ssf2.util::SaveData\"), k); }; tvSet = function(i) { return raw(tvSave(\"ControlSettings\"), \"player\" + i); }; 1",
    "tvFields = function(o) { var s = []; lookup(\"JSON\").stringify(o, function(k, v) { if (k == \"\") return v; s.push(k); return null; }); return s; }; 1",
    "tvNamed = function() { var s = []; var g = tvSave(\"Gamepads\"); for (d in tvFields(g)) { var all = raw(raw(g, d), \"names\"); for (n in tvFields(all)) if (tvFields(raw(all, n)).length > 0 && s.indexOf(\"pad:\" + n) < 0) s.push(\"pad:\" + n); } return s; }; 1",
    "tvTags = function() { var s = []; for (i in 2...5) { var c = tvSet(i); if (c != null && (raw(c, \"LEFT\") != 0 || raw(c, \"BUTTON1\") != 0)) s.push(\"keyboard:Player \" + i); } return s.concat(tvNamed()).concat([\".\"]).join(\"\\t\"); }; 1",
    "tvTag = function(n) { tvKeys = tvSet(1); for (i in 1...5) if (n == \"Player\\t\" + i && tvSet(i) != null) tvKeys = tvSet(i); p0.ControlSettings.setControls(tvKeys); tvTaps(tvKeys); return 1; }; tvTaps = function(c) { var s = p0.ControlSettings; s._TAP_JUMP = raw(c, \"TAP_JUMP\"); s._AUTO_DASH = raw(c, \"AUTO_DASH\"); s._DT_DASH = raw(c, \"DT_DASH\"); }; 1",
    // a controller, which the game reads itself: the one the picked name has controls for, else the one the game gives the
    // first player. the fighter is on it while anything is held there, and on the keyboard while nothing is (the game reads
    // one of the two). `tvHeard` once the game has read it: until then the page's own reading stands in (`tvHold`)
    "tvPad = null; tvPadSet = null; tvHeard = false; tvName = \"\"; tvAll = function() { return lookup(\"com.mcleodgaming.ssf2.input::GamepadManager\").getGamepads(); }; tvPick = function(n) { tvPad = null; tvPadSet = null; tvHeard = false; tvName = n.split(\"\\t\").join(\" \"); p0.ControlSettings.GamepadInstance = null; return 1; }; 1",
    "tvFind = function() { var l = tvAll(); for (i in 0...l.length) { var g = l[i]; var d = raw(tvSave(\"Gamepads\"), g.Name); if (d == null) continue; var c = null; if (tvName != \"\") c = raw(raw(d, \"names\"), tvName); else if (raw(tvSave(\"PortInputs\"), \"1\") == g.Name + \" \" + g.Port) c = raw(raw(d, \"ports\"), \"port\" + g.Port); if (c != null) { tvPad = g; tvPadSet = c; g.importControls(c); return; } } }; 1",
    "tvHeld = function() { for (k in [\"UP\",\"DOWN\",\"LEFT\",\"RIGHT\",\"BUTTON1\",\"BUTTON2\",\"GRAB\",\"JUMP\",\"JUMP2\",\"SHIELD\",\"SHIELD2\",\"TAUNT\",\"START\",\"DASH\",\"C_UP\",\"C_DOWN\",\"C_LEFT\",\"C_RIGHT\"]) if (raw(tvPad.ControlsMap, k)) return true; return false; }; 1",
    "tvRead = function() { if (tvPad == null) tvFind(); if (tvPad == null) return; if (!tvHeard) for (c in tvPad.ControlsList) if (raw(c, \"prevValue\") != 0) tvHeard = true; var s = p0.ControlSettings; var on = tvHeld(); if (on == (s.GamepadInstance != null)) return; tvTaps(on ? tvPadSet : tvKeys); s.GamepadInstance = on ? tvPad : null; }; 1",
    "tvKeys = tvSet(1); tvPick(\"\"); p0.MC.addEventListener(\"enterFrame\", function(ev) { if (p0 != null) tvRead(); }); 1",
    "tvHold = function(m) { var s = p0.ControlSettings; if (m == 0 || tvPad != null && tvHeard) { s.peptideActive = false; return 1; } s.peptideSeq = null; s.peptideHoldMask = m; s.peptideActive = true; return 1; }; 1",
];

/// the sessions started from here (none, and no more to be, once the app is closing)
static BEGUN: std::sync::Mutex<Option<Vec<std::process::Child>>> = std::sync::Mutex::new(Some(Vec::new()));

/// the games the editor started are ended, as the app closes
pub fn end_games() {
    let begun = BEGUN.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    // (both at once: each waits on its own game to end)
    let ends: Vec<_> = [session_dir(), ssf2_dir()].into_iter()
        .filter_map(|dir| crate::session::live_pairing(&dir))
        .map(|p| std::thread::spawn(move || crate::session::end_pairing(&p)))
        .collect();
    for e in ends { let _ = e.join(); }
    // (one whose game is still starting is not written down yet: it is ended here, and its game goes with it)
    for mut s in begun { if let Ok(None) = s.try_wait() { let _ = s.kill(); let _ = s.wait(); } }
}

/// each Live start asked for, counted: one still setting up when another is asked for (or Live is
/// left) gives up without starting its loop
static LIVE_WANT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the controls bit that calls the assist, in the session's mask of them
const ASSIST_BUTTON: u32 = 0x40;

/// the loop stops (the game is left as it is, for the next start to use).
pub fn live_stop() -> bool {
    if let Ok(mut told) = LIVE_LEFT.lock() { *told = None; }
    LIVE_WANT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    LIVE.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// the editor's games held still while nothing of the editor shows them (`true`), or let go on again. the whole
/// process is stopped where it is, so a game of either engine stops alike, drawing and all, and goes on from the same
/// frame. a game something still talks to (a start waiting for its match, the loop letting go of what it held as it
/// ends) is held only once that is done: stopped under it, it would never answer.
pub fn live_pause(on: bool) {
    let mut hold = hold();
    hold.want = on;
    if on { hold.settle(); } else { hold.let_go(&[session_dir(), ssf2_dir()]); }
}

/// the games that are to be held now are, as one that could not be before now can
#[cfg(windows)]
pub fn live_settle() { hold().settle(); }

/// the editor is left: its games are ended, each once nothing uses it, rather than kept for the next Live
pub fn live_leave() {
    hold().away = true;
    UNUSED.notify_all();
}

/// how long a game nothing uses is kept for the next Live
const KEPT: Duration = Duration::from_secs(10 * 60);
/// a game is out of use, or the editor was left
static UNUSED: std::sync::Condvar = std::sync::Condvar::new();

/// the games nothing uses are ended as their time is up, for as long as the app runs
fn end_unused() {
    let mut now = hold();
    loop {
        now = match now.next_over(Instant::now()) {
            None => UNUSED.wait(now).unwrap_or_else(|e| e.into_inner()),
            Some((_, left)) if !left.is_zero() => UNUSED.wait_timeout(now, left).unwrap_or_else(|e| e.into_inner()).0,
            Some((dir, _)) => {
                drop(now);
                end_if_unused(&dir);
                hold()
            }
        };
    }
}

/// (a start asked for meanwhile either has the game already, or waits here for its end and begins another)
fn end_if_unused(dir: &Path) {
    let _one = GAME.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut hold = hold();
        let Some(i) = hold.unused.iter().position(|(d, _)| d == dir) else { return };
        hold.unused.remove(i);
        hold.let_go(&[dir.to_path_buf()]);
    }
    if let Some(p) = crate::session::live_pairing(dir) { crate::session::end_pairing(&p); }
}

/// which of the editor's games are in use (by their session's folder, once for each start or loop using it), whether
/// they are to be held while they are not, and the processes held now. those out of use, since when, and whether the
/// editor was left
struct Hold { using: Vec<PathBuf>, want: bool, held: Vec<u32>, unused: Vec<(PathBuf, Instant)>, away: bool }
static HOLD: std::sync::Mutex<Hold> = std::sync::Mutex::new(Hold { using: Vec::new(), want: false, held: Vec::new(), unused: Vec::new(), away: false });
fn hold() -> std::sync::MutexGuard<'static, Hold> { HOLD.lock().unwrap_or_else(|e| e.into_inner()) }

impl Hold {
    /// the games to hold now, of these: none in use, and none at all until it is asked for or the other one is played
    fn idle<'a>(&self, all: &'a [PathBuf]) -> Vec<&'a PathBuf> {
        if !self.want && self.using.is_empty() { return Vec::new(); }
        all.iter().filter(|dir| !self.using.contains(dir)).collect()
    }
    /// the game to be ended next, and how long it still has
    fn next_over(&self, now: Instant) -> Option<(PathBuf, Duration)> {
        self.unused.iter().map(|(dir, since)| (dir.clone(), if self.away { Duration::ZERO } else { KEPT.saturating_sub(now.saturating_duration_since(*since)) }))
            .min_by_key(|(_, left)| *left)
    }
    fn settle(&mut self) {
        // (only by the app: a start from the command line ends at once, and could never let the game go again)
        if INSTANCE.get().is_none() { return; }
        for dir in self.idle(&[session_dir(), ssf2_dir()]) {
            let Some(pid) = crate::session::live_pairing(dir).and_then(|p| p.engine_pid) else { continue };
            // (once only: a process stopped twice has to be let go twice)
            if self.held.contains(&pid) { continue; }
            // (nor while its window is part of the app's: it would hold the app still with it)
            #[cfg(windows)]
            if crate::game_view::inside(pid) { continue; }
            crate::platform::hold_process(pid, true);
            self.held.push(pid);
        }
    }
    /// (let go even when not held from here: a game left stopped by an app that ended mid-way goes on too)
    fn let_go(&mut self, dirs: &[PathBuf]) {
        for pid in dirs.iter().filter_map(|dir| crate::session::live_pairing(dir)?.engine_pid) {
            crate::platform::hold_process(pid, false);
            self.held.retain(|p| *p != pid);
        }
    }
}

/// the game of this folder is in use from here until this is dropped: it is let go on, and not held meanwhile
struct InUse(PathBuf);
impl InUse {
    fn new(dir: &Path, cancelled: impl Fn() -> bool) -> InUse {
        let mut hold = hold();
        hold.using.push(dir.to_path_buf());
        hold.unused.retain(|(d, _)| d != dir);
        // (Live left since this start was asked for: what that asked stands)
        if !cancelled() { (hold.want, hold.away) = (false, false); }
        hold.let_go(&[dir.to_path_buf()]);
        InUse(dir.to_path_buf())
    }
}
impl Drop for InUse {
    fn drop(&mut self) {
        let mut hold = hold();
        if let Some(i) = hold.using.iter().position(|d| *d == self.0) { hold.using.remove(i); }
        if hold.want { hold.settle(); }
        // (only by the app, as with holding: a game started from the command line stays up)
        if INSTANCE.get().is_none() || hold.using.contains(&self.0) { return; }
        hold.unused.push((self.0.clone(), Instant::now()));
        static ENDS: std::sync::Once = std::sync::Once::new();
        ENDS.call_once(|| { std::thread::spawn(end_unused); });
        UNUSED.notify_all();
    }
}

/// the process of the editor's own game of that name (as the page names it), once it is up
#[cfg(windows)]
pub fn live_game_pid(source: &str) -> Option<u32> {
    let dir = match source { "editor" => session_dir(), "ssf2" => ssf2_dir(), _ => return None };
    crate::session::live_pairing(&dir)?.engine_pid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anim_line_ends_where_the_next_command_runs_on() {
        assert_eq!(anim_named("A_AIR_BACKWARD>> tick 2"), "A_AIR_BACKWARD");
        assert_eq!((anim_named("STAND<< TICK:2 frames"), after_anim("STAND<< TICK:2 frames")), ("STAND".to_string(), "<< TICK:2 frames"));
        assert_eq!((anim_named("STAND"), after_anim("STAND")), ("STAND".to_string(), ""));
    }

    #[test]
    fn what_live_tells_the_game_fits_its_lines_and_every_step_asked_for_is_there() {
        let lines = take_lines();
        for l in lines.iter().map(String::as_str).chain(LIVE_SCRIPT.iter().chain(LIVE_SCRIPT_SSF2).copied()).chain([LIVE_HITS]) { assert!(l.len() < 440, "{} letters: {l}", l.len()); }
        // (the two are one set of names in the game)
        let named = |l: &str| l.split_once(" = function").map(|(n, _)| n.to_string());
        for l in &lines { if let Some(n) = named(l) { assert!(!LIVE_SCRIPT.iter().any(|x| named(x).as_ref() == Some(&n)), "{n} is Live's already"); } }
        // (nor is one of Live's functions a value kept there)
        for n in LIVE_SCRIPT.iter().flat_map(|l| l.split("; ")).filter_map(named) { assert!(!lines.iter().any(|l| l.split([';', '{']).any(|x| x.trim().starts_with(&format!("{n} = ")))), "{n} is written over"); }
        for step in ["tvRead", "tvWhole", "tvParsed", "tvScripts", "tvAfresh", "tvAsDrawn", "tvSheets", "tvBoxes", "tvEntities", "tvSprites", "tvContents", "tvNumbers", "tvAnimNumbers", "tvStats"] {
            assert!(lines.iter().any(|l| l.starts_with(&format!("{step} = function("))), "{step}");
        }
    }

    #[test]
    fn only_a_boxes_numbers_go_into_a_running_ssf2() {
        let said = |boxes: &str, script: u64| json!({ "a.as": { "text": boxes }, "b.as": script });
        let was = said("// hero's 2 boxes\n{ a: { hitbox0: { damage: 9, direction: -40, effect_id: \"hit 2\" } } }", 1);
        assert_eq!(written_changes(&was, &was), Some(vec![]));
        assert_eq!(written_changes(&was, &said("// hero's 2 boxes\n{ a: { hitbox0: { damage: 9.5, direction: 40, effect_id: \"hit 2\" } } }", 1)), Some(vec![(9.0, 9.5), (-40.0, 40.0)]));
        // a word of it, a name, a field more, another script
        assert_eq!(written_changes(&was, &said("// hero's 2 boxes\n{ a: { hitbox0: { damage: 9, direction: -40, effect_id: \"hit 3\" } } }", 1)), None);
        assert_eq!(written_changes(&was, &said("// hero's 2 boxes\n{ a: { hitbox1: { damage: 9, direction: -40, effect_id: \"hit 2\" } } }", 1)), None);
        assert_eq!(written_changes(&was, &said("// hero's 2 boxes\n{ a: { hitbox0: { damage: 9, power: 1, direction: -40, effect_id: \"hit 2\" } } }", 1)), None);
        assert_eq!(written_changes(&was, &said(was["a.as"]["text"].as_str().unwrap(), 2)), None);
    }

    #[test]
    fn a_controllers_right_stick_and_strong_button_are_each_games_own() {
        let ssf2 = |mask| crate::vocab::fm_mask_to_ssf2(pad_ssf2(mask));
        // up, down, left, right of the stick, the last with the left one held the other way
        for (stick, fm, c) in [(0x2000, 1, 18), (0x4000, 2, 17), (0x8000, 4, 16), (0x10000, 8, 15)] {
            assert_eq!((pad_fm(stick), ssf2(stick)), (STRONG | fm, 1 << c));
        }
        assert_eq!(pad_fm(0x10000 | 4), STRONG | 8);
        assert_eq!([0x18, 0x40, 0x400].map(pad_fm), [0x18, 0x40, 0x400]);
        // strong is not grab in SSF2, and smashes the way that is held
        assert_eq!([0x400, 0x40, 0x48, 0x41].map(ssf2), [1 << 4, 1 << 5, 1 << 15, 1 << 18]);
    }

    #[test]
    fn a_tag_is_told_with_the_controllers_the_game_remembers_it_for() {
        let kept = "Steam Deck Controller:deck\tXInput Controller:my tag\tStadia Controller:my tag\t.";
        assert_eq!(kept_for(kept, "my tag"), ["XInput Controller", "Stadia Controller"]);
        assert!(kept_for(kept, "my").is_empty() && kept_for("null", "null").is_empty());
    }

    /// a package changed past its boxes, or anything put in beside it, takes a new SSF2: the game reads both as it starts
    #[test]
    fn a_fighter_changed_since_ssf2_started_starts_it_again() {
        let dir = std::env::temp_dir().join(format!("peptide-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let [own, list] = ["peptide_rival.ssf", "DAT1.ssf"].map(|n| dir.join(n));
        let package = test_content::Fighter::rival().package();
        std::fs::write(&own, &package).unwrap();
        std::fs::write(&list, "fighters: rival").unwrap();
        std::fs::write(dir.join("swap"), crate::ssf2::swap_line(format!("peptide_rival.ssf={}", own.display()), [format!("DAT1.ssf={}", list.display())])).unwrap();
        assert_eq!(swap_package(&dir).as_deref(), Some(own.as_path()));
        std::fs::write(dir.join("fighters"), "rival").unwrap();
        std::fs::write(dir.join("said"), "{}").unwrap();
        Ssf2.started(&dir);
        assert!(Ssf2.refreshable(&dir), "nothing changed");
        std::fs::write(&own, test_content::music()).unwrap();
        assert!(!Ssf2.refreshable(&dir), "the package changed");
        std::fs::write(&own, &package).unwrap();
        assert!(Ssf2.refreshable(&dir), "the package as it was");
        std::fs::write(&list, "fighters: rival, another").unwrap();
        assert!(!Ssf2.refreshable(&dir), "what is beside it changed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn how_much_starts_over_follows_from_what_changed() {
        let was = Holding { project: "a".into(), key: "character:hero".into(), parts: crate::pack::Parts { id: "hero".into(), held: 1, scripts: 1, stats: 1, entities: 1, pictures: 1 } };
        let with = |change: fn(&mut Holding)| { let mut new = was.clone(); change(&mut new); was.need(&new) };
        assert_eq!(with(|_| {}), Need::Nothing);
        assert_eq!(with(|h| h.parts.stats = 2), Need::InPlace);
        assert_eq!(with(|h| { h.parts.entities = 2; h.parts.pictures = 2; }), Need::InPlace);
        assert_eq!(with(|h| { h.parts.scripts = 2; h.parts.stats = 2; }), Need::InPlace);
        for game in [(|h| h.parts.held = 2) as fn(&mut Holding), |h| h.project = "b".into(), |h| h.key = "character:other".into()] { assert_eq!(with(game), Need::Game); }
        // a stage's pictures are the match's own
        let stage = Holding { key: "stage:s".into(), ..was.clone() };
        let mut drawn = stage.clone(); drawn.parts.pictures = 2;
        assert_eq!(stage.need(&drawn), Need::Game);
    }

    #[test]
    fn unsaved_edits_go_to_a_copy_that_follows_the_project() {
        let dir = std::env::temp_dir().join(format!("peptide-draft-{}", std::process::id()));
        let project = dir.join("hero/hero.fraytools");
        let script = dir.join("hero/library/scripts/S.hx");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&project, "{}").unwrap();
        std::fs::write(&script, "one").unwrap();
        let extra = script.with_file_name("T.hx");
        std::fs::write(&extra, "t").unwrap();
        assert_eq!(drafted_in(&dir.join("draft"), &project, &Value::Null).unwrap(), project);
        let edit = |text: &str| json!([{ "file": "library/scripts/S.hx", "text": text }]);
        let copy = drafted_in(&dir.join("draft"), &project, &edit("two")).unwrap();
        let copied = |f: &str| std::fs::read_to_string(copy.with_file_name("library").join("scripts").join(f)).ok();
        assert_ne!(copy, project);
        assert_eq!((copied("S.hx").as_deref(), std::fs::read_to_string(&script).unwrap().as_str()), (Some("two"), "one"));
        // the edit undone and another made elsewhere, a file gone and one changed on disk
        std::fs::remove_file(&extra).unwrap();
        std::fs::write(&script, "three!").unwrap();
        std::fs::write(script.with_file_name("U.hx"), "u").unwrap();
        drafted_in(&dir.join("draft"), &project, &json!([{ "file": "library/scripts/U.hx", "text": "you" }])).unwrap();
        assert_eq!((copied("S.hx").as_deref(), copied("T.hx"), copied("U.hx").as_deref()), (Some("three!"), None, Some("you")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reported_script_error_is_taken_apart() {
        let e = script_error("Script Interpret Error: sandbag:fall_loop:frame12:1:::Invalid function null (origin: sandbag:fall_loop:frame12)");
        assert_eq!(e["origin"], "sandbag:fall_loop:frame12");
        assert_eq!(e["line"], 1);
        assert_eq!(e["message"], "Invalid function null");
        let e = script_error("Script Interpret Error: hscript:2133: Unknown variable: foo (origin: hero)");
        assert_eq!((e["line"].as_u64(), e["message"].as_str(), e["origin"].as_str()), (Some(2133), Some("Unknown variable: foo"), Some("hero")));
        let e = script_error("Script Interpret Error: hero/heroScript:53: Unknown variable: foo (origin: hero/heroScript)");
        assert_eq!((e["line"].as_u64(), e["message"].as_str(), e["origin"].as_str()), (Some(53), Some("Unknown variable: foo"), Some("hero/heroScript")));
        let e = script_error("Script Interpret Error: hero/hero:jab:frame3:2: Unknown variable: foo (origin: hero/hero:jab:frame3)");
        assert_eq!((e["line"].as_u64(), e["origin"].as_str()), (Some(2), Some("hero/hero:jab:frame3")));
        let e = script_error("Script Interpret Error: debugger:1: Unknown variable: foo (origin: debugger)");
        assert_eq!((e["line"].as_u64(), e["message"].as_str(), e["origin"].as_str()), (Some(1), Some("Unknown variable: foo"), Some("debugger")));
        let e = script_error("playAnimation: this entity has no animation named uncrouch");
        assert_eq!((e["line"].as_u64(), e["message"].as_str()), (None, Some("playAnimation: this entity has no animation named uncrouch")));
        assert_eq!(e["warning"], false);
        let e = script_error("Warning: Assist content 'helper' declares no charge.");
        assert_eq!((e["message"].as_str(), e["origin"].as_str(), e["warning"].as_bool()), (Some("Assist content 'helper' declares no charge."), Some("helper"), Some(true)));
        let e = script_error("Warning: attachToFloor() was called with a null structure");
        assert_eq!((e["origin"].as_str(), e["warning"].as_bool()), (Some(""), Some(true)));
    }

    #[test]
    fn errors_put_away_stay_away_until_they_come_again() {
        let dir = std::env::temp_dir().join(format!("peptide_put_away_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("out.log");
        let said = || unread(&log).map(|t| reports(&t)).unwrap_or_default();
        let a = "<< SCRIPTERR: Unknown variable: a\n";
        std::fs::write(&log, a.repeat(3)).unwrap();
        assert_eq!(said(), [("Unknown variable: a".to_string(), 3)]);
        put_away(&log);
        assert_eq!(said(), []);
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(a.as_bytes()).unwrap();
        assert_eq!(said(), [("Unknown variable: a".to_string(), 1)]);
        // a log begun again is told from its start
        put_away(&log);
        std::fs::write(&log, a).unwrap();
        assert_eq!(said(), [("Unknown variable: a".to_string(), 1)]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// what either game reports in Live is read, and put away with the rest
    #[test]
    fn the_errors_told_are_those_of_every_game_live_keeps() {
        let logs = error_logs();
        for g in [&Fraymakers as &dyn LiveGame, &Ssf2] { assert!(logs.iter().any(|(l, from)| *l == g.dir().join("out.log") && *from == "the editor's Live view"), "{logs:?}"); }
    }

    #[test]
    fn what_live_plays_without_is_told_once_until_it_changes() {
        let (hero, other) = (Path::new("hero"), Path::new("other"));
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut told = None;
        let mut tell = |home: &Path, left: &[&str], warnings: &[&str]| left_of(&mut told, home, &list(left), &list(warnings));
        assert_eq!(tell(hero, &[], &[]), json!({ "left": [], "warnings": [], "missing": 0 }));
        assert_eq!(tell(hero, &["a"], &["w"]), json!({ "left": ["a"], "warnings": ["w"], "missing": 1 }));
        // the same list with the next edit, then one line more
        assert_eq!(tell(hero, &["a"], &["w"]), json!({ "left": [], "warnings": [], "missing": 1 }));
        assert_eq!(tell(hero, &["a", "b"], &["w"]), json!({ "left": ["b"], "warnings": [], "missing": 2 }));
        // one put right is new when it comes again, and another project's are all new
        assert_eq!(tell(hero, &["b"], &[]), json!({ "left": [], "warnings": [], "missing": 1 }));
        assert_eq!(tell(hero, &["a", "b"], &[]), json!({ "left": ["a"], "warnings": [], "missing": 2 }));
        assert_eq!(tell(other, &["a"], &[]), json!({ "left": ["a"], "warnings": [], "missing": 1 }));
    }

    /// a package made to test with says what the packer warns of, as an export does
    #[test]
    fn a_package_to_test_with_says_what_is_wrong_with_it() {
        let dir = std::env::temp_dir().join(format!("peptide-test-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join("fx/fx.fraytools");
        std::fs::create_dir_all(dir.join("fx/library/entities")).unwrap();
        for (file, text) in [("fx.fraytools", r#"{"publishFolders":[]}"#), ("library/manifest.json", r#"{"resourceId":"fx","content":[]}"#), ("library/manifest.json.meta", r#"{"guid":"m","id":"manifest"}"#),
            ("library/entities/e.entity", r#"{"id":"e","guid":"g","animations":[{"name":"idle","layers":["l"]}],"layers":[{"$id":"l","type":"IMAGE","name":"art","keyframes":["k"]}],
                "keyframes":[{"$id":"k","length":1,"symbol":"s"}],"symbols":[{"$id":"s","type":"IMAGE","imageAsset":"gone","x":0,"y":0}]}"#)] {
            std::fs::write(dir.join("fx").join(file), text).unwrap();
        }
        let (warnings, _) = pack_into(&project, &dir.join("out")).unwrap();
        assert!(warnings.iter().any(|w| w.contains("gone")), "{warnings:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live's grid goes over the plain stage it plays on by itself, never over one the project chose
    #[test]
    fn a_stage_chosen_to_test_on_is_played_as_it_is() {
        let dir = std::env::temp_dir().join(format!("peptide-tested-on-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (hero, stage) = (LiveTarget::ByHand { fighter: "hero".into() }, LiveTarget::Stage { stage_id: "s".into(), fighter: "hero".into() });
        let music = LiveTarget::Music { resource_id: "m".into(), track_id: "t".into(), fighter: "hero".into() };
        std::fs::write(dir.join("peptide.json"), "{}").unwrap();
        assert_eq!([&hero, &stage, &music].map(|t| (tested_on(&dir, t), on_grid(&dir, t))), [(None, true), (None, false), (None, true)]);
        std::fs::write(dir.join("peptide.json"), r#"{"test":{"stage":"field"}}"#).unwrap();
        assert_eq!([&hero, &stage, &music].map(|t| (tested_on(&dir, t), on_grid(&dir, t))), [(Some("field".into()), false), (None, false), (None, true)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_reports_each_error_and_warning_once_with_its_count() {
        let log = "<< SCRIPTERR: Null access .a\n<< SCRIPTLOG: [ Error ] Null access .a\n\
            >> SENT \"s hero stage helper hero\"\n<< SCRIPTERR: Null access .b\n<< SCRIPTLOG: [ Error ] Null access .b\n\
            << SCRIPTLOG: [ Warn ] Warning: no floor\n<< SCRIPTLOG: [ Warn ] no floor\n<< LAUNCHED hero\n\
            << SCRIPTERR: Null access .a\n<< SCRIPTLOG: [ Error ] Null access .a\n\
            << SCRIPTLOG: [ Error ] Warning: no charge\n<< SCRIPTERR: no animation\n<< SCRIPTLOG: hello\n";
        let want = [("Null access .a", 2), ("Warning: no floor", 2), ("Warning: no charge", 1), ("no animation", 1)];
        assert_eq!(reports(log), want.map(|(said, count)| (said.to_string(), count)));
    }

    #[test]
    fn a_rollback_that_changes_nothing_reports_no_difference_and_one_that_does_names_the_fighter() {
        let same = rolled("jab1,9,-30,-1,0;stand,4,30,-1,5.4;0/42/jab1,9,-30,-1,0;stand,4,30,-1,5.4;0");
        assert_eq!(same["frames"], 42);
        assert_eq!(same["differs"].as_array().unwrap().len(), 0);
        let other = rolled("stand,15,-30,-1,0;hurt,3,35,-104,16.9;1/75/side,29,-30,-1,0;stand,3,35,-104,5.4;0");
        let d = other["differs"].as_array().unwrap();
        assert_eq!(d.len(), 3);
        assert_eq!((d[0]["who"].as_u64(), d[0]["was"].as_str(), d[0]["now"].as_str()), (Some(1), Some("stand 15"), Some("side 29")));
        assert_eq!(d[2]["who"], Value::Null);
        assert!(rolled("an error the game gave").get("error").is_some());
    }

    #[test]
    fn windows_open_at_once_each_take_a_folder_and_one_that_ends_lets_go_of_it() {
        assert!(session_dir().starts_with(instance_root()));
        assert!(test_packages().starts_with(instance_root()));
        assert!(ssf2_dir().starts_with(instance_root()));

        let home = std::env::temp_dir().join(format!("peptide_instances_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        // the first window keeps Peptide's own folder, as the command line does; one beside it gets one of its own
        let first = claim_in(&home);
        let second = claim_in(&home);
        assert_eq!(first.0, home);
        assert_eq!(second.0, home.join("instances").join("1"));
        // a window that ended lets go of its folder: the next takes it again
        drop(second);
        assert_eq!(claim_in(&home).0, home.join("instances").join("1"));
        drop(first);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_game_nothing_uses_is_ended_after_its_time_or_at_once_when_the_editor_is_left() {
        let (start, minute) = (Instant::now(), Duration::from_secs(60));
        let mut hold = Hold { using: vec![], want: false, held: vec![], unused: vec![], away: false };
        assert_eq!(hold.next_over(start), None);
        hold.unused = vec![("a".into(), start + minute), ("b".into(), start)];
        assert_eq!(hold.next_over(start + 3 * minute), Some(("b".into(), 7 * minute)));
        assert_eq!(hold.next_over(start + 60 * minute).unwrap().1, Duration::ZERO);
        hold.away = true;
        assert_eq!(hold.next_over(start + minute).unwrap().1, Duration::ZERO);
    }

    #[test]
    fn a_game_is_held_only_while_nothing_uses_it() {
        let all = [PathBuf::from("fm"), PathBuf::from("ssf2")];
        let mut hold = Hold { using: vec![], want: false, held: vec![], unused: vec![], away: false };
        // nothing asked for: both go on
        assert!(hold.idle(&all).is_empty());
        // Live left: both are held, but not one a start or an ending loop still talks to
        hold.want = true;
        assert_eq!(hold.idle(&all), [&all[0], &all[1]]);
        hold.using = vec![all[0].clone(), all[0].clone()];
        assert_eq!(hold.idle(&all), [&all[1]]);
        hold.using.pop();
        assert_eq!(hold.idle(&all), [&all[1]]);
        // one played: the other is not left playing beside it
        hold.want = false;
        assert_eq!(hold.idle(&all), [&all[1]]);
    }

    #[test]
    fn a_name_keeps_its_spaces_on_the_way_to_the_game() {
        let line = format!("e tvTag({})", quoted("A  \"b\" "));
        assert_eq!(line.split_whitespace().count(), 2);
        assert_eq!(serde_json::from_str::<String>(&quoted("A  \"b\" ")).unwrap(), "A\t\t\"b\"\t");
    }

    #[test]
    fn a_tag_is_told_once_and_again_in_a_new_match() {
        let mut told = Told { hud: true, boxes: false, foe: 0, mask: 0, volume: None, tag: None, pad: None };
        live_options(&json!({ "tag": "Me \"2\"" }));
        assert_eq!(new_tag(&LIVE_TAG, &told.tag).as_deref(), Some("Me \"2\""));
        told.tag = new_tag(&LIVE_TAG, &told.tag);
        // (options that name none leave it)
        live_options(&json!({ "hud": true }));
        assert_eq!(new_tag(&LIVE_TAG, &told.tag), None);
        live_options(&json!({ "tag": "" }));
        assert_eq!(new_tag(&LIVE_TAG, &told.tag).as_deref(), Some(""));
        told.tag = None;
        assert_eq!(new_tag(&LIVE_TAG, &told.tag).as_deref(), Some(""));
        // the controller's is its own
        live_options(&json!({ "pad": "Clara B" }));
        assert_eq!((new_tag(&LIVE_TAG, &told.tag).as_deref(), new_tag(&LIVE_PAD, &told.pad).as_deref()), (Some(""), Some("Clara B")));
    }

    #[test]
    fn live_stop_bumps_cancellation_epoch() {
        let before = LIVE_WANT.load(std::sync::atomic::Ordering::SeqCst);
        live_stop();
        let after = LIVE_WANT.load(std::sync::atomic::Ordering::SeqCst);
        assert!(after > before, "live_stop must invalidate in-flight live_start calls");
    }

    #[test]
    fn live_plays_what_the_manifest_declares_a_project_is() {
        let root = std::env::temp_dir().join(format!("peptide_live_target_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |name: &str, manifest: &str| -> (PathBuf, PathBuf) {
            let d = root.join(name);
            std::fs::create_dir_all(d.join("library")).unwrap();
            let p = d.join(format!("{name}.fraytools"));
            std::fs::write(&p, "{}").unwrap();
            std::fs::write(d.join("library/manifest.json"), manifest).unwrap();
            (p, d)
        };
        let t = "sandbag";

        let (ch_p, ch_d) = mk("volt", r#"{"resourceId":"volt","content":[{"id":"volt_knight","type":"character"}]}"#);
        let view = json!({
            "run": { "fighter": "volt_knight" },
            "moves": { "jab1": { "name": "jab1", "total": 18 }, "stand": { "name": "stand", "total": 24 } }
        });
        assert_eq!(
            resolve_live_target(&ch_p, &ch_d, "jab1", "", t, Some(&view)).unwrap(),
            LiveTarget::Character { fighter: "volt_knight".into(), move_name: "jab1".into(), total: 18 }
        );
        // no animation open: the fighter stands
        assert_eq!(
            resolve_live_target(&ch_p, &ch_d, "", "library/scripts/Hero.hx", t, Some(&view)).unwrap(),
            LiveTarget::Character { fighter: "volt_knight".into(), move_name: "stand".into(), total: 24 }
        );
        // one open that was not read, or none read at all: the fighter with no move to loop
        let by_hand = LiveTarget::Character { fighter: "volt_knight".into(), move_name: String::new(), total: 0 };
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "nair", "", t, Some(&view)).unwrap(), by_hand);
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "", "", t, Some(&json!({ "run": { "fighter": "volt_knight" }, "moves": {} }))).unwrap(), by_hand);

        // an animation of another entity is not asked of the fighter, which can have one of the same name; its own is, whatever
        // id its entity has, and so is one of a project that does not say which entity the fighter's is
        let of = |own: &str| json!({
            "run": {}, "entities": [{ "id": own }, { "id": "spark" }],
            "moves": { "idle": { "name": "idle", "total": 9, "entity": "Hero", "entityId": own }, "fx/Spark::idle": { "name": "idle", "total": 4, "entity": "fx/Spark", "entityId": "spark" } }
        });
        let looped = |total: usize| LiveTarget::Character { fighter: "volt_knight".into(), move_name: "idle".into(), total };
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "idle", "", t, Some(&of("volt_knight"))).unwrap(), looped(9));
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "fx/Spark::idle", "", t, Some(&of("volt_knight"))).unwrap(), by_hand);
        assert!(of_another(&of("volt_knight"), &ch_d, "volt_knight", "fx/Spark::idle").is_some_and(|w| w.contains("idle") && w.contains("Spark")));
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "fx/Spark::idle", "", t, Some(&of("unknown"))).unwrap(), looped(4));
        std::fs::write(ch_d.join("library/manifest.json"), r#"{"resourceId":"volt","content":[{"id":"volt_knight","type":"character","objectStatsId":"stats"}]}"#).unwrap();
        std::fs::write(ch_d.join("library/Stats.hx"), "{\n\tspriteContent: self.getResource().getContent(\"body\")\n}").unwrap();
        std::fs::write(ch_d.join("library/Stats.hx.meta"), r#"{"id":"stats"}"#).unwrap();
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "idle", "", t, Some(&of("body"))).unwrap(), looped(9));
        assert_eq!(resolve_live_target(&ch_p, &ch_d, "fx/Spark::idle", "", t, Some(&of("body"))).unwrap(), by_hand);

        // a project of no fighter is played by hand, by the one it is tested with
        let (fx_p, fx_d) = mk("fx", r#"{"resourceId":"fx","content":[]}"#);
        let fx_view = json!({ "moves": { "spark": { "name": "spark", "total": 12 } } });
        assert_eq!(resolve_live_target(&fx_p, &fx_d, "spark", "", t, Some(&fx_view)).unwrap(), LiveTarget::ByHand { fighter: t.into() });

        // a stage that brings its own music is a stage
        let (st_p, st_d) = mk("sky", r#"{"resourceId":"sky_forge","content":[{"id":"sky_bgm","type":"music"},{"id":"sky_forge","type":"stage"}]}"#);
        assert_eq!(
            resolve_live_target(&st_p, &st_d, "stage", "", t, None).unwrap(),
            LiveTarget::Stage { stage_id: "sky_forge".into(), fighter: t.into() }
        );

        let (as_p, as_d) = mk("drone", r#"{"resourceId":"spark_drone","content":[{"id":"spark_drone","type":"assist"}]}"#);
        assert_eq!(
            resolve_live_target(&as_p, &as_d, "spawn", "", t, None).unwrap(),
            LiveTarget::Assist { assist_id: "spark_drone".into(), fighter: t.into() }
        );

        // music: the track open in the editor, else the first
        let (mu_p, mu_d) = mk("neon", r#"{"resourceId":"neon_pulse","content":[
            {"id":"neon_pulse_theme","type":"music","audioId":"neon_pulse_theme"},
            {"id":"neon_pulse_menu","type":"music","audioId":"neon_pulse_menu"}
        ]}"#);
        assert_eq!(
            resolve_live_target(&mu_p, &mu_d, "", "", t, None).unwrap(),
            LiveTarget::Music { resource_id: "neon_pulse".into(), track_id: "neon_pulse_theme".into(), fighter: t.into() }
        );
        assert_eq!(
            resolve_live_target(&mu_p, &mu_d, "", "library/audio/neon_pulse_menu.ogg", t, None).unwrap(),
            LiveTarget::Music { resource_id: "neon_pulse".into(), track_id: "neon_pulse_menu".into(), fighter: t.into() }
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// a project filed under an id of its own plays in SSF2 as the fighter its package declares
    #[test]
    fn an_ssf2_fighter_is_asked_for_by_the_name_its_package_declares() {
        let dir = std::env::temp_dir().join(format!("peptide-cast-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("peptide.json"), r#"{"native":"ssf2","declared":{"megaman":{}}}"#).unwrap();
        assert_eq!(Ssf2.cast(&dir, "x", "a"), ("megaman".to_string(), "a".to_string()));
        assert_eq!(Ssf2.cast(&dir, "megaman", "a"), ("megaman".to_string(), "a".to_string()));
        assert_eq!(Ssf2.cast(&dir, "megaman", "rush__a"), ("rush".to_string(), "a".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

}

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

/// a project packed to test with, into `test_packages`
fn pack_for_test(project: &Path) -> Result<(), String> {
    crate::pack::pack(&["--project".to_string(), project.display().to_string(), "--test-root".to_string(), test_packages().display().to_string()])
        .map(|_| ()).map_err(|e| format!("packing {}: {e}", project.display()))
}

/// Pack a music `.fraytools` project into `test_packages()` and, if `stage_id` is empty, generate
/// + pack `peptide_live` carrying its tracks so Test Project plays the music in-match.
pub fn pack_music_for_test(project: &Path, stage_id: &mut String) -> Result<PathBuf, String> {
    let project = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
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
/// the fighter `id` is started again from its package (the one an export just wrote) and put
/// into `animation`, so an edit is seen in play at once. the state it plays in is the one the
/// animation's own name leads to: the longest start of it the game has a state called.
pub fn live_play(id: &str, animation: &str, respawn: bool, session: Option<&Path>) -> Result<String, String> {
    let dir = session.map(Path::to_path_buf).unwrap_or_else(|| crate::platform::peptide_home_dir().join("session"));
    let meta = std::fs::read_to_string(dir.join("meta")).map_err(|_| "no game session is running".to_string())?;
    let field = |k: &str| meta.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string));
    if crate::session::live_pairing(&dir).is_none() { return Err("no game session is running".into()); }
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
/// session's log): what it said, the line it gave, and the content it named, each distinct one once
/// with how often it came. the newest session logs are read, the last stretch of each.
pub fn script_errors() -> Value {
    let home = crate::platform::peptide_home_dir();
    let mut seen: Vec<(String, usize, &str)> = Vec::new();
    for (dir, from) in [(home.join("session"), "your game session"), (session_dir(), "the editor's Live view")] {
        let Ok(bytes) = std::fs::read(dir.join("out.log")) else { continue };
        let text = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(400_000)..]).to_string();
        for line in text.lines() {
            let Some(at) = line.find("SCRIPTERR: ") else { continue };
            let said = line[at + 11..].trim().to_string();
            match seen.iter_mut().find(|(s, _, _)| *s == said) { Some(row) => row.1 += 1, None => seen.push((said, 1, from)) }
        }
    }
    Value::Array(seen.into_iter().map(|(said, count, from)| { let mut e = script_error(&said); e["count"] = serde_json::json!(count); e["from"] = serde_json::json!(from); e }).collect())
}

/// the parts of one reported error: `{ said, message, line, origin }`.
pub fn script_error(said: &str) -> Value {
    let (body, origin) = match said.rfind(" (origin: ") { Some(i) => (&said[..i], said[i + 10..].trim_end_matches(')').to_string()), None => (said, String::new()) };
    let body = body.trim_start_matches("Script Interpret Error: ").trim_start_matches("Script Parse Error: ");
    let body = if !origin.is_empty() { body.strip_prefix(origin.as_str()).unwrap_or(body) } else { body };
    let body = body.strip_prefix("hscript").unwrap_or(body);
    // a line number leads the message, between colons
    let digits: String = body.trim_start_matches(':').chars().take_while(|c| c.is_ascii_digit()).collect();
    let line = if body.starts_with(':') { digits.parse::<u64>().ok() } else { None };
    let message = match line { Some(_) => body.trim_start_matches(':')[digits.len()..].trim_start_matches(':').trim(), None => body.trim() };
    serde_json::json!({ "said": said, "message": message, "line": line, "origin": origin })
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
                // a script that failed while something else was waited for is still a failure
                if let Some(why) = line.strip_prefix("<< E:ERR") { return Err(format!("the game's script stopped{why}")); }
            }
            // (a session whose game never answered it is over, and writes no log)
            if want == LAUNCHED && std::fs::read_to_string(self.log.with_file_name("session.out")).is_ok_and(|t| t.contains("did not connect within")) { return Err("the game did not start in time: try Live again".into()); }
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

/// the newest change to what the game holds of a project once a match has started (its pictures,
/// entities, colours and manifest: not its scripts, which a package read again brings anew).
fn package_stamp(project_dir: &Path) -> u64 {
    fn newest(dir: &Path, skip_scripts: bool, best: &mut u64) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() { if !(skip_scripts && path.file_name().is_some_and(|n| n == "scripts")) { newest(&path, false, best); } continue; }
            if let Ok(t) = e.metadata().and_then(|m| m.modified()) { *best = (*best).max(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)); }
        }
    }
    let mut best = 0;
    newest(&project_dir.join("library"), true, &mut best);
    best
}

/// the package whose pictures the running game holds. a package read again after being forgotten
/// brings its new scripts and stats but not its pictures (the game keeps the ones it first loaded
/// under the fighter's id), so a game holding another package (or music track) than this one is started afresh.
fn holding(project: &Path, project_dir: &Path, cache_key: &str) -> String {
    format!("{}\n{}\n{}", project.display(), cache_key, package_stamp(project_dir))
}
fn holds(dir: &Path, project: &Path, project_dir: &Path, cache_key: &str) -> bool {
    std::fs::read_to_string(dir.join("holding")).is_ok_and(|h| h == holding(project, project_dir, cache_key))
}
fn now_holds(dir: &Path, project: &Path, project_dir: &Path, cache_key: &str) {
    let _ = std::fs::write(dir.join("holding"), holding(project, project_dir, cache_key));
}

/// what the running game has read of each project. it reads a package once, when a match first
/// uses it, so one that has changed since has to be forgotten (`forget`) before the next match
/// reads it again. kept beside the session as `{ project: the library's newest change }`.
fn game_read(dir: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(dir.join("read.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn library_stamp(project_dir: &Path) -> u64 {
    let mut all = 0;
    for e in walk(&project_dir.join("library")) {
        if let Ok(t) = e.metadata().and_then(|m| m.modified()) { all = all.max(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)); }
    }
    all
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() { out.extend(walk(&path)); } else { out.push(path); }
    }
    out
}

/// true when the running game read this project before it changed.
fn game_is_behind(dir: &Path, project: &Path, project_dir: &Path) -> bool {
    game_read(dir).get(&project.display().to_string()).is_some_and(|was| was.as_u64() != Some(library_stamp(project_dir)))
}

/// noted once a match has used the project: `fresh` when the game was started for it just now,
/// `again` when the game was made to read it anew.
fn game_has_read(dir: &Path, project: &Path, project_dir: &Path, fresh: bool, again: bool) {
    let mut read = if fresh { Default::default() } else { game_read(dir) };
    let key = project.display().to_string();
    if again { read.remove(&key); }
    read.entry(key).or_insert_with(|| json!(library_stamp(project_dir)));
    let _ = std::fs::write(dir.join("read.json"), Value::Object(read).to_string());
}

/// the game lets go of the project's package, so the next match that uses it reads it from disk
/// again (the match in play keeps what it holds until it ends).
fn forget(link: &mut Link, project_dir: &Path) -> Result<(), String> {
    let manifest = crate::library_manifest::Manifest::of_project(project_dir);
    let Some(id) = manifest.as_ref().and_then(|m| m.resource_id()).filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')) else { return Ok(()) };
    link.say(&format!("var id = \"private::{id}\"; var r = __Loaded.getResourceByID(id); if (r != null) {{ __Loaded.poolHash.remove(id); __Loaded.pool.remove(r); }} 1")).map(|_| ())
}

/// the kept game is set up by one Live start at a time (one asked for while another runs waits for it)
static GAME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// what a match is made of: who plays, where, with which assist, and what of the project it holds
struct LiveMatchSpec {
    roster: String,
    stage: String,
    assist: String,
    cache_key: String,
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
            } else { move_of(&v["moves"][move_name]) };
            // (nothing read to play: the match is still there to play by hand)
            Ok(LiveTarget::Character { fighter: own, move_name: if total == 0 { String::new() } else { full }, total })
        }
    }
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

/// what the page asks of the Live loop. the recording: 0 none, 1 asked for, 2 running, 3 asked to stop.
static LIVE_HUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static LIVE_REC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// the fighter is played by hand (the loop stands aside), and the controls held for it
static LIVE_PLAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_MASK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// a recording rolls back a few frames at a time, as an online match does, not a whole turn at once
static LIVE_ONLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the game draws its collision boxes; the damage the second fighter starts a turn with; what it does
static LIVE_BOXES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_FOE_DAMAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LIVE_FOE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// how loud the game is, in hundredths
static LIVE_VOLUME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(100);
/// wakes the loop while it waits for something to be asked of it
static LIVE_WAKE: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>> = std::sync::Mutex::new(None);

fn live_wake() { if let Ok(tx) = LIVE_WAKE.lock() { if let Some(tx) = tx.as_ref() { let _ = tx.send(()); } } }

/// the options of the Live game, from the page: `{ hud, boxes, foe: "stand" | "shield" | "jump" | "crouch", damage, online, volume: 0-100 }`.
/// what is not named stays as it is.
pub fn live_options(o: &Value) {
    use std::sync::atomic::Ordering::SeqCst;
    if let Some(v) = o["hud"].as_bool() { LIVE_HUD.store(v, SeqCst); }
    if let Some(v) = o["boxes"].as_bool() { LIVE_BOXES.store(v, SeqCst); }
    if let Some(v) = o["online"].as_bool() { LIVE_ONLINE.store(v, SeqCst); }
    if let Some(v) = o["volume"].as_u64() { LIVE_VOLUME.store(v.min(100) as u8, SeqCst); }
    if let Some(v) = o["damage"].as_u64() { LIVE_FOE_DAMAGE.store(v.min(999) as u32, SeqCst); }
    if let Some(v) = o["foe"].as_str() { LIVE_FOE.store(match v { "shield" => 1, "jump" => 2, "crouch" => 3, _ => 0 }, SeqCst); }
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

/// a key pressed or let go on the game played by hand: its code, and 1 or 2 for the left or right one of a pair.
pub fn live_key(code: u32, location: u32, down: bool) {
    if let Ok(mut q) = LIVE_KEYS.lock() { q.push((code, location, down)); }
    live_wake();
}

/// a recording is asked for or ended. while one runs, every turn of the loop is saved as its move
/// begins and, as it ends (or at once when the recording is ended), the match is put back there
/// and played forward again in one step, the way an online match rolls back, and what came out is
/// compared with the first playing.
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
struct Told { hud: bool, boxes: bool, foe: u8, mask: u32, volume: Option<u8> }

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
    /// a package it reads again keeps the pictures it first loaded: a kept session holding another
    /// package than the project's is started afresh (see `holding`)
    fn keeps_pictures(&self) -> bool { false }
    /// a stale kept session can be brought up to date in place, each match, by `refresh`
    fn refreshable(&self, _dir: &Path) -> bool { false }
    /// what changed since the session started, put into the match just begun: true when anything was
    fn refresh(&self, _link: &mut Link, _dir: &Path) -> Result<bool, String> { Ok(false) }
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
    /// the game holds an older reading of the project; it is made to read it again; it has read it
    fn behind(&self, _dir: &Path, _project: &Path, _project_dir: &Path) -> bool { false }
    fn forget(&self, _link: &mut Link, _project_dir: &Path) -> Result<(), String> { Ok(()) }
    fn read(&self, _dir: &Path, _project: &Path, _project_dir: &Path, _fresh: bool, _again: bool) {}
    /// the match is let settle, and taught what the loop will ask of it
    fn settle(&self, link: &mut Link) -> Result<(), String>;
    fn learn(&self, _link: &mut Link) -> Result<(), String> { Ok(()) }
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
    /// how loud the whole game is, in hundredths
    fn volume(&self, link: &mut Link, volume: u8) -> Result<(), String>;
    /// a match can be saved and put back (so a recording can roll back): the state saved (and
    /// the last one rolled back over first), and the last rollback of a recording
    fn rolls(&self) -> bool { false }
    fn step(&self, _link: &mut Link) -> Result<String, String> { Ok(String::new()) }
    fn end(&self, _link: &mut Link) -> Result<String, String> { Ok(String::new()) }
    /// how many of its own frames an animation of this many of the project's lasts, and how many it runs between looks at the page
    fn frames(&self, total: usize) -> usize { total }
    fn stride(&self) -> usize { 6 }
}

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
    fn keeps_pictures(&self) -> bool { true }
    fn started(&self, dir: &Path) { let _ = std::fs::write(dir.join("tested"), ""); }
    fn launched(&self) -> &'static str { LAUNCHED }
    fn starting(&self) -> &'static str { "starting the game (about 20 seconds, the first time only)" }
    fn plays_content(&self, _target: &LiveTarget) -> bool { true }
    fn prepare(&self, project: &Path, project_dir: &Path, target: &LiveTarget, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<LiveMatchSpec, String> {
        if crate::config::Config::load().fraymakers_root().is_none() {
            return Err("Fraymakers install not found (set it in Settings)".into());
        }
        note("packing the project");
        pack_for_test(project)?;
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
        Ok(LiveMatchSpec { roster: format!("{fighter},{fighter}"), stage, assist, cache_key: target.cache_key() })
    }
    fn behind(&self, dir: &Path, project: &Path, project_dir: &Path) -> bool { game_is_behind(dir, project, project_dir) }
    fn forget(&self, link: &mut Link, project_dir: &Path) -> Result<(), String> { forget(link, project_dir) }
    fn read(&self, dir: &Path, project: &Path, project_dir: &Path, fresh: bool, again: bool) { game_has_read(dir, project, project_dir, fresh, again) }
    fn settle(&self, link: &mut Link) -> Result<(), String> {
        link.wait("<< ANIM:", 60)?;
        link.tell("speed 8", "<< U:", 15)?;
        link.ticks(150)?;
        link.tell("speed 1", "<< U:", 15).map(|_| ())
    }
    fn learn(&self, link: &mut Link) -> Result<(), String> { for code in LIVE_SCRIPT { link.say(code)?; } Ok(()) }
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
    fn hold(&self, link: &mut Link, mask: u32) -> Result<(), String> { link.say(&format!("tvMe = {mask}; 1")).map(|_| ()) }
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
        Ok(())
    }
    fn volume(&self, link: &mut Link, volume: u8) -> Result<(), String> {
        link.say(&format!("__Sound.get().masterVolume = {}; 1", f64::from(volume) / 100.0)).map(|_| ())
    }
    fn rolls(&self) -> bool { true }
    fn step(&self, link: &mut Link) -> Result<String, String> { link.say("tvStep()") }
    fn end(&self, link: &mut Link) -> Result<String, String> { link.say("tvEnd()") }
    fn frames(&self, total: usize) -> usize { total + 45 }
}

/// the package a swap puts in the game
fn swap_package(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join("swap")).ok()?;
    text.lines().next()?.split(';').find_map(|one| one.split_once('=').map(|(_, p)| PathBuf::from(p)))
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

impl Ssf2 {
    /// the box changes between the package the game started on and the one `prepare` made; `None`
    /// when something else changed, and no changes at all when the game plays no package of the project's
    fn changes(&self, dir: &Path) -> Result<Option<Vec<ssf2_converter::declared_write::BoxChange>>, String> {
        let (Some(new), Ok(old)) = (swap_package(dir), std::fs::read(dir.join("started.ssf"))) else {
            return Ok(if swap_package(dir).is_none() && !dir.join("started.ssf").exists() { Some(Vec::new()) } else { None });
        };
        let new = std::fs::read(&new).map_err(|e| e.to_string())?;
        let (old, new) = (ssf2_converter::ssf::decompress(&old).map_err(|e| e.to_string())?, ssf2_converter::ssf::decompress(&new).map_err(|e| e.to_string())?);
        // (a change past the code, such as a clip set to play another way, takes a new game)
        if !ssf2_converter::clip_write::same_but_code(&old, &new).map_err(|e| e.to_string())? { return Ok(None) }
        let mut all = Vec::new();
        for fighter in std::fs::read_to_string(dir.join("fighters")).unwrap_or_default().lines().filter(|l| !l.is_empty()) {
            match ssf2_converter::declared_write::box_changes(&old, &new, fighter).map_err(|e| e.to_string())? { Some(c) => all.extend(c), None => return Ok(None) }
        }
        Ok(Some(all))
    }
}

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
        let fighter = target.fighter();
        note("building the package");
        let built = crate::native_project::for_ssf2(project).map_err(|e| format!("building the package: {e:#}"))?;
        let fighters = crate::native_project::fighters_of(project_dir);
        let (said, own_stage) = crate::ssf2::live_swap(&built.path, built.costumes.as_deref(), &fighters, crate::ssf2::LIVE_STAGE, dir).map_err(|e| format!("{e:#}"))?;
        std::fs::write(dir.join("swap"), said).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("fighters"), fighters.join("\n")).map_err(|e| e.to_string())?;
        // (a stage project is played on itself: the game's stage its package goes in for, or the
        // stage it is when the game lists it afresh)
        let stage = match target {
            LiveTarget::Stage { .. } => own_stage.or_else(|| crate::ssf2::stage_known_as(&built.path)).ok_or("the game has no stage of this package's name to play it on")?,
            _ => crate::ssf2::LIVE_STAGE.to_string(),
        };
        Ok(LiveMatchSpec { roster: format!("{fighter},{fighter}"), stage, assist: String::new(), cache_key: target.cache_key() })
    }
    // (its stages are its packages: a stage project plays on its own, and music in place of the
    // tracks the match's stage plays. it has no assists, so those are played by hand)
    fn plays_content(&self, target: &LiveTarget) -> bool { matches!(target, LiveTarget::Stage { .. } | LiveTarget::Music { .. }) }
    fn env(&self, dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> {
        std::fs::read_to_string(dir.join("swap")).ok().map(|s| vec![("PEPTIDE_SSF2_DATA", s.into())]).unwrap_or_default()
    }
    // (the game reads its packages as it starts: a changed one needs a new game)
    fn stale(&self, dir: &Path) -> bool { swap_said(&dir.join("swap")) != std::fs::read_to_string(dir.join("swapped")).unwrap_or_default() }
    fn started(&self, dir: &Path) {
        let _ = std::fs::write(dir.join("swapped"), swap_said(&dir.join("swap")));
        // (and the package it started on, to tell later what has changed since)
        match swap_package(dir) { Some(p) => { let _ = std::fs::copy(p, dir.join("started.ssf")); } None => { let _ = std::fs::remove_file(dir.join("started.ssf")); } }
    }
    // what changed since the game started is only attack box values: each is set on the match's
    // fighters, where it still holds the number the game started with, and read back. a match is
    // built from the package the game started on, so this is done for every match.
    fn refreshable(&self, dir: &Path) -> bool { self.changes(dir).is_ok_and(|c| c.is_some()) }
    fn refresh(&self, link: &mut Link, dir: &Path) -> Result<bool, String> {
        let Some(changes) = self.changes(dir)? else { return Err("the package changed in a way the running game cannot take".into()) };
        for c in &changes {
            let acc = match c.field.as_str() { "kbConstant" => "KBConstant".to_string(), "weightKB" => "WeightKB".to_string(), f => f[..1].to_uppercase() + &f[1..] };
            let mut took = false;
            for who in ["p0", "p1"] {
                for attack in &c.attacks {
                    let at = format!("{who}.AttackDataObj.getAttack(\"{attack}\").AttackBoxes[\"{}\"].{acc}", c.box_key);
                    if self.ask(link, &at).ok().and_then(|t| t.parse::<f64>().ok()) != Some(c.was) { continue }
                    self.ask(link, &format!("{at} = {}", c.now))?;
                    if self.ask(link, &at).ok().and_then(|t| t.parse::<f64>().ok()) != Some(c.now) { return Err(format!("{} {} {} did not take {}", c.attacks.join("/"), c.box_key, c.field, c.now)) }
                    took = true;
                }
            }
            if !took { return Err(format!("no fighter in the match has {} {} {} at {}", c.attacks.join("/"), c.box_key, c.field, c.was)) }
        }
        Ok(!changes.is_empty())
    }
    // (a move is named there by what the conversion recorded for it, read from the folder the projects are in)
    fn root(&self, project_dir: &Path) -> Option<PathBuf> {
        project_dir.parent().filter(|p| p.file_name().is_some_and(|n| n == "characters")).and_then(|p| p.parent()).map(Path::to_path_buf)
    }
    fn settle(&self, link: &mut Link) -> Result<(), String> { link.ticks(45) }
    fn ask(&self, link: &mut Link, code: &str) -> Result<String, String> { link.tell(&format!("e {code}"), "<< ", 20).map(|t| t.trim().to_string()) }
    fn learn(&self, link: &mut Link) -> Result<(), String> { for code in LIVE_SCRIPT_SSF2 { self.ask(link, code)?; } Ok(()) }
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
        crate::ssf2_target::ssf2_label_in(&[project_dir.join("conversion_stats.json")], name).unwrap_or_else(|| name.to_string())
    }
    // (its grab is the control the session calls action)
    fn hold(&self, link: &mut Link, mask: u32) -> Result<(), String> {
        // (nothing held hands the fighter back to its own controller, and so to the keyboard)
        if mask == 0 { return self.ask(link, "if (p0 != null) p0.ControlSettings.peptideActive = false; 1").map(|_| ()); }
        let mask = if mask & 0x400 != 0 { (mask & !0x400) | 0x40 } else { mask };
        link.tell(&format!("hold {mask}"), "<< hold", 10).map(|_| ())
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
        Ok(())
    }
    fn volume(&self, link: &mut Link, volume: u8) -> Result<(), String> {
        self.ask(link, &format!("lookup(\"flash.media.SoundMixer\").soundTransform = new flash.media.SoundTransform({}); 1", f64::from(volume) / 100.0)).map(|_| ())
    }
    // (it runs half as many frames a second: the same stretch of time, then a pause)
    fn frames(&self, total: usize) -> usize { total / 2 + 22 }
    fn stride(&self) -> usize { 3 }
}

/// one of the two games up on the project, with a match configured for `target`: a game kept
/// from before is used where it can be (given what changed in place, or told to read the project
/// again), else one is started. `again`: a new match even when the one up is of this project as it is.
fn game_up(g: &dyn LiveGame, project: &Path, project_dir: &Path, target: &LiveTarget, again: bool, note: &mut dyn FnMut(&str)) -> Result<Link, String> {
    let dir = g.dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut spec = g.prepare(project, project_dir, target, &dir, note)?;
    // (or the one the project is tested on, where it sets one and is not a stage, or music played on Live's own)
    if !matches!(target, LiveTarget::Stage { .. } | LiveTarget::Music { .. }) {
        if let Some(stage) = crate::native_project::test_setup(project_dir).1 { spec.stage = stage; }
    }
    // a game kept from before that does not share its frames is ended, so the one started here does
    let tap = g.tap();
    if !tap.is_empty() && !dir.join("tapped").exists() { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    // a kept game on an older package takes what changed in place where it can, and is started again where it cannot
    if g.stale(&dir) {
        if let Some(p) = crate::session::live_pairing(&dir) { if p.engine_pid.is_none() || !g.refreshable(&dir) { crate::session::end_pairing(&p); } }
    }
    if g.keeps_pictures() && !holds(&dir, project, project_dir, &spec.cache_key) { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    // the injections go in as a game starts: one started with others than are on now is started again
    let injections = std::env::var("PEPTIDE_INJECTIONS").unwrap_or_default();
    if std::fs::read_to_string(dir.join("injections")).ok().as_deref() != Some(injections.as_str()) {
        if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); }
    }
    let kept = crate::session::live_pairing(&dir).filter(|p| p.engine_pid.is_some());
    let fresh = kept.is_none();
    // one that read the project before it was last saved is made to read it again
    let behind = kept.is_some() && g.behind(&dir, project, project_dir);
    // (what the match up holds: a new one is spawned when it is of something else)
    let match_key = format!("{}\n{}\n{}\n{}\n{}\n{}", spec.roster, spec.stage, spec.assist, spec.cache_key, project.display(), swap_said(&dir.join("swap")));
    let same = !again && !behind && std::fs::read_to_string(dir.join("match")).is_ok_and(|was| was == match_key);
    let mut link = match kept {
        Some(_) if same => Link::new(&dir, false),
        Some(_) => {
            let mut link = Link::new(&dir, false);
            if behind { g.forget(&mut link, project_dir)?; }
            link.tell(format!("spawn {} {} {}", spec.roster, spec.stage, spec.assist).trim_end(), g.launched(), 60)?;
            link
        }
        None => {
            note(g.starting());
            let _ = std::fs::remove_file(dir.join("out.log"));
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
        Err(e) => { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } return Err(format!("{e}: trying again starts the game on the new package")) }
    }
    g.read(&dir, project, project_dir, fresh, behind);
    if g.keeps_pictures() { now_holds(&dir, project, project_dir, &spec.cache_key); }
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
pub fn live_start(project: &Path, move_name: &str, selected_file: &str, note: &mut dyn FnMut(&str), said: Box<dyn Fn(&str, &str) + Send>) -> Result<Option<String>, String> {
    use std::sync::atomic::Ordering;
    let want = LIVE_WANT.fetch_add(1, Ordering::SeqCst) + 1;
    match live_begin(want, project, move_name, selected_file, note, said) {
        // (a start given up since has nobody to tell: its failure would be taken for that of the one asked for after it)
        Err(why) if LIVE_WANT.load(Ordering::SeqCst) != want => { eprintln!("live: a start given up on ended: {why}"); Ok(None) }
        done => done,
    }
}
fn live_begin(want: u64, project: &Path, move_name: &str, selected_file: &str, note: &mut dyn FnMut(&str), said: Box<dyn Fn(&str, &str) + Send>) -> Result<Option<String>, String> {
    use std::sync::atomic::Ordering;
    let cancelled = || LIVE_WANT.load(Ordering::SeqCst) != want;
    let mut emit = |m: &str| {
        if !cancelled() { note(m); }
    };
    if cancelled() { return Ok(None); }
    let project = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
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
    let run = LIVE_RUN.fetch_add(1, Ordering::SeqCst) + 1;
    // (before the wait for the start ahead of this one: that one may be waiting on the game itself)
    let using = InUse::new(&dir, cancelled);
    let one = GAME.lock().unwrap_or_else(|e| e.into_inner());
    if cancelled() { return Ok(None); }
    let mut link = game_up(g.as_ref(), &project, &project_dir, &target, true, &mut emit).inspect_err(|why| live_failed(&dir, why))?;
    if cancelled() { return Ok(None); }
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
    std::thread::spawn(move || {
        let _using = using;
        // (`want` too: Live can be left in the moment between the start's last look and this)
        let alive = || LIVE.load(Ordering::SeqCst) && LIVE_RUN.load(Ordering::SeqCst) == run && LIVE_WANT.load(Ordering::SeqCst) == want;
        let mut told = Told { hud: true, boxes: false, foe: 0, mask: 0, volume: None };
        // (a move is said to be refused only when two turns in a row are: the first turn of a match can fall in its countdown)
        let (mut refused, mut refusals) = (false, 0);
        // a recording: what its rollbacks have come to so far
        struct Rec { on: bool, rolls: u64, frames: u64, differs: Value }
        let mut rec = Rec { on: false, rolls: 0, frames: 0, differs: json!([]) };
        let take = |rec: &mut Rec, answer: &str| {
            if answer.is_empty() { return; }
            let r = rolled(answer);
            rec.rolls += 1;
            rec.frames += r["frames"].as_u64().unwrap_or(0);
            if let Some(why) = r.get("error") { rec.differs = json!([{ "who": Value::Null, "was": "", "now": why }]); }
            else if rec.differs.as_array().is_some_and(|d| d.is_empty()) && r["differs"].as_array().is_some_and(|d| !d.is_empty()) { rec.differs = r["differs"].clone(); }
        };
        let tell = |rec: &Rec, more: bool| json!({ "frames": rec.frames, "rolls": rec.rolls, "differs": rec.differs, "more": more }).to_string();
        // what the page asked to be run: now (`with_move` false), or with the move just begun; by hand, all of it
        let asked = |link: &mut Link, with_move: Option<bool>| -> Result<(), String> {
            loop {
                let next = LIVE_ASKED.lock().ok().and_then(|mut q| q.iter().position(|(_, m)| with_move.is_none_or(|w| w == *m)).map(|i| q.remove(i)));
                let Some((line, _)) = next else { return Ok(()) };
                let out = link.ask(&line)?;
                said("line", &json!({ "ask": line, "out": out }).to_string());
            }
        };
        // a recording asked for begins (or, in a game that cannot put a match back, is answered at once)
        let begin = |link: &mut Link, rec: &mut Rec| -> Result<bool, String> {
            if LIVE_REC.load(Ordering::SeqCst) != 1 { return Ok(false); }
            if !g.rolls() {
                LIVE_REC.store(0, Ordering::SeqCst);
                said("roll", &json!({ "error": "this game cannot put a match back, so there is nothing to roll back" }).to_string());
                return Ok(false);
            }
            if LIVE_REC.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst).is_err() { return Ok(false); }
            g.step(link)?;
            *rec = Rec { on: true, rolls: 0, frames: 0, differs: json!([]) };
            said("rec", "on");
            Ok(true)
        };
        while alive() {
            let turn = (|| -> Result<bool, String> {
                g.show(&mut link, &mut told)?;
                if LIVE_PLAY.load(Ordering::SeqCst) {
                    // played by hand: the game is told what is held as it changes, and nothing else moves the fighter
                    let mut since = 0;
                    while alive() && LIVE_PLAY.load(Ordering::SeqCst) {
                        g.show(&mut link, &mut told)?;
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
                        if begin(&mut link, &mut rec)? { since = 0; }
                        if rec.on && LIVE_REC.load(Ordering::SeqCst) == 3 {
                            let answer = g.end(&mut link)?;
                            take(&mut rec, &answer);
                            rec.on = false;
                            LIVE_REC.store(0, Ordering::SeqCst);
                            said("roll", &tell(&rec, false));
                        } else if rec.on && LIVE_ONLINE.load(Ordering::SeqCst) {
                            // a few frames, then back over them and on again, as an online match goes
                            link.ticks(2)?;
                            since += 2;
                            if since >= 6 {
                                since = 0;
                                let answer = g.step(&mut link)?;
                                take(&mut rec, &answer);
                                if rec.rolls.is_multiple_of(10) { said("roll", &tell(&rec, true)); }
                            }
                        } else {
                            // nothing to do until the page asks for something (or the loop is to end)
                            let _ = rx.recv_timeout(std::time::Duration::from_millis(250));
                            while rx.try_recv().is_ok() {}
                            link.still_there()?;
                        }
                    }
                    let keys: Vec<(u32, u32, bool)> = LIVE_KEYS.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                    for (code, location, _) in keys.into_iter().filter(|k| !k.2) { g.key(&mut link, code, location, false)?; }
                    if told.mask != 0 { g.hold(&mut link, 0)?; told.mask = 0; }
                    return Ok(true);
                }
                asked(&mut link, Some(false))?;
                g.place(&mut link, at, LIVE_FOE_DAMAGE.load(Ordering::SeqCst))?;
                let (on, watched, frames) = match &loop_mode {
                    LoopMode::Move { name, total, .. } => {
                        // a watch asked for goes in right behind the move, so that the move plays inside what is watched: the turn is the watch
                        let watch = LIVE_ASKED.lock().ok().and_then(|mut q| q.iter().position(|(_, m)| *m).map(|i| q.remove(i)));
                        match watch {
                            Some((line, _)) => {
                                let out = link.ask_after(Some(&format!("move {name}")), &line)?;
                                said("line", &json!({ "ask": line, "out": out }).to_string());
                                (true, true, 0)
                            }
                            None => (g.begin(&mut link, name, at)?, false, g.frames(*total)),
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
                    LoopMode::Hand => (true, false, 60),
                };
                // a recording begins with the move: nothing but the game touches the match until it ends
                begin(&mut link, &mut rec)?;
                // the rest of the turn, a few frames at a time, so the page is answered at once
                let mut left = if watched { 0 } else { frames };
                while left > 0 && alive() && !LIVE_PLAY.load(Ordering::SeqCst) {
                    let run = left.min(g.stride());
                    link.ticks(run)?;
                    left -= run;
                    g.show(&mut link, &mut told)?;
                    asked(&mut link, Some(false))?;
                    if rec.on && LIVE_ONLINE.load(Ordering::SeqCst) { let answer = g.step(&mut link)?; take(&mut rec, &answer); }
                    match LIVE_REC.load(Ordering::SeqCst) {
                        1 if !rec.on => break,
                        3 => break,
                        _ => {}
                    }
                }
                if rec.on {
                    let answer = g.end(&mut link)?;
                    take(&mut rec, &answer);
                    rec.on = false;
                    // a recording left running takes the next turn too: it ends only when asked to
                    let more = alive() && !LIVE_PLAY.load(Ordering::SeqCst) && LIVE_REC.compare_exchange(2, 1, Ordering::SeqCst, Ordering::SeqCst).is_ok();
                    if !more { LIVE_REC.store(0, Ordering::SeqCst); }
                    said("roll", &tell(&rec, more));
                    link.ticks(40)?;
                }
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
        // a recording the loop was stopped under leaves nothing saved behind it, and nothing is left held
        if rec.on { let _ = g.end(&mut link); said("roll", "{}"); }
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
    "tvIn = new haxe.ds.IntMap(); tvMe = 0; tvFoeM = 0; tvRe = false; tvHeld = false; tvPut = function(c, w) { var f = c.inputFeed; f._pressedControls.buttons = w & (-1 - c.m_heldControls.buttons); f._heldControls.buttons = w; }; 1",
    "tvKey = function(k, l, down) { var w = __Window.getInstance(); var kind = __Type.createEnum(__EventKind, down ? \"EKeyDown\" : \"EKeyUp\", null); if (l == 1 || l == 2) { var a = new __Event(kind); a.keyCode = k | (l == 1 ? 256 : 512); w.event(a); } var e = new __Event(kind); e.keyCode = k; w.event(e); return 1; }; 1",
    "match.addEventListener(MatchEvent.TICK_START, function(e) { var F = p0.match.elapsedFrames; var w = 0; if (tvRe) { w = tvIn.get(F); if (w == null) w = 0; tvPut(p0, w); } else { w = p0.inputFeed._heldControls.buttons; if (tvMe != 0) { w = w | tvMe; tvPut(p0, w); } tvIn.set(F, w); } var q = tvFoeM; if (q == 128 && F % 50 > 1) q = 0; if (p1 != null && p1 != p0) tvPut(p1, q); }, { persistent: true }); 1",
    "tvRoll = function() { var m = p0.match; var a = tvSum(); var to = m.elapsedFrames; m.popState(); tvRe = true; var k = 0; while (m.elapsedFrames < to && k < 3000) { m.processTick(); k++; } tvRe = false; return a + \"/\" + k + \"/\" + tvSum(); }; 1",
    "tvStep = function() { var r = tvHeld ? tvRoll() : \"\"; p0.match.pushState(); tvHeld = true; return r; }; tvEnd = function() { var r = tvHeld ? tvRoll() : \"\"; tvHeld = false; return r; }; 1",
];

/// what the Live loop has SSF2 learn: a key goes to the stage as the player's keyboard would send it, the game
/// told first that its window is the one in front (it reads no keys while it isn't)
const LIVE_SCRIPT_SSF2: &[&str] = &[
    "tvKey = function(k, l, down) { if (p0 == null) return 0; var s = p0.MC.stage; if (down) s.dispatchEvent(new flash.events.Event(\"activate\")); var t = (s.focus != null) ? s.focus : s; t.dispatchEvent(new flash.events.KeyboardEvent(down ? \"keyDown\" : \"keyUp\", true, false, 0, k, l)); return 1; }; 1",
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

/// which of the editor's games are in use (by their session's folder, once for each start or loop using it), whether
/// they are to be held while they are not, and the processes held now
struct Hold { using: Vec<PathBuf>, want: bool, held: Vec<u32> }
static HOLD: std::sync::Mutex<Hold> = std::sync::Mutex::new(Hold { using: Vec::new(), want: false, held: Vec::new() });
fn hold() -> std::sync::MutexGuard<'static, Hold> { HOLD.lock().unwrap_or_else(|e| e.into_inner()) }

impl Hold {
    /// the games to hold now, of these: none in use, and none at all until it is asked for or the other one is played
    fn idle<'a>(&self, all: &'a [PathBuf]) -> Vec<&'a PathBuf> {
        if !self.want && self.using.is_empty() { return Vec::new(); }
        all.iter().filter(|dir| !self.using.contains(dir)).collect()
    }
    fn settle(&mut self) {
        // (only by the app: a start from the command line ends at once, and could never let the game go again)
        if INSTANCE.get().is_none() { return; }
        for dir in self.idle(&[session_dir(), ssf2_dir()]) {
            let Some(pid) = crate::session::live_pairing(dir).and_then(|p| p.engine_pid) else { continue };
            // (once only: a process stopped twice has to be let go twice)
            if self.held.contains(&pid) { continue; }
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
        // (Live left since this start was asked for: what that asked stands)
        if !cancelled() { hold.want = false; }
        hold.let_go(&[dir.to_path_buf()]);
        InUse(dir.to_path_buf())
    }
}
impl Drop for InUse {
    fn drop(&mut self) {
        let mut hold = hold();
        if let Some(i) = hold.using.iter().position(|d| *d == self.0) { hold.using.remove(i); }
        if hold.want { hold.settle(); }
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
    fn a_reported_script_error_is_taken_apart() {
        let e = script_error("Script Interpret Error: sandbag:fall_loop:frame12:1:::Invalid function null (origin: sandbag:fall_loop:frame12)");
        assert_eq!(e["origin"], "sandbag:fall_loop:frame12");
        assert_eq!(e["line"], 1);
        assert_eq!(e["message"], "Invalid function null");
        let e = script_error("Script Interpret Error: hscript:2133: Unknown variable: foo (origin: hero)");
        assert_eq!((e["line"].as_u64(), e["message"].as_str(), e["origin"].as_str()), (Some(2133), Some("Unknown variable: foo"), Some("hero")));
        let e = script_error("playAnimation: this entity has no animation named uncrouch");
        assert_eq!((e["line"].as_u64(), e["message"].as_str()), (None, Some("playAnimation: this entity has no animation named uncrouch")));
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
    fn a_game_is_held_only_while_nothing_uses_it() {
        let all = [PathBuf::from("fm"), PathBuf::from("ssf2")];
        let mut hold = Hold { using: vec![], want: false, held: vec![] };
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

//! the trail viewer's engine render: the game itself draws a listed move's trail, and Peptide
//! only takes the pictures. a game is kept running in the background with the project's
//! pictures loaded (a match on the blank stage of `trail_stage`, its fighters stopped and
//! hidden: the match is only there so the game has loaded them). the project's trail scripts
//! are then run inside the game by `trail_harness.hsx`, against a stand-in match and a fighter
//! that is only a picture, so nothing moves or collides and any animation plays one frame at a
//! time. every picture, container, shader and filter is the game's own class, so a game update
//! needs nothing changed here.
//!
//! everything asked of the game goes through a session (`peptide session`) of its own, as
//! commands a person could type: script through the game's public script calls, and captures.

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// one captured frame: the picture around the fighter, and where in it the fighter stands.
pub struct Frame {
    pub frame: usize,
    pub png: Vec<u8>,
    pub foot: (u32, u32),
}

pub struct Render {
    pub frames: Vec<Frame>,
    /// what the scripts logged on the way, for the person looking
    pub notes: Vec<String>,
}

/// how much of the game's frame is kept around the fighter: left and right of it, above and below its feet
const AROUND: (i64, i64, i64, i64) = (170, 170, 200, 80);

/// the session this render keeps for itself, apart from one a person is driving.
pub fn session_dir() -> PathBuf {
    std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide").join("trail-session")
}

/// where the editor's game reads the project it tests: packed here, never into the project's
/// publish folders, so testing leaves what was exported as it was
pub fn test_packages() -> PathBuf { session_dir().with_file_name("test-packages") }

/// a project packed to test with, into `test_packages`
fn pack_for_test(project: &Path) -> Result<(), String> {
    crate::pack::pack(&["--project".to_string(), project.display().to_string(), "--test-root".to_string(), test_packages().display().to_string()])
        .map(|_| ()).map_err(|e| format!("packing {}: {e}", project.display()))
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
    let dir = session.map(Path::to_path_buf).unwrap_or_else(|| std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide").join("session"));
    let meta = std::fs::read_to_string(dir.join("meta")).map_err(|_| "no game session is running".to_string())?;
    let field = |k: &str| meta.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string));
    if !field("pid").and_then(|p| p.parse::<u32>().ok()).is_some_and(crate::session::pid_alive) { return Err("no game session is running".into()); }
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
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir()).join(".peptide");
    let mut seen: Vec<(String, usize, &str)> = Vec::new();
    for (folder, from) in [("session", "your game session"), ("trail-session", "the editor's Game view")] {
        let Ok(bytes) = std::fs::read(home.join(folder).join("out.log")) else { continue };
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

/// the session's two files: commands go in at the end of one, replies are read off the other.
struct Link {
    control: PathBuf,
    log: PathBuf,
    seen: u64,
    pending: String,
}

impl Link {
    /// starts reading where the log now ends (or from its start, for a session just made).
    fn new(dir: &Path, from_start: bool) -> Link {
        let log = dir.join("out.log");
        let seen = if from_start { 0 } else { std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0) };
        Link { control: dir.join("control"), log, seen, pending: String::new() }
    }

    /// the next line starting with `want`, less that start. the log is a file another process
    /// appends to, with nothing to wake a reader, so it is looked at again every few
    /// milliseconds: the wait is for the game's reply, never for a length of time.
    fn wait(&mut self, want: &str, secs: u64) -> Result<String, String> {
        let until = Instant::now() + Duration::from_secs(secs);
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
                let line = line.trim_end();
                if let Some(rest) = line.strip_prefix(want) { return Ok(rest.to_string()); }
                // a script that failed while something else was waited for is still a failure
                if let Some(why) = line.strip_prefix("<< E:ERR") { return Err(format!("the game's script stopped{why}")); }
                if line.contains("engine gone") || line.contains("the game ended") { return Err("the game stopped".into()); }
            }
            if Instant::now() > until { return Err(format!("the game gave no \"{}\" reply in {secs} seconds", want.trim())); }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn tell(&mut self, cmd: &str, want: &str, secs: u64) -> Result<String, String> {
        // what the log already holds answers earlier commands (a reply can be written there more
        // than once), so none of it is this command's: reading starts at the log's end
        self.seen = std::fs::metadata(&self.log).map(|m| m.len()).unwrap_or(self.seen);
        self.pending.clear();
        let mut f = std::fs::OpenOptions::new().append(true).open(&self.control).map_err(|e| format!("the session's command file: {e}"))?;
        writeln!(f, "{cmd}").map_err(|e| e.to_string())?;
        self.wait(want, secs)
    }

    /// script run in the game, where the match, the stage and the script calls are in reach.
    fn say(&mut self, code: &str) -> Result<String, String> { self.say_for(code, 30) }

    /// the same, for script that does a whole render before it answers.
    fn say_long(&mut self, code: &str) -> Result<String, String> { self.say_for(code, 180) }

    fn say_for(&mut self, code: &str, secs: u64) -> Result<String, String> {
        if code.len() >= 440 { return Err(format!("a line of {} letters is longer than the game takes", code.len())); }
        let reply = self.tell(&format!("e {code}"), "<< E:", secs)?;
        if reply.starts_with("ERR") { Err(format!("the game refused `{code}`: {reply}")) } else { Ok(reply.trim().to_string()) }
    }

    fn ticks(&mut self, frames: usize) -> Result<(), String> { self.tell(&format!("tick {frames}"), "<< TICK:", 30).map(|_| ()) }
}

/// the script run inside the game for a render, kept beside this file so it reads as what it is.
const HARNESS: &str = include_str!("trail_harness.hsx");
/// the script calls the trail scripts may name, handed to each of them by name. these are the
/// game's own public classes; one a script uses that is not listed stops the render with its name.
const SCRIPT_CALLS: &[&str] = &["Container", "Sprite", "SolidColorShader", "HsbcColorFilter", "CollisionBoxType", "MatchEvent", "CameraEvent",
    "VfxLayer", "VfxStats", "Random", "Engine", "Math", "Std"];

/// what the harness is told: the move's frames and boxes as the entity states them, where each
/// scripted object's script is, and the trail list as the project writes it.
fn harness_data(view: &Value, dir: &Path, project_dir: &Path, key: &str, edits: &Value) -> Result<String, String> {
    let text = |v: &str| serde_json::to_string(v).unwrap_or_default();
    let m = &view["moves"][key];
    // the animation's own name is what plays and what a trail is listed under (the key can be
    // `Entity::animation`, for one of an entity that is not the fighter's: no trail is its)
    let move_name = m["name"].as_str().unwrap_or(key);
    let listed = !key.contains("::") || edits["listed"].as_bool() == Some(true);
    let entity = m["entityId"].as_str().ok_or("the move's entity has no id")?;
    let start = view["run"]["start"].as_str().ok_or("the manifest declares no object for the settings script")?;
    // only the trails of this move: the others never draw while it plays, and each one listed
    // has its pictures made before anything is drawn, which is most of a render's time
    let mut entries: Vec<String> = view["entries"].as_array().into_iter().flatten().enumerate().filter(|(_, e)| listed && e["move"].as_str() == Some(move_name))
        .map(|(i, e)| edits["entries"][i.to_string()].as_str().or(e["text"].as_str()).unwrap_or("{}").to_string()).collect();
    // trails added in the viewer and not yet written into the list
    entries.extend(edits["added"].as_array().into_iter().flatten().filter(|a| listed && a["move"].as_str() == Some(move_name)).filter_map(|a| a["text"].as_str().map(str::to_string)));
    let defaults: Vec<String> = view["defaults"].as_array().into_iter().flatten()
        .filter_map(|d| Some(format!("{}: {}", d["key"].as_str()?, d["value"].as_str()?))).collect();
    let mut out = format!("data = {{ entity: {}, start: {}, move: {}, around: [{}, {}, {}, {}], moves: new haxe.ds.StringMap(), scripts: new haxe.ds.StringMap(), trails: [{}], defaults: {} }};\n",
        text(entity), text(start), text(move_name), AROUND.0, AROUND.1, AROUND.2, AROUND.3, entries.join(", "),
        if defaults.is_empty() { "null".to_string() } else { format!("{{ {} }}", defaults.join(", ")) });
    // a script is read from the project's own file, or from a copy holding an edit not yet saved
    for (id, rel) in view["run"]["paths"].as_object().into_iter().flatten() {
        let file = match edits["objects"][id].as_str() {
            Some(code) => { let f = dir.join(format!("edit_{id}.hx")); std::fs::write(&f, code).map_err(|e| e.to_string())?; f }
            None => project_dir.join(rel.as_str().unwrap_or("")),
        };
        out.push_str(&format!("data.scripts.set({}, {});\n", text(id), text(&file.display().to_string())));
    }
    let num = |v: &Value| v.as_f64().map_or("null".to_string(), |n| n.to_string());
    // boxes moved in the editor and not yet saved come along in place of the file's
    let raw = if edits["raw"].is_object() { &edits["raw"] } else { &m["raw"] };
    let tops_of = if edits["hurtTop"].is_array() { &edits["hurtTop"] } else { &m["hurtTop"] };
    let frames_in = edits["total"].as_u64().or(m["total"].as_u64()).unwrap_or(0);
    let kinds: Vec<String> = raw.as_object().into_iter().flatten().filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric())).map(|(kind, frames)| {
        let each: Vec<String> = frames.as_array().into_iter().flatten().map(|b| if b.is_null() { "null".to_string() } else {
            format!("{{ x: {}, y: {}, width: {}, height: {}, pivotX: {}, pivotY: {}, rotation: {} }}", num(&b["x"]), num(&b["y"]), num(&b["width"]), num(&b["height"]),
                num(&b["pivotX"]), num(&b["pivotY"]), num(&b["rotation"]))
        }).collect();
        format!("[CollisionBoxType.{kind}, [{}]]", each.join(", "))
    }).collect();
    let tops: Vec<String> = tops_of.as_array().into_iter().flatten().map(num).collect();
    out.push_str(&format!("data.moves.set({}, {{ total: {}, hurtTop: [{}], boxes: [{}] }});\n", text(move_name), frames_in, tops.join(", "), kinds.join(", ")));
    Ok(out)
}

/// the newest change to what the game holds of a project once a match has started (its pictures,
/// entities, colours and manifest: not its scripts, which the harness reads from their files).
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
/// under the fighter's id), so a game holding another package than this one's is started afresh.
fn holding(project: &Path, project_dir: &Path) -> String { format!("{}\n{}", project.display(), package_stamp(project_dir)) }
fn holds(dir: &Path, project: &Path, project_dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("holding")).is_ok_and(|h| h == holding(project, project_dir))
}
fn now_holds(dir: &Path, project: &Path, project_dir: &Path) { let _ = std::fs::write(dir.join("holding"), holding(project, project_dir)); }

/// a copy of the project with the page's unsaved entity changes written in (`batch`, as Save
/// sends it), so the game draws what the page shows rather than what is on disk
fn draft_project(project: &Path, batch: &[Value]) -> Result<PathBuf, String> {
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            let (src, dst) = (e.path(), to.join(e.file_name()));
            if src.is_dir() { copy(&src, &dst)?; } else { std::fs::copy(&src, &dst)?; }
        }
        Ok(())
    }
    let from = project.parent().ok_or("the project has no folder")?;
    let to = session_dir().join("draft").join(from.file_name().ok_or("the project has no folder")?);
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    // (the project file, what sits beside it, and its library: not whatever else the folder holds)
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let src = e.path();
        if src.is_file() { std::fs::copy(&src, to.join(e.file_name())).map_err(|e| e.to_string())?; }
    }
    copy(&from.join("library"), &to.join("library")).map_err(|e| format!("copying the project: {e}"))?;
    let file = to.join(project.file_name().ok_or("the project has no name")?);
    crate::trail_view::save(&file, &json!({ "batch": batch }))?;
    Ok(file)
}

/// what the running game has read of each project. it reads a package once, when a match first
/// uses it, so one that has changed since has to be forgotten (`forget`) before the next match
/// reads it again. kept beside the
/// session as `{ project: [pictures, everything] }` (the two stamps: a render is fed the scripts
/// from their files and needs only the pictures to be current, Live needs all of it).
fn game_read(dir: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(dir.join("read.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn stamps(project_dir: &Path) -> [u64; 2] {
    let mut all = 0;
    for e in walk(&project_dir.join("library")) {
        if let Ok(t) = e.metadata().and_then(|m| m.modified()) { all = all.max(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)); }
    }
    [package_stamp(project_dir), all]
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() { out.extend(walk(&path)); } else { out.push(path); }
    }
    out
}

/// true when the running game read this project before it changed (`which`: 0 its pictures, 1 any of it).
fn game_is_behind(dir: &Path, project: &Path, project_dir: &Path, which: usize) -> bool {
    game_read(dir).get(&project.display().to_string()).is_some_and(|was| was[which].as_u64() != Some(stamps(project_dir)[which]))
}

/// noted once a match has used the project: `fresh` when the game was started for it just now,
/// `again` when the game was made to read it anew.
fn game_has_read(dir: &Path, project: &Path, project_dir: &Path, fresh: bool, again: bool) {
    let mut read = if fresh { Default::default() } else { game_read(dir) };
    let key = project.display().to_string();
    if again { read.remove(&key); }
    read.entry(key).or_insert_with(|| json!(stamps(project_dir)));
    let _ = std::fs::write(dir.join("read.json"), Value::Object(read).to_string());
}

/// the game lets go of the project's package, so the next match that uses it reads it from disk
/// again (the match in play keeps what it holds until it ends).
fn forget(link: &mut Link, project_dir: &Path) -> Result<(), String> {
    let manifest: Value = std::fs::read_to_string(project_dir.join("library/manifest.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let Some(id) = manifest["resourceId"].as_str().filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')) else { return Ok(()) };
    link.say(&format!("var id = \"private::{id}\"; var r = __Loaded.getResourceByID(id); if (r != null) {{ __Loaded.poolHash.remove(id); __Loaded.pool.remove(r); }} 1")).map(|_| ())
}

/// the frames of one animation, drawn by the game with whatever trails are listed for it:
/// `first..=last` of it (counting from 1), then `after` more with it over, as a trail fades.
/// `edits` holds text not yet saved: `{ entries: { "<index>": text }, added: [{ move, text }], objects: { "<content id>": code } }`.
pub fn render(project: &Path, move_name: &str, first: usize, last: usize, after: usize, edits: &Value, note: &mut dyn FnMut(&str)) -> Result<Render, String> {
    let _one = GAME.lock().unwrap_or_else(|e| e.into_inner());
    render_now(project, move_name, first, last, after, edits, note)
}

/// the kept game is driven by one thing at a time: a render, or Live setting up its match (one asked
/// for while the other runs waits for it)
static GAME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn render_now(project: &Path, move_name: &str, first: usize, last: usize, after: usize, edits: &Value, note: &mut dyn FnMut(&str)) -> Result<Render, String> {
    let project = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
    // pictures changed on the page and not saved: the game draws a copy of the project with them in
    if let Some(batch) = edits["batch"].as_array().filter(|b| !b.is_empty()) {
        let draft = draft_project(&project, batch)?;
        let mut rest = edits.clone();
        if let Some(o) = rest.as_object_mut() { o.remove("batch"); }
        return render_now(&draft, move_name, first, last, after, &rest, note);
    }
    let project_dir = project.parent().ok_or("the project has no folder")?.to_path_buf();
    let move_name = move_name.to_string();
    // (PEPTIDE_TIMING=1: how long each part of a render took, said as it goes)
    let (clock, timing) = (Instant::now(), std::env::var_os("PEPTIDE_TIMING").is_some());
    let view = project_view(&project, &project_dir, &move_name)?;
    if timing { note(&format!("timing: project read by {} ms", clock.elapsed().as_millis())); }
    // a project native to SSF2 is drawn by SSF2, from its own package
    if crate::native_project::native_of(&project_dir) == crate::native_project::Native::Ssf2 {
        return render_ssf2(&project, &project_dir, &view, &move_name, first, last, after, note);
    }
    let fighter = fighter_of(&view, &project_dir).ok_or("the manifest declares no fighter to draw it")?;
    let total = edits["total"].as_u64().or(view["moves"][&move_name]["total"].as_u64()).unwrap_or(0) as usize;
    if total == 0 { return Err(format!("no animation named {move_name} was read")); }
    let (first, last) = (first.clamp(1, total), last.clamp(1, total));
    let dir = session_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // the game holds the project's pictures from when its match started: it is given them again
    // only when they have changed, or another project's fighter is up
    let stamp = format!("{}\n{}\n{}", fighter, project.display(), package_stamp(&project_dir));
    // (a game kept from before it was told where the tested packages are reads the published ones: it is started again)
    if !dir.join("tested").exists() { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    let live = crate::session::live_pairing(&dir).filter(|p| p.engine_pid.is_some());
    // (one holding another package's pictures is started afresh)
    if let Some(p) = live.as_ref().filter(|_| !holds(&dir, &project, &project_dir)) { crate::session::end_pairing(p); }
    let live = live.filter(|_| holds(&dir, &project, &project_dir));
    let behind = live.is_some() && game_is_behind(&dir, &project, &project_dir, 0);
    let fresh = live.is_none();
    let same = live.is_some() && std::fs::read_to_string(dir.join("loaded")).is_ok_and(|was| was == stamp);
    let mut link = if same { Link::new(&dir, false) } else {
        let pack = |p: &Path| crate::pack::pack(&["--project".to_string(), p.display().to_string()]).map(|_| ()).map_err(|e| format!("packing {}: {e}", p.display()));
        note("packing the project");
        pack_for_test(&project)?;
        pack(&crate::trail_stage::write(&dir).map_err(|e| e.to_string())?)?;
        let mut link = match live {
            Some(_) => {
                let mut link = Link::new(&dir, false);
                if behind { forget(&mut link, &project_dir)?; }
                link.tell(&format!("spawn {fighter} {}", crate::trail_stage::ID), "<< LAUNCHED", 60)?;
                link
            }
            None => {
                note("starting the game (about 20 seconds, the first time only)");
                let _ = std::fs::remove_file(dir.join("out.log"));
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let quiet = || std::fs::File::create(dir.join("session.out")).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
                // (where the game can share its frames, it does: the editor's live view shows them)
                let tap = crate::game_view::tap_env(&tap_file());
                let _ = if tap.is_empty() { std::fs::remove_file(dir.join("tapped")) } else { std::fs::write(dir.join("tapped"), "") };
                std::process::Command::new(exe)
                    .args(["session", "--char", &fighter, "--stage", crate::trail_stage::ID, "--no-overlay", "--dir"]).arg(&dir).envs(tap).envs(test_env()).envs([hidden_env()])
                    .stdin(std::process::Stdio::null()).stdout(quiet()).stderr(quiet())
                    .spawn().map_err(|e| format!("starting the session: {e}"))?;
                let _ = std::fs::write(dir.join("tested"), "");
                let mut link = Link::new(&dir, true);
                link.wait("<< LAUNCHED", 150)?;
                link
            }
        };
        link.wait("<< ANIM:", 60)?;
        // past the fighters' entrances; then they are stopped where they stand and taken off the
        // screen with their damage panels, so the camera rests and only the harness's picture shows
        link.tell("speed 8", "<< U:", 15)?;
        link.ticks(150)?;
        link.tell("speed 1", "<< U:", 15)?;
        link.say("for (c in match.getCharacters()) { c.forceStartHitstop(99999999, false); c.setAlpha(0); c.getDamageCounterContainer().alpha = 0; } 1")?;
        link.ticks(30)?;
        // what every render after this uses, kept in the game: a way to run a script file, and the script calls by name
        link.say("tvV = null; tvP = new hscript.Parser(); tvP.allowTypes = true; tvP.allowJSON = true; tvLoad = function(i, f) { return i.execute(tvP.parseString(__File.getBytes(f).toString())); }; 1")?;
        let pairs: Vec<String> = SCRIPT_CALLS.iter().map(|n| format!("[\"{n}\", {n}]")).collect();
        link.say(&format!("tvG = [{}]; 1", pairs.join(", ")))?;
        // and what a harness is given beside them (see the top of trail_harness.hsx)
        link.say("tvGive = function(i, at) { var v = i.variables; for (g in tvG) { v.set(g[0], g[1]); } for (g in [[\"globals\", tvG], [\"real\", match], [\"stage\", stage], \
                  [\"fighter\", match.getCharacters()[0]], [\"load\", tvLoad], [\"me\", i], [\"layer\", __drawLayer], [\"files\", __File], [\"folder\", at]]) { v.set(g[0], g[1]); } return v; }; 1")?;
        std::fs::write(dir.join("loaded"), &stamp).map_err(|e| e.to_string())?;
        now_holds(&dir, &project, &project_dir);
        game_has_read(&dir, &project, &project_dir, fresh, behind);
        link
    };

    // the harness, fresh each time, and the whole render as one request: the last one's drawings
    // come off, the scripts load anew, and the game steps through the frames and writes each
    // picture itself, into this folder
    if timing { note(&format!("timing: game ready by {} ms", clock.elapsed().as_millis())); }
    note("drawing");
    let after = if last == total { after } else { 0 };
    let data = format!("{}data.first = {first}; data.last = {last}; data.after = {after};\n", harness_data(&view, &dir, &project_dir, &move_name, edits)?);
    std::fs::write(dir.join("harness.hsx"), HARNESS).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("data.hsx"), data).map_err(|e| e.to_string())?;
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("frame_"))) {
        let _ = std::fs::remove_file(old);
    }
    let folder = serde_json::to_string(&dir.display().to_string()).unwrap_or_default();
    let reply = link.say_long(&format!("try {{ tvV.get(\"stop\")(); }} catch (e:Dynamic) {{ }} tvH = new hscript.Interp(); tvV = tvGive(tvH, {folder}); \
        tvLoad(tvH, {folder} + \"/harness.hsx\"); tvV.get(\"film\")()"))?;
    if timing { note(&format!("timing: frames drawn by {} ms", clock.elapsed().as_millis())); }
    let mut parts = reply.splitn(3, '|');
    let made: usize = parts.next().and_then(|n| n.trim().parse().ok()).ok_or_else(|| format!("the game answered \"{reply}\""))?;
    let foot: Vec<u32> = parts.next().unwrap_or("").split(',').filter_map(|v| v.trim().parse().ok()).collect();
    if foot.len() != 2 { return Err("where the fighter stands in the pictures was not read".into()); }
    let notes: Vec<String> = parts.next().map(str::trim).filter(|n| !n.is_empty()).map(|n| vec![n.to_string()]).unwrap_or_default();
    let mut frames = Vec::new();
    for frame in first..=last + after {
        let png = std::fs::read(dir.join(format!("frame_{frame}.png"))).map_err(|e| format!("the picture of frame {frame}: {e}"))?;
        frames.push(Frame { frame, png, foot: (foot[0], foot[1]) });
    }
    if timing { note(&format!("timing: pictures read by {} ms", clock.elapsed().as_millis())); }
    if frames.len() != made { return Err(format!("the game drew {made} pictures and {} were found", frames.len())); }
    Ok(Render { frames, notes })
}

/// the fighter a project is drawn and played as: the one whose script lists the trails, else the
/// first character the manifest declares.
fn fighter_of(view: &Value, project_dir: &Path) -> Option<String> {
    view["run"]["fighter"].as_str().map(str::to_string).or_else(|| {
        let m: Value = std::fs::read_to_string(project_dir.join("library/manifest.json")).ok().and_then(|t| serde_json::from_str(&t).ok())?;
        m["content"].as_array()?.iter().find(|c| c["type"] == "character").and_then(|c| c["id"].as_str().map(str::to_string))
    })
}

/// the id a project's entity file of that name declares, wherever in the library it is kept
fn entity_id(dir: &Path, stem: &str) -> Option<String> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() { if let Some(id) = entity_id(&p, stem) { return Some(id) } continue }
        if p.extension().is_some_and(|x| x == "entity") && p.file_stem().is_some_and(|n| n.to_string_lossy() == stem) {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
            return v["id"].as_str().map(str::to_string);
        }
    }
    None
}

/// the frames of one animation of a project native to SSF2, drawn by SSF2: its fighter posed on each
/// frame of the clip the animation is in its package (where the import recorded it) and drawn alone,
/// in the colours its art is stored in (the page dresses it as it dresses the project's pictures). each frame of the package's is two of the project's, as the
/// import made them; `after` more hold the last.
#[allow(clippy::too_many_arguments)]
fn render_ssf2(project: &Path, project_dir: &Path, view: &Value, move_name: &str, first: usize, last: usize, after: usize, note: &mut dyn FnMut(&str)) -> Result<Render, String> {
    use std::sync::atomic::Ordering;
    let g = Ssf2;
    let full = view["moves"][move_name]["name"].as_str().unwrap_or(move_name).to_string();
    let total = view["moves"][move_name]["total"].as_u64().unwrap_or(0) as usize;
    if total == 0 { return Err(format!("no animation named {move_name} was read")); }
    let home = fighter_of(view, project_dir).ok_or("the manifest declares no fighter to draw it")?;
    // the game poses its fighter: another object's animation is drawn in Draft
    if let Some((entity, _)) = move_name.split_once("::") {
        if entity_id(&project_dir.join("library"), entity).is_some_and(|id| !id.eq_ignore_ascii_case(&home)) {
            return Err(format!("Game draws {home}'s own animations in SSF2: {entity} is drawn in Draft"));
        }
    }
    let (fighter, name) = g.cast(&home, &full);
    let record: Value = std::fs::read_to_string(project_dir.join("conversion_stats.json")).ok().and_then(|t| serde_json::from_str(&t).ok())
        .ok_or("the import's record of the package's animations (conversion_stats.json) is not beside the project")?;
    let ranges = record["clip_frames"].as_object().ok_or("this project was imported before Peptide kept where each animation's frames are in the package: import it again")?;
    let r = ranges.get(&name).or_else(|| ranges.get(&full)).ok_or_else(|| format!("the import kept no frames in the package for {move_name}"))?;
    let clip = r["clip"].as_str().unwrap_or("");
    let plain = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !plain(&fighter) || !plain(clip) { return Err(format!("{full} is not a name the game can be asked for")); }
    let (from, to, head) = (r["from"].as_u64().unwrap_or(0), r["to"].as_i64().unwrap_or(-1), r["head"].as_u64().unwrap_or(0));
    // (the game is drawn from here, not played: Live stands aside)
    LIVE.store(false, Ordering::SeqCst);
    LIVE_RUN.fetch_add(1, Ordering::SeqCst);
    let mut link = game_up(&g, project, project_dir, &fighter, false, note)?;
    note("drawing");
    let dir = g.dir();
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("frame_"))) {
        let _ = std::fs::remove_file(old);
    }
    let folder = serde_json::to_string(&dir.display().to_string()).unwrap_or_default();
    let end = if last >= total { total + after } else { last };
    // frame f of the project's is the package's (f - 1) / 2 of the slice, then of the frames added from
    // the clip's start (the slice begins after them); the fighter's own clip holds the animation in `stance`
    let code = format!("var mc = p0.MC; mc.gotoAndStop(\"{clip}\"); var st = mc.getChildByName(\"stance\"); if (st == null) st = mc; \
        var to = {to} < 0 ? st.totalFrames : {to}; var n = to - {from}; var out = \"\"; \
        for (f in {first}...{end} + 1) {{ var k = Math.floor((Math.min(f, {total}) - 1) / 2); \
        var at = k < n ? {from} + k : {from} - {head} + (k - n); \
        st.gotoAndStop(at + 1); var b = mc.getBounds(mc); var x0 = Math.floor(b.x) - 1; var y0 = Math.floor(b.y) - 1; \
        var bd = new flash.display.BitmapData(Math.max(1, Math.ceil(b.x + b.width) - x0 + 1), Math.max(1, Math.ceil(b.y + b.height) - y0 + 1), true, 0); \
        var m = new flash.geom.Matrix(); m.translate(-x0, -y0); bd.draw(mc, m); var fs = new flash.filesystem.FileStream(); \
        fs.open(new flash.filesystem.File({folder} + \"/frame_\" + f + \".png\"), \"write\"); fs.writeBytes(bd.encode(bd.rect, new flash.display.PNGEncoderOptions())); fs.close(); \
        out += (-x0) + \",\" + (-y0) + \";\"; }} out");
    let reply = g.ask(&mut link, &code)?;
    let feet: Vec<(u32, u32)> = reply.split(';').filter(|t| !t.is_empty()).filter_map(|t| {
        let (x, y) = t.split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    }).collect();
    if feet.len() != end + 1 - first { return Err(format!("the game answered \"{}\"", reply.chars().take(200).collect::<String>())); }
    let mut frames = Vec::new();
    for (frame, foot) in (first..=end).zip(feet) {
        let png = std::fs::read(dir.join(format!("frame_{frame}.png"))).map_err(|e| format!("the picture of frame {frame}: {e}"))?;
        frames.push(Frame { frame, png, foot });
    }
    Ok(Render { frames, notes: Vec::new() })
}

/// what was read of the project for a move, kept until something in its library changes: a
/// render asks for it every time, and reading a large project again is a second or two.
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
/// wakes the loop while it waits for something to be asked of it
static LIVE_WAKE: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>> = std::sync::Mutex::new(None);

fn live_wake() { if let Ok(tx) = LIVE_WAKE.lock() { if let Some(tx) = tx.as_ref() { let _ = tx.send(()); } } }

/// the options of the Live game, from the page: `{ hud, boxes, foe: "stand" | "shield" | "jump" | "crouch", damage, online }`.
/// what is not named stays as it is.
pub fn live_options(o: &Value) {
    use std::sync::atomic::Ordering::SeqCst;
    if let Some(v) = o["hud"].as_bool() { LIVE_HUD.store(v, SeqCst); }
    if let Some(v) = o["boxes"].as_bool() { LIVE_BOXES.store(v, SeqCst); }
    if let Some(v) = o["online"].as_bool() { LIVE_ONLINE.store(v, SeqCst); }
    if let Some(v) = o["damage"].as_u64() { LIVE_FOE_DAMAGE.store(v.min(999) as u32, SeqCst); }
    if let Some(v) = o["foe"].as_str() { LIVE_FOE.store(match v { "shield" => 1, "jump" => 2, "crouch" => 3, _ => 0 }, SeqCst); }
    live_wake();
}

/// the fighter is played by hand from here on (or goes back to its loop).
pub fn live_by_hand(on: bool) {
    LIVE_PLAY.store(on, std::sync::atomic::Ordering::SeqCst);
    if !on { LIVE_MASK.store(0, std::sync::atomic::Ordering::SeqCst); }
    live_wake();
}

/// the controls held for the fighter played by hand, as the session's own mask of them.
pub fn live_hold(mask: u32) { LIVE_MASK.store(mask, std::sync::atomic::Ordering::SeqCst); live_wake(); }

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
struct Told { hud: bool, boxes: bool, foe: u8, mask: u32 }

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
    /// who plays there and what the move is called: `(fighter, move)`
    fn cast(&self, home: &str, full: &str) -> (String, String) { (home.to_string(), full.to_string()) }
    /// what has to be on disk before a match (its packages), and the stage it plays on
    fn prepare(&self, project: &Path, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<String, String>;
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
    /// the page's options, where the game has them
    fn show(&self, _link: &mut Link, _told: &mut Told) -> Result<(), String> { Ok(()) }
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
fn live_game(name: &str) -> Box<dyn LiveGame> {
    match name { "ssf2" => Box::new(Ssf2), _ => Box::new(Fraymakers) }
}

impl LiveGame for Fraymakers {
    fn dir(&self) -> PathBuf { session_dir() }
    fn tap(&self) -> Vec<(&'static str, std::ffi::OsString)> { crate::game_view::tap_env(&tap_file()) }
    fn session(&self) -> Vec<&'static str> { vec!["session", "--no-overlay"] }
    fn env(&self, _dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> { let mut e = test_env(); e.push(hidden_env()); e }
    // (a game kept from before it was told where the tested packages are reads the published ones)
    fn stale(&self, dir: &Path) -> bool { !dir.join("tested").exists() }
    fn keeps_pictures(&self) -> bool { true }
    fn started(&self, dir: &Path) { let _ = std::fs::write(dir.join("tested"), ""); }
    fn launched(&self) -> &'static str { "<< LAUNCHED" }
    fn starting(&self) -> &'static str { "starting the game (about 20 seconds, the first time only)" }
    fn prepare(&self, project: &Path, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<String, String> {
        let pack = |p: &Path| crate::pack::pack(&["--project".to_string(), p.display().to_string()]).map(|_| ()).map_err(|e| format!("packing {}: {e}", p.display()));
        note("packing the project");
        pack_for_test(project)?;
        pack(&crate::trail_stage::write_live(dir).map_err(|e| e.to_string())?)?;
        let _ = std::fs::remove_file(dir.join("loaded"));       // (a render after this prepares the game afresh)
        Ok(crate::trail_stage::LIVE_ID.to_string())
    }
    fn behind(&self, dir: &Path, project: &Path, project_dir: &Path) -> bool { game_is_behind(dir, project, project_dir, 1) }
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
        Ok(())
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
    fn dir(&self) -> PathBuf { ssf2_dir() }
    fn tap(&self) -> Vec<(&'static str, std::ffi::OsString)> { crate::game_view::tap_env_ssf2(&ssf2_tap_file()) }
    fn session(&self) -> Vec<&'static str> { vec!["ssf2", "session", "--no-overlay"] }
    fn launched(&self) -> &'static str { "<< spawn" }
    fn starting(&self) -> &'static str { "starting SSF2 (about 15 seconds, the first time only)" }
    // a move of another form the project holds is that form's own fighter there, under its own name
    fn cast(&self, home: &str, full: &str) -> (String, String) {
        match full.split_once("__") { Some((form, rest)) if !form.is_empty() => (form.to_string(), rest.to_string()), _ => (home.to_string(), full.to_string()) }
    }
    // a project native to SSF2 plays as its own package, in the slot of the game's copy of that fighter
    fn prepare(&self, project: &Path, dir: &Path, note: &mut dyn FnMut(&str)) -> Result<String, String> {
        let project_dir = project.parent().ok_or("the project has no folder")?;
        let swap = dir.join("swap");
        if crate::native_project::native_of(project_dir) == crate::native_project::Native::Ssf2 {
            note("building the package");
            let built = crate::native_project::for_ssf2(project).map_err(|e| format!("building the package: {e:#}"))?;
            let fighters = crate::native_project::fighters_of(project_dir);
            let said = crate::ssf2::live_swap(&built.path, built.costumes.as_deref(), &fighters, dir).map_err(|e| format!("{e:#}"))?;
            std::fs::write(&swap, said).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("fighters"), fighters.join("\n")).map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&swap);
        }
        Ok("finaldestination".to_string())
    }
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
    fn place_now(&self, link: &mut Link) -> Result<(f64, f64), String> {
        let mut read = |code: &str| -> Result<f64, String> { let t = self.ask(link, code)?; t.parse::<f64>().map_err(|_| format!("the game answered {t}")) };
        Ok((read("p0.X")?, read("p0.Y")?))
    }
    fn place(&self, link: &mut Link, at: (f64, f64), damage: u32) -> Result<(), String> {
        for code in [format!("p0.X = {}", at.0), format!("p0.Y = {}", at.1), format!("p1.X = {}", at.0 + 46.0), format!("p1.Y = {}", at.1), "p0.faceRight()".to_string(), "p1.faceLeft()".to_string()] { self.ask(link, &code)?; }
        link.tell(&format!("dmg p1 {damage}"), "<< ", 10)?;
        link.ticks(6)
    }
    fn begin(&self, link: &mut Link, name: &str, _at: (f64, f64)) -> Result<bool, String> {
        Ok(link.tell(&format!("move {name}"), "<< MOVE:", 15)?.trim_end().ends_with("ok"))
    }
    // (a move is started there as an attack: standing, walking and the like are its fighter's own, played from the controls)
    fn refused(&self, name: &str) -> String { format!("SSF2 won't start {name} on its own: play it by hand") }
    // (a project converted from SSF2 records, beside it, the name each of its animations had there)
    fn spell(&self, project_dir: &Path, name: &str) -> String {
        crate::ssf2_target::ssf2_label_in(&[project_dir.join("conversion_stats.json")], name).unwrap_or_else(|| name.to_string())
    }
    // (its grab is the control the session calls action)
    fn hold(&self, link: &mut Link, mask: u32) -> Result<(), String> {
        let mask = if mask & 0x400 != 0 { (mask & !0x400) | 0x40 } else { mask };
        link.tell(&format!("hold {mask}"), "<< hold", 10).map(|_| ())
    }
    fn show(&self, link: &mut Link, told: &mut Told) -> Result<(), String> {
        use std::sync::atomic::Ordering;
        let hud = LIVE_HUD.load(Ordering::SeqCst);
        if hud != told.hud {
            for who in ["p0", "p1"] { self.ask(link, &format!("{who}.HealthBox.visible = {hud}"))?; }
            told.hud = hud;
        }
        Ok(())
    }
    // (it runs half as many frames a second: the same stretch of time, then a pause)
    fn frames(&self, total: usize) -> usize { total / 2 + 22 }
    fn stride(&self) -> usize { 3 }
}

/// one of the two games up on the project, with a match of its fighter against itself: a game kept
/// from before is used where it can be (given what changed in place, or told to read the project
/// again), else one is started. `again`: a new match even when the one up is of this project as it is.
fn game_up(g: &dyn LiveGame, project: &Path, project_dir: &Path, fighter: &str, again: bool, note: &mut dyn FnMut(&str)) -> Result<Link, String> {
    let dir = g.dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stage = g.prepare(project, &dir, note)?;
    // a game kept from before that does not share its frames is ended, so the one started here does
    let tap = g.tap();
    if !tap.is_empty() && !dir.join("tapped").exists() { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    // a kept game on an older package takes what changed in place where it can, and is started again where it cannot
    if g.stale(&dir) {
        if let Some(p) = crate::session::live_pairing(&dir) { if p.engine_pid.is_none() || !g.refreshable(&dir) { crate::session::end_pairing(&p); } }
    }
    if g.keeps_pictures() && !holds(&dir, project, project_dir) { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } }
    let kept = crate::session::live_pairing(&dir).filter(|p| p.engine_pid.is_some());
    let fresh = kept.is_none();
    // one that read the project before it was last saved is made to read it again
    let behind = kept.is_some() && g.behind(&dir, project, project_dir);
    let roster = format!("{fighter},{fighter}");
    // (what the match up holds: a new one is spawned when it is of something else)
    let holds = format!("{roster}\n{}\n{}", project.display(), swap_said(&dir.join("swap")));
    let same = !again && !behind && std::fs::read_to_string(dir.join("match")).is_ok_and(|was| was == holds);
    let mut link = match kept {
        Some(_) if same => Link::new(&dir, false),
        Some(_) => { let mut link = Link::new(&dir, false); if behind { g.forget(&mut link, project_dir)?; } link.tell(&format!("spawn {roster} {stage}"), g.launched(), 60)?; link }
        None => {
            note(g.starting());
            let _ = std::fs::remove_file(dir.join("out.log"));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quiet = || std::fs::File::create(dir.join("session.out")).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
            let _ = if tap.is_empty() { std::fs::remove_file(dir.join("tapped")) } else { std::fs::write(dir.join("tapped"), "") };
            let mut start = std::process::Command::new(exe);
            start.args(g.session()).args(["--char", &roster, "--stage", &stage, "--dir"]).arg(&dir).envs(tap).envs(g.env(&dir))
                .stdin(std::process::Stdio::null()).stdout(quiet()).stderr(quiet());
            if let Some(root) = g.root(project_dir) { start.current_dir(root); }
            start.spawn().map_err(|e| format!("starting the session: {e}"))?;
            g.started(&dir);
            let mut link = Link::new(&dir, true);
            link.wait(g.launched(), 150)?;
            link
        }
    };
    if !same { g.settle(&mut link)?; }
    match g.refresh(&mut link, &dir) {
        Ok(true) => note("the project's changes put into the running game"),
        Ok(false) => {}
        // (the next start begins the game on the new package)
        Err(e) => { if let Some(p) = crate::session::live_pairing(&dir) { crate::session::end_pairing(&p); } return Err(format!("{e}: trying again starts the game on the new package")) }
    }
    g.read(&dir, project, project_dir, fresh, behind);
    if g.keeps_pictures() { now_holds(&dir, project, project_dir); }
    let _ = std::fs::write(dir.join("match"), holds);
    Ok(link)
}

/// the open animation played for real, over and over, in one of the two games: the project as it
/// is on disk (in SSF2, the fighter it was converted from), with the game's physics on a stage of
/// its own and a second fighter stood in front to be hit. the game is left running the loop until
/// `live_stop` (or another `live_start`).
pub fn live_start(project: &Path, move_name: &str, game: &str, note: &mut dyn FnMut(&str), said: Box<dyn Fn(&str, &str) + Send>) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    let g = live_game(game);
    let project = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
    let project_dir = project.parent().ok_or("the project has no folder")?.to_path_buf();
    let view = project_view(&project, &project_dir, move_name)?;
    let full = view["moves"][move_name]["name"].as_str().unwrap_or(move_name).to_string();
    let total = view["moves"][move_name]["total"].as_u64().unwrap_or(0) as usize;
    if total == 0 { return Err(format!("no animation named {move_name} was read")); }
    let home = fighter_of(&view, &project_dir).ok_or("the manifest declares no fighter to play it")?;
    let (fighter, name) = g.cast(&home, &full);
    let (shown, name) = (move_name.to_string(), g.spell(&project_dir, &name));
    let plain = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !plain(&fighter) || !plain(&name) { return Err(format!("{full} is not a name the game can be asked for")); }
    let dir = g.dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    LIVE.store(false, Ordering::SeqCst);
    LIVE_REC.store(0, Ordering::SeqCst);
    let run = LIVE_RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let one = GAME.lock().unwrap_or_else(|e| e.into_inner());
    let mut link = game_up(g.as_ref(), &project, &project_dir, &fighter, true, note)?;
    // where the two stand at the start of every turn: the second a little in front of the first
    let at = g.place_now(&mut link)?;
    g.learn(&mut link)?;
    drop(one);
    note("playing");
    LIVE.store(true, Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    if let Ok(mut wake) = LIVE_WAKE.lock() { *wake = Some(tx); }
    std::thread::spawn(move || {
        let alive = || LIVE.load(Ordering::SeqCst) && LIVE_RUN.load(Ordering::SeqCst) == run;
        let mut told = Told { hud: true, boxes: false, foe: 0, mask: 0 };
        let mut refused = false;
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
                        let mask = LIVE_MASK.load(Ordering::SeqCst);
                        if mask != told.mask { g.hold(&mut link, mask)?; told.mask = mask; }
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
                        }
                    }
                    if told.mask != 0 { g.hold(&mut link, 0)?; told.mask = 0; }
                    return Ok(true);
                }
                g.place(&mut link, at, LIVE_FOE_DAMAGE.load(Ordering::SeqCst))?;
                let on = g.begin(&mut link, &name, at)?;
                // a recording begins with the move: nothing but the game touches the match until it ends
                begin(&mut link, &mut rec)?;
                // the rest of the turn, a few frames at a time, so the page is answered at once
                let mut left = g.frames(total);
                while left > 0 && alive() && !LIVE_PLAY.load(Ordering::SeqCst) {
                    let run = left.min(g.stride());
                    link.ticks(run)?;
                    left -= run;
                    g.show(&mut link, &mut told)?;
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
                Ok(true) => { if refused { refused = false; said("note", ""); } }
                Ok(false) => { if !refused && alive() { refused = true; said("note", &g.refused(&shown)); } }
                Err(_) => break,
            }
        }
        // a recording the loop was stopped under leaves nothing saved behind it, and nothing is left held
        if rec.on { let _ = g.end(&mut link); said("roll", "{}"); }
        let _ = g.hold(&mut link, 0);
        if LIVE_REC.load(Ordering::SeqCst) != 0 && LIVE_RUN.load(Ordering::SeqCst) == run { LIVE_REC.store(0, Ordering::SeqCst); }
    });
    Ok(format!("{}|{}", at.0, at.1))
}

/// what the Live loop has the game learn as a match starts. the match's state in a line; the
/// controls held each frame for the fighter and the one in front of it, written at the start of
/// every frame and kept by frame, so that frames played again are given what they were given
/// first; and a rollback: back to the state saved, forward again to where the match was.
const LIVE_SCRIPT: &[&str] = &[
    "tvSum = function() { var s = \"\"; for (c in match.getCharacters()) s += c.getAnimation() + \",\" + c.getCurrentFrame() + \",\" + Math.round(c.getX() * 100) / 100 + \",\" + Math.round(c.getY() * 100) / 100 + \",\" + c.getDamage() + \";\"; return s + match.getProjectiles().length; }; 1",
    "tvIn = new haxe.ds.IntMap(); tvMe = 0; tvFoeM = 0; tvRe = false; tvHeld = false; tvPut = function(c, w) { var f = c.inputFeed; f._pressedControls.buttons = w & (-1 - c.m_heldControls.buttons); f._heldControls.buttons = w; }; 1",
    "match.addEventListener(MatchEvent.TICK_START, function(e) { var F = p0.match.elapsedFrames; var w = tvMe; if (tvRe) { w = tvIn.get(F); if (w == null) w = 0; } else tvIn.set(F, w); tvPut(p0, w); var q = tvFoeM; if (q == 128 && F % 50 > 1) q = 0; if (p1 != null && p1 != p0) tvPut(p1, q); }, { persistent: true }); 1",
    "tvRoll = function() { var m = p0.match; var a = tvSum(); var to = m.elapsedFrames; m.popState(); tvRe = true; var k = 0; while (m.elapsedFrames < to && k < 3000) { m.processTick(); k++; } tvRe = false; return a + \"/\" + k + \"/\" + tvSum(); }; 1",
    "tvStep = function() { var r = tvHeld ? tvRoll() : \"\"; p0.match.pushState(); tvHeld = true; return r; }; tvEnd = function() { var r = tvHeld ? tvRoll() : \"\"; tvHeld = false; return r; }; 1",
];

/// the loop stops (the game is left as it is: a render after this prepares it afresh).
pub fn live_stop() -> bool { LIVE.swap(false, std::sync::atomic::Ordering::SeqCst) }

/// ends the game kept for these renders, if one is running.
pub fn stop() -> bool {
    LIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    let ssf2 = crate::session::live_pairing(&ssf2_dir()).map(|p| crate::session::end_pairing(&p)).is_some();
    match crate::session::live_pairing(&session_dir()) {
        Some(p) => { crate::session::end_pairing(&p); true }
        None => ssf2,
    }
}

/// `peptide trail-render <project.fraytools> <entry> [first last] [--out <dir>]`, or `--stop`.
pub fn cli(args: &[String]) -> std::io::Result<()> {
    if args.iter().any(|a| a == "--stop") {
        println!("{}", if stop() { "stopped the game kept for trail renders" } else { "no game is kept for trail renders" });
        return Ok(());
    }
    let plain: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let out_dir = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // what follows a flag is that flag's, not a frame or a project
    let taken: Vec<&String> = args.iter().enumerate().filter(|(i, _)| *i > 0 && args[i - 1].starts_with("--")).map(|(_, a)| a).collect();
    let plain: Vec<&String> = plain.into_iter().filter(|a| !taken.iter().any(|t| std::ptr::eq(*t, *a))).collect();
    let (Some(project), Some(which)) = (plain.first(), plain.get(1)) else {
        eprintln!("usage: peptide trail-render <project.fraytools> <entry, from 0 | animation> [first last] [--after <frames>] [--edits <file.json>] [--out <dir>] | --stop\n\
                   the game draws that trail's move, frame by frame, and the frames are written as PNGs.");
        return Ok(());
    };
    let first = plain.get(2).and_then(|v| v.parse().ok()).unwrap_or(1);
    let last = plain.get(3).and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let after = args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(0);
    // text not yet saved, as the viewer sends it: a JSON file of { entries: { "<index>": text }, objects: { "<id>": code } }
    let edits_file = args.iter().position(|a| a == "--edits").and_then(|i| args.get(i + 1));
    let edits = edits_file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let started = Instant::now();
    // a number is a trail in the list, by its place; anything else is an animation's name
    let move_name = match which.parse::<usize>() {
        Ok(entry) => {
            let view: Value = crate::trail_view::view(Path::new(project.as_str()), false, &[]).ok().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(Value::Null);
            match view["entries"][entry]["move"].as_str() { Some(m) => m.to_string(), None => { eprintln!("trail-render: the project lists no trail {entry}"); return Ok(()); } }
        }
        Err(_) => which.to_string(),
    };
    match render(Path::new(project.as_str()), &move_name, first, last, after, &edits, &mut |n| eprintln!("trail-render: {n}")) {
        Ok(r) => {
            let out = out_dir.unwrap_or_else(|| PathBuf::from("."));
            std::fs::create_dir_all(&out)?;
            for f in &r.frames { std::fs::write(out.join(format!("frame_{:03}.png", f.frame)), &f.png)?; }
            for n in &r.notes { println!("{n}"); }
            println!("{} frames in {:.1}s, in {}", r.frames.len(), started.elapsed().as_secs_f64(), out.display());
        }
        Err(e) => eprintln!("trail-render: {e}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_harness_is_told_the_move_the_scripts_and_the_list() {
        let view = serde_json::json!({
            "entries": [{ "move": "swing", "text": "{ move: \"swing\", mode: \"ARC\" }" }, { "move": "other", "text": "{ move: \"other\" }" },
                { "move": "swing", "text": "{ move: \"swing\", frames: [1, 2] }" }],
            "defaults": [{ "key": "backBox", "value": "CollisionBoxType.CUSTOMC" }],
            "run": { "start": "trail", "paths": { "trail": "library/scripts/Trail/Settings.hx" } },
            "moves": { "swing": { "entityId": "hero", "total": 2, "hurtTop": [-40.5, null],
                "raw": { "CUSTOMB": [null, { "x": 1.0, "y": 2.0, "width": 20.0, "height": 4.0, "pivotX": 10.0, "pivotY": 2.0, "rotation": 90.0 }] } } },
        });
        let dir = std::env::temp_dir();
        let edits = serde_json::json!({ "entries": { "1": "{ move: \"other\", length: 9 }", "2": "{ move: \"swing\", length: 9 }" } });
        let data = harness_data(&view, &dir, Path::new("/proj"), "swing", &edits).unwrap();
        assert!(data.contains("entity: \"hero\", start: \"trail\""));
        assert!(data.contains("trails: [{ move: \"swing\", mode: \"ARC\" }, { move: \"swing\", length: 9 }]"), "the move's own trails, an unsaved one in the saved one's place");
        assert!(data.contains("defaults: { backBox: CollisionBoxType.CUSTOMC }"));
        assert!(data.contains("data.scripts.set(\"trail\", \"/proj/library/scripts/Trail/Settings.hx\");"));
        assert!(data.contains("hurtTop: [-40.5, null], boxes: [[CollisionBoxType.CUSTOMB, [null, { x: 1, y: 2, width: 20, height: 4, pivotX: 10, pivotY: 2, rotation: 90 }]]]"));
    }
}

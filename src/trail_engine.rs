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

/// what the running game has read of each project. it reads a package once, when a match first
/// uses it, so one that has changed since is only read by a game started afresh. kept beside the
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

/// noted once a match has used the project: `fresh` when the game was started for it just now.
fn game_has_read(dir: &Path, project: &Path, project_dir: &Path, fresh: bool) {
    let mut read = if fresh { Default::default() } else { game_read(dir) };
    read.entry(project.display().to_string()).or_insert_with(|| json!(stamps(project_dir)));
    let _ = std::fs::write(dir.join("read.json"), Value::Object(read).to_string());
}

/// the frames of one animation, drawn by the game with whatever trails are listed for it:
/// `first..=last` of it (counting from 1), then `after` more with it over, as a trail fades.
/// `edits` holds text not yet saved: `{ entries: { "<index>": text }, added: [{ move, text }], objects: { "<content id>": code } }`.
pub fn render(project: &Path, move_name: &str, first: usize, last: usize, after: usize, edits: &Value, note: &mut dyn FnMut(&str)) -> Result<Render, String> {
    let project = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
    let project_dir = project.parent().ok_or("the project has no folder")?.to_path_buf();
    let move_name = move_name.to_string();
    // (PEPTIDE_TIMING=1: how long each part of a render took, said as it goes)
    let (clock, timing) = (Instant::now(), std::env::var_os("PEPTIDE_TIMING").is_some());
    let view = project_view(&project, &project_dir, &move_name)?;
    if timing { note(&format!("timing: project read by {} ms", clock.elapsed().as_millis())); }
    let fighter = view["run"]["fighter"].as_str().ok_or("the manifest names no fighter for the script that lists the trails")?.to_string();
    let total = edits["total"].as_u64().or(view["moves"][&move_name]["total"].as_u64()).unwrap_or(0) as usize;
    if total == 0 { return Err(format!("no animation named {move_name} was read")); }
    let (first, last) = (first.clamp(1, total), last.clamp(1, total));
    let dir = session_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // the game holds the project's pictures from when its match started: it is given them again
    // only when they have changed, or another project's fighter is up
    let stamp = format!("{}\n{}\n{}", fighter, project.display(), package_stamp(&project_dir));
    let mut live = crate::session::live_pairing(&dir).filter(|p| p.engine_pid.is_some());
    if live.is_some() && game_is_behind(&dir, &project, &project_dir, 0) { stop(); live = None; }
    let fresh = live.is_none();
    let same = live.is_some() && std::fs::read_to_string(dir.join("loaded")).is_ok_and(|was| was == stamp);
    let mut link = if same { Link::new(&dir, false) } else {
        let pack = |p: &Path| crate::pack::pack(&["--project".to_string(), p.display().to_string()]).map(|_| ()).map_err(|e| format!("packing {}: {e}", p.display()));
        note("packing the project");
        pack(&project)?;
        pack(&crate::trail_stage::write(&dir).map_err(|e| e.to_string())?)?;
        let mut link = match live {
            Some(_) => {
                let mut link = Link::new(&dir, false);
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
                    .args(["session", "--char", &fighter, "--stage", crate::trail_stage::ID, "--no-overlay", "--dir"]).arg(&dir).envs(tap)
                    .stdin(std::process::Stdio::null()).stdout(quiet()).stderr(quiet())
                    .spawn().map_err(|e| format!("starting the session: {e}"))?;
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
        game_has_read(&dir, &project, &project_dir, fresh);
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

/// what the strip under the Live game asks of the loop: the HUD shown or hidden, and the recording
/// (0 none, 1 asked for, 2 running, 3 asked to stop).
static LIVE_HUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static LIVE_REC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn live_hud(show: bool) { LIVE_HUD.store(show, std::sync::atomic::Ordering::SeqCst); }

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

/// the move played for real in the editor's own game, over and over: the project as it is on
/// disk, its fighter with the game's physics on the blank stage, a second fighter stood in front
/// of it to be hit. the game is left running the loop until `live_stop` (or another `live_start`).
pub fn live_start(project: &Path, move_name: &str, note: &mut dyn FnMut(&str), said: Box<dyn Fn(&str, &str) + Send>) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    let project = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
    let project_dir = project.parent().ok_or("the project has no folder")?.to_path_buf();
    let view = project_view(&project, &project_dir, move_name)?;
    let name = view["moves"][move_name]["name"].as_str().unwrap_or(move_name).to_string();
    let total = view["moves"][move_name]["total"].as_u64().unwrap_or(0) as usize;
    if total == 0 { return Err(format!("no animation named {move_name} was read")); }
    // the fighter: the one whose script lists the trails, else the first character the manifest declares
    let fighter = view["run"]["fighter"].as_str().map(str::to_string).or_else(|| {
        let m: Value = std::fs::read_to_string(project_dir.join("library/manifest.json")).ok().and_then(|t| serde_json::from_str(&t).ok())?;
        m["content"].as_array()?.iter().find(|c| c["type"] == "character").and_then(|c| c["id"].as_str().map(str::to_string))
    }).ok_or("the manifest declares no fighter to play it")?;
    let dir = session_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    LIVE.store(false, Ordering::SeqCst);
    LIVE_REC.store(0, Ordering::SeqCst);
    let run = LIVE_RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let pack = |p: &Path| crate::pack::pack(&["--project".to_string(), p.display().to_string()]).map(|_| ()).map_err(|e| format!("packing {}: {e}", p.display()));
    note("packing the project");
    pack(&project)?;
    pack(&crate::trail_stage::write_live(&dir).map_err(|e| e.to_string())?)?;
    // a game kept from before that does not share its frames is ended, so the one started here does
    let wants_tap = !crate::game_view::tap_env(&tap_file()).is_empty();
    if wants_tap && !dir.join("tapped").exists() { stop(); }
    // and so is one that read the project before it was last saved: it would play the old one
    if crate::session::live_pairing(&dir).is_some_and(|p| p.engine_pid.is_some()) && game_is_behind(&dir, &project, &project_dir, 1) { stop(); }
    let _ = std::fs::remove_file(dir.join("loaded"));       // (a render after this prepares the game afresh)
    let kept = crate::session::live_pairing(&dir).filter(|p| p.engine_pid.is_some());
    let fresh = kept.is_none();
    let mut link = match kept {
        Some(_) => { let mut link = Link::new(&dir, false); link.tell(&format!("spawn {fighter},{fighter} {}", crate::trail_stage::LIVE_ID), "<< LAUNCHED", 60)?; link }
        None => {
            note("starting the game (about 20 seconds, the first time only)");
            let _ = std::fs::remove_file(dir.join("out.log"));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quiet = || std::fs::File::create(dir.join("session.out")).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
            let tap = crate::game_view::tap_env(&tap_file());
            let _ = if tap.is_empty() { std::fs::remove_file(dir.join("tapped")) } else { std::fs::write(dir.join("tapped"), "") };
            std::process::Command::new(exe)
                .args(["session", "--char", &fighter, "--stage", crate::trail_stage::LIVE_ID, "--no-overlay", "--dir"]).arg(&dir).envs(tap)
                .stdin(std::process::Stdio::null()).stdout(quiet()).stderr(quiet())
                .spawn().map_err(|e| format!("starting the session: {e}"))?;
            let mut link = Link::new(&dir, true);
            link.wait("<< LAUNCHED", 150)?;
            link
        }
    };
    link.wait("<< ANIM:", 60)?;
    game_has_read(&dir, &project, &project_dir, fresh);
    link.tell("speed 8", "<< U:", 15)?;
    link.ticks(150)?;
    link.tell("speed 1", "<< U:", 15)?;
    // where the two stand at the start of every turn: the second a little in front of the first
    let at = link.say("var a = match.getCharacters(); tvAt = [a[0].getX(), a[0].getY()]; tvAt[0] + \"|\" + tvAt[1] + \"|\" + a.length")?;
    link.say("tvSum = function() { var s = \"\"; for (c in match.getCharacters()) s += c.getAnimation() + \",\" + c.getCurrentFrame() + \",\" + Math.round(c.getX() * 100) / 100 + \",\" + Math.round(c.getY() * 100) / 100 + \",\" + c.getDamage() + \";\"; return s + match.getProjectiles().length; }; 1")?;
    link.say("tvRoll = function() { var m = p0.match; var a = tvSum(); var to = m.elapsedFrames; m.popState(); var k = 0; while (m.elapsedFrames < to && k < 3000) { m.processTick(); k++; } return a + \"/\" + k + \"/\" + tvSum(); }; 1")?;
    note("playing");
    LIVE.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let alive = || LIVE.load(Ordering::SeqCst) && LIVE_RUN.load(Ordering::SeqCst) == run;
        let (mut told, mut hud, mut recording) = (false, true, false);
        let show = |link: &mut Link, hud: &mut bool| -> Result<(), String> {
            let want = LIVE_HUD.load(Ordering::SeqCst);
            if want != *hud {
                link.say(&format!("for (c in match.getCharacters()) c.getDamageCounterContainer().alpha = {}; 1", if want { 1 } else { 0 }))?;
                *hud = want;
            }
            Ok(())
        };
        while alive() {
            let turn = (|| -> Result<bool, String> {
                show(&mut link, &mut hud)?;
                link.say("var a = match.getCharacters(); a[0].setX(tvAt[0]); a[0].setY(tvAt[1]); if (a.length > 1) { a[1].setX(tvAt[0] + 60); a[1].setY(tvAt[1]); a[1].setDamage(0); } 1")?;
                link.ticks(12)?;
                let playing = |link: &mut Link| -> Result<bool, String> { Ok(link.say("match.getCharacters()[0].getAnimation()")?.eq_ignore_ascii_case(&name)) };
                link.tell(&format!("move {name}"), "<< MOVE:", 15)?;
                link.ticks(2)?;
                let mut on = playing(&mut link)?;
                if !on {
                    // a move the ground will not start is tried from the air (an aerial started standing only lands)
                    link.say("var c = match.getCharacters()[0]; c.setY(tvAt[1] - 150); c.setYSpeed(0); 1")?;
                    link.ticks(2)?;
                    link.tell(&format!("move {name}"), "<< MOVE:", 15)?;
                    link.ticks(2)?;
                    on = playing(&mut link)?;
                }
                // a recording begins with the move: nothing but the game touches the match until it ends
                if LIVE_REC.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    link.say("p0.match.pushState(); 1")?;
                    recording = true;
                    said("rec", "on");
                }
                // the rest of the turn, a few frames at a time, so the strip is answered at once
                let mut left = total + 45;
                while left > 0 && alive() {
                    let run = left.min(6);
                    link.ticks(run)?;
                    left -= run;
                    show(&mut link, &mut hud)?;
                    match LIVE_REC.load(Ordering::SeqCst) {
                        1 if !recording => break,
                        3 => break,
                        _ => {}
                    }
                }
                if recording {
                    recording = false;
                    let answer = link.say("tvRoll()")?;
                    // a recording left running takes the next turn too: it ends only when asked to
                    let more = alive() && LIVE_REC.compare_exchange(2, 1, Ordering::SeqCst, Ordering::SeqCst).is_ok();
                    if !more { LIVE_REC.store(0, Ordering::SeqCst); }
                    let mut out = rolled(&answer);
                    out["more"] = json!(more);
                    said("roll", &out.to_string());
                    link.ticks(40)?;
                }
                Ok(on)
            })();
            match turn {
                Ok(true) => { if told { told = false; said("note", ""); } }
                Ok(false) => { if !told && alive() { told = true; said("note", &format!("the game will not start {name} from standing or from the air")); } }
                Err(_) => break,
            }
        }
        // a recording the loop was stopped under leaves nothing saved behind it
        if recording { let _ = link.say("p0.match.popState(); 1"); said("roll", "{}"); }
        if LIVE_REC.load(Ordering::SeqCst) != 0 && LIVE_RUN.load(Ordering::SeqCst) == run { LIVE_REC.store(0, Ordering::SeqCst); }
    });
    Ok(at)
}

/// the loop stops (the game is left as it is: a render after this prepares it afresh).
pub fn live_stop() -> bool { LIVE.swap(false, std::sync::atomic::Ordering::SeqCst) }

/// ends the game kept for these renders, if one is running.
pub fn stop() -> bool {
    LIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    match crate::session::live_pairing(&session_dir()) {
        Some(p) => { crate::session::end_pairing(&p); true }
        None => false,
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

//! link — headless runtime: the loopback TCP server that the injected engine
//! dials into. `serve` is the interactive stdin<->socket link; `send_once` is a
//! one-shot for scripts. Connection setup (await_engine) lives in `ui` and is shared.

use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::interpreter::{translate, gloss, Translated};
use crate::arg_val;

const DEFAULT_PORT: u16 = 17999;

/// Write one wire line + flush; false if the socket is gone. Shared by the
/// interactive `serve` loop and the persistent `session` daemon.
fn send_wire(w: &mut TcpStream, wire: &str) -> bool {
    let mut line = wire.to_string();
    line.push('\n');
    w.write_all(line.as_bytes()).is_ok() && w.flush().is_ok()
}
/// whether a wire is an input timeline (`seq`): several input lines, one for each frame
fn is_timeline(wire: &str) -> bool {
    wire.lines().count() > 1 && wire.lines().all(|l| l.starts_with("i "))
}

/// the session's commands on their way to the game, in the order they were given: (line, whether
/// a frame is waited for after it, whether one is waited for before it)
type Queued = (String, bool, bool);
static WIRE_QUEUE: std::sync::Mutex<Option<(u16, mpsc::Sender<Queued>)>> = std::sync::Mutex::new(None);

/// Queue a command for the game behind the ones before it. An input timeline goes out one line
/// an ENGINE FRAME, on the frames the engine pushes: written in one piece, the game takes a line
/// each time it draws, and a display faster than the match draws several times a frame (a walk
/// of sixty frames lasted eighteen). What is sent after a timeline waits its turn behind it, so
/// a change of speed lands when the last input has, and the session's own commands (`tick`,
/// `trace`) run beside it as they always have.
pub(crate) fn queue_wire(w: &TcpStream, wire: &str) -> bool {
    let key = w.local_addr().map(|a| a.port()).unwrap_or(0);
    let mut queue = WIRE_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    for _ in 0..2 {
        if queue.as_ref().map(|q| q.0) != Some(key) {
            let Ok(mut out) = w.try_clone() else { return false };
            let (tx, rx) = mpsc::channel::<Queued>();
            thread::spawn(move || {
                let frame = || { crate::session::frame_wait(1, Duration::from_millis(400)); };
                for (line, after, before) in rx {
                    // (a timeline begins just after a frame, so its first line is in before the next)
                    if before { frame(); }
                    if !send_wire(&mut out, &line) { break; }
                    if after { frame(); }
                }
            });
            *queue = Some((key, tx));
        }
        let Some((_, tx)) = queue.as_ref() else { return false };
        let sent = if is_timeline(wire) {
            wire.lines().enumerate().all(|(k, l)| tx.send((l.to_string(), true, k == 0)).is_ok())
        } else {
            tx.send((wire.to_string(), false, false)).is_ok()
        };
        if sent { return true; }
        // (the game this queue wrote to has gone: one more try on the connection given)
        *queue = None;
    }
    false
}

pub fn parse_port(args: &[String]) -> u16 {
    args.iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}
pub fn parse_token(args: &[String]) -> Option<String> {
    args.iter()
        .position(|a| a == "--token")
        .and_then(|i| args.get(i + 1))
        .cloned()
}
/// Read the engine's byte stream, assemble newline-delimited lines, drop channel
/// feeds (matchStatus/icons), dedup repeated per-frame ANIM lines, gloss the rest,
/// and hand each surviving line to `emit(raw, pretty)`. Signals `ready_tx` on every
/// READY line. Returns when the stream ends (EOF or read error) — the caller must
/// NOT close the socket on return (that Eof-crashes the engine's per-frame write).
///
/// ROBUSTNESS: reads RAW BYTES + lossy-decodes, instead of `reader.lines()` (which
/// aborts the moment the engine emits a non-UTF8 byte). Shared by `serve` (emits to
/// stdout) and `session` (emits to the log file).
/// CLI sink for the shared Fraymakers stream router (`session::pump_fray_stream`): mirrors
/// meaningful lines to `emit` (stdout for `serve`, the log for `session`) and signals READY.
/// Channel feeds (matchStatus/icons) are dropped — they're not for the CLI/log. Per-frame
/// ANIM telemetry is suppressed unless the state changed.
struct CliStreamSink<'a, F: FnMut(&str, &str)> {
    ready_tx: &'a mpsc::Sender<()>,
    emit: F,
    last_anim: String,
}
impl<F: FnMut(&str, &str)> CliStreamSink<'_, F> {
    fn pretty(line: &str) -> String {
        // A display-walk row arrives as FIELDS (`N\t…`). Render it with the shared
        // stage-node formatter, the same one the SSF2 walk uses, so the session shows one
        // comparable shape rather than raw engine output — and so this driver can't disagree
        // with the run_command driver about what `tree` looks like.
        if line.trim_start().starts_with("N\t") {
            return format!("<< {}", crate::debug_target::fmt_fm_tree(line).trim_end());
        }
        match gloss(line) {
            Some(g) => format!("<< {line:<28} ({g})"),
            None => format!("<< {line}"),
        }
    }
}
impl<F: FnMut(&str, &str)> crate::session::FrayStreamSink for CliStreamSink<'_, F> {
    fn on_ready(&mut self) { let _ = self.ready_tx.send(()); }
    // RESDIAG flows to the sink like a normal line (the caller's `emit` captures the
    // breadcrumb for the crash report and logs it), matching the prior behavior.
    fn on_resdiag(&mut self, line: &str) { (self.emit)(line, &Self::pretty(line)); }
    // channel feeds belong to widgets, not the log, bar one: what an injection told Peptide has
    // no panel to go to here, so each thing told is a line
    fn on_channel(&mut self, channel: &str, payload: &str) {
        if channel != "told" { return; }
        for told in payload.split('\t').filter(|t| !t.is_empty()) {
            let line = format!("TOLD:{told}");
            (self.emit)(&line, &Self::pretty(&line));
        }
    }
    // the state-change hook fires for EVERY fighter in the match, the training dummy's hurt
    // and landing included, and nothing on the line says whose it was. the per-frame stream
    // is the driven fighter's alone, so its animation changes are what the log announces.
    fn on_anim(&mut self, _state: &str) {}
    fn on_frame(&mut self, payload: &str) {
        let mut f = payload.split('|');
        let mut anim = f.next().unwrap_or("").trim();
        // the intro is a state the fighter stands through, not a stand: announced as itself so
        // a driver waiting for the fighter to be ready does not act during it
        if f.next().map(str::trim) == Some("INTRO") { anim = "INTRO"; }
        if anim.is_empty() || anim == self.last_anim { return; }
        self.last_anim = anim.to_string();
        let line = format!("ANIM:{}", anim.to_uppercase());
        (self.emit)(&line, &Self::pretty(&line));
    }
    fn on_line(&mut self, raw: &str) { (self.emit)(raw, &Self::pretty(raw)); }
}

fn pump_engine_lines(
    reader: BufReader<TcpStream>,
    ready_tx: &mpsc::Sender<()>,
    emit: impl FnMut(&str, &str),
) {
    let mut sink = CliStreamSink { ready_tx, emit, last_anim: String::new() };
    crate::session::pump_fray_stream(reader, &mut sink);
}

pub fn serve(port: u16, token: Option<&str>) {
    let (reader, mut write_half) = crate::ui::await_engine(port, token);

    // socket -> stdout; signal once the engine reports READY. Keep a small ring of
    // the last meaningful events so a crash dump can show what was happening.
    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    // Eval replies are also forwarded here so a host-side command can READ engine state
    // instead of sleeping. `await` polls the animation clock over this channel; without
    // it the only way to "wait for an animation" is a wall-clock guess, which observes a
    // half-played animation under load and idles the rest of the time.
    let (eval_tx, eval_rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        let mut history: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        pump_engine_lines(reader, &ready_tx, |raw, pretty| {
            if let Some(v) = raw.strip_prefix("E:") { let _ = eval_tx.send(v.to_string()); }
            // A frame comes back as hex on this same channel. Decode it HERE rather than
            // logging it: it is megabytes of hex, and the useful artefact is the file.
            if let Some(hex) = raw.strip_prefix("SHOT:") {
                println!("{}", crate::debug_target::write_shot(hex));
                return;
            }
            println!("{pretty}");
            if raw.starts_with(|c: char| c.is_ascii_uppercase()) && raw.contains(':') {
                history.push_back(raw.to_string());
                if history.len() > 16 { history.pop_front(); }
            }
        });
        eprintln!("peptide-link: engine stream ended (holding socket open)");
        if !history.is_empty() {
            eprintln!("peptide-link: ── last {} engine events before stream ended (crash context) ──", history.len());
            for ev in &history { eprintln!("peptide-link:    {ev}"); }
        }
    });

    // Always wait for READY before accepting any input.
    eprintln!("peptide-link: waiting for engine READY…");
    match ready_rx.recv_timeout(Duration::from_secs(60)) {
        Ok(()) => eprintln!("peptide-link: engine is READY — enter commands:"),
        Err(_) => {
            eprintln!("peptide-link: timed out waiting for READY");
            return;
        }
    }

    // stdin -> socket. The FIRST command fires the instant READY arrives
    // (event-driven, no artificial pre-delay). FRAY_CMD_GAP (seconds, may be
    // fractional) paces SUBSEQUENT commands so a piped multi-command sequence
    // doesn't all flush at once — callers dump every command immediately and
    // let us space them, instead of sleeping before READY.
    let cmd_gap = std::env::var("FRAY_CMD_GAP").ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|g| *g > 0.0);
    let stdin = std::io::stdin();
    let mut first = true;
    for line in stdin.lock().lines() {
        let Ok(raw) = line else { break };
        // `await` / `awaitmatch` are executed HERE, host-side, by polling the engine's
        // own animation clock — neither has a wire verb. This is the pacing primitive:
        // a caller sends a state, then `await`, and the next command doesn't go out until
        // the animation has actually played (or looped / stalled), whatever that took in
        // wall-clock terms.
        let parsed = crate::interpreter::parse(&raw);
        // `record`/`trace` are pure host-side buffer operations over the FRAME: telemetry
        // the engine pushes — no wire verb, nothing to ask the engine.
        // record/trace are pure host-side buffer ops over the pushed FRAME: telemetry.
        // Rendering goes through the SHARED formatters so this path can't drift from the
        // trait path — the divergence that made `tree` answer differently per driver.
        // `shot` rides the wire like any other verb; the host only has to remember where the
        // frame it asked for should land, since the reply arrives on the reader thread.
        if let crate::interpreter::Command::Shot(ref path) = parsed {
            crate::debug_target::set_shot_path(path);
        }
        if let crate::interpreter::Command::Record { on } = parsed {
            if on { crate::debug_target::fm_frames_clear(); }
            for l in crate::debug_target::fmt_record(on).lines() { println!("<< {l}"); }
            first = false;
            continue;
        }
        // `info` enumerates live players, which needs the reply channel — same host-side
        // shape as record/trace.
        if matches!(parsed, crate::interpreter::Command::Info) {
            for l in info_over_socket(&mut write_half, &eval_rx) { println!("<< {l}"); }
            first = false;
            continue;
        }
        if let crate::interpreter::Command::Trace { raw, .. } = parsed {
            let frames = crate::debug_target::fm_frames_take();
            if raw {
                for l in crate::debug_target::fmt_trace_raw(&frames).lines() { println!("<< {l}"); }
                first = false;
                continue;
            }
            let runs = crate::debug_target::rle_frames(&frames);
            for l in crate::debug_target::fmt_trace(frames.len(), &runs, &[]).lines() {
                println!("<< {l}");
            }
            first = false;
            continue;
        }
        // Hits is host-side: the poll runs here over this session's reply channel. Same helper
        // serves the daemon path so `tell "hits"` measures identically.
        if let crate::interpreter::Command::Hits { idx, frames, raw, ref masks } = parsed {
            let msg = hits_over_socket(&mut write_half, &eval_rx, idx, frames, raw, masks);
            for l in msg.lines() { println!("<< {l}"); }
            first = false;
            continue;
        }
        if matches!(parsed, crate::interpreter::Command::Await { .. }
                          | crate::interpreter::Command::AwaitMatch { .. })
        {
            let idx = match parsed {
                crate::interpreter::Command::Await { idx, .. }
                | crate::interpreter::Command::AwaitMatch { idx, .. } => idx,
                _ => 0,
            };
            let w = &mut write_half;
            // One sampler for both: ask for the clock, then take the next reply that is
            // actually a sample. Replies from EARLIER commands are still queued (`E:true`
            // from the toState that got us here), so returning the first thing off the
            // channel reads a stale value and the watch gives up before it starts.
            let mut sample = || {
                if !send_wire(w, &format!("e animFeed({idx})")) {
                    return Ok(None);
                }
                let deadline = Instant::now() + Duration::from_millis(1500);
                while Instant::now() < deadline {
                    match eval_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(v) => {
                            if let Some(s) = crate::debug_target::AnimState::parse(&v) {
                                return Ok(Some(s));
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => return Ok(None),
                    }
                }
                Ok(None)
            };
            let msg = match parsed {
                crate::interpreter::Command::AwaitMatch { tries, .. } => {
                    match crate::debug_target::await_live(sample, tries) {
                        Ok(live) => crate::debug_target::fmt_ready(live.as_ref(), idx, tries),
                        Err(e) => format!("MATCHREADY:error {e}"),
                    }
                }
                crate::interpreter::Command::Await { budget, .. } => {
                    match crate::debug_target::watch_animation(&mut sample, budget, 3) {
                        Ok(w) => crate::debug_target::fmt_await(&w, idx),
                        Err(e) => format!("AWAIT:error {e}"),
                    }
                }
                _ => unreachable!(),
            };
            println!("<< {msg}");
            first = false;
            continue;
        }
        // Translate the friendly command into the engine wire line; `help` is
        // handled here and never reaches the engine.
        match translate(&raw) {
            Translated::Client(text) => { print!("{text}"); continue; }
            Translated::Wire(wire) => {
                if !first {
                    if let Some(g) = cmd_gap { thread::sleep(Duration::from_secs_f64(g)); }
                }
                first = false;
                if wire == raw.trim() {
                    eprintln!("peptide-link: SENT {wire:?}");
                } else {
                    eprintln!("peptide-link: SENT {wire:?}  (from {:?})", raw.trim());
                }
                if !send_wire(&mut write_half, &wire) {
                    eprintln!("peptide-link: write failed (engine gone?)");
                    break;
                }
            }
        }
    }

    // CRITICAL: stdin EOF (e.g. a piped command list finished) must NOT close the
    // socket — that would Eof-crash the engine's per-frame write. Hold the socket
    // open until the engine itself goes away. FRAY_HOLD_SECS bounds the wait so a
    // scripted run still terminates; default is long enough for a match.
    let hold = std::env::var("FRAY_HOLD_SECS").ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(600);
    eprintln!("peptide-link: stdin closed; holding socket open up to {hold}s (engine keeps running)");
    let mut probe = [0u8; 1];
    let deadline = Duration::from_secs(hold);
    let step = Duration::from_millis(250);
    let mut waited = Duration::ZERO;
    // Keep the write half alive; periodically check the engine is still there by
    // attempting a zero-impact write of nothing (flush). If the engine vanished,
    // the flush/write eventually errors and we exit.
    while waited < deadline {
        thread::sleep(step);
        waited += step;
        if write_half.write_all(&[]).is_err() || write_half.flush().is_err() {
            eprintln!("peptide-link: engine gone; exiting");
            break;
        }
        let _ = &mut probe; // reserved for future liveness ping
    }
}
pub fn send_once(port: u16, token: Option<&str>, cmd: &str) {
    // Client-only commands (help) never open a socket — answer them inline through
    // the shared parser so the vocabulary stays identical to SSF2's.
    match crate::interpreter::parse(cmd) {
        crate::interpreter::Command::Help => { print!("{}", crate::interpreter::help_text()); return; }
        crate::interpreter::Command::Client(s) => { if !s.trim().is_empty() { print!("{s}"); } return; }
        _ => {}
    }
    let (mut reader, write_half) = crate::ui::await_engine(port, token);

    // ALWAYS wait for the engine's "READY" line (title screen / welcome announcer
    // = all .fra content loaded) before sending any command. Sending earlier runs
    // engine code mid-load, which crashes. Bounded read-timeout loop so a stalled
    // boot eventually gives up instead of blocking forever.
    let _ = reader.get_ref().set_read_timeout(Some(Duration::from_secs(1)));
    eprintln!("peptide-link: waiting for engine READY…");
    let ready_deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => { eprintln!("peptide-link: connection closed before READY"); return; }
            Ok(_) => {
                let l = line.trim();
                if !l.is_empty() { println!("<< {l}"); }
                if l.contains("READY") { eprintln!("peptide-link: engine is READY"); break; }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock
                || e.kind() == std::io::ErrorKind::TimedOut => {
                if std::time::Instant::now() >= ready_deadline {
                    eprintln!("peptide-link: timed out waiting for READY — aborting send");
                    return;
                }
            }
            Err(_) => { eprintln!("peptide-link: read error waiting for READY — aborting"); return; }
        }
    }
    // Optional delay AFTER READY before sending the command. READY fires at boot
    // complete, but custom/workshop content (UGC) loads ASYNC during the title
    // sequence and may not be in the engine's resource pool yet. Sending
    // `s <custom char>` too early hits an unresolved content ref and crashes the spawn.
    // FRAY_POST_READY_DELAY (seconds) lets UGC finish before we send.
    if let Ok(d) = std::env::var("FRAY_POST_READY_DELAY") {
        if let Ok(secs) = d.trim().parse::<f64>() {
            if secs > 0.0 {
                eprintln!("peptide-link: post-READY delay {secs}s (let UGC load)…");
                thread::sleep(Duration::from_millis((secs * 1000.0) as u64));
            }
        }
    }

    // Execute through the SAME OOP dispatcher SSF2 uses: parse → Command → backend.
    let mut target = crate::debug_target::FraymakersTarget::new(reader, write_half);
    eprintln!("peptide-link: sent {cmd:?}");
    match crate::debug_target::run_command(&mut target, cmd) {
        Ok(Some(reply)) => for l in reply.lines() { println!("<< {l}"); },
        Ok(None) => {}
        Err(e) => eprintln!("peptide-link: {e}"),
    }
}

// ── persistent session (agent-driven iterative testing) ─────────────────────
// `peptide session` is the long-lived daemon for iterating on a character or a
// conversion fix: it boots the engine (or attaches to one), HOLDS the TCP link
// open, and processes commands appended to a control file while mirroring every
// engine line to a log. Unlike `serve` (one stdin stream, consumed once) it lets
// a caller inject NEW commands over time — `peptide tell "<cmd>"` queues one,
// `peptide log` reads the replies — so you can send an eval, read its result,
// then decide the next eval, all against the SAME live match. This is how the
// game keeps streaming TCP messages back while you run evals. Stop it with
// `peptide tell exit` (clean engine shutdown) or by killing the process.

/// Where a session keeps its control file + output log. `PEPTIDE_SESSION_DIR`
/// overrides; `--dir` on the command line overrides that. One well-known dir by
/// default so `tell`/`log` find the running session with no arguments.
/// Holds the spawned overlay child and kills it when the session drops.
pub(crate) fn default_session_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PEPTIDE_SESSION_DIR") {
        if !d.trim().is_empty() { return PathBuf::from(d); }
    }
    crate::platform::peptide_home_dir().join("session")
}

/// `--attach` asks to drive the session that is already running rather than start another.
fn wants_attach(args: &[String]) -> bool { args.iter().any(|a| a == "--attach") }

/// The command text of a `peptide tell` argument list: every word that is not a
/// `--dir D` pair, in order, so the flag may lead or trail the command.
pub fn tell_command(args: &[String]) -> String {
    let mut words: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--dir" { i += 2; continue; }
        words.push(args[i].as_str());
        i += 1;
    }
    words.join(" ")
}



fn session_dir(args: &[String]) -> PathBuf {
    arg_val(args, "--dir").map(PathBuf::from).unwrap_or_else(default_session_dir)
}

/// Mirror one line to BOTH the session log file (canonical — what `peptide log`
/// reads) and stdout (useful when the daemon is run in the foreground).
fn slog(log: &Arc<Mutex<std::fs::File>>, s: &str) {
    if let Ok(mut f) = log.lock() {
        let _ = writeln!(f, "{s}");
        let _ = f.flush();
    }
    println!("{s}");
    let _ = std::io::stdout().flush();
}

/// Translate one queued command and send it to the engine, logging the action.
/// Run a command that executes HOST-SIDE (record / trace / await / awaitmatch), returning the
/// lines to report, or `None` if this command isn't one of them.
///
/// One home for both drivers. `serve` (the interactive terminal) had these inline while the
/// session daemon only LOGGED them and dropped them -- so every `peptide tell "await …"` and
/// `tell "record"` through a session was a silent no-op that printed a reassuring line, and
/// frame-accurate measurement quietly degraded to wall-clock polling. Anything host-side has to
/// work identically on both paths or the pacing primitive isn't actually available where the
/// work happens.
/// Poll one character's damage + velocity over the live socket and report every hit.
///
/// Host-side because a hit is only visible AS IT HAPPENS: the engine keeps no record of what a
/// move did, so the outcome has to be sampled frame by frame. Both drivers (interactive `serve`
/// and the session daemon) call this so a measurement means the same thing either way.
fn hits_over_socket(
    writer: &mut TcpStream, eval_rx: &mpsc::Receiver<String>, idx: usize, frames: u32, raw: bool,
    masks: &[u32],
) -> String {
    crate::debug_target::watch_hits_with(idx, frames, raw, |mask| {
        // an input frame goes out with the sample, so the move plays out inside the window
        if let Some(m) = mask { send_wire(writer, &format!("i {m}")); }
        if !send_wire(writer, &format!("e hitFeed({idx})")) { return None; }
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            match eval_rx.recv_timeout(Duration::from_millis(200)) {
                // replies from EARLIER commands are still queued, so take the next one that
                // actually parses as a sample rather than whatever is first off the channel
                Ok(v) => {
                    if let Some(st) = crate::debug_target::HitState::parse(&v) { return Some(st); }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return None,
            }
        }
        None
    }, masks)
}

/// `info`: every live player's animation, frame, place and state, one line each. It enumerates
/// the players, so it needs the reply channel like the other host-side commands.
fn info_over_socket(writer: &mut TcpStream, eval_rx: &mpsc::Receiver<String>) -> Vec<String> {
    let mut out = Vec::new();
    for idx in 0..4 {
        if !send_wire(writer, &format!("e animFeed({idx})")) { break; }
        let deadline = Instant::now() + Duration::from_millis(1200);
        let mut sample = None;
        while Instant::now() < deadline {
            // a player the game has states its animation; an empty slot answers null
            match eval_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(v) => {
                    if let Some(st) = crate::debug_target::AnimState::parse(&v) { sample = Some(st); break; }
                    // (another eval's line passing through is skipped; a bare null is the empty slot's own reply)
                    let bare = v.trim().trim_start_matches("E:").trim();
                    if bare.is_empty() || bare == "null" { break; }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        }
        // players fill the slots in order, so the first empty one is the end of them
        let Some(s) = sample else { break };
        out.push(format!("p{idx}: anim={} frame={}/{} pos=({:.1},{:.1}) state={}", s.anim, s.frame, s.total, s.x, s.y, s.state));
    }
    out
}

/// True for a command Peptide runs itself, reading the game's replies as it goes (a watch, a
/// wait on the frame clock, a read of every player), rather than one line sent to the game.
pub(crate) fn is_host_side(raw: &str) -> bool {
    use crate::interpreter::Command;
    matches!(crate::interpreter::parse(raw),
        Command::Tick { .. } | Command::Clock | Command::Record { .. } | Command::Trace { .. } | Command::Hits { .. }
        | Command::Catch { .. } | Command::Var { .. } | Command::Move { .. } | Command::Await { .. }
        | Command::AwaitMatch { .. } | Command::Info)
}

pub(crate) fn run_host_side(
    writer: &mut TcpStream, raw: &str, eval_rx: &mpsc::Receiver<String>,
) -> Option<Vec<String>> {
    use crate::interpreter::Command;
    let parsed = crate::interpreter::parse(raw);
    if let Command::Info = parsed { return Some(info_over_socket(writer, eval_rx)); }
    // a wait on the engine's own frame clock: the pacing primitive, host-side on both engines
    if let Command::Tick { n } = parsed {
        return Some(vec![crate::session::frame_wait_reply(n)]);
    }
    if let Command::Clock = parsed {
        return Some(vec![format!("CLOCK:{} frames", crate::session::frames_seen())]);
    }
    // record/trace are pure buffer operations over the FRAME: telemetry the engine pushes.
    if let Command::Record { on } = parsed {
        if on { crate::debug_target::fm_frames_clear(); }
        return Some(crate::debug_target::fmt_record(on).lines().map(str::to_string).collect());
    }
    if let Command::Trace { raw, .. } = parsed {
        let frames = crate::debug_target::fm_frames_take();
        if raw {
            return Some(crate::debug_target::fmt_trace_raw(&frames).lines().map(str::to_string).collect());
        }
        let runs = crate::debug_target::rle_frames(&frames);
        return Some(crate::debug_target::fmt_trace(frames.len(), &runs, &[])
            .lines().map(str::to_string).collect());
    }
    if let Command::Hits { idx, frames, raw, ref masks } = parsed {
        return Some(hits_over_socket(writer, eval_rx, idx, frames, raw, masks).lines().map(str::to_string).collect());
    }
    // catch = record + play out `budget` frames on the engine's own clock + scan the window for
    // the first frame the driven fighter reaches `label`, in one round trip. composed from the
    // same FRAME: buffer record/trace read, so it reports the same on both engines.
    if let Command::Catch { ref label, budget } = parsed {
        crate::debug_target::fm_frames_clear();
        crate::session::frame_wait(budget as u64, Duration::from_millis(500 + 200 * budget as u64));
        let frames = crate::debug_target::fm_frames_take();
        let hit = frames.iter().enumerate()
            .find(|(_, f)| f.split('|').next().unwrap_or("").trim().eq_ignore_ascii_case(label));
        return Some(vec![match hit {
            Some((i, f)) => format!("CATCH:{label} at frame {i} ({})", f.trim()),
            None => format!("CATCH:{label} not seen in {budget} frames"),
        }]);
    }
    // an eval inside one entity's script: sent, and its reply waited for, so an entity whose
    // script is compiled (a built-in fighter: no interpreter to enter, no locals to reach) gets
    // the console's eval with `self` bound to it instead, the way the other engine answers
    // a fighter's named value: the eval inside the fighter's own script that reads or sets it
    let parsed = match parsed {
        Command::Var { idx, ref name, value } =>
            Command::EvalIn { target: idx.to_string(), expr: crate::debug_target::fm_var_expr(name, value) },
        other => other,
    };
    if let Command::EvalIn { ref target, ref expr } = parsed {
        while eval_rx.try_recv().is_ok() {}   // replies nobody waited for
        let wire = format!("j{}{expr}", target.chars().next().unwrap_or('s'));
        if !send_wire(writer, &wire) { return Some(vec!["E:ERR: engine gone".to_string()]); }
        let reply = match eval_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(v) => v,
            Err(_) => return Some(vec!["E:ERR: no reply from the engine".to_string()]),
        };
        if !reply.contains("script is compiled") {
            return Some(vec![format!("E:{reply}")]);
        }
        let root = crate::debug_target::self_root(target);
        let bound = crate::debug_target::bind_self(target, expr);
        if !send_wire(writer, &format!("e {bound}")) { return Some(vec!["E:ERR: engine gone".to_string()]); }
        return Some(match eval_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(v) => vec![format!("E:{v}  (compiled script: run on the console with self = {root})")],
            Err(_) => vec!["E:ERR: no reply from the engine".to_string()],
        });
    }
    // a NAMED move: the two engines spell it differently, and over this socket the Fraymakers
    // spelling is the one that goes
    if let Command::Move { idx, ref name } = parsed {
        // a jab's pieces (`jab1`, `jab2`) are one state here, started from its first; the name
        // asked for as it is made no state at all, and the fighter did nothing
        let state = if name.starts_with("jab") && name[3..].chars().all(|c| c.is_ascii_digit()) {
            "JAB".to_string()
        } else {
            name.to_ascii_uppercase()
        };
        crate::engine_link::send_wire(writer, &format!("e p{idx}.toState(CState.{state})"));
        return Some(vec![format!("MOVE:p{idx} {name}")]);
    }
    if !matches!(parsed, Command::Await { .. } | Command::AwaitMatch { .. }) { return None; }
    let idx = match parsed {
        Command::Await { idx, .. } | Command::AwaitMatch { idx, .. } => idx,
        _ => 0,
    };
    // One sampler for both: ask for the clock, then take the next reply that is actually a
    // sample. Replies from EARLIER commands are still queued, so returning the first thing off
    // the channel reads a stale value and the watch gives up before it starts.
    let mut sample = || {
        if !send_wire(writer, &format!("e animFeed({idx})")) { return Ok(None); }
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            match eval_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(v) => {
                    if let Some(s) = crate::debug_target::AnimState::parse(&v) { return Ok(Some(s)); }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Ok(None),
            }
        }
        Ok(None)
    };
    let msg = match parsed {
        Command::AwaitMatch { tries, .. } => match crate::debug_target::await_live(sample, tries) {
            Ok(live) => crate::debug_target::fmt_ready(live.as_ref(), idx, tries),
            Err(e) => format!("MATCHREADY:error {e}"),
        },
        Command::Await { budget, .. } => match crate::debug_target::watch_animation(&mut sample, budget, 3) {
            Ok(w) => crate::debug_target::fmt_await(&w, idx),
            Err(e) => format!("AWAIT:error {e}"),
        },
        _ => unreachable!(),
    };
    Some(vec![msg])
}

fn process_cmd(
    writer: &mut TcpStream, raw: &str, log: &Arc<Mutex<std::fs::File>>,
    eval_rx: &mpsc::Receiver<String>,
) {
    // `shot` rides the wire like any other verb; the host only has to remember where the frame
    // it asked for should land, because the reply arrives on the reader thread.
    if let crate::interpreter::Command::Shot(ref p) = crate::interpreter::parse(raw) {
        crate::debug_target::set_shot_path(p);
    }
    // host-side verbs (record/trace/await) actually RUN here now; they used to be logged and
    // dropped, which silently removed frame-accurate pacing from every session.
    if let Some(lines) = run_host_side(writer, raw, eval_rx) {
        for l in lines { slog(log, &format!("<< {l}")); }
        return;
    }
    match translate(raw) {
        Translated::Client(text) => slog(log, &format!(">> (client) {}", text.trim_end())),
        Translated::Wire(wire) => {
            // (a hitbox's stats are set through the fighter the content api hands out)
            let wire = wire.strip_prefix("e ").and_then(crate::debug_target::fm_tune_expr).map(|e| format!("e {e}")).unwrap_or(wire);
            slog(log, &format!(">> SENT {wire:?}  (from {:?})", raw.trim()));
            if !queue_wire(writer, &wire) { slog(log, ">> write failed (engine gone?)"); }
        }
    }
}

/// Decide whether the session should also take typed commands from this terminal.
/// Default: yes when stdin is a TTY (a human/agent sitting at the prompt). `-i` /
/// `--interactive` forces it on even when stdin is piped; `--no-input` forces it off
/// (pure daemon: only `peptide tell` feeds it).
fn want_interactive(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--no-input") { return false; }
    if args.iter().any(|a| a == "-i" || a == "--interactive") { return true; }
    std::io::stdin().is_terminal()
}

/// Foreground REPL feeder: read lines typed at this terminal and append each to the
/// session control file, so they flow through the SAME single-writer dispatch path as
/// `peptide tell` (no second socket writer → no races). Engine output is already
/// mirrored to stdout by `slog`, so the terminal behaves like the GUI chat: type a
/// command, watch the reply stream back. EOF (Ctrl-D) just stops reading stdin; it does
/// NOT close the socket or kill the engine — type `exit` (or Ctrl-C) to shut down.
fn spawn_stdin_feeder(control: PathBuf, log: Arc<Mutex<std::fs::File>>) {
    thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(raw) = line else { break };
            if raw.trim().is_empty() { continue; }
            match std::fs::OpenOptions::new().append(true).open(&control) {
                Ok(mut f) => { let _ = writeln!(f, "{}", raw.trim()); }
                Err(e) => { slog(&log, &format!("[session] stdin: cannot write control file: {e}")); break; }
            }
        }
    });
}

/// `peptide session [--dir D] [--char C | --full] [--no-boot --port N --token T] [-i|--no-input]`
/// Boot (or attach to) an engine and run the persistent command loop.
pub fn session(args: &[String]) {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("peptide session — boot (or adopt) a Fraymakers engine and hold the link\n\n\
\x20 --char <a[,b…]>   character(s) to bake for the fast boot\n\
\x20 --stage <id>      stage to bake alongside them\n\
\x20 --assist <id>     assist to bake alongside them\n\
\x20 --attach          drive the session already running instead of starting another\n\
\x20 --full            boot to the title with the link only (no baked match)\n\
\x20 --no-boot         launch nothing; wait for an engine to dial in on --port\n\
\x20 --versus          force versus mode for 1-2 players\n\
\x20 --unlocked-fps    draw motion between ticks on displays faster than 60 Hz (off by default;\n\
\x20                   shows the match one tick late). may cause motion sickness: the game\n\
\x20                   moves its camera a lot. --smooth is the same\n\
\x20 --rollback        rollback improvements (off by default): sounds carry on through a\n\
\x20                   rollback, and a rollback whose inputs were guessed right is not taken\n\
\x20 --inject <a[,b…]>  run these installed injections in the game (see `peptide injection`)\n\
\x20 --hooks           put the hook points in with no injection, to listen with `Peptide.addEventListener` from the debugger\n\
\x20 --dir <path>      session directory (default ~/.peptide/session)\n\n\
A session and the game it drives are ONE pairing: starting another replaces it,\n\
so you never end up with two engines fighting over the same control file.\n\n\
Drive it with `peptide tell \"<cmd>\"`, watch it with `peptide log`.");
        return;
    }
    let dir = session_dir(args);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("peptide session: cannot create session dir {}: {e}", dir.display());
        std::process::exit(1);
    }
    let control = dir.join("control");
    let logp = dir.join("out.log");
    let metap = dir.join("meta");

    // ONE PAIRING AT A TIME. A session and the game it drives are a pair, and a second pair
    // on the same session dir is not a second workspace: both daemons read the same control
    // file, so a command lands in whichever got there first, and the game left over from the
    // first pair goes on rendering a match nobody is talking to.
    //   --attach : adopt the pair that is already running and drive it, launching nothing.
    //   default  : stand the old pair down and take its place.
    match crate::session::live_pairing(&dir) {
        Some(p) if wants_attach(args) => {
            println!("peptide session: attaching to the {} session already running \
                      (pid {}, port {}) — nothing new launched.\n  drive it with: peptide tell \"<cmd>\"\n  watch it with: peptide log",
                     p.engine, p.pid, p.port);
            return;
        }
        Some(p) => {
            let opts = crate::fastboot::BootOptions::from_cli(args);
            let cmd = crate::fastboot::command(crate::fastboot::Engine::Fraymakers, &opts);
            if crate::session::adopt_pairing(&p, cmd.as_deref(), args, "peptide tell") { return; }
            eprintln!("peptide session: replacing the {} session already running (pid {})", p.engine, p.pid);
            crate::session::end_pairing(&p);
        }
        None => {}
    }

    // Acquire the engine connection. Default: BOOT a throwaway engine we own (a
    // baked --char triggers headless fast-boot; --full does a Title/UGC link
    // boot you then drive with `spawn`). `--no-boot`/`--attach`: connect to an
    // engine someone else launched on --port/--token.
    // `--attach` is handled above (adopt a running pair). With no pair to adopt it falls
    // through to here and means what it always did: do not boot, wait for an engine to dial in.
    let no_boot = args.iter().any(|a| a == "--no-boot" || a == "--attach");
    // When we BOOT a headless engine with a baked char (not --full, not --attach), the
    // engine reaches READY with all match content loaded but parked — the `s` start-match
    // is socket-driven and nobody has sent it yet. A true "quick boot" lands straight in a
    // match, so we auto-fire a single bare `s` once READY arrives (uses the baked default
    // char/stage/assist). Set below in the boot branch; None for --full / --attach.
    let mut autostart = false;
    let (reader, write_half, port, token, mut _guard) = if no_boot {
        let port = parse_port(args);
        let token = parse_token(args);
        eprintln!("peptide session: attaching on :{port} (waiting for engine to dial in)…");
        let (r, w) = crate::ui::await_engine(port, token.as_deref());
        (r, w, port, token.unwrap_or_default(), None)
    } else {
        // read by the patcher this launch spawns; a session without the flag patches as before
        if let Some(ids) = args.iter().position(|a| a == "--inject").and_then(|i| args.get(i + 1)) {
            crate::injections::launch_with(ids);
        }
        // a flag for one of Peptide's own injections is that injection, after the ones named
        if args.iter().any(|a| a == "--smooth" || a == "--unlocked-fps") { crate::injections::launch_also("unlocked-fps"); }
        if args.iter().any(|a| a == "--rollback") { crate::injections::launch_also("better-rollback"); }
        if args.iter().any(|a| a == "--hooks") { std::env::set_var("PEPTIDE_HOOKS", "1"); }
        let full = args.iter().any(|a| a == "--full");
        // `--char` may carry a comma-separated roster (e.g. `mario,mario`) so the auto-boot builds
        // a multi-player match directly; the patcher bakes player 1 (first token) and is told the
        // whole roster, so it knows which of the rest are built-in, and the rest resolve at launch
        // from the full roster the fastboot command carries.
        let bake: Option<String> = if full {
            None
        } else {
            let roster = arg_val(args, "--char").unwrap_or_else(|| crate::config::Config::load().char_name());
            Some(roster.split(',').map(str::trim).collect::<Vec<_>>().join(","))
        };
        autostart = bake.is_some();
        // `--stage` bakes a stage the same way `--char` bakes a character, which is what
        // makes a converted stage loadable at all (see patch_and_launch_with_progress).
        let bake_stage = arg_val(args, "--stage");
        if let Some(a) = arg_val(args, "--assist").filter(|s| !s.is_empty()) {
            std::env::set_var("FRAY_ASSIST", &a);
        }
        match crate::ui::patch_and_launch_with_progress(None, bake.as_deref(), bake_stage.as_deref()) {
            Ok((port, token, guard, listener)) => {
                // a session runs behind whatever the user is doing
                if let Some(pid) = guard.engine_pid() { crate::platform::keep_behind(pid); }
                eprintln!("peptide session: engine launched on :{port}; waiting for it to dial in…");
                match crate::ui::reawait_listener(listener, &token, 45) {
                    Some((r, w)) => (r, w, port, token, Some(guard)),
                    None => { eprintln!("peptide session: engine did not connect within 45s"); return; }
                }
            }
            Err(e) => { eprintln!("peptide session: boot failed: {e}"); return; }
        }
    };

    // Fresh log + control each run. Truncate control so stale queued commands
    // from a previous session are never replayed; we read only what's appended
    // after startup (tracked by byte offset).
    let log = match std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&logp) {
        Ok(f) => Arc::new(Mutex::new(f)),
        Err(e) => { eprintln!("peptide session: cannot open log {}: {e}", logp.display()); return; }
    };
    let _ = std::fs::write(&control, b"");
    let _ = &metap;
    crate::session::write_pairing(&dir, "fraymakers", port, &token,
                                  _guard.as_ref().and_then(|g| g.engine_pid()));

    // Float the transparent debugger HUD over the game, tailing this session's log. Engine-
    // agnostic: the SSF2 session spawns it the same way. On by default; opt out with
    // --no-overlay or PEPTIDE_OVERLAY=0. Killed when the session ends (drop + pid watchdog).
    let _overlay = crate::overlay::spawn_for_session(&logp, args, "fraymakers,hl");

    // socket -> log (+ stdout); signal READY once the engine reports it. Shares the
    // reader with `serve` via pump_engine_lines; the emit closure mirrors each line
    // to the log and collects the engine's RESDIAG breadcrumbs (the failing resource
    // id) so a crash report can name what didn't load — error.log alone can't.
    let done = Arc::new(AtomicBool::new(false));
    let resdiag = Arc::new(Mutex::new(Vec::<String>::new()));
    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    let (eval_tx, eval_rx) = mpsc::channel::<String>();
    {
        let log = Arc::clone(&log);
        let done = Arc::clone(&done);
        let resdiag = Arc::clone(&resdiag);
        thread::spawn(move || {
            pump_engine_lines(reader, &ready_tx, |raw, pretty| {
                // eval replies feed the host-side commands (await polls the animation clock over
                // this); without it `await` can never sample and silently does nothing.
                if let Some(v) = raw.strip_prefix("E:") { let _ = eval_tx.send(v.to_string()); }
                if raw.starts_with("RESDIAG") || raw.contains("resource id:") {
                    if let Ok(mut v) = resdiag.lock() { v.push(raw.to_string()); }
                }
                // A captured frame comes back as hex on this same stream. Decode it to the
                // requested PNG instead of logging it: the payload is megabytes of hex and the
                // artefact people want is the file.
                if let Some(hex) = raw.strip_prefix("SHOT:") {
                    slog(&log, &format!("<< {}", crate::debug_target::write_shot(hex)));
                    return;
                }
                slog(&log, pretty);
            });
            slog(&log, "<< [engine stream ended]");
            done.store(true, Relaxed);
        });
    }

    slog(&log, &format!("[session] dir={} port={} — waiting for engine READY…", dir.display(), port));
    // Soft READY wait: a freshly-booted engine emits READY; an attached one may
    // have sent it before we connected. Either way proceed after the wait so
    // `--attach` to a live match still works.
    let interactive = want_interactive(args);
    let how = if interactive { "type commands here, or peptide tell \"<cmd>\"" } else { "peptide tell \"<cmd>\"" };
    match ready_rx.recv_timeout(Duration::from_secs(60)) {
        Ok(()) => slog(&log, &format!("[session] engine READY — accepting commands ({how})")),
        Err(_) => slog(&log, &format!("[session] no READY within 60s — accepting commands anyway ({how}, attach mode?)")),
    }

    // Foreground REPL: also take commands typed at this terminal. They're appended to the
    // control file so they share the one dispatch path below (and `tell` keeps working).
    // This is the terminal equivalent of the GUI chat — hold focus, send, watch replies.
    if interactive {
        slog(&log, "[session] interactive — type a command and press Enter (`exit` or Ctrl-C to quit, Ctrl-D stops input)");
        spawn_stdin_feeder(control.clone(), Arc::clone(&log));
    }

    // Poll the control file for newly-appended command lines and dispatch them.
    let mut writer = write_half;

    // Quick boot: a baked-char headless boot lands straight in a match. The engine is
    // READY with all content loaded but the `s` start-match is socket-driven, so fire the
    // shared fastboot command now. The decision + command live in `fastboot` (one home for
    // CLI + GUI). --full/--attach already cleared `autostart` → link-only boot.
    // an injection loads now, before any match is launched: the game sets its interpreter up
    // (and loads commands.hsx, the injections and their pictures into it) when it is first sent
    // a line, and that must not be in the middle of a match
    if std::env::var("PEPTIDE_INJECTIONS").is_ok_and(|v| !v.trim().is_empty()) {
        process_cmd(&mut writer, "e 0", &log, &eval_rx);
    }
    if autostart {
        let opts = crate::fastboot::BootOptions::from_cli(args);
        if let Some(cmd) = crate::fastboot::command(crate::fastboot::Engine::Fraymakers, &opts) {
            slog(&log, &format!("[session] quick boot — auto-launching ({cmd})"));
            process_cmd(&mut writer, &cmd, &log, &eval_rx);
        }
    }
    let mut asked_exit = false;
    // Shared control-file tail loop (see `session::tail_control`). Stop when the engine
    // stream ends (the reader thread set `done`); each line is sent to the engine.
    crate::session::tail_control(
        &control,
        // how often the command file is looked at: a command waits this long at most before it
        // is sent, so a caller sending many (a render, a gate) is not held up by it
        Duration::from_millis(4),
        || {
            if done.load(Relaxed) {
                slog(&log, "[session] engine gone; exiting");
                // a moment for the process to be reaped, then the one fact that tells a crash
                // from a kill from a quit
                thread::sleep(Duration::from_millis(300));
                if let Some(how) = _guard.as_mut().and_then(|g| g.exit_status()) {
                    slog(&log, &format!("[session] the game ended: {how}"));
                }
                true
            } else {
                false
            }
        },
        |raw| {
            if matches!(crate::interpreter::parse(raw), crate::interpreter::Command::Exit) { asked_exit = true; }
            process_cmd(&mut writer, raw, &log, &eval_rx);
            true
        },
    );

    // (a game told to exit closes the link from its side: that ending is not a crash, whatever its log holds)
    if asked_exit {
        slog(&log, "[session] the game exited as asked");
        return;
    }
    // Crash triage: the engine vanished. Gather the diagnostics needed to find
    // the failing resource — the engine's error.log + the RESDIAG breadcrumbs
    // (the resource id error.log lacks) — interpret them, and write a dedicated
    // crash.log in the session dir (read it with `peptide log --crash`).
    write_crash_log(&dir, port, &resdiag, &log);
}

/// Build the session's crash.log from the engine's error.log + collected RESDIAG
/// breadcrumbs, and echo the plain-English interpretation into the session log.
fn write_crash_log(dir: &std::path::Path, port: u16, resdiag: &Arc<Mutex<Vec<String>>>, log: &Arc<Mutex<std::fs::File>>) {
    // Let the engine's crash handler finish flushing error.log after the socket EOF.
    thread::sleep(Duration::from_millis(700));
    let elog = crate::config::Config::load().fraymakers_root()
        .map(|r| r.join("error.log"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let breadcrumbs: Vec<String> = resdiag.lock().map(|v| v.clone()).unwrap_or_default();
    if elog.trim().is_empty() && breadcrumbs.is_empty() {
        slog(log, "[session] engine exited with no error.log (clean shutdown or no crash dump)");
        return;
    }
    let interp = crate::interpreter::interpret_crash(&elog, &breadcrumbs);
    let mut report = String::new();
    report.push_str(&format!("peptide session crash report  (port={port}, dir={})\n\n", dir.display()));
    if let Some(ref i) = interp {
        report.push_str("== what happened ==\n");
        report.push_str(i);
        report.push_str("\n\n");
    }
    if !breadcrumbs.is_empty() {
        report.push_str("== RESDIAG breadcrumbs (engine resource-load trail) ==\n");
        for b in &breadcrumbs { report.push_str(b); report.push('\n'); }
        report.push('\n');
    }
    report.push_str("== engine error.log ==\n");
    report.push_str(if elog.trim().is_empty() { "(empty / not found)\n" } else { &elog });
    let crashp = dir.join("crash.log");
    let _ = std::fs::write(&crashp, &report);
    slog(log, &format!("[session] CRASH — full diagnostics in {} (peptide log --crash)", crashp.display()));
    if let Some(i) = interp {
        for l in i.lines() { slog(log, &format!("[crash] {l}")); }
    }
}

const TELL_USAGE: &str = "usage: peptide tell [--dir D] \"<command>\"  |  peptide tell --file <path>\n\
    queues a command for the running `peptide session` (`exit` shuts the game down); read the replies with `peptide log`";

/// `peptide tell [--dir D] "<command>"` — queue one command for a running session.
pub fn tell(args: &[String]) {
    if matches!(tell_command(args).trim(), "--help" | "-h") {
        println!("{TELL_USAGE}");
        return;
    }
    let dir = session_dir(args);
    let control = dir.join("control");
    if !control.exists() {
        eprintln!("peptide tell: no session at {} — start one with `peptide session`", dir.display());
        std::process::exit(1);
    }

    // Batch mode: `tell --file <path>` queues every command in a file in one go (one per
    // line; blank lines and `#` comments are skipped). The lines share the session's single
    // dispatch path, so a file can mix engine commands, `e <hscript>`, and `seq`/`hold`
    // inputs — a whole test scenario from disk. Covers peptide todo #9 (CLI half).
    if let Some(path) = arg_val(args, "--file").or_else(|| arg_val(args, "-F")) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => { eprintln!("peptide tell: cannot read batch file {path}: {e}"); std::process::exit(1); }
        };
        let lines: Vec<&str> = text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        if lines.is_empty() {
            eprintln!("peptide tell: batch file {path} has no commands (blank/comment-only)");
            std::process::exit(1);
        }
        match std::fs::OpenOptions::new().append(true).open(&control) {
            Ok(mut f) => {
                for l in &lines {
                    if writeln!(f, "{l}").is_err() {
                        eprintln!("peptide tell: write failed mid-batch"); std::process::exit(1);
                    }
                }
                eprintln!("peptide tell: queued {} command(s) from {path}", lines.len());
            }
            Err(e) => { eprintln!("peptide tell: cannot write {}: {e}", control.display()); std::process::exit(1); }
        }
        return;
    }

    // The command is everything that is not a flag (so both quoted "spawn sandbag"
    // and bare `tell spawn sandbag` work), and `--dir D` may sit on either side of it:
    // a trailing `--dir` used to ride into the command text, where `seq` read it as a
    // control name and dropped the whole line.
    let cmd = tell_command(args);
    if cmd.trim().is_empty() {
        eprintln!("{TELL_USAGE}");
        std::process::exit(2);
    }
    match std::fs::OpenOptions::new().append(true).open(&control) {
        Ok(mut f) => {
            if writeln!(f, "{}", cmd.trim()).is_ok() {
                eprintln!("peptide tell: queued {:?}", cmd.trim());
            } else {
                eprintln!("peptide tell: write failed");
                std::process::exit(1);
            }
        }
        Err(e) => { eprintln!("peptide tell: cannot write {}: {e}", control.display()); std::process::exit(1); }
    }
}

/// `peptide log [--dir D] [-n N] [--follow] [--crash]` — print the session's
/// engine output, or the crash report (`--crash`).
pub fn log(args: &[String]) {
    let dir = session_dir(args);
    if args.iter().any(|a| a == "--crash") {
        let crashp = dir.join("crash.log");
        match std::fs::read_to_string(&crashp) {
            Ok(c) => print!("{c}"),
            Err(_) => eprintln!("peptide log: no crash report at {} (the engine didn't crash, or no session ran)", crashp.display()),
        }
        return;
    }
    let logp = dir.join("out.log");
    let follow = args.iter().any(|a| a == "--follow" || a == "-f");
    let n: usize = arg_val(args, "-n").or_else(|| arg_val(args, "--tail"))
        .and_then(|s| s.parse().ok()).unwrap_or(40);
    if !logp.exists() {
        eprintln!("peptide log: no session log at {} — start one with `peptide session`", logp.display());
        std::process::exit(1);
    }
    let content = std::fs::read_to_string(&logp).unwrap_or_default();
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(n);
    for l in &lines[start..] { println!("{l}"); }
    if follow {
        let mut offset = content.len() as u64;
        loop {
            thread::sleep(Duration::from_millis(200));
            if let Ok(mut f) = std::fs::File::open(&logp) {
                use std::io::Seek;
                if f.seek(std::io::SeekFrom::Start(offset)).is_ok() {
                    let mut chunk = String::new();
                    if let Ok(k) = f.read_to_string(&mut chunk) {
                        if k > 0 { offset += k as u64; print!("{chunk}"); let _ = std::io::stdout().flush(); }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tell_tests {
    use super::tell_command;
    fn v(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }
    #[test]
    fn dir_flag_on_either_side_of_the_command() {
        assert_eq!(tell_command(&v(&["--dir", "/x", "seq right:20"])), "seq right:20");
        assert_eq!(tell_command(&v(&["seq right:20", "--dir", "/x"])), "seq right:20");
        assert_eq!(tell_command(&v(&["spawn", "sandbag"])), "spawn sandbag");
        assert_eq!(tell_command(&v(&["--dir", "/x"])), "");
    }
    #[test]
    fn help_is_printed_not_sent() {
        let dir = std::env::temp_dir().join(format!("peptide-tell-help-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("control"), "").unwrap();
        let d = dir.display().to_string();
        super::tell(&v(&["--help", "--dir", &d]));
        super::tell(&v(&["--dir", &d, "-h"]));
        assert_eq!(std::fs::read_to_string(dir.join("control")).unwrap(), "");
        super::tell(&v(&["--dir", &d, "help"]));
        assert_eq!(std::fs::read_to_string(dir.join("control")).unwrap(), "help\n", "a command that is not the flag is queued");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

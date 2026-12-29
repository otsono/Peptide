//! session — shared plumbing for the CLI session loops (`peptide session` /
//! `peptide ssf2 session`).
//!
//! The two engines drive commands over different transports (Fraymakers = an async
//! full-duplex socket with a reader thread; SSF2 = synchronous request/response RPC),
//! so their boot/ready halves stay engine-specific — that split is honest, not
//! accidental. What they DO share is the front end of the loop: tailing the session
//! control file and dispatching each newly-appended line. That boilerplate lived twice;
//! it lives here once now.
//!
//! The GUI does not use this — it's event-loop driven over webview IPC, not a control
//! file — which is exactly why the shared surface is the control-file tail and not a
//! grand unified "session" object.

use std::io::Write;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// Classification sink for the Fraymakers engine line stream. The byte-framing and the
/// line classification (RESDIAG breadcrumb / channel feed / ANIM telemetry / READY /
/// normal line) are shared by the CLI session loop and the GUI reader — they differ ONLY
/// in where each class is routed, which is what a sink implements. Default methods are
/// no-ops, so each sink overrides just the classes it cares about (e.g. the GUI drops ANIM
/// from the chat; the CLI drops channel feeds from the log).
pub trait FrayStreamSink {
    /// The engine reported READY (boot complete / match-ready).
    fn on_ready(&mut self) {}
    /// A `RESDIAG:` breadcrumb (the failing resource id) — for the enhanced crash log.
    fn on_resdiag(&mut self, _line: &str) {}
    /// A channel feed (`matchStatus`, `charIcon`, …) → its widget, not the transcript.
    fn on_channel(&mut self, _channel: &str, _payload: &str) {}
    /// Per-transition `ANIM:<state>` telemetry (fires on change).
    fn on_anim(&mut self, _state: &str) {}
    /// Per-frame `FRAME:` telemetry, the driven fighter's own animation each frame.
    fn on_frame(&mut self, _payload: &str) {}
    /// A normal engine line (includes the READY line itself, after `on_ready`).
    fn on_line(&mut self, _raw: &str) {}
    /// The game is about to end its process, by its own quit or its window's close.
    fn on_bye(&mut self) {}
    /// The socket closed (engine gone) or a read error ended the stream.
    fn on_eof(&mut self) {}
}

/// Read the Fraymakers engine socket byte-by-byte, frame `\n`-terminated lines, classify
/// each, and dispatch to `sink`. The ONE place FM stream framing + classification lives —
/// the CLI session and the GUI both drive it, differing only in their sink. Returns when
/// the stream ends (EOF / error), after calling `sink.on_eof()`.
pub fn pump_fray_stream(mut reader: BufReader<TcpStream>, sink: &mut impl FrayStreamSink) {
    let mut buf: Vec<u8> = Vec::with_capacity(256);
    let mut one = [0u8; 1];
    loop {
        match reader.read(&mut one) {
            Ok(0) => { sink.on_eof(); break; } // clean EOF
            Ok(_) => {
                if one[0] == b'\n' {
                    let line = String::from_utf8_lossy(&buf).trim_end_matches('\r').to_string();
                    buf.clear();
                    if line == "BYE" {
                        sink.on_bye();
                    } else if line.contains("RESDIAG:") {
                        sink.on_resdiag(&line);
                    } else if let Some((ch, payload)) = crate::interpreter::channel_payload(&line) {
                        sink.on_channel(ch, payload);
                    } else if let Some(state) = line.strip_prefix("FRAME:") {
                        // Per-frame timing telemetry. Routed OUT of the normal line path
                        // (60/sec would swamp the log) into the frame buffer `trace` reads,
                        // mirroring how the SSF2 reader routes its own FRAME: pushes.
                        crate::debug_target::push_frame(state);
                        frame_tick();
                        sink.on_frame(state);
                    } else if let Some(state) = line.strip_prefix("ANIM:") {
                        sink.on_anim(state);
                    } else {
                        if line.contains("READY") { sink.on_ready(); }
                        sink.on_line(&line);
                    }
                } else {
                    buf.push(one[0]);
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => { sink.on_eof(); break; } // transient/decode error: stop mirroring
        }
    }
}

/// Tail `control`, dispatching each newly-appended, non-empty line to `on_line`.
///
/// - `tick` is polled once per cycle BEFORE reading; return `true` to stop the loop
///   (e.g. the engine stream ended). Use it for periodic liveness checks.
/// - `on_line` handles one command line; return `false` to stop the loop after it
///   (e.g. an `exit`/`quit` command). Lines are already trimmed and non-empty.
///
/// Blocks until either callback asks to stop. Tracks the read offset so only content
/// appended after the previous read is dispatched (stale queued commands aren't replayed
/// — the caller truncates the file at startup).
// ── the frame clock: the engine's own frames, as a thing to block on ─────────────────────
//
// both engines push one line per frame for the driven fighter. counting those is a clock
// that runs at the engine's rate, whatever speed it is set to, and a wait on it ends the
// moment the frame arrives: no host-side poll, no sleep sized for the slowest case.
static FRAME_CLOCK: (std::sync::Mutex<u64>, std::sync::Condvar) =
    (std::sync::Mutex::new(0), std::sync::Condvar::new());

/// one engine frame has arrived (called by the stream pumps, once per pushed frame).
pub fn frame_tick() {
    let (m, cv) = &FRAME_CLOCK;
    *m.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    cv.notify_all();
}

/// every frame the session has seen since it connected: the engine's own count of the match
/// so far, which is what two engines are brought to the same moment of by
pub fn frames_seen() -> u64 {
    *FRAME_CLOCK.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// block until `n` more frames have arrived, or `timeout` passes: the frames that did.
pub fn frame_wait(n: u64, timeout: Duration) -> u64 {
    let (m, cv) = &FRAME_CLOCK;
    let mut count = m.lock().unwrap_or_else(|e| e.into_inner());
    let start = *count;
    let deadline = Instant::now() + timeout;
    while *count < start + n {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() { break; }
        count = cv.wait_timeout(count, left).unwrap_or_else(|e| e.into_inner()).0;
    }
    *count - start
}

/// the reply to `tick N`: waited on the engine's clock, or ran out of patience first.
pub fn frame_wait_reply(n: u32) -> String {
    // a frame is 16ms at the slowest either engine runs; ten times that is a wedged engine
    let got = frame_wait(n as u64, Duration::from_millis(500 + 200 * n as u64));
    if got >= n as u64 { format!("TICK:{n} frames") } else { format!("TICK:timeout after {got} of {n} frames") }
}

pub fn tail_control(
    control: &Path,
    poll: Duration,
    mut tick: impl FnMut() -> bool,
    mut on_line: impl FnMut(&str) -> bool,
) {
    let mut offset: u64 = 0;
    let mut leftover = String::new();
    loop {
        if tick() {
            break;
        }
        if let Ok(mut f) = std::fs::File::open(control) {
            // a file shorter than what has been read was written over (the next session asking
            // this one to exit): it is read from its start
            if f.metadata().is_ok_and(|m| m.len() < offset) {
                offset = 0;
            }
            if f.seek(SeekFrom::Start(offset)).is_ok() {
                let mut chunk = String::new();
                if let Ok(n) = f.read_to_string(&mut chunk) {
                    if n > 0 {
                        offset += n as u64;
                        leftover.push_str(&chunk);
                        let mut stop = false;
                        while let Some(nl) = leftover.find('\n') {
                            let raw: String = leftover.drain(..=nl).collect();
                            let raw = raw.trim();
                            if raw.is_empty() {
                                continue;
                            }
                            if !on_line(raw) {
                                stop = true;
                                break;
                            }
                        }
                        if stop {
                            break;
                        }
                    }
                }
            }
        }
        // woken by the next engine frame, so a command and an announcement are both picked
        // up within a frame of arriving; `poll` only bounds the wait when no frames come
        frame_wait(1, poll);
    }
}

// ── the running pairing: one peptide session + the game it drives ─────────────────────
//
// A session records itself so the NEXT one can find it. Without that, launching a second
// session leaves the first one holding a game that still owns the port and the control
// file, and the two fight: commands land in whichever daemon read the file first, and the
// orphaned game sits there rendering a match nobody is talking to.

/// What a live session left behind: where to talk to it, and who to signal.
#[derive(Debug, Clone)]
pub struct Pairing {
    /// the game this session started has ended (one still starting is not written down yet)
    pub game_gone: bool,
    pub dir: std::path::PathBuf,
    /// The peptide session daemon.
    pub pid: u32,
    /// When the daemon started: with `pid`, which process it is (see [`ours`]).
    pub pid_start: u64,
    /// The game it launched, when it launched one (`--attach` sessions adopt a game they
    /// did not start, and must not kill it).
    pub engine_pid: Option<u32>,
    /// When the game started.
    pub engine_start: Option<u64>,
    pub engine: String,
    pub port: u16,
}

fn read_kv(dir: &std::path::Path) -> std::collections::HashMap<String, String> {
    std::fs::read_to_string(dir.join("meta")).unwrap_or_default().lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

/// Is this process still there? Signal 0 asks the kernel without touching the process.
#[cfg(target_os = "macos")]
fn zombie(pid: u32) -> bool {
    // (the process table still lists it, as a zombie: its own info is no longer given)
    // (the process entry as the kernel lays it out on 64-bit macOS: 648 bytes, its state at 36)
    const SIZE: usize = 648;
    const STAT: usize = 36;
    const SZOMB: u8 = 5;
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid as i32];
    let mut info = [0u8; SIZE];
    let mut size = SIZE;
    let got = unsafe { libc::sysctl(mib.as_mut_ptr(), 4, info.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    got == 0 && size == SIZE && info[STAT] == SZOMB
}
#[cfg(all(unix, not(target_os = "macos")))]
fn zombie(pid: u32) -> bool {
    // (the state follows the name in parentheses, which may itself hold spaces)
    std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|t| t.rsplit_once(')').map(|(_, r)| r.trim_start().starts_with('Z'))).unwrap_or(false)
}

pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 { return false; }
    // (a game that has exited and was not yet reaped by the session that started it is not alive)
    #[cfg(unix)]
    { (unsafe { libc::kill(pid as i32, 0) == 0 }) && !zombie(pid) }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() { return false; }
            let mut code = 0u32;
            let asked = GetExitCodeProcess(process, &mut code);
            CloseHandle(process);
            asked != 0 && code == STILL_ACTIVE as u32
        }
    }
    #[cfg(not(any(unix, windows)))]
    { std::path::Path::new(&format!("/proc/{pid}")).exists() }
}

/// Is `pid` still the process that started at `start`? A pid written down before a crash or a
/// restart can belong to some other program by now, and that one must never be signalled.
pub fn ours(pid: u32, start: u64) -> bool {
    pid_alive(pid) && crate::platform::process_start_time(pid) == Some(start)
}

/// End a process that would not go when asked.
fn end_process(pid: u32) {
    #[cfg(unix)]
    unsafe { libc::kill(pid as i32, libc::SIGTERM); }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !process.is_null() {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// The session running in `dir`, if one still is. A stale meta file (the daemon died, or
/// the machine restarted) reads as no pairing rather than as a session to talk to.
/// A meta without the start times (written before they were kept) is stale too: its pids can't
/// be told from whatever got those numbers since.
pub fn live_pairing(dir: &std::path::Path) -> Option<Pairing> {
    let kv = read_kv(dir);
    let pid: u32 = kv.get("pid")?.parse().ok()?;
    let pid_start: u64 = kv.get("pid_start")?.parse().ok()?;
    if !ours(pid, pid_start) { return None; }
    let engine = kv.get("engine_pid").and_then(|s| s.parse::<u32>().ok())
        .zip(kv.get("engine_start").and_then(|s| s.parse::<u64>().ok()))
        .filter(|&(p, start)| ours(p, start));
    let game_gone = engine.is_none() && kv.get("engine_pid").is_some_and(|p| !p.is_empty());
    Some(Pairing {
        game_gone,
        dir: dir.to_path_buf(),
        pid,
        pid_start,
        engine_pid: engine.map(|(p, _)| p),
        engine_start: engine.map(|(_, start)| start),
        engine: kv.get("engine").cloned().unwrap_or_else(|| "fraymakers".into()),
        port: kv.get("port").and_then(|s| s.parse().ok()).unwrap_or(0),
    })
}

/// A game already open is driven, not replaced: the session already running is handed the
/// match this launch asks for (its `spawn`, or nothing when no roster was named), and this
/// process goes away. `--fresh` is the way to say "a new game regardless". Returns false
/// when the old pair has no live game to hand the match to (then it is replaced).
pub fn adopt_pairing(p: &Pairing, spawn: Option<&str>, args: &[String], tell: &str) -> bool {
    if args.iter().any(|a| a == "--fresh") { return false; }
    let game_alive = !p.game_gone && match (p.engine_pid, p.engine_start) { (Some(e), Some(start)) => ours(e, start), _ => true };
    if !game_alive { return false; }
    match spawn {
        Some(cmd) => {
            let mut f = match std::fs::OpenOptions::new().append(true).open(p.dir.join("control")) {
                Ok(f) => f, Err(_) => return false,
            };
            let _ = writeln!(f, "{cmd}");
            println!("peptide: the {} game is already open (session pid {}, port {}); starting the match there instead of launching another.\n  sent: {cmd}\n  drive it with: {tell} \"<cmd>\"  (--fresh launches a new game)",
                     p.engine, p.pid, p.port);
        }
        None => {
            println!("peptide: the {} game is already open (session pid {}, port {}); nothing launched.\n  drive it with: {tell} \"<cmd>\"  (--fresh launches a new game)",
                     p.engine, p.pid, p.port);
        }
    }
    true
}

/// Stand the previous pairing down before taking its place: ask the daemon to exit through
/// its own control file first (so it shuts the game down the clean way it already knows),
/// and only signal it directly if it will not go.
pub fn end_pairing(p: &Pairing) {
    // (every signal below is sent only while the pid is still the process the meta recorded)
    let game = p.engine_pid.zip(p.engine_start).filter(|&(e, start)| ours(e, start));
    // (a game held still is let go first: a stopped process answers nothing, not even being asked to end)
    if let Some((e, _)) = game { crate::platform::hold_process(e, false); }
    if ours(p.pid, p.pid_start) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p.dir.join("control")) {
            use std::io::Write;
            let _ = f.write_all(b"exit\n");
        }
        for _ in 0..40 {
            if !ours(p.pid, p.pid_start) { break; }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if ours(p.pid, p.pid_start) { end_process(p.pid); }
    }
    // the game is only ended if this session started it AND it outlived its daemon
    if let Some((e, start)) = game {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if ours(e, start) { end_process(e); }
    }
    let _ = std::fs::remove_file(p.dir.join("meta"));
}

/// Record this pairing so the next session can find (or replace) it.
/// Each pid goes with when its process started, so a later reader can tell it from another
/// process that got the same number.
pub fn write_pairing(dir: &std::path::Path, engine: &str, port: u16, token: &str, engine_pid: Option<u32>) {
    let me = std::process::id();
    let start = |p: u32| crate::platform::process_start_time(p).map(|t| t.to_string()).unwrap_or_default();
    let ep = engine_pid.map(|p| p.to_string()).unwrap_or_default();
    let es = engine_pid.map(start).unwrap_or_default();
    let _ = std::fs::write(dir.join("meta"), format!(
        "port={port}\ntoken={token}\ncontrol={}\nlog={}\npid={me}\npid_start={}\nengine={engine}\nengine_pid={ep}\nengine_start={es}\n",
        dir.join("control").display(), dir.join("out.log").display(), start(me)));
}

/// A running session's folder, as the terminal reaches it: commands go in at its control file and
/// everything the game says comes out in its log. Both engines' sessions keep one, so `tell`, `log`
/// and `send` are one thing on both; `cli` is how the command was typed (`peptide`, `peptide ssf2`),
/// for what they say.
pub struct SessionDir {
    pub dir: std::path::PathBuf,
    pub cli: &'static str,
}

impl SessionDir {
    /// `tell [--dir D] "<command>"` or `tell --file <path>`: queue a command, or every command in a
    /// file (one a line; blank lines and `#` notes skipped), for the running session
    pub fn tell(&self, args: &[String]) {
        let cli = self.cli;
        let usage = format!("usage: {cli} tell [--dir D] \"<command>\"  |  {cli} tell --file <path>\n\
            queues a command for the running `{cli} session` (`exit` shuts the game down); read the replies with `{cli} log`");
        if matches!(crate::engine_link::tell_command(args).trim(), "--help" | "-h") {
            println!("{usage}");
            return;
        }
        let control = self.dir.join("control");
        if !control.exists() {
            eprintln!("{cli} tell: no session at {} — start one with `{cli} session`", self.dir.display());
            std::process::exit(1);
        }
        let lines: Vec<String> = match crate::arg_val(args, "--file").or_else(|| crate::arg_val(args, "-F")) {
            Some(path) => {
                let text = match std::fs::read_to_string(&path) {
                    Ok(t) => t,
                    Err(e) => { eprintln!("{cli} tell: cannot read batch file {path}: {e}"); std::process::exit(1); }
                };
                let lines: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect();
                if lines.is_empty() {
                    eprintln!("{cli} tell: batch file {path} has no commands (blank/comment-only)");
                    std::process::exit(1);
                }
                lines
            }
            // the command is every word that is not a `--dir D` pair, so the flag may lead or trail it
            None => {
                let cmd = crate::engine_link::tell_command(args);
                if cmd.trim().is_empty() {
                    eprintln!("{usage}");
                    std::process::exit(2);
                }
                vec![cmd.trim().to_string()]
            }
        };
        match std::fs::OpenOptions::new().append(true).open(&control) {
            Ok(mut f) => {
                for l in &lines {
                    if writeln!(f, "{l}").is_err() { eprintln!("{cli} tell: write failed"); std::process::exit(1); }
                }
                match lines.as_slice() {
                    [one] => eprintln!("{cli} tell: queued {one:?}"),
                    many => eprintln!("{cli} tell: queued {} command(s)", many.len()),
                }
            }
            Err(e) => { eprintln!("{cli} tell: cannot write {}: {e}", control.display()); std::process::exit(1); }
        }
    }

    /// `log [--dir D] [-n N] [--follow] [--crash]`: the session's last lines of game output, the
    /// lines as they come (`--follow`), or the crash report (`--crash`)
    pub fn log(&self, args: &[String]) {
        let cli = self.cli;
        if args.iter().any(|a| a == "--crash") {
            let crashp = self.dir.join("crash.log");
            match std::fs::read_to_string(&crashp) {
                Ok(c) => print!("{c}"),
                Err(_) => eprintln!("{cli} log: no crash report at {} (the engine didn't crash, or no session ran)", crashp.display()),
            }
            return;
        }
        let logp = self.dir.join("out.log");
        let n: usize = crate::arg_val(args, "-n").or_else(|| crate::arg_val(args, "--tail")).and_then(|s| s.parse().ok()).unwrap_or(40);
        if !logp.exists() {
            eprintln!("{cli} log: no session log at {} — start one with `{cli} session`", logp.display());
            std::process::exit(1);
        }
        let content = std::fs::read_to_string(&logp).unwrap_or_default();
        let lines: Vec<&str> = content.lines().collect();
        for l in &lines[lines.len().saturating_sub(n)..] { println!("{l}"); }
        if args.iter().any(|a| a == "--follow" || a == "-f") {
            let mut offset = content.len() as u64;
            loop {
                // the log is a file the session appends to: there is no event to wake on, so it is
                // read again after a short pause
                std::thread::sleep(Duration::from_millis(200));
                if let Ok(mut f) = std::fs::File::open(&logp) {
                    if f.seek(SeekFrom::Start(offset)).is_ok() {
                        let mut chunk = String::new();
                        if let Ok(k) = f.read_to_string(&mut chunk) {
                            if k > 0 { offset += k as u64; print!("{chunk}"); let _ = std::io::stdout().flush(); }
                        }
                    }
                }
            }
        }
    }

    /// one command sent to the running session, and its reply: the session writes `>> <cmd>` and then
    /// `<< <reply>` to its log, so the reply is the first `<< ` line after where the log ended
    pub fn send(&self, cmd: &str, within: Duration) -> anyhow::Result<String> {
        let cli = self.cli;
        let control = self.dir.join("control");
        let logp = self.dir.join("out.log");
        if !control.exists() {
            anyhow::bail!("no session at {} — start one with `{cli} session`", self.dir.display());
        }
        let mut offset = std::fs::metadata(&logp).map(|m| m.len()).unwrap_or(0);
        writeln!(std::fs::OpenOptions::new().append(true).open(&control)?, "{cmd}")?;
        let mut pending = String::new();
        let deadline = Instant::now() + within;
        while Instant::now() < deadline {
            // the log is a file the session appends to: there is no event to wake on, so it is read
            // again after a short pause
            std::thread::sleep(Duration::from_millis(80));
            let Ok(mut f) = std::fs::File::open(&logp) else { continue };
            if f.seek(SeekFrom::Start(offset)).is_err() { continue }
            let mut chunk = String::new();
            let Ok(k) = f.read_to_string(&mut chunk) else { continue };
            offset += k as u64;
            pending.push_str(&chunk);
            // (only whole lines: a reply still being written is read when it is done)
            let whole = &pending[..pending.rfind('\n').map_or(0, |i| i + 1)];
            if let Some(reply) = whole.lines().find_map(|l| l.strip_prefix("<< ")) {
                return Ok(reply.to_string());
            }
        }
        anyhow::bail!("no reply from the session within {}s", within.as_secs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("peptide-pairing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_pairing_is_live_only_while_its_pid_is_the_process_that_wrote_it() {
        let dir = meta_dir("live");
        write_pairing(&dir, "fraymakers", 1234, "t", None);
        let p = live_pairing(&dir).expect("this process wrote it and is still running");
        assert_eq!((p.pid, p.port, p.engine_pid), (std::process::id(), 1234, None));
        // the same pid, started at another time: some other program got the number
        let meta = std::fs::read_to_string(dir.join("meta")).unwrap();
        let other = meta.lines().map(|l| if l.starts_with("pid_start=") { "pid_start=1".to_string() } else { l.to_string() })
            .collect::<Vec<_>>().join("\n");
        std::fs::write(dir.join("meta"), &other).unwrap();
        assert!(live_pairing(&dir).is_none(), "a reused pid is not this session");
        // a meta from before start times were kept can't be told apart, so it is stale
        let old = meta.lines().filter(|l| !l.starts_with("pid_start=") && !l.starts_with("engine_start=")).collect::<Vec<_>>().join("\n");
        std::fs::write(dir.join("meta"), &old).unwrap();
        assert!(live_pairing(&dir).is_none(), "an old meta is stale");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_pid_that_is_no_longer_the_game_is_dropped() {
        let dir = meta_dir("engine");
        // (this process stands in for the game: alive, with a known start time)
        write_pairing(&dir, "ssf2", 1, "", Some(std::process::id()));
        assert_eq!(live_pairing(&dir).and_then(|p| p.engine_pid), Some(std::process::id()));
        let meta = std::fs::read_to_string(dir.join("meta")).unwrap();
        let other = meta.lines().map(|l| if l.starts_with("engine_start=") { "engine_start=1".to_string() } else { l.to_string() })
            .collect::<Vec<_>>().join("\n");
        std::fs::write(dir.join("meta"), &other).unwrap();
        let p = live_pairing(&dir).expect("the daemon itself is still this process");
        assert_eq!(p.engine_pid, None, "a game pid now held by another process is not the game");
        assert!(p.game_gone && !adopt_pairing(&p, Some("spawn a b"), &[], ""), "a session whose game has ended takes no match");
        write_pairing(&dir, "ssf2", 1, "", None);
        assert!(!live_pairing(&dir).unwrap().game_gone, "a game not written down yet is still starting");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

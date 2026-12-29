//! ssf2_link — the HOST side of the SSF2 runtime link, mirroring the Fraymakers
//! `engine_link.rs` (session / tell / log / send) but for the AVM2 engine over an ASYNC
//! TCP SOCKET. The patched SSF2 dials into our loopback server (the port is baked
//! into the link at patch time) and answers on `socketData` events.
//!
//! This replaced the old per-frame FileStream IPC: its synchronous reads ran every
//! frame and starved SSF2's async resource loader (breaking spawns). Event-driven
//! socket IO touches the engine ONLY when we send a command, so the loader runs
//! undisturbed — the same transport model as Fraymakers' loopback socket.
//!
//! Wire protocol (request/response, one command at a time over the persistent
//! connection): host writes "<seq>\t<verb>\t<a1>\t<a2>"; the engine replies
//! "<seq> <result>\n". The seq disambiguates; a socket EOF means SSF2 went away.

use anyhow::{bail, Result};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use crate::arg_val;

/// Path for the per-frame jump-probe trajectory CSV. Computed at call time so it
/// resolves to the platform temp dir on both macOS (`/tmp/`) and Windows (`%TEMP%`).
/// Uses forward slashes so Flash's `FileStream` accepts the path on Windows too.
/// The frames the engine has PUSHED since the last `record`.
///
/// Mirrors the Fraymakers side, where the engine pushes `ANIM:` telemetry over the harness
/// socket and the host's stream pump routes it by prefix. SSF2's injected recorder
/// (`abc_inject::inject_frame_recorder`) pushes
/// `FRAME:<label>|<frame>|<x>|<y>|<xspeed>|<yspeed>|<netx>|<nety>|<damage>|<player>` on the same
/// socket the command protocol uses; the response reader is seq-matched, so these arrive as
/// non-matching lines and are routed here instead of dropped.
static FRAMES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Animation-label TRANSITIONS derived from the pushed frame stream. The session used to
/// get this by polling the engine every 300ms, which existed only because the link was
/// request/response with nothing engine-initiated. The engine pushes a label every frame
/// now, so a change is simply the previous line's label differing from this one.
static ANIM_CHANGES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Engine-side errors pushed as `SCRIPTERR:` lines (see abc_inject::inject_error_reporter).
static ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Drain the engine errors seen since the last call.
pub fn errors_take() -> Vec<String> {
    std::mem::take(&mut *ERRORS.lock().unwrap_or_else(|e| e.into_inner()))
}
static LAST_LABEL: Mutex<String> = Mutex::new(String::new());
/// what each fighter had taken a frame ago (nothing known yet: NAN), so that a hit is seen as it lands
static TAKEN: Mutex<[f64; 4]> = Mutex::new([f64::NAN; 4]);
/// where the reader thread writes an announcement the moment it sees it. set by the session:
/// queued for the session loop instead, an announcement could trail a reply the loop was
/// writing when the frame arrived, and a driver reading the two in order was misled
static PUSH_LOG: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// announce animation changes and engine errors straight into this log as they arrive.
pub fn set_push_log(path: std::path::PathBuf) {
    *PUSH_LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
}

fn push_log(line: &str) -> bool {
    let guard = PUSH_LOG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = guard.as_ref() else { return false };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{line}");
    }
    println!("{line}");
    true
}

/// A new match: the last announced label is forgotten, so the new fighter's first label is
/// announced even when it is the same word the old fighter ended on.
pub fn anim_reset() {
    LAST_LABEL.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *TAKEN.lock().unwrap_or_else(|e| e.into_inner()) = [f64::NAN; 4];
    FRAMES.lock().unwrap().clear();
}

/// Drain the animation transitions seen since the last call.
pub fn anim_changes_take() -> Vec<String> {
    std::mem::take(&mut *ANIM_CHANGES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Route one engine-pushed line. Returns true if it was consumed as telemetry (and so must
/// not be treated as a command response).
fn route_pushed(line: &str) -> bool {
    // Engine errors are unsolicited telemetry, exactly like Fraymakers' — they must not be
    // mistaken for a command reply, and they belong in the log where the script-error scan
    // reads them.
    if line.starts_with("SCRIPTERR:") {
        if !push_log(line) { ERRORS.lock().unwrap_or_else(|e| e.into_inner()).push(line.to_string()); }
        return true;
    }
    // one each frame the game draws, match or not: the frame clock
    if line == "FRAMETICK" { crate::session::frame_tick(); return true; }
    if let Some(rest) = line.strip_prefix("FRAME:") {
        // label is the first field; a change is an animation transition. Only the FIRST
        // character's stream drives that: both are recorded now, and two interleaved streams
        // would report a transition every time the lines alternate.
        let f: Vec<&str> = rest.split('|').collect();
        let player: usize = f.get(9).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        let label = f.first().copied().unwrap_or("").trim().to_string();
        // (the clock is the FRAMETICK line above, one a frame whether or not there is a match)
        if !label.is_empty() && player == 0 {
            let mut last = LAST_LABEL.lock().unwrap_or_else(|e| e.into_inner());
            if *last != label {
                *last = label.clone();
                if !push_log(&format!("ANIM:{}", label.to_uppercase())) {
                    ANIM_CHANGES.lock().unwrap_or_else(|e| e.into_inner()).push(label);
                }
            }
        }
        // a hit is written down as it lands, beside the log, as the other game writes its own (`trail_engine::hits_file`)
        if let (Some(now), true) = (f.get(8).and_then(|d| d.trim().parse::<f64>().ok()), player < 4) {
            let mut taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
            let rise = now - taken[player];
            taken[player] = now;
            if rise > 0.0 {
                let log = PUSH_LOG.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(mut out) = log.and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p.with_file_name("hits")).ok()) { let _ = writeln!(out, "{player}|{rise}"); }
            }
        }
        let mut f = FRAMES.lock().unwrap();
        // Bounded: a session left recording must not grow without limit. 20k frames is
        // ~11 minutes of SSF2 at 30fps, far more than any single measurement window.
        if f.len() < 20_000 { f.push(rest.to_string()); }
        return true;
    }
    false
}

/// Clear the buffer — opens a recording window.
pub fn frames_clear() { FRAMES.lock().unwrap().clear(); }

/// Take everything pushed since the last clear.
pub fn frames_take() -> Vec<String> { FRAMES.lock().unwrap().clone() }

pub fn traj_path() -> String {
    std::env::temp_dir()
        .join("peptide_ssf2_traj.csv")
        .to_string_lossy()
        .replace('\\', "/")
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// The live loopback connection to the patched SSF2 (None until it dials in / after
/// it goes away). All `request()`s share it; the Mutex also serializes them, so the
/// matchStatus poll and a console command can't interleave on the one socket.
struct SockConn {
    writer: TcpStream,
}

/// Command replies, forwarded by the reader thread. Requests are serialized by the
/// `CONN` lock (one in flight at a time), so a single channel is enough — `request`
/// drains it until it sees its own seq.
static REPLIES: Mutex<Option<std::sync::mpsc::Receiver<String>>> = Mutex::new(None);
static CONN: Mutex<Option<SockConn>> = Mutex::new(None);

/// Bind the loopback listener BEFORE launching SSF2 (the engine connects from its
/// document ctor, so the port must already be open). Hand the returned listener to
/// `accept_engine` after the launch.
pub fn bind(port: u16) -> Result<TcpListener> {
    Ok(TcpListener::bind(("127.0.0.1", port))?)
}

/// Accept the engine's dial-in (call AFTER launch). Stores the live connection,
/// replacing any prior one. Bounded by `secs` so a no-show can't hang the boot.
pub fn accept_engine(listener: &TcpListener, secs: u64) -> Result<()> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        match listener.accept() {
            Ok((stream, _peer)) => {
                stream.set_nonblocking(false)?;
                let _ = stream.set_nodelay(true);
                let writer = stream.try_clone()?;
                // A DEDICATED READER THREAD, the same shape as `engine_link.rs`'s Fraymakers
                // pump. Without it the socket is only drained while a command is in
                // flight, so engine-pushed telemetry would sit in the kernel buffer until
                // someone happened to ask something — and the animation feed had to be a
                // 300ms poll instead of coming off the stream.
                let (tx, rx) = std::sync::mpsc::channel::<String>();
                *REPLIES.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
                std::thread::spawn(move || {
                    let mut r = BufReader::new(stream);
                    loop {
                        let mut line = String::new();
                        match r.read_line(&mut line) {
                            Ok(0) | Err(_) => break, // EOF / error — engine gone
                            Ok(_) => {
                                let l = line.trim_end_matches(['\r', '\n']);
                                // route engine-pushed telemetry; everything else is a reply
                                if !route_pushed(l) && tx.send(l.to_string()).is_err() { break; }
                            }
                        }
                    }
                });
                *CONN.lock().unwrap_or_else(|e| e.into_inner()) = Some(SockConn { writer });
                SCRIPT_LOADED.store(false, Ordering::Relaxed);
                return Ok(());
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline { bail!("SSF2 did not connect within {secs}s"); }
                // (the game is still starting: no frames and no event to wait on yet)
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => bail!("accept failed: {e}"),
        }
    }
}

/// Drop the current connection (on disconnect / before a fresh boot).
/// Whether this connection's engine has been given the command script yet.
pub static SCRIPT_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn disconnect() {
    SCRIPT_LOADED.store(false, Ordering::Relaxed);
    *CONN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Pick a loopback port for the SSF2 link (19000–20999), away from the Fraymakers
/// range (18000–19999). Wall-clock seeded so successive boots vary.
pub fn pick_port() -> u16 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7);
    // the clock is coarse on some machines (the same two or three values come back), and a
    // second session may already hold the one it gives: take the first free port from there
    let first = n % 2000;
    (0..2000u32)
        .map(|step| 19000 + ((first + step) % 2000) as u16)
        .find(|port| TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .unwrap_or(19000 + first as u16)
}

/// A process-unique starting seq (seeded from the wall clock; the atomic increments
/// within a process) so reply matching is robust across reconnects.
fn seq_base() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0);
    (nanos % 1_000_000_000) * 1000
}

/// Where an SSF2 session keeps its control file and log: `--dir`, else
/// `PEPTIDE_SSF2_SESSION_DIR`, else one well-known folder. (not the Fraymakers session's
/// `PEPTIDE_SESSION_DIR`: the two run side by side, and one folder is one pairing)
fn session_dir(args: &[String]) -> PathBuf {
    arg_val(args, "--dir")
        .or_else(|| std::env::var("PEPTIDE_SSF2_SESSION_DIR").ok().filter(|d| !d.trim().is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".peptide/ssf2-session"))
}

/// Send one command and read its reply over the socket. `command` is TAB-joined
/// "verb\ta1\ta2"; we prepend "<seq>\t" so the engine's `split("\t")` yields
/// [seq, verb, a1, a2]. The reply line is "<seq> <result>". Holds the connection
/// lock for the whole exchange (serializing all requests). A socket EOF surfaces as
/// an error AND drops the connection — that's how we learn SSF2 was closed.
pub fn request(command: &str, timeout: Duration) -> Result<String> {
    if SEQ.load(Ordering::Relaxed) == 0 { SEQ.store(seq_base().max(1), Ordering::Relaxed); }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut guard = CONN.lock().unwrap_or_else(|e| e.into_inner());
    let conn = guard.as_mut().ok_or_else(|| anyhow::anyhow!("no SSF2 connection"))?;

    // write the command — no trailing newline: one command per send, and the engine
    // reads `bytesAvailable` per socketData event (strict request/response).
    if let Err(e) = conn.writer.write_all(format!("{seq}\t{command}").as_bytes())
        .and_then(|_| conn.writer.flush())
    {
        *guard = None;
        bail!("SSF2 write failed (connection gone): {e}");
    }

    // Take replies off the reader thread until one matches our seq. Telemetry never
    // reaches this channel — the thread routes it — so anything non-matching here is a
    // stale reply from a timed-out earlier request.
    let prefix = format!("{seq} ");
    let deadline = Instant::now() + timeout;
    let rx_guard = REPLIES.lock().unwrap_or_else(|e| e.into_inner());
    let rx = rx_guard.as_ref().ok_or_else(|| anyhow::anyhow!("no SSF2 reader"))?;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() { bail!("no response for {command:?} within {timeout:?}"); }
        match rx.recv_timeout(left) {
            Ok(line) => {
                if let Some(rest) = line.strip_prefix(&prefix) { return Ok(rest.to_string()); }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                bail!("no response for {command:?} within {timeout:?}");
            }
            Err(_) => { *guard = None; bail!("SSF2 connection closed"); }
        }
    }
}


/// Wait until the engine is STABLY responsive — the SSF2 analogue of Fraymakers'
/// `READY` line. The per-frame reflection hook answers `PING` very early (from the
/// document ctor), but while SSF2 is still loading its boot content the engine
/// starves frames, so PINGs come back only intermittently and any command fired in
/// that window runs at a bad time and crashes the game. We therefore gate on a RUN
/// of `needed` consecutive PINGs (the streak resets on every miss): it can only
/// accumulate once the boot load is finished and frames run smoothly. This makes
/// the host "queue" the boot spawn / user commands until loading completes, instead
/// of firing them into the loading hook. Returns true on a clean streak, false on
/// overall timeout.
pub fn wait_ready(needed: u32, total: Duration) -> bool {
    let start = Instant::now();
    let deadline = start + total;
    // Minimum settle floor: SSF2's boot has lulls BETWEEN load phases where a single
    // PING (or even a quick probe) succeeds, so a streak alone can pass too early.
    // Require at least this much wall time before accepting readiness.
    let floor = Duration::from_secs(6);
    let mut streak = 0u32;
    while Instant::now() < deadline {
        // A MULTI-OP probe (3 round-trips that must ALL land) is a much stronger
        // "frames aren't being starved by a load" signal than a single PING: during
        // a load the per-frame handler can't service three requests back-to-back.
        if probe_responsive() {
            streak += 1;
            if streak >= needed && start.elapsed() >= floor { return true; }
            // the next frame if the game's clock is running, at most a quarter second if not
            crate::session::frame_wait(2, Duration::from_millis(250));
        } else {
            streak = 0; // a dropped probe means the engine is still loading — restart
        }
    }
    false
}

/// One multi-op responsiveness probe: read the live match's stage data (GC → GET →
/// READ). All three must land within the short window; a load starving frames will
/// drop at least one, which is exactly the "still loading" condition we gate on.
fn probe_responsive() -> bool {
    let t = Duration::from_millis(500);
    request("GC", t).is_ok()
        && request("GET\tstageData", t).is_ok()
        && request("READ", t).is_ok()
}

/// Block until the patched engine emits its one-shot `READY` line — the SSF2 analogue of
/// Fraymakers firing READY at boot complete. The link injects it at
/// the boot's initial-menu entry point (boot complete; see `abc_inject::inject_ready_signal`),
/// so this is a REAL boot-complete event, not the old PING-streak/flat-floor heuristic.
/// Reads the persistent connection until a bare `READY` line arrives (accumulating across
/// read timeouts so a split line isn't dropped) or `total` elapses. Returns true on READY.
pub fn wait_for_ready(total: Duration) -> bool {
    // READY arrives on the reader thread's channel like any other unsolicited line, so
    // this drains replies looking for it rather than owning the socket itself.
    let deadline = Instant::now() + total;
    let guard = REPLIES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(rx) = guard.as_ref() else { return false };
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() { return false; }
        match rx.recv_timeout(left) {
            Ok(line) => { if line.trim() == "READY" { return true; } }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return false,
            Err(_) => return false, // reader thread gone
        }
    }
}

/// Wait for the engine to be boot-complete. Primary path: the event-driven `READY` line.
/// Fallback (only if READY never arrives — e.g. an unexpected SSF2 build where the hook
/// no-op'd): the legacy responsiveness settle, so a boot still succeeds rather than hangs.
pub fn wait_ready_signal(total: Duration) -> bool {
    if wait_for_ready(total) {
        return true;
    }
    wait_ready(10, Duration::from_secs(6))
}

/// `peptide ssf2 send "<cmd>"` — one-shot command, printing the reply. Because the
/// engine dials into ONE process's socket, the live connection lives in the
/// `session` process; a standalone `send` therefore routes through the running
/// session's control file and reads the reply back from its log (a synchronous
/// `tell`). Start a session first (`peptide ssf2 session`).
pub fn send(args: &[String]) -> Result<()> {
    let cmd = crate::engine_link::tell_command(args);
    if cmd.trim().is_empty() { bail!("usage: peptide ssf2 send \"<command>\""); }
    let reply = crate::session::SessionDir { dir: session_dir(args), cli: "peptide ssf2" }.send(cmd.trim(), Duration::from_secs(10))?;
    println!("{reply}");
    Ok(())
}

/// What runs the patched game. Its own program by default; with `PEPTIDE_SSF2_PLAYER` set, that
/// player instead, handed the patched movie (and `PEPTIDE_SSF2_PLAYER_ARGS` before it, split on
/// spaces), so the same session drives the game inside another Flash player. That player's own
/// output is kept in the session directory, since what it reports is the point of running it.
fn engine_command(app: &std::path::Path, dir: &std::path::Path) -> std::process::Command {
    let Some(player) = std::env::var_os("PEPTIDE_SSF2_PLAYER") else {
        // (what the game itself prints is kept beside the session's log: a game that ends says why there, if anywhere)
        let kept = |name: &str| std::fs::File::create(dir.join(name)).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
        let mut cmd = std::process::Command::new(crate::ssf2::ssf2_exe_path(app));
        cmd.stdout(kept("game.out")).stderr(kept("game.err")).envs(engine_insert());
        return cmd;
    };
    let mut cmd = std::process::Command::new(player);
    if let Ok(extra) = std::env::var("PEPTIDE_SSF2_PLAYER_ARGS") {
        cmd.args(extra.split_whitespace());
    }
    cmd.arg(crate::ssf2::ssf2_swf_path(app));
    let out = |name: &str| std::fs::File::create(dir.join(name))
        .map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
    cmd.stdout(out("player.out")).stderr(out("player.err"));
    cmd
}

/// `peptide ssf2 session` — boot the patched app (echo handler for now) and run
/// the control-file command loop, mirroring each result to out.log.
pub fn session(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("peptide ssf2 session — boot SSF2 with the link in and hold it

  --char <a[,b…]>   fighter(s) to start the match with
  --stage <id>      stage to start it on
  --project <.fraytools>  play a project native to SSF2 as its own package
  --attach          drive the session already running instead of starting another
  --full            boot to the menus with the link only (no match)
  --inject <a[,b…]>  run these installed injections in the game (see `peptide injection`)
  --hooks           put the hook points in with no injection
  --dir <path>      session directory (default ~/.peptide/ssf2-session, or $PEPTIDE_SSF2_SESSION_DIR)

A session and the game it drives are ONE pairing: starting another replaces it.

Drive it with `peptide ssf2 tell \"<cmd>\"`, watch it with `peptide ssf2 log`.");
        return Ok(());
    }
    // read by the patch this launch makes and by the script loading after it
    if args.iter().any(|a| a == "--hooks") { std::env::set_var("PEPTIDE_HOOKS", "1"); }
    if let Some(ids) = arg_val(args, "--inject") {
        crate::injections::launch_with(&ids);
    }
    let dir = session_dir(args);
    std::fs::create_dir_all(&dir)?;
    // (`--project`: a project native to SSF2 plays as its own package, as Live plays it)
    if let Some(project) = arg_val(args, "--project") {
        let project = std::path::PathBuf::from(project);
        let built = crate::native_project::for_ssf2(&project)?;
        for l in built.not_written() { eprintln!("{l}"); }
        let fighters = crate::native_project::fighters_of(project.parent().unwrap_or(std::path::Path::new(".")));
        std::env::set_var("PEPTIDE_SSF2_DATA", crate::ssf2::live_swap(&built.path, built.costumes.as_deref(), &fighters, crate::ssf2::LIVE_STAGE, &dir)?.0);
    }
    let control = dir.join("control");
    let logp = dir.join("out.log");
    let metap = dir.join("meta");
    if !args.iter().any(|a| a == "--attach") { crate::config::Config::load().ssf2_needed().map_err(|e| anyhow::anyhow!(e))?; }
    // One pairing at a time, the same rule the Fraymakers session follows: `--attach` drives
    // the session already running, anything else stands it down and takes its place. Two
    // daemons on one session dir read the same control file and steal each other's commands.
    match crate::session::live_pairing(&dir) {
        Some(p) if args.iter().any(|a| a == "--attach") => {
            println!("peptide ssf2 session: attaching to the {} session already running \
                      (pid {}, port {}) — nothing new launched.\n  drive it with: peptide ssf2 tell \"<cmd>\"\n  watch it with: peptide ssf2 log",
                     p.engine, p.pid, p.port);
            return Ok(());
        }
        Some(p) => {
            let opts = crate::fastboot::BootOptions::from_cli(args);
            let cmd = crate::fastboot::command(crate::fastboot::Engine::Ssf2, &opts);
            if crate::session::adopt_pairing(&p, cmd.as_deref(), args, "peptide ssf2 tell") { return Ok(()); }
            eprintln!("peptide ssf2 session: replacing the {} session already running (pid {})", p.engine, p.pid);
            crate::session::end_pairing(&p);
        }
        None => {}
    }
    std::fs::write(&control, b"")?;
    std::fs::write(&logp, b"")?;

    // Same host-side overlay the Fraymakers session uses — one shared spawn, engine-agnostic.
    let _overlay = crate::overlay::spawn_for_session(&logp, args, "ssf2");

    // bind the loopback server FIRST (the engine dials in from its ctor), patch the
    // app to connect to that port, launch, then accept the connection.
    let port = pick_port();
    let listener = bind(port)?;
    disconnect(); // drop any stale connection
    // Quick boot: bake the match char + stage so SSF2 skips the disclaimer/menus and loads
    // straight toward the match (see inject_quickboot). `--full` = a normal boot (the
    // disclaimer plays and fires the event-driven READY).
    let opts = crate::fastboot::BootOptions::from_cli(args);
    let cfg = crate::config::Config::load();
    let fastboot: Option<(String, String)> = if opts.full {
        None
    } else {
        let ch = opts.char_name.clone().unwrap_or_else(|| cfg.ssf2_char());
        // `--stage` overrides the configured stage for the bake as well as the launch, which is
        // what BootOptions promises. Ignoring it here baked one stage and launched another, so a
        // stage named on the command line was never queued and never loaded.
        let stage = opts.stage_name.clone().unwrap_or_else(|| cfg.ssf2_stage());
        if ch.trim().is_empty() { None } else { Some((ch, stage)) }
    };
    let app = crate::ssf2::install_patched(
        port, fastboot.as_ref().map(|(c, s)| (c.as_str(), s.as_str())))?;
    let mut child = crate::platform::spawn_tied(&mut engine_command(&app, &dir))?;
    crate::platform::keep_behind(child.id());
    let _ = &metap;
    crate::session::write_pairing(&dir, "ssf2", port, "", Some(child.id()));

    let slog = |msg: &str| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&logp) {
            let _ = writeln!(f, "{msg}");
        }
        println!("{msg}");
    };
    set_push_log(logp.clone());
    slog(&format!("[ssf2-session] booted {} (pid {}) on :{port}; waiting for connection…", app.display(), child.id()));
    let mut connected = true;
    if let Err(e) = accept_engine(&listener, 30) {
        connected = false;
        slog(&format!("[ssf2-session] {e}"));
        // A LAUNCH THAT NEVER DIALS IN is usually parked on the runtime's own startup lock: a
        // named semaphore an earlier instance took and, killed outright, never gave back. The
        // kernel keeps it, and every launch after that waits on it before opening a single file.
        // The parked process names it (through its descriptor), so it is unlinked, the parked
        // instance let go, and the app started once more.
        if let Some(name) = stale_runtime_semaphore(child.id() as i32) {
            slog(&format!("[ssf2-session] the engine is parked on a stale runtime semaphore ({name}): clearing it and starting again"));
            let _ = child.kill();
            let _ = child.wait();
            unlink_named_semaphore(&name);
            child = crate::platform::spawn_tied(&mut engine_command(&app, &dir))?;
            crate::platform::keep_behind(child.id());
            crate::session::write_pairing(&dir, "ssf2", port, "", Some(child.id()));
            slog(&format!("[ssf2-session] booted {} again (pid {}); waiting for connection…", app.display(), child.id()));
            match accept_engine(&listener, 30) {
                Ok(()) => connected = true,
                Err(e) => slog(&format!("[ssf2-session] {e}")),
            }
        }
    }
    // a game that never dialled in has nothing to drive: it is closed and the session ends,
    // not left holding the folder for commands nothing will answer
    if !connected {
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(&metap);
        slog("[ssf2-session] the game never connected; session ended");
        anyhow::bail!("the game never connected");
    }

    // Readiness. Quick boot SKIPS the disclaimer, so there's no event-driven READY — use the
    // responsiveness heuristic (the boot loading settling un-starves frames). A normal boot
    // (--full) waits for the disclaimer's READY. Generous timeout for a cold boot either way.
    let ready = if fastboot.is_some() {
        wait_ready(10, Duration::from_secs(120))
    } else {
        wait_ready_signal(Duration::from_secs(120))
    };
    slog(if ready { "[ssf2-session] engine READY — peptide ssf2 tell \"<cmd>\"" }
         else { "[ssf2-session] engine never settled — accepting commands anyway" });

    // an injection listens from the start, not from the first line somebody types
    if ready && std::env::var("PEPTIDE_INJECTIONS").is_ok_and(|v| !v.trim().is_empty()) {
        match crate::ssf2_target::Ssf2Target::new().load_scripts() {
            Ok(_) => slog("[ssf2-session] injections loaded"),
            Err(e) => slog(&format!("[ssf2-session] injections did not load: {e}")),
        }
    }

    // Quick boot (headless): just like the Fraymakers `session --char`, land straight in a
    // match instead of parking the link at the boot screen. The match-launch (SPAWN +
    // config + GO) is host-driven over the link. The decision + command come from the
    // shared `fastboot` module (one home for CLI + GUI); `--full` opts out via BootOptions.
    if ready {
        let opts = crate::fastboot::BootOptions::from_cli(args);
        if let Some(cmd) = crate::fastboot::command(crate::fastboot::Engine::Ssf2, &opts) {
            slog(&format!("[ssf2-session] quick boot — auto-launching ({cmd})"));
            let mut target = crate::ssf2_target::Ssf2Target::new();
            match crate::debug_target::run_command(&mut target, &cmd) {
                Ok(Some(r)) => slog(&format!("<< {r}")),
                Ok(None) => {}
                Err(e) => {
                    slog(&format!("<< quick-boot spawn failed: {e}"));
                    if let Ok(Some(status)) = child.try_wait() { slog(&format!("[ssf2-session] the game ended ({status})")); }
                }
            }
        }
    }

    // ANIM state tracking, now genuinely the same shape as the Fraymakers session: the
    // engine PUSHES a label every frame and the reader thread routes it, so a transition is
    // just consecutive labels differing. This replaced a 300ms reflection poll that existed
    // only because the link used to be request/response with nothing engine-initiated —
    // the poll both cost a round trip and could miss a state that came and went between
    // samples.
    let anim_tick = move || {
        for label in anim_changes_take() {
            slog(&format!("ANIM:{}", label.to_uppercase()));
        }
        for e in errors_take() { slog(&e); }
        false
    };

    // Shared control-file tail loop (see `session::tail_control`); `exit`/`quit` kills the
    // app and stops the loop. SSF2 is synchronous RPC, so each line runs inline here.
    crate::session::tail_control(
        &control,
        Duration::from_millis(50),
        anim_tick,
        |raw| {
            if raw == "exit" || raw == "quit" {
                slog("[ssf2-session] exit");
                let _ = child.kill(); // cross-platform (was pkill -f SSF2-patched)
                return false;
            }
            slog(&format!(">> {raw}"));
            let mut target = crate::ssf2_target::Ssf2Target::new();
            match crate::debug_target::run_command(&mut target, raw) {
                Ok(Some(r)) => slog(&format!("<< {r}")),
                Ok(None) => {}
                Err(e) => {
                    slog(&format!("<< ERR: {e}"));
                    if let Ok(Some(status)) = child.try_wait() { slog(&format!("[ssf2-session] the game ended ({status})")); }
                }
            }
            true
        },
    );
    Ok(())
}

/// `peptide ssf2 jumpcapture <char>` — drive a live SSF2 jump and capture the
/// per-frame trajectory (written by the injected probe). Requires a running
/// `peptide ssf2 session`. Steps: SPAWN the char, wait for the match, navigate
/// to Characters[0], read its CharacterStats.JumpSpeed, set YSpeed=-JumpSpeed to
/// launch a jump, then read the trajectory CSV the probe accumulated.
pub fn jumpcapture(args: &[String]) -> Result<()> {
    let ch = args.iter().rev().find(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "mario".into());
    let t = Duration::from_secs(5);
    let nav = |path: &[&str]| -> Result<String> {
        // a path of reflection steps, root first, then each field read, then an index
        let mut last = String::new();
        for step in path { last = request(&step.replace(' ', "\t"), t)?; }
        Ok(last)
    };
    let stage = args.iter().position(|a| a == "--stage").and_then(|i| args.get(i+1)).cloned().unwrap_or_else(|| "battlefield".into());
    // 1. SPAWN: build the game + queue stage/char + kick the async resource load.
    println!("SPAWN {ch} on {stage} → {}", request(&format!("SPAWN\t{ch}\t{stage}"), Duration::from_secs(8))?);
    // 2. wait for the async resource load to finish.
    let mut loaded = false;
    for _ in 0..80 {
        if request("LOADED", t).map(|r| r == "true").unwrap_or(false) { loaded = true; break; }
        std::thread::sleep(Duration::from_millis(400));
    }
    println!("resources fully loaded: {loaded}");
    // 3. GO: start the match — spawns the stage next frame.
    println!("GO → {}", request("GO", Duration::from_secs(8))?);
    // wait for the match to come up (its stage data is there)
    let mut up = false;
    for _ in 0..40 {
        let _ = request("GC", t);
        let _ = request("GET\tstageData", t);
        if request("READ", t).map(|r| r != "null").unwrap_or(false) { up = true; break; }
        std::thread::sleep(Duration::from_millis(300));
    }
    if !up { bail!("match did not start (stageData stayed null) — SPAWN may need more setup"); }
    println!("match is live");
    // navigate to Characters[0]
    nav(&["GC", "GET stageData", "GET Characters", "IDX 0"])?;
    // read JumpSpeed: cur=char → CharacterStats → JumpSpeed
    nav(&["GET CharacterStats", "GET JumpSpeed"])?;
    let js = request("READ", t)?;
    println!("character JumpSpeed = {js}");
    let jsv: f64 = js.trim().parse().unwrap_or(15.0);
    let tp = traj_path();
    std::fs::write(&tp, b"")?;
    nav(&["GC", "GET stageData", "GET Characters", "IDX 0"])?;
    request(&format!("SETP\tYSpeed\t{}", -jsv), t)?;
    println!("launched jump (YSpeed = {}), capturing…", -jsv);
    std::thread::sleep(Duration::from_millis(1500));
    let traj = std::fs::read_to_string(&tp).unwrap_or_default();
    println!("=== SSF2 jump trajectory (t,X,Y,YSpeed) ===\n{traj}");
    // find apex (min Y, y is down-positive)
    let mut min_y = f64::INFINITY; let mut ground = f64::NEG_INFINITY;
    for line in traj.lines() {
        let cols: Vec<&str> = line.split(',').collect();
        if cols.len() >= 3 { if let Ok(y) = cols[2].parse::<f64>() { min_y = min_y.min(y); ground = ground.max(y); } }
    }
    if min_y.is_finite() {
        println!("SSF2 apex displacement = {:.1} px (ground {:.1} → apex {:.1})", ground - min_y, ground, min_y);
    }
    Ok(())
}

/// `peptide ssf2 tell "<cmd>"` — queue a command for a running session.
pub fn tell(args: &[String]) -> Result<()> {
    crate::session::SessionDir { dir: session_dir(args), cli: "peptide ssf2" }.tell(args);
    Ok(())
}

/// `peptide ssf2 log [-n N] [--follow] [--crash]` — print the session output log.
pub fn log(args: &[String]) -> Result<()> {
    crate::session::SessionDir { dir: session_dir(args), cli: "peptide ssf2" }.log(args);
    Ok(())
}

/// The name of the POSIX named semaphore a process holds on its first descriptors, if any:
/// the runtime opens its startup lock before anything else, so a launch parked on it shows
/// nothing but that descriptor. Read through the process-info call `lsof` uses (which lists the
/// semaphore but not its name).
#[cfg(target_os = "macos")]
fn stale_runtime_semaphore(pid: i32) -> Option<String> {
    extern "C" {
        fn proc_pidfdinfo(pid: i32, fd: i32, flavor: i32, buffer: *mut std::ffi::c_void, buffersize: i32) -> i32;
    }
    const PROC_PIDFDPSEMINFO: i32 = 4;
    let mut buf = vec![0u8; 8192];
    for fd in 0..8 {
        let n = unsafe { proc_pidfdinfo(pid, fd, PROC_PIDFDPSEMINFO, buf.as_mut_ptr() as *mut _, buf.len() as i32) };
        if n <= 0 { continue }
        // the name is the one printable run in the record
        let mut best: Option<String> = None;
        let mut cur = String::new();
        for &b in &buf[..n as usize] {
            if (0x20..0x7f).contains(&b) { cur.push(b as char); }
            else { if cur.len() >= 4 && best.as_ref().is_none_or(|x| cur.len() > x.len()) { best = Some(cur.clone()); } cur.clear(); }
        }
        if best.is_some() { return best }
    }
    None
}

#[cfg(not(target_os = "macos"))]
fn stale_runtime_semaphore(_pid: i32) -> Option<String> { None }

/// Unlink a POSIX named semaphore by name (both spellings the runtime might have used).
#[cfg(unix)]
fn unlink_named_semaphore(name: &str) {
    for n in [name.to_string(), format!("/{name}")] {
        if let Ok(c) = std::ffi::CString::new(n) {
            let _ = unsafe { libc::sem_unlink(c.as_ptr()) };
        }
    }
}

/// Windows has no POSIX named semaphores, so there is none to clear.
#[cfg(not(unix))]
fn unlink_named_semaphore(_name: &str) {}

/// a library the game is asked to load as it starts (macOS: one that shares its frames), named by
/// `$PEPTIDE_SSF2_INSERT`. it is set on the game alone, never on Peptide.
fn engine_insert() -> Vec<(&'static str, std::ffi::OsString)> {
    match std::env::var_os("PEPTIDE_SSF2_INSERT") {
        Some(lib) if cfg!(target_os = "macos") && !lib.is_empty() => vec![("DYLD_INSERT_LIBRARIES", lib)],
        _ => Vec::new(),
    }
}
